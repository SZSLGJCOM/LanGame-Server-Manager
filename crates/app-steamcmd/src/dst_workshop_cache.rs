use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, TryLockError};
use std::time::Duration;

use app_core::{InstallVerificationProgress, InstallVerificationStage as Stage};
use thiserror::Error;

use crate::dst_workshop_cache_fs::{
    CopyStats, canonical_plain_directory, copy_tree_with, create_stage, ensure_plain_directory,
    inspect_tree_with, require_plain_file,
};
use crate::dst_workshop_cache_publish::PublishStage;
use crate::dst_workshop_cache_vdf::{KvEntry, KvValue, parse_document, render_document};
use crate::workshop_cache_integrity::check_cancel;
use crate::workshop_cache_transaction_copy::copy;
use crate::workshop_cache_transaction_progress::Progress;
use crate::{InstallCancellation, VerifiedWorkshopCache};

const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
static DEPLOY_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DstWorkshopCacheDeployment {
    pub item_ids: Vec<String>,
    pub file_count: u64,
    pub byte_count: u64,
    pub unchanged: bool,
}

#[derive(Debug, Error)]
pub enum DstWorkshopCacheError {
    #[error("invalid Workshop item id `{item_id}`")]
    InvalidItemId { item_id: String },
    #[error("unsafe Workshop cache path: {path}")]
    UnsafePath { path: PathBuf },
    #[error("invalid Workshop manifest {path}: {message}")]
    InvalidManifest { path: PathBuf, message: String },
    #[error("incomplete Workshop source item {item_id}: {message}")]
    IncompleteSource { item_id: String, message: String },
    #[error("failed to {operation} {path}: {source}")]
    Io {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Workshop cache deployment lock is unavailable")]
    LockUnavailable,
    #[error("Workshop cache rollback failed; preserved recovery data at {stage}: {message}")]
    RollbackFailed { stage: PathBuf, message: String },
}

#[derive(Clone)]
struct SourceItem {
    id: String,
    manifest: String,
    installed: KvEntry,
    details: KvEntry,
    source_path: PathBuf,
    stats: CopyStats,
}

pub(super) struct DeploymentWork<'a> {
    cancellation: &'a InstallCancellation,
    progress: Progress<'a>,
}

impl<'a> DeploymentWork<'a> {
    fn new(
        cancellation: &'a InstallCancellation,
        on_progress: &'a mut dyn FnMut(InstallVerificationProgress),
    ) -> Self {
        Self {
            cancellation,
            progress: Progress::new(on_progress),
        }
    }

    pub(super) fn check(&self, path: &Path) -> Result<(), DstWorkshopCacheError> {
        check_cancel(self.cancellation).map_err(|error| io("check cancellation", path, error))
    }

    pub(super) fn finish_checks(&mut self, path: &Path) -> Result<(), DstWorkshopCacheError> {
        self.progress.flush();
        self.check(path)
    }

    pub(super) fn inspect(&mut self, path: &Path) -> Result<CopyStats, DstWorkshopCacheError> {
        inspect_tree_with(
            path,
            0,
            &mut || check_cancel(self.cancellation),
            &mut || self.progress.advance(0, 1),
        )
    }

    fn verify_package(
        &mut self,
        verified: &VerifiedWorkshopCache,
        id: &str,
        path: &Path,
        description: &'static str,
    ) -> Result<(), DstWorkshopCacheError> {
        verified
            .verify_deployed_with_counter(id, path, self.cancellation, &mut self.progress)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::Interrupted {
                    io(description, path, error)
                } else {
                    incomplete(id, &format!("{description}: {error}"))
                }
            })
    }
}

pub fn deploy_dst_workshop_cache(
    source_workshop_root: &Path,
    target_ugc_root: &Path,
    item_ids: &[String],
) -> Result<DstWorkshopCacheDeployment, DstWorkshopCacheError> {
    deploy_dst_workshop_cache_with_progress(
        source_workshop_root,
        target_ugc_root,
        item_ids,
        &InstallCancellation::new(),
        &mut |_| {},
    )
}

