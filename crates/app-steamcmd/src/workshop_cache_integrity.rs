//! Old Workshop packages require file hashes, not merely ACF total byte counts.
//! A cached native manifest certifies a legacy package locally. Later native
//! `validate` successes persist exact SHA256 receipts outside the payload tree.
//! Neither source proves that an offline package is the latest remote version.
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::{Digest as _, Sha1};
use sha2::Sha256;

use crate::steam_depot::{self, Entry};
use crate::workshop_cache::InstalledItem;
use crate::{InstallCancellation, SteamWorkshopDownloadResult};

const MAX_RECEIPT: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 200_000;
static RECEIPT_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct FileDigest {
    pub(super) size: u64,
    pub(super) sha256: String,
}

pub(super) type Files = BTreeMap<String, FileDigest>;
pub(super) type Sha1s = BTreeMap<String, String>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    version: u32,
    app_id: u32,
    item_id: String,
    manifest: u64,
    files: Files,
}

pub(super) fn check_cancel(cancellation: &InstallCancellation) -> io::Result<()> {
    if cancellation.is_cancelled() {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Workshop verification cancelled",
        ))
    } else {
        Ok(())
    }
}

fn file_digests(
    path: &Path,
    cancellation: &InstallCancellation,
    with_sha1: bool,
    pinned_parent: bool,
    advance: &mut dyn FnMut(u64, u64),
) -> io::Result<(FileDigest, Option<String>)> {
    #[cfg(windows)]
    let mut file = if pinned_parent {
        crate::workshop_cache_windows::read_child(path)?
    } else {
        steam_depot::open_read(path)?
    };
    #[cfg(not(windows))]
    let mut file = steam_depot::open_read(path)?;
    let before = file.metadata()?;
    #[cfg(windows)]
    if pinned_parent {
        use std::os::windows::fs::MetadataExt;
        if !before.is_file()
            || before.file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                != 0
        {
            return Err(steam_depot::invalid("linked or non-file Workshop payload"));
        }
    }
    let mut sha1 = with_sha1.then(Sha1::new);
    let mut sha256 = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut size = 0_u64;
    loop {
        check_cancel(cancellation)?;
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size = size
            .checked_add(count as u64)
            .ok_or_else(|| steam_depot::invalid("Workshop file overflow"))?;
        if size > before.len() {
            return Err(steam_depot::invalid(
                "Workshop file changed during verification",
            ));
        }
        if let Some(sha1) = &mut sha1 {
            sha1.update(&buffer[..count]);
        }
        sha256.update(&buffer[..count]);
        advance(count as u64, 0);
    }
    let after = file.metadata()?;
    if size != before.len()
        || before.len() != after.len()
        || before.modified()? != after.modified()?
    {
        return Err(steam_depot::invalid(
            "Workshop file changed during verification",
        ));
    }
    // On Windows open_read excludes writers/replacements until this handle is
    // released. Recheck the plain path as well; lifecycle leases exclude app IO.
    if !pinned_parent {
        steam_depot::check_plain(path, false)?;
    }
    Ok((
        FileDigest {
            size,
            sha256: hex(&sha256.finalize()),
        },
        sha1.map(|hash| hex(&hash.finalize())),
    ))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn inventory(path: &Path, cancellation: &InstallCancellation) -> io::Result<Files> {
    let files = inventory_allow_empty(path, cancellation)?;
    if files.is_empty() {
        return Err(steam_depot::invalid("Workshop package has no files"));
    }
    Ok(files)
}

pub(super) fn inventory_allow_empty(
    path: &Path,
    cancellation: &InstallCancellation,
) -> io::Result<Files> {
    inventory_with_progress(path, cancellation, false, &mut |_, _| {}).map(|(files, _)| files)
}

pub(super) fn inventory_with_progress(
    path: &Path,
    cancellation: &InstallCancellation,
    with_sha1: bool,
    advance: &mut dyn FnMut(u64, u64),
) -> io::Result<(Files, Sha1s)> {
    let mut files = BTreeMap::new();
    let mut sha1s = BTreeMap::new();
    let mut entries = MAX_ENTRIES;
    #[cfg(windows)]
    let parents = match crate::workshop_cache_windows::pin_ancestors(path) {
        Ok(handles) => Some(handles),
        // An ACL may grant access to the known child but deny listing an ancestor.
        Err(error) if crate::workshop_cache_windows::pin_unavailable(&error) => None,
        Err(error) => return Err(error),
    };
    let mut inventory = Inventory {
        files: &mut files,
        sha1s: &mut sha1s,
        with_sha1,
        cancellation,
        advance,
    };
    #[cfg(windows)]
    let pinned = parents.is_some();
    #[cfg(not(windows))]
    let pinned = false;
    inventory.walk(path, path, 0, &mut entries, pinned)?;
    let mut spellings = std::collections::HashSet::new();
    if files
        .keys()
        .any(|name| !spellings.insert(steam_depot::folded(name)))
    {
        return Err(steam_depot::invalid("case-conflicting Workshop files"));
    }
    Ok((files, sha1s))
}

struct Inventory<'a> {
    files: &'a mut Files,
    sha1s: &'a mut Sha1s,
    with_sha1: bool,
    cancellation: &'a InstallCancellation,
    advance: &'a mut dyn FnMut(u64, u64),
}

