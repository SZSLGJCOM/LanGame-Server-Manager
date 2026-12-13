//! Preserve both SteamCMD-managed cache locations before native in-place writes.
//! Rollback is explicit and checked; uncertain recovery data remains on disk.
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::steam_depot;
use crate::workshop_cache::InstalledItem;
use crate::workshop_cache_integrity::{self as integrity, Files};
use crate::{InstallCancellation, SteamWorkshopDownloadItemResult, SteamWorkshopDownloadResult};
use app_core::{InstallVerificationProgress, InstallVerificationStage};

use crate::workshop_cache_transaction_copy as copy;
use crate::workshop_cache_transaction_progress::Progress;

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Optional semantic source choices supplied by the game adapter. A choice can
/// only select this request's IDs within the two protected managed cache roots.
#[derive(Clone, Copy)]
pub struct WorkshopCacheScope<'a> {
    pub consumer_app_id: u32,
    pub install_root: &'a Path,
    pub ids: &'a [String],
    pub fallback_sources: Option<&'a BTreeMap<String, Vec<PathBuf>>>,
}

#[derive(Debug, Clone)]
pub(super) struct VerifiedItem {
    pub(super) id: String,
    pub(super) path: PathBuf,
    pub(super) files: Files,
}

#[derive(Debug, Clone)]
pub struct VerifiedWorkshopCache {
    pub(super) result: SteamWorkshopDownloadResult,
    pub(super) items: Vec<VerifiedItem>,
}

/// A complete original deployment containing additional operator/game files.
/// These files have no known replacement policy, so publication may only leave
/// this exact deployment in place when the native package itself is unchanged.
#[derive(Debug, Clone)]
pub struct WorkshopDeploymentProtection {
    id: String,
    path: PathBuf,
    files: Files,
    payload: Option<Files>,
}

impl WorkshopDeploymentProtection {
    pub fn item_id(&self) -> &str {
        &self.id
    }
    pub fn verify(&self, path: &Path, cancellation: &InstallCancellation) -> io::Result<()> {
        if path != self.path || integrity::inventory(path, cancellation)? != self.files {
            return Err(steam_depot::invalid(
                "original Workshop deployment or operator data changed; replacement refused",
            ));
        }
        Ok(())
    }
    pub fn payload_unchanged(
        &self,
        source: &Path,
        cancellation: &InstallCancellation,
    ) -> io::Result<bool> {
        match &self.payload {
            Some(payload) => Ok(integrity::inventory(source, cancellation)? == *payload),
            None => Ok(false),
        }
    }
}

fn replaceable_deployment(
    app: u32,
    package: &Files,
    deployed: &Files,
    retain: fn(&str) -> bool,
) -> bool {
    deployed.iter().all(|(name, digest)| {
        let Some(original) = package.get(name) else {
            return false;
        };
        // tModLoader ships workshop.json at the item root. Only the verified
        // package's own copy may be replaced along with the mod.
        !retain(name)
            || (app == app_core::terraria::TML_WORKSHOP_APP_ID
                && name.eq_ignore_ascii_case("workshop.json")
                && digest == original)
    })
}

