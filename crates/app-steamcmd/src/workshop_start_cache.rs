//! Per-instance startup receipts bind native Workshop manifests to the SteamCMD
//! cache and any loading directories deployed by the manager.
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use app_core::{StartupFileChange, StartupFileStamp};
use serde::{Deserialize, Serialize};

use crate::workshop_cache::{InstalledItem, read_installed_inventory};
use crate::workshop_cache_integrity::check_cancel;
use crate::workshop_cache_transaction::require_no_unconfirmed_recovery;
use crate::{
    InstallCancellation, SteamWorkshopDownloadResult, VerifiedWorkshopCache,
    WorkshopDeploymentBaseline, steam_depot,
};

#[path = "workshop_start_legacy.rs"]
mod legacy;

type Tree = BTreeMap<String, Option<StartupFileStamp>>;
const MAX_RECEIPT: usize = 64 * 1024 * 1024;

#[derive(Clone)]
pub enum LoadingRoots {
    /// The game manages its own mounts and can maintain a separate cache.
    EngineManaged,
    Staged(PathBuf),
    Dst(PathBuf),
}

#[derive(Clone)]
pub struct StartupCache {
    app: u32,
    instance: PathBuf,
    install: PathBuf,
    steamcmd: PathBuf,
    sources: Vec<PathBuf>,
    loading: LoadingRoots,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    version: u8,
    app: u32,
    id: String,
    manifest: u64,
    source: usize,
    cache: Tree,
    deployed: Vec<Tree>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    retained: crate::workshop_cache_integrity::Files,
    /// Legacy verification may use a cached Steam manifest or a sibling cache's receipt.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    legacy_files: crate::workshop_cache_integrity::Files,
}

pub struct CheckedSources(Vec<Receipt>);

impl CheckedSources {
    pub fn differing_revisions(&self, published: &HashMap<String, u64>) -> Vec<String> {
        self.0
            .iter()
            .filter(|item| {
                published
                    .get(&item.id)
                    .is_some_and(|revision| *revision != item.manifest)
            })
            .map(|item| item.id.clone())
            .collect()
    }
}

pub struct StartupCheck {
    pub pending_items: Vec<String>,
    pub rechecked_files: usize,
    pub backfilled_items: usize,
}

struct LocalState {
    sources: Vec<HashMap<String, InstalledItem>>,
    shards: Vec<HashMap<String, InstalledItem>>,
    loading: Vec<PathBuf>,
}

impl LocalState {
    fn shards_match(&self, id: &str, installed: InstalledItem) -> bool {
        self.shards
            .iter()
            .all(|items| items.get(id) == Some(&installed))
    }
}

impl StartupCache {
    pub fn new(
        app: u32,
        instance: PathBuf,
        install: PathBuf,
        settings: &app_core::AppSettings,
        loading: LoadingRoots,
    ) -> Self {
        let suffix = Path::new("steamapps/workshop/content").join(app.to_string());
        let steamcmd = PathBuf::from(crate::steamcmd_status(settings).root);
        let mut sources = vec![install.join(&suffix), steamcmd.join(suffix)];
        sources.dedup();
        Self {
            app,
            instance,
            install,
            steamcmd,
            sources,
            loading,
        }
    }