impl Inventory<'_> {
    fn walk(
        &mut self,
        root: &Path,
        path: &Path,
        depth: usize,
        remaining: &mut usize,
        pinned: bool,
    ) -> io::Result<()> {
        check_cancel(self.cancellation)?;
        if depth > 64 {
            return Err(steam_depot::invalid(
                "Workshop package nesting exceeds its limit",
            ));
        }
        #[cfg(windows)]
        let directory = if pinned {
            match crate::workshop_cache_windows::directory(path) {
                Ok(handle) => Some(handle),
                Err(error) if crate::workshop_cache_windows::pin_unavailable(&error) => None,
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        #[cfg(windows)]
        let pinned = directory.is_some();
        if !pinned {
            steam_depot::check_plain(path, true)?;
        }
        for entry in fs::read_dir(path)? {
            check_cancel(self.cancellation)?;
            *remaining = remaining
                .checked_sub(1)
                .ok_or_else(|| steam_depot::invalid("Workshop package entry limit exceeded"))?;
            let entry = entry?;
            let child = entry.path();
            if entry.file_type()?.is_dir() {
                self.walk(root, &child, depth + 1, remaining, pinned)?;
            } else {
                let relative = child.strip_prefix(root).map_err(steam_depot::invalid)?;
                let relative = steam_depot::relative(
                    relative
                        .to_str()
                        .ok_or_else(|| steam_depot::invalid("non-Unicode Workshop path"))?,
                )?;
                let (digest, sha1) = file_digests(
                    &child,
                    self.cancellation,
                    self.with_sha1,
                    pinned,
                    self.advance,
                )?;
                if let Some(sha1) = sha1 {
                    self.sha1s.insert(relative.clone(), sha1);
                }
                self.files.insert(relative, digest);
                (self.advance)(0, 1);
            }
        }
        Ok(())
    }
}

pub(super) fn receipt_path(content: &Path, app: u32, id: &str) -> io::Result<PathBuf> {
    let workshop = content
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| steam_depot::invalid("invalid Workshop content root"))?;
    Ok(workshop
        .join(".langame-validated")
        .join(app.to_string())
        .join(format!("{id}.json")))
}

#[cfg(test)]
fn verify_old_item(
    content: &Path,
    steamcmd: &Path,
    install: &Path,
    app: u32,
    id: &str,
    installed: InstalledItem,
    cancellation: &InstallCancellation,
) -> io::Result<Files> {
    check_cancel(cancellation)?;
    let evidence = old_item_evidence(content, steamcmd, install, app, id, installed)?;
    let (actual, sha1s) = inventory_with_progress(
        &content.join(id),
        cancellation,
        evidence.needs_sha1(),
        &mut |_, _| {},
    )?;
    evidence.verify(installed, &actual, &sha1s)?;
    Ok(actual)
}

pub(super) enum Evidence {
    Receipt(Files),
    Manifest(BTreeMap<String, Entry>),
}

impl Evidence {
    pub(super) fn needs_sha1(&self) -> bool {
        matches!(self, Self::Manifest(_))
    }

    pub(super) fn matches_file_sizes<'a>(
        &'a self,
        sizes: impl Iterator<Item = (&'a str, u64)>,
    ) -> bool {
        match self {
            Self::Receipt(files) => {
                sizes.eq(files.iter().map(|(name, file)| (name.as_str(), file.size)))
            }
            Self::Manifest(files) => sizes.eq(files
                .iter()
                .map(|(name, entry)| (name.as_str(), entry.size))),
        }
    }

    pub(super) fn verify(
        &self,
        installed: InstalledItem,
        actual: &Files,
        sha1s: &Sha1s,
    ) -> io::Result<()> {
        if actual.is_empty()
            || actual
                .values()
                .try_fold(0_u64, |s, f| s.checked_add(f.size))
                != Some(installed.bytes)
        {
            return Err(steam_depot::invalid(
                "Workshop package size differs from installed manifest",
            ));
        }
        match self {
            Self::Receipt(files) if files == actual => Ok(()),
            Self::Receipt(_) => Err(steam_depot::invalid(
                "Workshop package differs from its native validation receipt",
            )),
            Self::Manifest(files)
                if files.len() == actual.len()
                    && files.iter().all(|(name, entry)| {
                        actual.get(name).is_some_and(|file| file.size == entry.size)
                            && sha1s.get(name) == Some(&entry.sha1)
                    }) =>
            {
                Ok(())
            }
            Self::Manifest(_) => Err(steam_depot::invalid(
                "Workshop files differ from native manifest",
            )),
        }
    }
}