pub fn deploy_dst_workshop_cache_with_progress(
    source_workshop_root: &Path,
    target_ugc_root: &Path,
    item_ids: &[String],
    cancellation: &InstallCancellation,
    on_progress: &mut impl FnMut(InstallVerificationProgress),
) -> Result<DstWorkshopCacheDeployment, DstWorkshopCacheError> {
    deploy_cache(
        source_workshop_root,
        target_ugc_root,
        item_ids,
        None,
        &mut DeploymentWork::new(cancellation, on_progress),
    )
}

/// Publish an older installed revision only with exact cached file-hash proof.
/// Available/newer source metadata is left unchanged; target metadata describes
/// the revision actually published. Ordinary fresh-download publication remains strict.
pub fn deploy_verified_dst_workshop_cache(
    source_workshop_root: &Path,
    target_ugc_root: &Path,
    item_ids: &[String],
    verified: &crate::VerifiedWorkshopCache,
) -> Result<DstWorkshopCacheDeployment, DstWorkshopCacheError> {
    deploy_verified_dst_workshop_cache_with_progress(
        source_workshop_root,
        target_ugc_root,
        item_ids,
        verified,
        &InstallCancellation::new(),
        &mut |_| {},
    )
}

pub fn deploy_verified_dst_workshop_cache_with_progress(
    source_workshop_root: &Path,
    target_ugc_root: &Path,
    item_ids: &[String],
    verified: &VerifiedWorkshopCache,
    cancellation: &InstallCancellation,
    on_progress: &mut impl FnMut(InstallVerificationProgress),
) -> Result<DstWorkshopCacheDeployment, DstWorkshopCacheError> {
    if verified.download_result().consumer_app_id != 322_330 {
        return Err(incomplete("", "verified package belongs to another app"));
    }
    deploy_cache(
        source_workshop_root,
        target_ugc_root,
        item_ids,
        Some(verified),
        &mut DeploymentWork::new(cancellation, on_progress),
    )
}

fn deploy_cache(
    source_workshop_root: &Path,
    target_ugc_root: &Path,
    item_ids: &[String],
    verified: Option<&crate::VerifiedWorkshopCache>,
    work: &mut DeploymentWork<'_>,
) -> Result<DstWorkshopCacheDeployment, DstWorkshopCacheError> {
    let _guard = loop {
        work.check(target_ugc_root)?;
        match DEPLOY_LOCK.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
            Err(TryLockError::Poisoned(_)) => return Err(DstWorkshopCacheError::LockUnavailable),
        }
    };
    let sources = normalized_ids(item_ids)?
        .into_iter()
        .map(|id| (id, source_workshop_root.to_path_buf()))
        .collect::<Vec<_>>();
    deploy_selected_cache(
        322_330,
        &sources,
        target_ugc_root,
        verified,
        verified.is_some(),
        false,
        work,
    )
}

/// Publish the exact locations selected by a native-success result, including
/// requests whose items were split between install-local and runtime caches.
/// The prefetch/publish caller owns both source and target path lifecycle leases;
/// unrelated private snapshots need no process-wide DST deployment lock.
pub(super) fn deploy_prefetched_cache(
    verified: &crate::VerifiedWorkshopCache,
    target_ugc_root: &Path,
) -> Result<DstWorkshopCacheDeployment, DstWorkshopCacheError> {
    let result = verified.download_result();
    let sources = result
        .items
        .iter()
        .map(|item| {
            let path = Path::new(&item.expected_path);
            let root = path
                .ancestors()
                .nth(3)
                .ok_or_else(|| incomplete(&item.item_id, "invalid native cache location"))?;
            if path
                != root
                    .join("content")
                    .join(result.consumer_app_id.to_string())
                    .join(&item.item_id)
            {
                return Err(incomplete(&item.item_id, "unexpected native cache layout"));
            }
            Ok((item.item_id.clone(), root.to_path_buf()))
        })
        .collect::<Result<Vec<_>, DstWorkshopCacheError>>()?;
    deploy_selected_cache(
        result.consumer_app_id,
        &sources,
        target_ugc_root,
        Some(verified),
        false,
        true,
        &mut DeploymentWork::new(&InstallCancellation::new(), &mut |_| {}),
    )
}