    fn path(&self, id: &str) -> io::Result<PathBuf> {
        if !(6..=20).contains(&id.len()) || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(steam_depot::invalid("invalid Workshop item id"));
        }
        Ok(self
            .instance
            .join(".langame-workshop-startup")
            .join(self.app.to_string())
            .join(format!("{id}.json")))
    }

    fn loading_roots(&self) -> Vec<PathBuf> {
        match &self.loading {
            LoadingRoots::EngineManaged => Vec::new(),
            LoadingRoots::Staged(root) => vec![root.clone()],
            LoadingRoots::Dst(ugc) => app_core::dst_shards::DST_SHARDS
                .iter()
                .map(|shard| {
                    ugc.join(shard.directory)
                        .join("content")
                        .join(self.app.to_string())
                })
                .collect(),
        }
    }

    fn inventories(
        &self,
        roots: &[PathBuf],
        current: bool,
    ) -> io::Result<Vec<HashMap<String, InstalledItem>>> {
        roots
            .iter()
            .map(|root| read_installed_inventory(root, self.app, current).map_err(io::Error::other))
            .collect()
    }

    /// Automatic startup requires a current remote manifest for each individual
    /// item. Fast startup only asks whether the installed content can be loaded.
    pub fn pending(
        &self,
        ids: &[String],
        remote: Option<&HashMap<String, u64>>,
        cancellation: &InstallCancellation,
    ) -> io::Result<StartupCheck> {
        require_no_unconfirmed_recovery(&self.install)?;
        let loading = self.loading_roots();
        let state = LocalState {
            sources: self.inventories(&self.sources, remote.is_some())?,
            shards: if matches!(self.loading, LoadingRoots::Dst(_)) {
                self.inventories(&loading, remote.is_some())?
            } else {
                Vec::new()
            },
            loading,
        };
        let mut checked = StartupCheck {
            pending_items: Vec::new(),
            rechecked_files: 0,
            backfilled_items: 0,
        };
        for id in ids {
            check_cancel(cancellation)?;
            let path = self.path(id)?;
            let ready = match remote {
                Some(remote) => match remote.get(id) {
                    Some(manifest) => {
                        self.current(&state, id, *manifest, &path, cancellation, &mut checked)?
                    }
                    None => false,
                },
                None => self.available(&state, id, cancellation)?,
            };
            if !ready {
                checked.pending_items.push(id.clone());
            }
        }
        Ok(checked)
    }

    fn current(
        &self,
        state: &LocalState,
        id: &str,
        manifest: u64,
        path: &Path,
        cancel: &InstallCancellation,
        checked: &mut StartupCheck,
    ) -> io::Result<bool> {
        let bytes = match steam_depot::bounded(path, MAX_RECEIPT) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if self.backfill_legacy(state, id, manifest, path, cancel)? {
                    checked.backfilled_items += 1;
                    return Ok(true);
                }
                return Ok(false);
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidData => return Ok(false),
            Err(error) => return Err(error),
        };
        let Ok(mut receipt) = serde_json::from_slice::<Receipt>(&bytes) else {
            return Ok(false);
        };
        let Some(installed) = state
            .sources
            .get(receipt.source)
            .and_then(|items| items.get(id))
        else {
            return Ok(false);
        };
        if receipt.version != 1
            || receipt.app != self.app
            || receipt.id != id
            || receipt.manifest != manifest
            || installed.manifest != manifest
            || !complete(&receipt.cache, installed.bytes)
            || !state.shards_match(id, *installed)
            || receipt.deployed.len() != state.loading.len()
        {
            return Ok(false);
        }
        let content = &self.sources[receipt.source];
        let mut changes = Vec::new();
        if !timestamp_changes(
            &content.join(id),
            &receipt.cache,
            None,
            cancel,
            &mut changes,
        )? {
            return Ok(false);
        }
        for (index, (root, expected)) in state.loading.iter().zip(&receipt.deployed).enumerate() {
            if !timestamp_changes(&root.join(id), expected, Some(index), cancel, &mut changes)? {
                return Ok(false);
            }
        }
        if changes.is_empty() {
            return Ok(true);
        }
        let native_files;
        let files = if receipt.legacy_files.is_empty() {
            native_files = match crate::workshop_cache_integrity::validated_files(
                content, self.app, id, manifest,
            ) {
                Ok(files) => files,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    ) =>
                {
                    return Ok(false);
                }
                Err(error) => return Err(error),
            };
            &native_files
        } else {
            &receipt.legacy_files
        };
        for (index, name, stamp) in changes {
            let (root, previous, expected) = match index {
                Some(index) => (
                    &state.loading[index],
                    &mut receipt.deployed[index],
                    receipt.retained.get(&name).or_else(|| files.get(&name)),
                ),
                None => (content, &mut receipt.cache, files.get(&name)),
            };
            let Some(expected) = expected else {
                return Ok(false);
            };
            checked.rechecked_files += 1;
            match crate::workshop_cache_integrity::matches_file_stamp(
                &root.join(id).join(&name),
                stamp,
                expected,
                cancel,
            ) {
                Ok(true) => {}
                Ok(false) => return Ok(false),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    ) =>
                {
                    return Ok(false);
                }
                Err(error) => return Err(error),
            }
            previous.insert(name, Some(stamp));
        }
        write_receipt(path, &receipt, cancel)?;
        Ok(true)
    }

    fn available(
        &self,
        state: &LocalState,
        id: &str,
        cancel: &InstallCancellation,
    ) -> io::Result<bool> {
        for (root, items) in self.sources.iter().zip(&state.sources) {
            let Some(item) = items.get(id) else { continue };
            if !state.shards_match(id, *item) {
                continue;
            }
            let Some(source) = tree_if_present(&root.join(id), cancel)? else {
                continue;
            };
            if !complete(&source, item.bytes) {
                continue;
            }
            let mut deployed = true;
            for root in &state.loading {
                let target = tree_if_present(&root.join(id), cancel)?;
                if !target.is_some_and(|target| {
                    source.iter().all(|(name, stamp)| {
                        target
                            .get(name)
                            .is_some_and(|other| stamp.map(|f| f.size) == other.map(|f| f.size))
                    })
                }) {
                    deployed = false;
                    break;
                }
            }
            if deployed {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn before_validation(
        &self,
        result: &SteamWorkshopDownloadResult,
        cancel: &InstallCancellation,
    ) -> io::Result<CheckedSources> {
        let acfs = self.inventories(&self.sources, true)?;
        let mut items = Vec::with_capacity(result.items.len());
        for item in &result.items {
            let id = &item.item_id;
            self.path(id)?;
            let source = self
                .sources
                .iter()
                .position(|root| root.join(id) == Path::new(&item.expected_path))
                .ok_or_else(|| steam_depot::invalid("unknown native Workshop source"))?;
            let installed = acfs[source]
                .get(id)
                .ok_or_else(|| steam_depot::invalid("missing native Workshop manifest"))?;
            let cache = tree(&self.sources[source].join(id), cancel)?;
            if !complete(&cache, installed.bytes) {
                return Err(steam_depot::invalid("incomplete native Workshop content"));
            }
            items.push(Receipt {
                version: 1,
                app: self.app,
                id: id.clone(),
                manifest: installed.manifest,
                source,
                cache,
                deployed: Vec::new(),
                retained: BTreeMap::new(),
                legacy_files: BTreeMap::new(),
            });
        }
        Ok(CheckedSources(items))
    }

    /// Capture loading-root metadata across verification of the final bytes.
    /// A manual deployment may also contain protected operator configuration.
    pub fn after_deployment(
        &self,
        checked: &mut CheckedSources,
        verified: &VerifiedWorkshopCache,
        baselines: &[WorkshopDeploymentBaseline],
        cancel: &InstallCancellation,
    ) -> io::Result<()> {
        let acfs = self.inventories(&self.sources, true)?;
        let loading = self.loading_roots();
        for item in &mut checked.0 {
            let id = &item.id;
            if !acfs[item.source]
                .get(id)
                .is_some_and(|installed| installed.manifest == item.manifest)
                || tree(&self.sources[item.source].join(id), cancel)? != item.cache
            {
                return Err(steam_depot::invalid(
                    "Workshop source changed during native validation or deployment",
                ));
            }
            for root in &loading {
                let path = root.join(id);
                let before = tree(&path, cancel)?;
                if let Some(baseline) = baselines.iter().find(|baseline| baseline.item_id() == id) {
                    baseline.verify(&path, cancel)?;
                    let source = verified
                        .items
                        .iter()
                        .find(|source| source.id == *id)
                        .ok_or_else(|| steam_depot::invalid("missing verified Workshop item"))?;
                    item.retained = baseline.retained_files(&source.files);
                } else {
                    verified.verify_deployed_item(id, &path, cancel)?;
                }
                if tree(&path, cancel)? != before {
                    return Err(steam_depot::invalid(
                        "Workshop loading root changed during verification",
                    ));
                }
                item.deployed.push(before);
            }
        }
        Ok(())
    }

    /// Publish only after the native cache transaction has committed.
    pub fn publish(&self, checked: CheckedSources, cancel: &InstallCancellation) -> io::Result<()> {
        for item in checked.0 {
            let path = self.path(&item.id)?;
            write_receipt(&path, &item, cancel)?;
        }
        Ok(())
    }
}

fn write_receipt(path: &Path, receipt: &Receipt, cancel: &InstallCancellation) -> io::Result<()> {
    let bytes = serde_json::to_vec(receipt).map_err(steam_depot::invalid)?;
    if bytes.len() > MAX_RECEIPT {
        return Err(steam_depot::invalid(
            "Workshop startup receipt exceeds its size limit",
        ));
    }
    crate::workshop_instance_membership::write_record(path, &bytes, cancel)
}

fn timestamp_changes(
    root: &Path,
    expected: &Tree,
    deployment: Option<usize>,
    cancel: &InstallCancellation,
    changes: &mut Vec<(Option<usize>, String, StartupFileStamp)>,
) -> io::Result<bool> {
    let Some(actual) = tree_if_present(root, cancel)? else {
        return Ok(false);
    };
    if actual.len() != expected.len() {
        return Ok(false);
    }
    for (name, new) in actual {
        match (new, expected.get(&name)) {
            (None, Some(None)) => {}
            (Some(new), Some(Some(old))) => match old.compare(new) {
                StartupFileChange::Unchanged => {}
                StartupFileChange::TimestampChanged => changes.push((deployment, name, new)),
                StartupFileChange::SizeChanged => return Ok(false),
            },
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn complete(files: &Tree, bytes: u64) -> bool {
    bytes > 0
        && files
            .values()
            .flatten()
            .try_fold(0u64, |sum, file| sum.checked_add(file.size))
            == Some(bytes)
}

fn tree_if_present(root: &Path, cancel: &InstallCancellation) -> io::Result<Option<Tree>> {
    match fs::symlink_metadata(root) {
        Ok(meta) if meta.is_file() && !crate::workshop_cache::is_link(&meta) => return Ok(None),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
        Ok(_) => {}
    }
    match tree(root, cancel) {
        Ok(tree) => Ok(Some(tree)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn tree(root: &Path, cancel: &InstallCancellation) -> io::Result<Tree> {
    steam_depot::check_plain(root, true)?;
    let mut result = Tree::new();
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        check_cancel(cancel)?;
        for entry in fs::read_dir(&directory)? {
            check_cancel(cancel)?;
            let entry = entry?;
            let path = entry.path();
            let relative = steam_depot::relative(
                path.strip_prefix(root)
                    .map_err(steam_depot::invalid)?
                    .to_str()
                    .ok_or_else(|| steam_depot::invalid("non-Unicode Workshop path"))?,
            )?;
            let metadata = entry.metadata()?;
            if crate::workshop_cache::is_link(&metadata) {
                return Err(steam_depot::invalid("linked Workshop content"));
            }
            let stamp = if metadata.is_file() {
                Some(StartupFileStamp::from_metadata(&metadata)?)
            } else if metadata.is_dir() {
                directories.push(path);
                None
            } else {
                return Err(steam_depot::invalid("unexpected Workshop content type"));
            };
            result.insert(relative, stamp);
            if result.len() > 200_000 {
                return Err(steam_depot::invalid(
                    "Workshop package entry limit exceeded",
                ));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
#[path = "workshop_start_cache_tests.rs"]
mod tests;
