use super::*;
use app_core::{StartupFileChange, StartupFileStamp};
use app_storage::mod_management_state::target_identity;

const MAX_RECEIPT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
struct FileDigest {
    stamp: StartupFileStamp,
    sha256: String,
}

#[derive(Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
struct Receipt {
    packages: BTreeMap<String, String>,
    files: BTreeMap<String, FileDigest>,
}

/// The ownership record supplies package versions and expected hashes.
/// Paths from this optional cache are never opened.
#[derive(Default)]
pub(super) struct StartupDigests {
    previous: Receipt,
    current: Option<Receipt>,
    original: Option<Vec<u8>>,
}

impl StartupDigests {
    pub(super) fn load(path: &Path) -> Self {
        let original = match app_steamcmd::steam_depot::bounded(path, MAX_RECEIPT_BYTES) {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    eprintln!("Could not read the Thunderstore startup cache: {error}");
                }
                None
            }
        };
        let previous = original
            .as_deref()
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .unwrap_or_default();
        Self {
            previous,
            original,
            current: Some(Receipt::default()),
        }
    }

    pub(super) fn save(&self, path: &Path) -> std::io::Result<()> {
        let Some(current) = &self.current else {
            return Ok(());
        };
        if &self.previous == current {
            return Ok(());
        }
        let bytes = serde_json::to_vec(current)?;
        if bytes.len() > MAX_RECEIPT_BYTES {
            return Ok(());
        }
        validate_manual_mod_existing_path_components(path, false).map_err(std::io::Error::other)?;
        if let Some(original) = self.original.as_deref() {
            app_storage::compare_and_swap_file_atomically(path, original, &bytes)?;
        } else {
            fs::create_dir_all(
                path.parent()
                    .ok_or_else(|| std::io::Error::other("Missing startup cache directory"))?,
            )?;
            app_storage::create_file_atomically(path, &bytes)?;
        }
        Ok(())
    }

    pub(super) fn select_package(
        &mut self,
        key: &str,
        package: &InstalledPackage,
        target: &Path,
        root: &Path,
    ) -> Result<(), String> {
        let Some(current) = &mut self.current else {
            return Ok(());
        };
        let identity =
            serde_json::to_vec(&(&package.version, &package.files, &package.routed_files))
                .map_err(|e| e.to_string())?;
        let revision = digest_hex(&sha2::Sha256::digest(identity));
        if self.previous.packages.get(key) != Some(&revision) {
            let installed = target.join(&package.target_name);
            for name in package.files.keys() {
                let path = if name.is_empty() {
                    installed.clone()
                } else {
                    installed.join(name)
                };
                self.previous.files.remove(&target_identity(&path));
            }
            for name in package.routed_files.keys() {
                self.previous
                    .files
                    .remove(&target_identity(&root.join(name)));
            }
        }
        current.packages.insert(key.to_owned(), revision);
        Ok(())
    }

    fn digest(&mut self, path: &Path, metadata: &fs::Metadata) -> Result<String, String> {
        let stamp = StartupFileStamp::from_metadata(metadata).map_err(|e| e.to_string())?;
        let key = self.current.as_ref().map(|_| target_identity(path));
        let previous = key
            .as_ref()
            .and_then(|key| self.previous.files.get(key))
            .filter(|_| {
                !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case(ONLINE_MOD_MANIFEST))
            });
        let sha256 = match previous {
            Some(entry) if entry.stamp.compare(stamp) == StartupFileChange::Unchanged => {
                entry.sha256.clone()
            }
            _ => {
                let mut file =
                    app_steamcmd::steam_depot::open_read(path).map_err(|e| e.to_string())?;
                let (hash, bytes) = hash_package_file(&mut file, stamp.size)?;
                let after = validate_manual_mod_source_filesystem_entry(path)?;
                if bytes != stamp.size
                    || StartupFileStamp::from_metadata(&after).map_err(|e| e.to_string())? != stamp
                {
                    return Err("Mod file changed during startup verification".into());
                }
                hash
            }
        };
        if let (Some(current), Some(key)) = (&mut self.current, key) {
            current.files.insert(
                key,
                FileDigest {
                    stamp,
                    sha256: sha256.clone(),
                },
            );
        }
        Ok(sha256)
    }

    pub(super) fn tree(&mut self, path: &Path) -> Result<BTreeMap<String, String>, String> {
        self.scan_tree(path, |_, _| Ok(()))
    }

    pub(super) fn backup_tree(path: &Path) -> Result<BTreeMap<String, String>, String> {
        let mut stamps = BTreeMap::new();
        let hashes = Self::default().scan_tree(path, |relative, metadata| {
            stamps.insert(
                relative.to_owned(),
                StartupFileStamp::from_metadata(metadata).map_err(|e| e.to_string())?,
            );
            Ok(())
        })?;
        // A file near the start of a large backup may change while later files
        // are being hashed. Check names and timestamps again before cleanup.
        visit_startup_files(path, |_, relative, metadata| {
            let stamp = StartupFileStamp::from_metadata(metadata).map_err(|e| e.to_string())?;
            if stamps.remove(&relative.to_lowercase()) != Some(stamp) {
                return Err(
                    "Thunderstore backup changed during verification; recovery files were retained"
                        .into(),
                );
            }
            Ok(())
        })?;
        if !stamps.is_empty() {
            return Err(
                "Thunderstore backup disappeared during verification; recovery files were retained"
                    .into(),
            );
        }
        Ok(hashes)
    }

    fn scan_tree(
        &mut self,
        path: &Path,
        mut observe: impl FnMut(&str, &fs::Metadata) -> Result<(), String>,
    ) -> Result<BTreeMap<String, String>, String> {
        let mut tree = BTreeMap::new();
        visit_startup_files(path, |path, relative, metadata| {
            let key = relative.to_lowercase();
            observe(&key, metadata)?;
            if tree.insert(key, self.digest(path, metadata)?).is_some() {
                return Err("Mod files have conflicting Windows path names".into());
            }
            Ok(())
        })?;
        Ok(tree)
    }
}

fn visit_startup_files(
    path: &Path,
    visit: impl FnMut(&Path, String, &fs::Metadata) -> Result<(), String>,
) -> Result<(), String> {
    // A runtime backup can contain BepInEx/plugins, its packages and their assets.
    visit_package_files(
        path,
        MAX_START_PACKAGES * MAX_PACKAGE_FILES,
        MAX_PACKAGE_DEPTH + 3,
        visit,
    )
}