fn deploy_selected_cache(
    consumer_app_id: u32,
    sources: &[(String, PathBuf)],
    target_ugc_root: &Path,
    verified: Option<&crate::VerifiedWorkshopCache>,
    allow_verified_installed: bool,
    allow_missing_details: bool,
    work: &mut DeploymentWork<'_>,
) -> Result<DstWorkshopCacheDeployment, DstWorkshopCacheError> {
    let item_ids = normalized_ids(&sources.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>())?;
    if item_ids.is_empty() {
        return Ok(DstWorkshopCacheDeployment {
            item_ids,
            file_count: 0,
            byte_count: 0,
            unchanged: true,
        });
    }

    let app_id = consumer_app_id.to_string();
    let manifest_name = format!("appworkshop_{app_id}.acf");
    let mut source_items = Vec::with_capacity(item_ids.len());
    let mut source_documents = HashMap::new();
    work.progress.begin(Stage::CheckingSourceData, (0, 0));
    for (id, source_root) in sources {
        work.check(source_root)?;
        let source_root = canonical_plain_directory(source_root)?;
        let source_manifest_path = source_root.join(&manifest_name);
        let source_document = match source_documents.entry(source_root.clone()) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(read_manifest(&source_manifest_path)?)
            }
        };
        let source_app = app_workshop(source_document, &source_manifest_path)?;
        require_app_id(source_app, &source_manifest_path, &app_id)?;
        let item = load_source_item(
            &source_root,
            source_app,
            id,
            &app_id,
            allow_verified_installed,
            allow_missing_details,
            work,
        )?;
        source_items.push(item);
    }
    let totals = item_totals(source_items.iter());
    if let Some(verified) = verified {
        work.progress
            .begin(Stage::CheckingSourceData, (totals.bytes, totals.files));
        for item in &source_items {
            work.verify_package(
                verified,
                &item.id,
                &item.source_path,
                "cached file integrity verification failed",
            )?;
        }
    }
    work.finish_checks(target_ugc_root)?;

    if target_ugc_root.exists() {
        let target = canonical_plain_directory(target_ugc_root)?
            .join("content")
            .join(&app_id);
        if source_items
            .iter()
            .all(|item| item.source_path == target.join(&item.id))
        {
            return Ok(deployment(item_ids, totals, true));
        }
    }

    let target_manifest_path = target_ugc_root.join(&manifest_name);
    let target_exists = target_manifest_path.exists();
    let mut target_document = if target_exists {
        let document = read_manifest(&target_manifest_path)?;
        require_app_id(
            app_workshop(&document, &target_manifest_path)?,
            &target_manifest_path,
            &app_id,
        )?;
        document
    } else {
        new_manifest_document(&app_id)
    };

    let mut unchanged_items = HashSet::new();
    if target_exists {
        let target_app = app_workshop(&target_document, &target_manifest_path)?;
        work.progress.begin(Stage::CheckingRecoveryData, (0, 0));
        let mut candidates = Vec::new();
        for item in &source_items {
            if target_item_is_current(target_ugc_root, target_app, item, &app_id, work)? {
                candidates.push(item);
            }
        }
        if verified.is_some() && !candidates.is_empty() {
            let expected = item_totals(candidates.iter().copied());
            work.progress.begin(
                Stage::CheckingRecoveryData,
                (expected.bytes, expected.files),
            );
        }
        for item in candidates {
            if let Some(verified) = verified {
                let target = target_ugc_root.join("content").join(&app_id).join(&item.id);
                match verified.verify_deployed_with_counter(
                    &item.id,
                    &target,
                    work.cancellation,
                    &mut work.progress,
                ) {
                    Ok(()) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::InvalidData | std::io::ErrorKind::NotFound
                        ) =>
                    {
                        continue;
                    }
                    Err(error) => return Err(io("verify cached deployment", &target, error)),
                }
            }
            unchanged_items.insert(item.id.clone());
        }
    }
    merge_items(&mut target_document, &target_manifest_path, &source_items)?;
    let rendered_manifest = render_document(&target_document);
    let manifest_unchanged =
        target_exists && read_file(&target_manifest_path)? == rendered_manifest.as_bytes();
    work.finish_checks(target_ugc_root)?;
    if unchanged_items.len() == source_items.len() && manifest_unchanged {
        return Ok(deployment(item_ids, totals, true));
    }

    ensure_plain_directory(target_ugc_root)?;
    let content_root = target_ugc_root.join("content").join(&app_id);
    ensure_plain_directory(&content_root)?;
    let stage = create_stage(target_ugc_root)?;
    let staged_content = stage.join("content").join(&app_id);
    let staged_manifest = stage.join(&manifest_name);
    let changed: Vec<_> = source_items
        .iter()
        .filter(|item| !unchanged_items.contains(&item.id))
        .collect();
    let stage_result = (|| {
        fs::create_dir_all(&staged_content)
            .map_err(|source| io("create staging directory", &staged_content, source))?;
        let pending = item_totals(changed.iter().copied());
        if !changed.is_empty() {
            work.progress
                .begin(Stage::DeployingWorkshopData, (pending.bytes, pending.files));
        }
        for item in &changed {
            work.check(&staged_content)?;
            let destination = staged_content.join(&item.id);
            fs::create_dir(&destination)
                .map_err(|source| io("create staged item", &destination, source))?;
            let copied = copy_tree_with(
                &item.source_path,
                &destination,
                0,
                &mut || check_cancel(work.cancellation),
                &mut |source, target, size| {
                    copy(source, target, size, work.cancellation, &mut work.progress)
                },
            )?;
            if copied.files != item.stats.files || copied.bytes != item.stats.bytes {
                return Err(DstWorkshopCacheError::IncompleteSource {
                    item_id: item.id.clone(),
                    message: String::from("payload changed while it was copied"),
                });
            }
        }
        if let Some(verified) = verified
            && !changed.is_empty()
        {
            work.progress
                .begin(Stage::CheckingRecoveryData, (pending.bytes, pending.files));
            for item in &changed {
                work.verify_package(
                    verified,
                    &item.id,
                    &staged_content.join(&item.id),
                    "staged cached file integrity verification failed",
                )?;
            }
        }
        work.finish_checks(&stage)?;
        fs::write(&staged_manifest, rendered_manifest.as_bytes())
            .map_err(|source| io("write staged manifest", &staged_manifest, source))?;
        Ok(())
    })();
    if let Err(error) = stage_result {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }

    work.progress.begin(Stage::CheckingRecoveryData, (0, 0));
    let publish_result = PublishStage {
        stage: &stage,
        staged_content: &staged_content,
        staged_manifest: &staged_manifest,
        content_root: &content_root,
        target_manifest: &target_manifest_path,
        item_ids: changed.iter().map(|item| item.id.as_str()).collect(),
        manifest_unchanged,
    }
    .publish(work);
    if let Err(error) = publish_result {
        if !matches!(error, DstWorkshopCacheError::RollbackFailed { .. }) {
            let _ = fs::remove_dir_all(&stage);
        }
        return Err(error);
    }
    fs::remove_dir_all(&stage).map_err(|source| io("remove staging directory", &stage, source))?;
    Ok(deployment(item_ids, totals, false))
}