impl VerifiedWorkshopCache {
    /// Capture the exact payload that this invocation's native validate selected.
    /// Only the owned prefetch runner may establish this proof without an older
    /// receipt; it retains every selected source root while hashing.
    pub(super) fn capture_native_download(
        result: SteamWorkshopDownloadResult,
        cancellation: &InstallCancellation,
    ) -> io::Result<Self> {
        let items = result
            .items
            .iter()
            .map(|item| {
                let path = PathBuf::from(&item.expected_path);
                Ok(VerifiedItem {
                    id: item.item_id.clone(),
                    files: integrity::inventory(&path, cancellation)?,
                    path,
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self { result, items })
    }

    /// Called only after publication verified the staged bytes against this proof.
    pub(super) fn relocated_to(mut self, install_root: &Path) -> Self {
        let content = install_root
            .join("steamapps/workshop/content")
            .join(self.result.consumer_app_id.to_string());
        self.result.install_root = install_root.to_string_lossy().into_owned();
        self.result.workshop_root = content.to_string_lossy().into_owned();
        for item in &mut self.result.items {
            item.expected_path = content.join(&item.item_id).to_string_lossy().into_owned();
        }
        for item in &mut self.items {
            item.path = content.join(&item.id);
        }
        self
    }

    pub fn download_result(&self) -> &SteamWorkshopDownloadResult {
        &self.result
    }

    pub fn protect_deployed_item(
        &self,
        id: &str,
        path: &Path,
        cancellation: &InstallCancellation,
    ) -> io::Result<Option<WorkshopDeploymentProtection>> {
        self.protect_deployed_item_with_retained_files(id, path, |_| false, |_| false, cancellation)
    }

    pub fn protect_deployed_item_with_retained_files(
        &self,
        id: &str,
        path: &Path,
        retain: fn(&str) -> bool,
        reject_unowned: fn(&str) -> bool,
        cancellation: &InstallCancellation,
    ) -> io::Result<Option<WorkshopDeploymentProtection>> {
        let item = self
            .items
            .iter()
            .find(|item| item.id == id)
            .ok_or_else(|| steam_depot::invalid("unrequested Workshop deployment"))?;
        let files = match integrity::inventory_allow_empty(path, cancellation) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if files
            .keys()
            .any(|name| !item.files.contains_key(name) && reject_unowned(name))
        {
            return Err(steam_depot::invalid(
                "Workshop loading root contains an unknown loadable payload outside the validated package; automatic replacement and cached startup refused, existing files preserved",
            ));
        }
        if files.iter().any(|(name, digest)| {
            retain(name) && item.files.get(name).is_some_and(|old| old != digest)
        }) {
            return Err(steam_depot::invalid(
                "operator configuration supplied by the Mod was modified; automatic replacement refused to preserve its bytes",
            ));
        }
        if replaceable_deployment(self.result.consumer_app_id, &item.files, &files, retain) {
            return Ok(None);
        }
        if item
            .files
            .iter()
            .any(|(name, digest)| files.get(name) != Some(digest))
        {
            return Err(steam_depot::invalid(
                "Workshop deployment contains additional operator data and its payload is incomplete or damaged; automatic root replacement refused to preserve those files",
            ));
        }
        Ok(Some(WorkshopDeploymentProtection {
            id: id.into(),
            path: path.into(),
            files,
            payload: Some(item.files.clone()),
        }))
    }

    /// The actual native deployment must match the old, certified package too.
    pub fn verify_deployed_item(
        &self,
        id: &str,
        path: &Path,
        cancellation: &InstallCancellation,
    ) -> io::Result<()> {
        self.verify_deployed_item_with_progress(id, path, cancellation, &mut |_| {})
    }

    pub fn verify_deployed_item_with_progress(
        &self,
        id: &str,
        path: &Path,
        cancellation: &InstallCancellation,
        on_progress: &mut impl FnMut(InstallVerificationProgress),
    ) -> io::Result<()> {
        let mut progress = Progress::new(on_progress);
        progress.begin(InstallVerificationStage::CheckingRecoveryData, (0, 0));
        self.verify_deployed_with_counter(id, path, cancellation, &mut progress)?;
        drop(progress);
        integrity::check_cancel(cancellation)
    }

    pub(super) fn verify_deployed_with_counter(
        &self,
        id: &str,
        path: &Path,
        cancellation: &InstallCancellation,
        progress: &mut Progress<'_>,
    ) -> io::Result<()> {
        integrity::check_cancel(cancellation)?;
        let item = self
            .items
            .iter()
            .find(|item| item.id == id)
            .ok_or_else(|| steam_depot::invalid("unrequested Workshop deployment"))?;
        let (files, _) =
            integrity::inventory_with_progress(path, cancellation, false, &mut |b, f| {
                progress.advance(b, f)
            })?;
        if files.is_empty() {
            return Err(steam_depot::invalid("Workshop package has no files"));
        }
        if files != item.files {
            return Err(steam_depot::invalid(
                "deployed Workshop package is missing or differs from verified cache",
            ));
        }
        Ok(())
    }
}

#[derive(Debug)]
enum Saved {
    Directory(Files),
    File(Vec<u8>, fs::Permissions),
    Missing,
}

#[derive(Debug)]
struct Entry {
    path: PathBuf,
    backup: PathBuf,
    saved: Saved,
    verified_app: Option<u32>,
}

impl Entry {
    fn verify(
        &self,
        path: &Path,
        cancellation: &InstallCancellation,
        progress: &mut Progress<'_>,
    ) -> io::Result<()> {
        integrity::check_cancel(cancellation)?;
        let matches = match &self.saved {
            Saved::Directory(expected) => {
                let (actual, _) =
                    integrity::inventory_with_progress(path, cancellation, false, &mut |b, f| {
                        progress.advance(b, f)
                    })?;
                actual == *expected
            }
            Saved::File(expected, _) => {
                let actual = steam_depot::bounded(path, 64 * 1024 * 1024)?;
                progress.advance(actual.len() as u64, 1);
                actual == *expected
            }
            Saved::Missing => !path.try_exists()?,
        };
        if !matches {
            return Err(steam_depot::invalid(
                "preserved Workshop data differs from its original inventory",
            ));
        }
        Ok(())
    }
}

/// Holds only requested cache packages and their per-app ACFs. Neither game
/// configuration, saves, credentials, nor disabled package payloads are backed up
/// or changed. The caller retains both lifecycle leases through every method.
pub struct WorkshopCacheTransaction {
    stage: PathBuf,
    stages: Vec<PathBuf>,
    entries: Vec<Entry>,
    fallback: Option<VerifiedWorkshopCache>,
}

impl WorkshopCacheTransaction {
    pub fn verified_cache(&self) -> Option<&VerifiedWorkshopCache> {
        self.fallback.as_ref()
    }

    /// No integrity proof can authorize treating an unknown original extra file
    /// as disposable payload. This only blocks publication; it never certifies
    /// fallback or prevents a native repairing download from being attempted.
    pub fn protect_uncertified_deployment(
        &self,
        id: &str,
        path: &Path,
        cancellation: &InstallCancellation,
    ) -> io::Result<Option<WorkshopDeploymentProtection>> {
        self.protect_uncertified_deployment_with_retained_files(id, path, |_| false, cancellation)
    }

    pub fn protect_uncertified_deployment_with_retained_files(
        &self,
        id: &str,
        path: &Path,
        retain: fn(&str) -> bool,
        cancellation: &InstallCancellation,
    ) -> io::Result<Option<WorkshopDeploymentProtection>> {
        let mut sources = Vec::new();
        let mut verified = None;
        let mut requested = false;
        for entry in &self.entries {
            if entry.path.file_name().and_then(|name| name.to_str()) == Some(id) {
                requested = true;
                if let Saved::Directory(files) = &entry.saved {
                    sources.push(files);
                    if let Some(app) = entry.verified_app {
                        verified.get_or_insert((app, files));
                    }
                }
            }
        }
        if !requested {
            return Err(steam_depot::invalid("unrequested Workshop deployment"));
        }
        let files = match integrity::inventory_allow_empty(path, cancellation) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        // A newly requested item can prevent batch fallback without invalidating
        // the per-item evidence collected before SteamCMD ran.
        if verified
            .is_some_and(|(app, package)| replaceable_deployment(app, package, &files, retain))
            || files
                .keys()
                .all(|name| sources.iter().any(|source| source.contains_key(name)) && !retain(name))
        {
            return Ok(None);
        }
        Ok(Some(WorkshopDeploymentProtection {
            id: id.into(),
            path: path.into(),
            files,
            payload: None,
        }))
    }
    /// Read-only proof used when a backup cannot be allocated before any native
    /// update has run. Caller must still verify actual deployment before starting.
    pub fn verify_existing(
        settings: &app_core::AppSettings,
        app: u32,
        install: &Path,
        ids: &[String],
        guard: &crate::GameInstallLifecycleGuard,
        steamcmd: &crate::SteamCmdLifecycleGuard,
        cancellation: &InstallCancellation,
    ) -> Result<Option<VerifiedWorkshopCache>, crate::SteamCmdError> {
        Self::verify_scoped(
            settings,
            WorkshopCacheScope {
                consumer_app_id: app,
                install_root: install,
                ids,
                fallback_sources: None,
            },
            guard,
            steamcmd,
            cancellation,
        )
    }

    pub fn verify_scoped(
        settings: &app_core::AppSettings,
        scope: WorkshopCacheScope<'_>,
        guard: &crate::GameInstallLifecycleGuard,
        steamcmd: &crate::SteamCmdLifecycleGuard,
        cancellation: &InstallCancellation,
    ) -> Result<Option<VerifiedWorkshopCache>, crate::SteamCmdError> {
        Self::verify_scoped_with_progress(
            settings,
            scope,
            guard,
            steamcmd,
            cancellation,
            &mut |_| {},
        )
    }

    pub fn verify_scoped_with_progress(
        settings: &app_core::AppSettings,
        scope: WorkshopCacheScope<'_>,
        guard: &crate::GameInstallLifecycleGuard,
        steamcmd: &crate::SteamCmdLifecycleGuard,
        cancellation: &InstallCancellation,
        on_progress: &mut impl FnMut(InstallVerificationProgress),
    ) -> Result<Option<VerifiedWorkshopCache>, crate::SteamCmdError> {
        let (native, roots, ids) = scoped_context(settings, &scope, guard, steamcmd)?;
        verify_existing_cache(
            WorkshopCacheScope { ids: &ids, ..scope },
            &native,
            &roots,
            cancellation,
            &mut Progress::new(on_progress),
        )
        .map_err(|source| crate::SteamCmdError::WorkshopInventoryRead {
            path: scope.install_root.to_path_buf(),
            source,
        })
    }

    pub fn instance_candidate_ids(
        settings: &app_core::AppSettings,
        app: u32,
        install: &Path,
        guard: &crate::GameInstallLifecycleGuard,
        steamcmd: &crate::SteamCmdLifecycleGuard,
        cancellation: &InstallCancellation,
    ) -> Result<Vec<String>, crate::SteamCmdError> {
        guard.0.ensure_root(install)?;
        steamcmd.ensure_settings(settings)?;
        crate::workshop_instance_membership::instance_candidate_ids(install, app, cancellation)
            .map_err(|source| crate::SteamCmdError::WorkshopInventoryRead {
                path: install.to_path_buf(),
                source,
            })
    }
    pub fn prepare(
        settings: &app_core::AppSettings,
        app: u32,
        install: &Path,
        ids: &[String],
        guard: &crate::GameInstallLifecycleGuard,
        steamcmd: &crate::SteamCmdLifecycleGuard,
        cancellation: &InstallCancellation,
    ) -> Result<Self, crate::SteamCmdError> {
        Self::prepare_scoped(
            settings,
            WorkshopCacheScope {
                consumer_app_id: app,
                install_root: install,
                ids,
                fallback_sources: None,
            },
            guard,
            steamcmd,
            cancellation,
        )
    }

    pub fn prepare_scoped(
        settings: &app_core::AppSettings,
        scope: WorkshopCacheScope<'_>,
        guard: &crate::GameInstallLifecycleGuard,
        steamcmd: &crate::SteamCmdLifecycleGuard,
        cancellation: &InstallCancellation,
    ) -> Result<Self, crate::SteamCmdError> {
        Self::prepare_scoped_with_progress(
            settings,
            scope,
            guard,
            steamcmd,
            cancellation,
            &mut |_| {},
        )
    }

    pub fn prepare_scoped_with_progress(
        settings: &app_core::AppSettings,
        scope: WorkshopCacheScope<'_>,
        guard: &crate::GameInstallLifecycleGuard,
        steamcmd: &crate::SteamCmdLifecycleGuard,
        cancellation: &InstallCancellation,
        on_progress: &mut impl FnMut(InstallVerificationProgress),
    ) -> Result<Self, crate::SteamCmdError> {
        let (native, roots, ids) = scoped_context(settings, &scope, guard, steamcmd)?;
        Self::capture_with_progress(
            WorkshopCacheScope { ids: &ids, ..scope },
            &native,
            &roots,
            cancellation,
            &mut Progress::new(on_progress),
        )
        .map_err(|source| crate::SteamCmdError::WorkshopInventoryRead {
            path: scope.install_root.to_path_buf(),
            source,
        })
    }

    #[cfg(test)]
    fn capture(
        app: u32,
        install: &Path,
        steamcmd: &Path,
        roots: &[PathBuf],
        ids: &[String],
        cancellation: &InstallCancellation,
    ) -> io::Result<Self> {
        Self::capture_scoped(
            WorkshopCacheScope {
                consumer_app_id: app,
                install_root: install,
                ids,
                fallback_sources: None,
            },
            steamcmd,
            roots,
            cancellation,
        )
    }

    #[cfg(test)]
    fn capture_scoped(
        scope: WorkshopCacheScope<'_>,
        steamcmd: &Path,
        roots: &[PathBuf],
        cancellation: &InstallCancellation,
    ) -> io::Result<Self> {
        Self::capture_with_progress(
            scope,
            steamcmd,
            roots,
            cancellation,
            &mut Progress::new(&mut |_| {}),
        )
    }

    fn capture_with_progress(
        scope: WorkshopCacheScope<'_>,
        steamcmd: &Path,
        roots: &[PathBuf],
        cancellation: &InstallCancellation,
        progress: &mut Progress<'_>,
    ) -> io::Result<Self> {
        Self::capture_using(scope, steamcmd, roots, cancellation, progress, copy::copy)
    }

    fn capture_using(
        scope: WorkshopCacheScope<'_>,
        steamcmd: &Path,
        roots: &[PathBuf],
        cancellation: &InstallCancellation,
        progress: &mut Progress<'_>,
        mut copy_file: impl FnMut(
            &Path,
            &Path,
            u64,
            &InstallCancellation,
            &mut Progress<'_>,
        ) -> io::Result<u64>,
    ) -> io::Result<Self> {
        let app = scope.consumer_app_id;
        let install = scope.install_root;
        let ids = scope.ids;
        steam_depot::check_plain(install, true)?;
        require_no_unconfirmed_recovery(install)?;
        progress.begin(InstallVerificationStage::CheckingSourceData, (0, 0));
        integrity::check_cancel(cancellation)?;
        let mut evidence = fallback_evidence(
            app,
            install,
            steamcmd,
            roots,
            ids,
            cancellation,
            scope.fallback_sources,
        )?;
        let mut certified = HashMap::new();
        let stage = install.join(format!(
            ".langame-workshop-recovery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&stage)?;
        let native_stage = steamcmd.join(format!(
            ".langame-workshop-recovery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let native_stage_result = crate::dst_workshop_cache_fs::ensure_plain_directory(steamcmd)
            .map_err(cache_fs_error)
            .and_then(|_| fs::create_dir(&native_stage));
        if let Err(error) = native_stage_result {
            let _ = fs::remove_dir(&stage);
            return Err(error);
        }
        let mut result = Self {
            // Remove the secondary stage first so the coordinator/index remains
            // available if cleanup fails. Every live-path rename stays on its volume.
            stages: vec![native_stage.clone(), stage.clone()],
            stage,
            entries: Vec::new(),
            fallback: None,
        };
        let capture_result: io::Result<()> = (|| {
            let mut paths = std::collections::HashSet::new();
            let mut capture =
                |result: &mut Self, path: PathBuf, local_stage: &Path| -> io::Result<()> {
                    integrity::check_cancel(cancellation)?;
                    let backup = local_stage.join(result.entries.len().to_string());
                    let mut verified_app = None;
                    let saved = match fs::symlink_metadata(&path) {
                        Ok(metadata) if metadata.is_dir() => {
                            let proof = evidence.take(&path);
                            let (files, sha1s) = integrity::inventory_with_progress(
                                &path,
                                cancellation,
                                proof
                                    .as_ref()
                                    .is_some_and(|(_, evidence)| evidence.needs_sha1()),
                                &mut |b, f| progress.advance(b, f),
                            )?;
                            if let Some((installed, proof)) = proof
                                && proof.verify(installed, &files, &sha1s).is_ok()
                            {
                                certified.insert(path.clone(), result.entries.len());
                                verified_app = Some(app);
                            }
                            Saved::Directory(files)
                        }
                        Ok(metadata) => {
                            let bytes = steam_depot::bounded(&path, 64 * 1024 * 1024)?;
                            progress.advance(bytes.len() as u64, 1);
                            Saved::File(bytes, metadata.permissions())
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {
                            plain_existing_ancestors(&path)?;
                            Saved::Missing
                        }
                        Err(error) => return Err(error),
                    };
                    result.entries.push(Entry {
                        path,
                        backup,
                        saved,
                        verified_app,
                    });
                    Ok(())
                };
            for root in roots {
                for path in ids
                    .iter()
                    .map(|id| root.join(id))
                    .chain(
                        ids.iter()
                            .map(|id| integrity::receipt_path(root, app, id))
                            .collect::<io::Result<Vec<_>>>()?,
                    )
                    .chain(std::iter::once(
                        root.parent()
                            .and_then(Path::parent)
                            .ok_or_else(|| steam_depot::invalid("invalid Workshop root"))?
                            .join(format!("appworkshop_{app}.acf")),
                    ))
                {
                    if paths.insert(path.clone()) {
                        let local_stage = if path.starts_with(install) {
                            result.stage.clone()
                        } else if path.starts_with(steamcmd) {
                            native_stage.clone()
                        } else {
                            return Err(steam_depot::invalid("unmanaged Workshop recovery target"));
                        };
                        capture(&mut result, path, &local_stage)?;
                    }
                }
            }
            for id in ids {
                let path = crate::workshop_instance_membership::membership_path(install, app, id)?;
                if paths.insert(path.clone()) {
                    let stage = result.stage.clone();
                    capture(&mut result, path, &stage)?;
                }
            }
            result.fallback = assemble_fallback(app, install, roots, ids, |path| {
                Ok(certified
                    .remove(path)
                    .and_then(|index| match &result.entries[index].saved {
                        Saved::Directory(files) => Some(files.clone()),
                        _ => None,
                    }))
            })?;
            let totals = result.totals();
            progress.begin(InstallVerificationStage::PreservingData, totals);
            for entry in &result.entries {
                integrity::check_cancel(cancellation)?;
                match &entry.saved {
                    Saved::Directory(_) => {
                        fs::create_dir(&entry.backup)?;
                        crate::dst_workshop_cache_fs::copy_tree_with(
                            &entry.path,
                            &entry.backup,
                            0,
                            &mut || integrity::check_cancel(cancellation),
                            &mut |from, to, size| copy_file(from, to, size, cancellation, progress),
                        )
                        .map_err(cache_fs_error)?;
                    }
                    Saved::File(bytes, permissions) => {
                        fs::write(&entry.backup, bytes)?;
                        fs::set_permissions(&entry.backup, permissions.clone())?;
                        progress.advance(bytes.len() as u64, 1);
                    }
                    Saved::Missing => {}
                }
            }
            progress.begin(InstallVerificationStage::CheckingRecoveryData, totals);
            for entry in &result.entries {
                entry.verify(&entry.backup, cancellation, progress)?;
            }
            integrity::check_cancel(cancellation)?;
            let index = result
                .entries
                .iter()
                .map(|entry| serde_json::json!({"target":entry.path,"backup":entry.backup}))
                .collect::<Vec<_>>();
            fs::write(
                result.stage.join("recovery.json"),
                serde_json::to_vec(&index).map_err(steam_depot::invalid)?,
            )?;
            Ok(())
        })();
        if let Err(error) = capture_result {
            // Native mutation has not started, so failed preparation needs no
            // recovery copies. Do not strand the disk-full copies on every retry.
            if let Err(cleanup) = result.cleanup(progress) {
                return Err(io::Error::other(format!(
                    "Workshop backup preparation failed: {error}; cleanup failed at {}: {cleanup}",
                    result.stage.display()
                )));
            }
            return Err(error);
        }
        Ok(result)
    }

    fn totals(&self) -> (u64, u64) {
        let mut bytes = 0_u64;
        let mut count = 0;
        for entry in &self.entries {
            match &entry.saved {
                Saved::Directory(files) => {
                    for file in files.values() {
                        bytes = bytes.saturating_add(file.size);
                    }
                    count += files.len() as u64;
                }
                Saved::File(data, _) => {
                    bytes = bytes.saturating_add(data.len() as u64);
                    count += 1;
                }
                Saved::Missing => {}
            }
        }
        (bytes, count)
    }

    /// Once the native child has exited, rollback must finish even if startup was cancelled.
    pub fn rollback(&mut self) -> io::Result<Option<VerifiedWorkshopCache>> {
        self.rollback_with_progress(&mut |_| {})
    }

    pub fn rollback_with_progress(
        &mut self,
        on_progress: &mut impl FnMut(InstallVerificationProgress),
    ) -> io::Result<Option<VerifiedWorkshopCache>> {
        let mut progress = Progress::new(on_progress);
        let recovery = InstallCancellation::new();
        let totals = self.totals();
        progress.begin(InstallVerificationStage::CheckingRecoveryData, totals);
        for entry in &self.entries {
            plain_existing_ancestors(&entry.path)?;
            entry.verify(&entry.backup, &recovery, &mut progress)?;
        }
        progress.begin(InstallVerificationStage::CheckingRestoredData, totals);
        for (index, entry) in self.entries.iter().enumerate() {
            match fs::symlink_metadata(&entry.path) {
                Ok(metadata) => {
                    steam_depot::check_plain(&entry.path, metadata.is_dir())?;
                    let local_stage = entry
                        .backup
                        .parent()
                        .ok_or_else(|| steam_depot::invalid("Workshop backup has no parent"))?;
                    fs::rename(&entry.path, local_stage.join(format!("failed-{index}")))?;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            if !matches!(entry.saved, Saved::Missing) {
                crate::dst_workshop_cache_fs::ensure_plain_directory(
                    entry
                        .path
                        .parent()
                        .ok_or_else(|| steam_depot::invalid("Workshop target has no parent"))?,
                )
                .map_err(cache_fs_error)?;
                fs::rename(&entry.backup, &entry.path)?;
            }
            entry.verify(&entry.path, &recovery, &mut progress)?;
        }
        if let Some(fallback) = &self.fallback {
            progress.begin(InstallVerificationStage::CheckingRestoredData, (0, 0));
            for item in &fallback.items {
                let (files, _) = integrity::inventory_with_progress(
                    &item.path,
                    &recovery,
                    false,
                    &mut |b, f| progress.advance(b, f),
                )?;
                if files != item.files {
                    return Err(steam_depot::invalid(
                        "restored Workshop package differs from verified cache",
                    ));
                }
            }
        }
        let fallback = self.fallback.clone();
        self.cleanup(&mut progress)?;
        Ok(fallback)
    }

    pub fn commit(&mut self) -> io::Result<()> {
        self.commit_with_progress(&mut |_| {})
    }

    pub fn commit_with_progress(
        &mut self,
        on_progress: &mut impl FnMut(InstallVerificationProgress),
    ) -> io::Result<()> {
        self.cleanup(&mut Progress::new(on_progress))
    }
    pub fn recovery_path(&self) -> &Path {
        &self.stage
    }
    fn cleanup(&mut self, progress: &mut Progress<'_>) -> io::Result<()> {
        progress.begin(InstallVerificationStage::CheckingRecoveryData, (0, 0));
        let mut counts = Vec::new();
        for stage in &self.stages {
            steam_depot::check_plain(stage, true)?;
            // inspect_tree refuses nested reparse points before recursive removal.
            let inspected = crate::dst_workshop_cache_fs::inspect_tree_with(
                stage,
                0,
                &mut || Ok(()),
                &mut || progress.advance(0, 1),
            )
            .map_err(cache_fs_error)?;
            counts.push(inspected.files);
        }
        progress.begin(
            InstallVerificationStage::CleaningRecoveryData,
            (0, counts.iter().sum()),
        );
        for (stage, count) in self.stages.iter().zip(counts) {
            #[cfg(windows)]
            match crate::workshop_cache_windows::pin_ancestors(stage) {
                Ok(_parents) => {
                    let mut remaining = count;
                    remove_private_directory(
                        stage,
                        stage == &self.stage,
                        0,
                        &mut remaining,
                        progress,
                    )?;
                    continue;
                }
                // Traversal-only ACLs or an already-open ancestor can preclude
                // directory pinning. Retain the original checked removal path.
                Err(error) if crate::workshop_cache_windows::pin_unavailable(&error) => {
                    clear_private_readonly_files(stage)?
                }
                Err(error) => return Err(error),
            }
            fs::remove_dir_all(stage)?;
            progress.advance(0, count);
        }
        Ok(())
    }
}

#[cfg(windows)]
fn remove_private_directory(
    path: &Path,
    coordinator: bool,
    depth: usize,
    remaining: &mut u64,
    progress: &mut Progress<'_>,
) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    if depth > 64 {
        return Err(steam_depot::invalid(
            "private Workshop recovery directory exceeds traversal limit",
        ));
    }
    let guard = match crate::workshop_cache_windows::directory(path) {
        Ok(guard) => guard,
        Err(error) if crate::workshop_cache_windows::pin_unavailable(&error) => {
            steam_depot::check_plain(path, true)?;
            let files = crate::dst_workshop_cache_fs::inspect_tree(path, depth)
                .map_err(cache_fs_error)?
                .files;
            *remaining = remaining.checked_sub(files).ok_or_else(|| {
                steam_depot::invalid("private Workshop recovery file set changed during cleanup")
            })?;
            clear_private_readonly_files(path)?;
            fs::remove_dir_all(path)?;
            progress.advance(0, files);
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let mut index = None;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = entry.path();
        let metadata = entry.metadata()?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(steam_depot::invalid(
                "linked private Workshop recovery entry",
            ));
        }
        if metadata.is_dir() {
            remove_private_directory(&child, false, depth + 1, remaining, progress)?;
        } else if metadata.is_file() {
            *remaining = remaining.checked_sub(1).ok_or_else(|| {
                steam_depot::invalid("private Workshop recovery file set changed during cleanup")
            })?;
            if coordinator && entry.file_name() == "recovery.json" {
                index = Some((child, metadata.permissions().readonly()));
                continue;
            }
            remove_private_file(&child, metadata.permissions().readonly())?;
            progress.advance(0, 1);
        } else {
            return Err(steam_depot::invalid(
                "unexpected private Workshop recovery entry",
            ));
        }
    }
    if let Some((index, readonly)) = index {
        remove_private_file(&index, readonly)?;
        progress.advance(0, 1);
    }
    drop(guard);
    // Removing one empty directory never recursively follows a replacement.
    fs::remove_dir(path)
}

#[cfg(windows)]
fn remove_private_file(path: &Path, readonly: bool) -> io::Result<()> {
    if readonly {
        crate::workshop_cache_windows::remove_readonly(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(windows)]
fn clear_private_readonly_files(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_READONLY, SetFileAttributesW};

    // Only the checked, private recovery copies are modified. Original cache
    // permissions are retained when a backup is moved back to its live path.
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        steam_depot::check_plain(&path, metadata.is_dir())?;
        if metadata.is_dir() {
            clear_private_readonly_files(&path)?;
        } else if metadata.permissions().readonly() {
            let attributes = metadata.file_attributes() & !FILE_ATTRIBUTE_READONLY;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            // Preserve ACLs and every other attribute. The owned path buffer
            // remains NUL-terminated and alive for the native call.
            if unsafe { SetFileAttributesW(wide.as_ptr(), attributes) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

fn cache_fs_error(error: crate::DstWorkshopCacheError) -> io::Error {
    match error {
        crate::DstWorkshopCacheError::Io { source, .. } => source,
        other => io::Error::other(other),
    }
}

fn scoped_context(
    settings: &app_core::AppSettings,
    scope: &WorkshopCacheScope<'_>,
    guard: &crate::GameInstallLifecycleGuard,
    steamcmd: &crate::SteamCmdLifecycleGuard,
) -> Result<(PathBuf, Vec<PathBuf>, Vec<String>), crate::SteamCmdError> {
    guard.0.ensure_root(scope.install_root)?;
    steamcmd.ensure_settings(settings)?;
    let ids = crate::normalize_steam_workshop_item_ids(scope.ids);
    if ids.is_empty()
        || ids.len() != scope.ids.len()
        || ids.len() > 8192
        || scope.consumer_app_id == 0
    {
        return Err(crate::SteamCmdError::MissingWorkshopItemIds);
    }
    let native = PathBuf::from(crate::steamcmd_status(settings).root);
    let roots = crate::workshop_paths::resolve_workshop_content_roots(
        scope.install_root,
        &native,
        scope.consumer_app_id,
    );
    let roots = vec![roots.0, roots.1];
    if let Some(sources) = scope.fallback_sources
        && (sources.len() > ids.len()
            || sources.iter().any(|(id, choices)| {
                !ids.contains(id)
                    || choices.len() > 2
                    || choices
                        .iter()
                        .any(|choice| !roots.iter().any(|root| *choice == root.join(id)))
            }))
    {
        return Err(crate::SteamCmdError::MissingWorkshopItemIds);
    }
    Ok((native, roots, ids))
}

pub(super) fn require_no_unconfirmed_recovery(root: &Path) -> io::Result<()> {
    for (index, entry) in fs::read_dir(root)?.enumerate() {
        if index > 16_384 {
            return Err(steam_depot::invalid(
                "Workshop recovery inspection limit exceeded",
            ));
        }
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(".langame-workshop-recovery-"))
        {
            let path = entry.path();
            steam_depot::check_plain(&path, true)?;
            if path.join("recovery.json").try_exists()? {
                return Err(io::Error::other(format!(
                    "上次 Workshop 更新的退出或恢复未确认；请先检查保留的恢复数据 {}，再重试启动",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

// Dropping an unconfirmed operation deliberately preserves its private backup.
// It never mutates live paths or claims successful rollback from Drop.

fn verify_existing_cache(
    scope: WorkshopCacheScope<'_>,
    steamcmd: &Path,
    roots: &[PathBuf],
    cancellation: &InstallCancellation,
    progress: &mut Progress<'_>,
) -> io::Result<Option<VerifiedWorkshopCache>> {
    let WorkshopCacheScope {
        consumer_app_id: app,
        install_root: install,
        ids,
        fallback_sources: sources,
    } = scope;
    progress.begin(InstallVerificationStage::CheckingSourceData, (0, 0));
    let mut candidates =
        fallback_evidence(app, install, steamcmd, roots, ids, cancellation, sources)?;
    assemble_fallback(app, install, roots, ids, |path| {
        integrity::check_cancel(cancellation)?;
        let Some((installed, evidence)) = candidates.take(path) else {
            return Ok(None);
        };
        let read = integrity::inventory_with_progress(
            path,
            cancellation,
            evidence.needs_sha1(),
            &mut |b, f| progress.advance(b, f),
        );
        match read {
            Ok((files, sha1s)) if evidence.verify(installed, &files, &sha1s).is_ok() => {
                Ok(Some(files))
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Err(error),
            _ => Ok(None),
        }
    })
}

struct FallbackCandidates<'a> {
    app: u32,
    install: &'a Path,
    steamcmd: &'a Path,
    installed: HashMap<PathBuf, InstalledItem>,
}

impl FallbackCandidates<'_> {
    // Read only the current package's receipt or manifest. Large workspaces
    // need not hold the file inventories of every candidate simultaneously.
    fn take(&mut self, path: &Path) -> Option<(InstalledItem, integrity::Evidence)> {
        let installed = self.installed.remove(path)?;
        let proof = integrity::old_item_evidence(
            path.parent()?,
            self.steamcmd,
            self.install,
            self.app,
            path.file_name()?.to_str()?,
            installed,
        )
        .ok()?;
        Some((installed, proof))
    }
}

fn fallback_evidence<'a>(
    app: u32,
    install: &'a Path,
    steamcmd: &'a Path,
    roots: &[PathBuf],
    ids: &[String],
    cancellation: &InstallCancellation,
    sources: Option<&BTreeMap<String, Vec<PathBuf>>>,
) -> io::Result<FallbackCandidates<'a>> {
    let mut candidates = HashMap::new();
    for root in roots {
        let inventory = crate::workshop_cache::read_installed_inventory(root, app, false)
            .map_err(io::Error::other)?;
        for id in ids {
            integrity::check_cancel(cancellation)?;
            let path = root.join(id);
            if let Some(installed) = inventory.get(id)
                && !sources
                    .and_then(|s| s.get(id))
                    .is_some_and(|choices| !choices.contains(&path))
            {
                candidates.insert(path, *installed);
            }
        }
    }
    Ok(FallbackCandidates {
        app,
        install,
        steamcmd,
        installed: candidates,
    })
}

fn assemble_fallback(
    app: u32,
    install: &Path,
    roots: &[PathBuf],
    ids: &[String],
    mut verified_files: impl FnMut(&Path) -> io::Result<Option<Files>>,
) -> io::Result<Option<VerifiedWorkshopCache>> {
    let mut verified = Vec::new();
    for id in ids {
        for root in roots {
            let path = root.join(id);
            if let Some(files) = verified_files(&path)? {
                verified.push(VerifiedItem {
                    id: id.clone(),
                    path,
                    files,
                });
                break;
            }
        }
    }
    if verified.len() != ids.len() {
        return Ok(None);
    }
    Ok(Some(VerifiedWorkshopCache {
        result: SteamWorkshopDownloadResult {
            consumer_app_id: app,
            install_root: install.to_string_lossy().into_owned(),
            workshop_root: roots[0].to_string_lossy().into_owned(),
            items: verified
                .iter()
                .map(|item| SteamWorkshopDownloadItemResult {
                    item_id: item.id.clone(),
                    expected_path: item.path.to_string_lossy().into_owned(),
                    expected_path_exists: true,
                })
                .collect(),
            output_excerpt: String::new(),
        },
        items: verified,
    }))
}

fn plain_existing_ancestors(path: &Path) -> io::Result<()> {
    for ancestor in path.ancestors().skip(1) {
        match fs::symlink_metadata(ancestor) {
            Ok(_) => return steam_depot::check_plain(ancestor, true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Err(steam_depot::invalid(
        "Workshop path has no existing plain ancestor",
    ))
}

#[cfg(test)]
#[path = "workshop_cache_transaction_tests.rs"]
mod tests;