pub(super) fn old_item_evidence(
    content: &Path,
    steamcmd: &Path,
    install: &Path,
    app: u32,
    id: &str,
    installed: InstalledItem,
) -> io::Result<Evidence> {
    match validated_files(content, app, id, installed.manifest) {
        Ok(files) => return Ok(Evidence::Receipt(files)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    manifest_evidence(steamcmd, install, app, installed.manifest)
}

pub(super) fn manifest_evidence(
    steamcmd: &Path,
    install: &Path,
    app: u32,
    manifest: u64,
) -> io::Result<Evidence> {
    // The UGC app/manifest identity must match inside the native manifest too.
    // Unsupported/encrypted/missing manifests never authorize legacy reuse.
    // https://github.com/SteamRE/DepotDownloader/blob/master/DepotDownloader/ContentDownloader.cs
    let mut expected: Option<BTreeMap<String, Entry>> = None;
    for base in std::iter::once(steamcmd).chain((install != steamcmd).then_some(install)) {
        let manifest_path = base
            .join("depotcache")
            .join(format!("{app}_{manifest}.manifest"));
        let bytes = match steam_depot::bounded(&manifest_path, steam_depot::MAX_MANIFEST) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let files = steam_depot::manifest::manifest(&bytes, u64::from(app), manifest)?;
        if expected.as_ref().is_some_and(|old| old != &files) {
            return Err(steam_depot::invalid(
                "conflicting cached Workshop manifests",
            ));
        }
        expected = Some(files);
    }
    let expected = expected.ok_or_else(|| steam_depot::invalid("Workshop cache has no file integrity evidence; validate it once while Steam is available"))?;
    Ok(Evidence::Manifest(expected))
}

pub(super) fn validated_files(
    content: &Path,
    app: u32,
    id: &str,
    manifest: u64,
) -> io::Result<Files> {
    matching_validated_files(content, app, id, manifest)?.ok_or_else(|| {
        steam_depot::invalid("Workshop package differs from its native validation receipt")
    })
}

/// A well-formed receipt for an older revision cannot describe the newly installed bytes.
pub(super) fn matching_validated_files(
    content: &Path,
    app: u32,
    id: &str,
    manifest: u64,
) -> io::Result<Option<Files>> {
    let bytes = steam_depot::bounded(&receipt_path(content, app, id)?, MAX_RECEIPT)?;
    let receipt: Receipt = serde_json::from_slice(&bytes).map_err(steam_depot::invalid)?;
    if receipt.version != 1
        || receipt.app_id != app
        || receipt.item_id != id
        || receipt.manifest == 0
    {
        return Err(steam_depot::invalid(
            "Workshop package differs from its native validation receipt",
        ));
    }
    Ok((receipt.manifest == manifest).then_some(receipt.files))
}

pub(super) fn matches_file_stamp(
    path: &Path,
    stamp: app_core::StartupFileStamp,
    expected: &FileDigest,
    cancel: &InstallCancellation,
) -> io::Result<bool> {
    let (digest, _) = file_digests(path, cancel, false, false, &mut |_, _| {})?;
    Ok(digest == *expected
        && app_core::StartupFileStamp::from_metadata(&fs::symlink_metadata(path)?)? == stamp)
}

/// Publish receipts only for the exact result of a successful native validate,
/// while both lifecycle leases remain held. Call from the caller's owned IO worker.
pub fn record_validated_workshop_items(
    result: &SteamWorkshopDownloadResult,
    guard: &crate::GameInstallLifecycleGuard,
    steamcmd: &crate::SteamCmdLifecycleGuard,
    settings: &app_core::AppSettings,
    cancellation: &InstallCancellation,
) -> Result<(), crate::SteamCmdError> {
    record_validated_workshop_items_with_progress(
        result,
        guard,
        steamcmd,
        settings,
        cancellation,
        &mut |_| {},
    )
    .map(|_| ())
}

pub fn record_validated_workshop_items_with_progress(
    result: &SteamWorkshopDownloadResult,
    guard: &crate::GameInstallLifecycleGuard,
    steamcmd: &crate::SteamCmdLifecycleGuard,
    settings: &app_core::AppSettings,
    cancellation: &InstallCancellation,
    on_progress: &mut impl FnMut(app_core::InstallVerificationProgress),
) -> Result<crate::VerifiedWorkshopCache, crate::SteamCmdError> {
    guard.0.ensure_root(Path::new(&result.install_root))?;
    steamcmd.ensure_settings(settings)?;
    let mut progress = crate::workshop_cache_transaction_progress::Progress::new(on_progress);
    progress.begin(
        app_core::InstallVerificationStage::CheckingSourceData,
        (0, 0),
    );
    let mut verified = Vec::with_capacity(result.items.len());
    for item in &result.items {
        if item.item_id.len() < 6 || !item.item_id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(crate::SteamCmdError::MissingWorkshopItemIds);
        }
        let path = Path::new(&item.expected_path);
        let content = path
            .parent()
            .ok_or(crate::SteamCmdError::MissingWorkshopItemIds)?;
        let known = crate::workshop_paths::resolve_workshop_content_roots(
            Path::new(&result.install_root),
            Path::new(&crate::steamcmd_status(settings).root),
            result.consumer_app_id,
        );
        if ![known.0, known.1]
            .iter()
            .any(|root| path == root.join(&item.item_id))
            || !item.expected_path_exists
        {
            return Err(crate::SteamCmdError::MissingWorkshopItemIds);
        }
        let receipt = record_item_with_progress(
            content,
            result.consumer_app_id,
            &item.item_id,
            cancellation,
            &mut |b, f| progress.advance(b, f),
        )
        .map_err(|source| crate::SteamCmdError::WorkshopInventoryRead {
            path: path.to_path_buf(),
            source,
        })?;
        crate::workshop_instance_membership::record_native_success(
            Path::new(&result.install_root),
            result.consumer_app_id,
            &item.item_id,
            receipt.manifest,
            cancellation,
        )
        .map_err(|source| crate::SteamCmdError::WorkshopInventoryRead {
            path: path.to_path_buf(),
            source,
        })?;
        verified.push(crate::workshop_cache_transaction::VerifiedItem {
            id: item.item_id.clone(),
            path: path.into(),
            files: receipt.files,
        });
    }
    Ok(crate::VerifiedWorkshopCache {
        result: result.clone(),
        items: verified,
    })
}

pub(super) fn record_item(
    content: &Path,
    app: u32,
    id: &str,
    cancellation: &InstallCancellation,
) -> io::Result<()> {
    record_item_with_progress(content, app, id, cancellation, &mut |_, _| {}).map(|_| ())
}

fn record_item_with_progress(
    content: &Path,
    app: u32,
    id: &str,
    cancellation: &InstallCancellation,
    advance: &mut dyn FnMut(u64, u64),
) -> io::Result<Receipt> {
    let installed = crate::workshop_cache::read_installed_inventory(content, app, true)
        .map_err(io::Error::other)?;
    let installed = installed
        .get(id)
        .ok_or_else(|| steam_depot::invalid("missing completed Workshop manifest"))?;
    let (files, _) = inventory_with_progress(&content.join(id), cancellation, false, advance)?;
    check_cancel(cancellation)?;
    if files.is_empty() {
        return Err(steam_depot::invalid("Workshop package has no files"));
    }
    if files
        .values()
        .try_fold(0_u64, |sum, file| sum.checked_add(file.size))
        != Some(installed.bytes)
    {
        return Err(steam_depot::invalid(
            "Workshop validation byte count changed",
        ));
    }
    let receipt = Receipt {
        version: 1,
        app_id: app,
        item_id: id.into(),
        manifest: installed.manifest,
        files,
    };
    let bytes = serde_json::to_vec(&receipt).map_err(steam_depot::invalid)?;
    if bytes.len() > MAX_RECEIPT {
        return Err(steam_depot::invalid("Workshop receipt exceeds bound"));
    }
    let path = receipt_path(content, app, id)?;
    crate::dst_workshop_cache_fs::ensure_plain_directory(
        path.parent()
            .ok_or_else(|| steam_depot::invalid("Workshop receipt has no parent"))?,
    )
    .map_err(io::Error::other)?;
    let sequence = RECEIPT_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporary = path.with_extension(format!("json-{}-{sequence}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let write_result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    // Existing receipts are only replaced after the new, bounded file is durable.
    let previous = path.with_extension(format!("previous-{}-{sequence}", std::process::id()));
    let had_previous = path.try_exists()?;
    if had_previous {
        steam_depot::check_plain(&path, false)?;
        fs::rename(&path, &previous)?;
    }
    if let Err(error) = fs::rename(&temporary, &path) {
        if had_previous {
            fs::rename(&previous, &path)?;
        }
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if had_previous {
        fs::remove_file(previous)?;
    }
    Ok(receipt)
}

#[cfg(test)]
#[path = "workshop_cache_integrity_tests.rs"]
mod tests;