fn item_totals<'a>(items: impl Iterator<Item = &'a SourceItem>) -> CopyStats {
    items.fold(CopyStats::default(), |mut sum, item| {
        sum.files += item.stats.files;
        sum.bytes += item.stats.bytes;
        sum
    })
}

fn deployment(ids: Vec<String>, stats: CopyStats, unchanged: bool) -> DstWorkshopCacheDeployment {
    DstWorkshopCacheDeployment {
        item_ids: ids,
        file_count: stats.files,
        byte_count: stats.bytes,
        unchanged,
    }
}

fn normalized_ids(ids: &[String]) -> Result<Vec<String>, DstWorkshopCacheError> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for raw in ids {
        let id = raw.trim();
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) || id == "0" {
            return Err(DstWorkshopCacheError::InvalidItemId {
                item_id: raw.clone(),
            });
        }
        if seen.insert(id.to_owned()) {
            result.push(id.to_owned());
        }
    }
    Ok(result)
}

fn load_source_item(
    source_root: &Path,
    source_app: &[KvEntry],
    id: &str,
    app_id: &str,
    allow_verified_installed: bool,
    allow_missing_details: bool,
    work: &mut DeploymentWork<'_>,
) -> Result<SourceItem, DstWorkshopCacheError> {
    let installed = section_entry(source_app, "WorkshopItemsInstalled", id)
        .cloned()
        .ok_or_else(|| incomplete(id, "missing WorkshopItemsInstalled metadata"))?;
    let details = if allow_verified_installed {
        installed.clone()
    } else {
        section_entry(source_app, "WorkshopItemDetails", id)
            .or_else(|| allow_missing_details.then_some(&installed))
            .cloned()
            .ok_or_else(|| incomplete(id, "missing WorkshopItemDetails metadata"))?
    };
    let installed_object = object_value(&installed)
        .ok_or_else(|| incomplete(id, "installed metadata is not an object"))?;
    let details_object =
        object_value(&details).ok_or_else(|| incomplete(id, "detail metadata is not an object"))?;
    let manifest = text_value(installed_object, "manifest")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| incomplete(id, "missing installed manifest id"))?;
    if text_value(details_object, "manifest") != Some(manifest) {
        return Err(incomplete(id, "installed and detail manifest ids differ"));
    }
    let expected_size = text_value(installed_object, "size")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| incomplete(id, "missing or invalid installed size"))?;
    let source_path = source_root.join("content").join(app_id).join(id);
    let stats = work.inspect(&source_path)?;
    if stats.files == 0 || stats.bytes != expected_size {
        return Err(incomplete(
            id,
            &format!(
                "payload size {} does not match official metadata {expected_size}",
                stats.bytes
            ),
        ));
    }
    Ok(SourceItem {
        id: id.to_owned(),
        manifest: manifest.to_owned(),
        installed,
        details,
        source_path,
        stats,
    })
}

fn target_item_is_current(
    target_root: &Path,
    target_app: &[KvEntry],
    source: &SourceItem,
    app_id: &str,
    work: &mut DeploymentWork<'_>,
) -> Result<bool, DstWorkshopCacheError> {
    let Some(installed) =
        section_entry(target_app, "WorkshopItemsInstalled", &source.id).and_then(object_value)
    else {
        return Ok(false);
    };
    if text_value(installed, "manifest") != Some(source.manifest.as_str()) {
        return Ok(false);
    }
    let target_path = target_root.join("content").join(app_id).join(&source.id);
    if !target_path.exists() {
        return Ok(false);
    }
    let stats = work.inspect(&target_path)?;
    Ok(stats.files == source.stats.files && stats.bytes == source.stats.bytes)
}

fn merge_items(
    document: &mut [KvEntry],
    path: &Path,
    source_items: &[SourceItem],
) -> Result<(), DstWorkshopCacheError> {
    let app = app_workshop_mut(document, path)?;
    for (section, select) in [
        ("WorkshopItemsInstalled", false),
        ("WorkshopItemDetails", true),
    ] {
        let entries = ensure_object(app, section, path)?;
        for item in source_items {
            let replacement = if select {
                &item.details
            } else {
                &item.installed
            };
            if let Some(existing) = entries.iter_mut().find(|entry| entry.key == item.id) {
                *existing = replacement.clone();
            } else {
                entries.push(replacement.clone());
            }
        }
    }
    let total = app
        .iter()
        .find(|entry| entry.key == "WorkshopItemsInstalled")
        .and_then(object_value)
        .and_then(|entries| {
            entries.iter().try_fold(0_u64, |sum, entry| {
                let size = text_value(object_value(entry)?, "size")?
                    .parse::<u64>()
                    .ok()?;
                sum.checked_add(size)
            })
        });
    if let Some(total) = total {
        let value = KvValue::Text(total.to_string());
        if let Some(entry) = app.iter_mut().find(|entry| entry.key == "SizeOnDisk") {
            entry.value = value;
        } else {
            app.push(KvEntry {
                key: "SizeOnDisk".into(),
                value,
            });
        }
    }
    Ok(())
}

fn read_manifest(path: &Path) -> Result<Vec<KvEntry>, DstWorkshopCacheError> {
    require_plain_file(path)?;
    let metadata = fs::metadata(path).map_err(|source| io("read metadata", path, source))?;
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err(invalid_manifest(path, "manifest exceeds 16 MiB"));
    }
    let bytes = read_file(path)?;
    let text =
        String::from_utf8(bytes).map_err(|_| invalid_manifest(path, "manifest is not UTF-8"))?;
    parse_document(&text).map_err(|message| invalid_manifest(path, &message))
}

fn read_file(path: &Path) -> Result<Vec<u8>, DstWorkshopCacheError> {
    fs::read(path).map_err(|source| io("read file", path, source))
}

fn app_workshop<'a>(
    document: &'a [KvEntry],
    path: &Path,
) -> Result<&'a [KvEntry], DstWorkshopCacheError> {
    document
        .iter()
        .find(|entry| entry.key == "AppWorkshop")
        .and_then(object_value)
        .ok_or_else(|| invalid_manifest(path, "missing AppWorkshop object"))
}

fn app_workshop_mut<'a>(
    document: &'a mut [KvEntry],
    path: &Path,
) -> Result<&'a mut Vec<KvEntry>, DstWorkshopCacheError> {
    document
        .iter_mut()
        .find(|entry| entry.key == "AppWorkshop")
        .and_then(|entry| match &mut entry.value {
            KvValue::Object(value) => Some(value),
            KvValue::Text(_) => None,
        })
        .ok_or_else(|| invalid_manifest(path, "missing AppWorkshop object"))
}

fn require_app_id(app: &[KvEntry], path: &Path, app_id: &str) -> Result<(), DstWorkshopCacheError> {
    if text_value(app, "appid") != Some(app_id) {
        return Err(invalid_manifest(path, &format!("appid is not {app_id}")));
    }
    Ok(())
}

fn section_entry<'a>(app: &'a [KvEntry], section: &str, id: &str) -> Option<&'a KvEntry> {
    app.iter()
        .find(|entry| entry.key == section)
        .and_then(object_value)?
        .iter()
        .find(|entry| entry.key == id)
}

fn object_value(entry: &KvEntry) -> Option<&[KvEntry]> {
    match &entry.value {
        KvValue::Object(value) => Some(value),
        KvValue::Text(_) => None,
    }
}

fn text_value<'a>(entries: &'a [KvEntry], key: &str) -> Option<&'a str> {
    entries
        .iter()
        .find(|entry| entry.key == key)
        .and_then(|entry| match &entry.value {
            KvValue::Text(value) => Some(value.as_str()),
            KvValue::Object(_) => None,
        })
}

fn ensure_object<'a>(
    entries: &'a mut Vec<KvEntry>,
    key: &str,
    path: &Path,
) -> Result<&'a mut Vec<KvEntry>, DstWorkshopCacheError> {
    if !entries.iter().any(|entry| entry.key == key) {
        entries.push(KvEntry {
            key: key.to_owned(),
            value: KvValue::Object(Vec::new()),
        });
    }
    let Some(entry) = entries.iter_mut().find(|entry| entry.key == key) else {
        return Err(invalid_manifest(
            path,
            &format!("failed to create {key} object"),
        ));
    };
    match &mut entry.value {
        KvValue::Object(value) => Ok(value),
        KvValue::Text(_) => Err(invalid_manifest(path, &format!("{key} is not an object"))),
    }
}

fn new_manifest_document(app_id: &str) -> Vec<KvEntry> {
    vec![KvEntry {
        key: String::from("AppWorkshop"),
        value: KvValue::Object(vec![
            KvEntry {
                key: String::from("appid"),
                value: KvValue::Text(app_id.to_owned()),
            },
            KvEntry {
                key: String::from("SizeOnDisk"),
                value: KvValue::Text(String::from("0")),
            },
            KvEntry {
                key: String::from("NeedsUpdate"),
                value: KvValue::Text(String::from("0")),
            },
            KvEntry {
                key: String::from("NeedsDownload"),
                value: KvValue::Text(String::from("0")),
            },
            KvEntry {
                key: String::from("WorkshopItemsInstalled"),
                value: KvValue::Object(Vec::new()),
            },
            KvEntry {
                key: String::from("WorkshopItemDetails"),
                value: KvValue::Object(Vec::new()),
            },
        ]),
    }]
}

fn incomplete(id: &str, message: &str) -> DstWorkshopCacheError {
    DstWorkshopCacheError::IncompleteSource {
        item_id: id.to_owned(),
        message: message.to_owned(),
    }
}
fn invalid_manifest(path: &Path, message: &str) -> DstWorkshopCacheError {
    DstWorkshopCacheError::InvalidManifest {
        path: path.to_path_buf(),
        message: message.to_owned(),
    }
}
fn io(operation: &'static str, path: &Path, source: std::io::Error) -> DstWorkshopCacheError {
    DstWorkshopCacheError::Io {
        operation,
        path: path.to_path_buf(),
        source,
    }
}
