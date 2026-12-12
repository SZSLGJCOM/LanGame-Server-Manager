use super::*;
use crate::SteamWorkshopDownloadItemResult;

const APP: u32 = 322330;
const FIRST: &str = "123456";
const SECOND: &str = "123457";

struct Fixture {
    root: PathBuf,
    cache: StartupCache,
    download: SteamWorkshopDownloadResult,
    ids: Vec<String>,
    remote: HashMap<String, u64>,
    cancel: InstallCancellation,
}

impl Fixture {
    fn new(dst: bool) -> Self {
        Self::with_cache(dst, None)
    }

    fn with_cache(dst: bool, external: Option<&Path>) -> Self {
        let root = crate::tests::unique_test_root();
        let install = root.join("install");
        let instance = root.join("instance");
        fs::create_dir_all(&install).unwrap();
        fs::create_dir_all(&instance).unwrap();
        let loading = if dst {
            LoadingRoots::Dst(instance.join("data/ugc"))
        } else {
            LoadingRoots::Staged(instance.join("mods"))
        };
        let configured = root.join("steam");
        if external.is_none() {
            fs::create_dir_all(&configured).unwrap();
            fs::write(configured.join("steamcmd.exe"), b"inert").unwrap();
        }
        let settings = app_core::AppSettings {
            steamcmd_root: configured.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let cache = StartupCache::new(APP, instance, install.clone(), &settings, loading);
        let ids = vec![FIRST.to_owned(), SECOND.to_owned()];
        let remote = HashMap::from([(FIRST.into(), 17), (SECOND.into(), 18)]);
        let acf = format!(
            r#""AppWorkshop" {{ "appid" "{APP}" "WorkshopItemsInstalled" {{ "{FIRST}" {{ "manifest" "17" "size" "6" }} "{SECOND}" {{ "manifest" "18" "size" "6" }} }} }}"#
        );
        let source = match external {
            Some(external) => {
                let source = external
                    .join("steamapps/workshop/content")
                    .join(APP.to_string());
                assert_eq!(cache.sources[1], source);
                source
            }
            None => cache.sources[0].clone(),
        };
        for content in std::iter::once(source.clone()).chain(cache.loading_roots()) {
            for id in &ids {
                fs::create_dir_all(content.join(id)).unwrap();
                fs::write(content.join(id).join("payload"), b"abc").unwrap();
                fs::write(content.join(id).join("untouched"), b"def").unwrap();
            }
            if content == source || dst {
                fs::write(
                    content
                        .ancestors()
                        .nth(2)
                        .unwrap()
                        .join(format!("appworkshop_{APP}.acf")),
                    &acf,
                )
                .unwrap();
            }
        }
        let download = SteamWorkshopDownloadResult {
            consumer_app_id: APP,
            install_root: install.to_string_lossy().into_owned(),
            workshop_root: source.to_string_lossy().into_owned(),
            output_excerpt: String::new(),
            items: ids
                .iter()
                .map(|id| SteamWorkshopDownloadItemResult {
                    item_id: id.clone(),
                    expected_path: source.join(id).to_string_lossy().into_owned(),
                    expected_path_exists: true,
                })
                .collect(),
        };
        Self {
            root,
            cache,
            download,
            ids,
            remote,
            cancel: InstallCancellation::new(),
        }
    }

    fn certify(&self) {
        let mut before = self
            .cache
            .before_validation(&self.download, &self.cancel)
            .unwrap();
        for id in &self.ids {
            crate::workshop_cache_integrity::record_item(
                Path::new(&self.download.workshop_root),
                APP,
                id,
                &self.cancel,
            )
            .unwrap();
        }
        let verified =
            VerifiedWorkshopCache::capture_native_download(self.download.clone(), &self.cancel)
                .unwrap();
        self.cache
            .after_deployment(&mut before, &verified, &[], &self.cancel)
            .unwrap();
        self.cache.publish(before, &self.cancel).unwrap();
    }

    fn pending(&self, remote: Option<&HashMap<String, u64>>) -> Vec<String> {
        self.cache
            .pending(&self.ids, remote, &self.cancel)
            .unwrap()
            .pending_items
    }
}

#[cfg(windows)]
#[test]
fn external_steamcmd_cache_remains_current_after_native_validation() {
    const EXTERNAL: &str = "LANGAME_TEST_WORKSHOP_STEAMCMD_ON_PATH";
    if let Some(external) = std::env::var_os(EXTERNAL) {
        let fixture = Fixture::with_cache(false, Some(Path::new(&external)));
        assert!(!fixture.cache.sources[0].exists());
        fixture.certify();
        let actual = fixture
            .cache
            .pending(&fixture.ids, Some(&fixture.remote), &fixture.cancel)
            .unwrap();
        assert!(actual.pending_items.is_empty());
        assert_eq!(actual.rechecked_files, 0);
        return;
    }
    let parent = Fixture::new(false);
    let external = parent.root.join("external-steamcmd");
    fs::create_dir(&external).unwrap();
    fs::write(external.join("steamcmd.exe"), b"inert").unwrap();
    let current = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(external.clone()).chain(std::env::split_paths(&current)),
    )
    .unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "workshop_start_cache::tests::external_steamcmd_cache_remains_current_after_native_validation", "--nocapture"])
        .env(EXTERNAL, &external).env("PATH", path)
        .output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        external
            .join("steamapps/workshop/.langame-validated")
            .join(APP.to_string())
            .join(format!("{FIRST}.json"))
            .is_file()
    );
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(self.root.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn startup_checks_only_the_changed_workshop_item_and_keeps_unverified_items_cold() {
    let f = Fixture::new(false);
    assert_eq!(f.pending(Some(&f.remote)), f.ids);
    assert!(
        f.pending(None).is_empty(),
        "fast mode can use a complete legacy installation offline"
    );
    f.certify();
    #[cfg(windows)]
    let _unreadable_payload = {
        use std::os::windows::fs::OpenOptionsExt;
        [
            f.cache.sources[0].join(FIRST).join("payload"),
            f.cache.sources[0].join(SECOND).join("untouched"),
        ]
        .map(|path| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(path)
                .unwrap()
        })
    };
    assert!(f.pending(Some(&f.remote)).is_empty());
    let mut partial = f.remote.clone();
    partial.remove(SECOND);
    assert_eq!(f.pending(Some(&partial)), [SECOND]);
    let installed = f.cache.before_validation(&f.download, &f.cancel).unwrap();
    assert!(installed.differing_revisions(&partial).is_empty());
    partial.insert(SECOND.into(), 19);
    assert_eq!(f.pending(Some(&partial)), [SECOND]);
    assert_eq!(installed.differing_revisions(&partial), [SECOND]);
    let source = f.cache.sources[0].join(SECOND);
    fs::create_dir(source.join("new-empty-directory")).unwrap();
    assert_eq!(f.pending(Some(&f.remote)), [SECOND]);
    fs::remove_dir(source.join("new-empty-directory")).unwrap();
    let file = fs::File::options()
        .write(true)
        .open(source.join("payload"))
        .unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(42))
        .unwrap();
    drop(file);
    let same = f.cache.pending(&f.ids, Some(&f.remote), &f.cancel).unwrap();
    assert!(same.pending_items.is_empty());
    assert_eq!(same.rechecked_files, 1);
    let again = f.cache.pending(&f.ids, Some(&f.remote), &f.cancel).unwrap();
    assert!(again.pending_items.is_empty());
    assert_eq!(again.rechecked_files, 0, "the timestamp refresh is durable");
    fs::write(source.join("payload"), b"xyz").unwrap();
    fs::File::options()
        .write(true)
        .open(source.join("payload"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(43))
        .unwrap();
    let corrupt = f.cache.pending(&f.ids, Some(&f.remote), &f.cancel).unwrap();
    assert_eq!(corrupt.pending_items, [SECOND]);
    assert_eq!(corrupt.rechecked_files, 1);
    fs::remove_file(f.cache.loading_roots()[0].join(FIRST).join("payload")).unwrap();
    assert_eq!(f.pending(None), [FIRST]);
    assert_eq!(f.pending(Some(&f.remote)), [FIRST, SECOND]);
    let recovery = f.cache.install.join(".langame-workshop-recovery-1");
    fs::create_dir(&recovery).unwrap();
    fs::write(recovery.join("recovery.json"), "{}").unwrap();
    assert!(f.cache.pending(&f.ids, None, &f.cancel).is_err());
}

#[test]
fn startup_requires_each_dst_shards_manifest_and_verified_payload() {
    let f = Fixture::new(true);
    f.certify();
    let roots = f.cache.loading_roots();
    let payload = roots.last().unwrap().join(SECOND).join("payload");
    fs::write(&payload, b"xyz").unwrap();
    fs::File::options()
        .write(true)
        .open(&payload)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(42))
        .unwrap();
    assert_eq!(f.pending(Some(&f.remote)), [SECOND]);
    let verified =
        VerifiedWorkshopCache::capture_native_download(f.download.clone(), &f.cancel).unwrap();
    let mut checked = f.cache.before_validation(&f.download, &f.cancel).unwrap();
    assert!(
        f.cache
            .after_deployment(&mut checked, &verified, &[], &f.cancel)
            .is_err()
    );
    let acf = roots[0]
        .ancestors()
        .nth(2)
        .unwrap()
        .join(format!("appworkshop_{APP}.acf"));
    fs::remove_file(acf).unwrap();
    assert_eq!(f.pending(Some(&f.remote)), [FIRST, SECOND]);
    assert_eq!(f.pending(None), [FIRST, SECOND]);
}

#[test]
fn legacy_receipts_require_matching_sources_and_each_actual_loading_directory() {
    let f = Fixture::new(true);
    let duplicate = &f.cache.sources[1];
    let acf = |root: &Path| {
        root.ancestors()
            .nth(2)
            .unwrap()
            .join(format!("appworkshop_{APP}.acf"))
    };
    for id in &f.ids {
        fs::create_dir_all(duplicate.join(id)).unwrap();
        for file in ["payload", "untouched"] {
            fs::copy(
                f.cache.sources[0].join(id).join(file),
                duplicate.join(id).join(file),
            )
            .unwrap();
        }
    }
    fs::copy(acf(&f.cache.sources[0]), acf(duplicate)).unwrap();
    for id in &f.ids {
        crate::workshop_cache_integrity::record_item(duplicate, APP, id, &f.cancel).unwrap();
    }
    let original = fs::read_to_string(acf(duplicate)).unwrap();
    fs::write(acf(duplicate), original.replace(r#""17""#, r#""19""#)).unwrap();
    let shards = f.cache.loading_roots();
    let damaged = shards.last().unwrap().join(SECOND).join("payload");
    fs::write(&damaged, b"xyz").unwrap();
    assert_eq!(f.pending(Some(&f.remote)), f.ids);
    assert!(!f.cache.path(FIRST).unwrap().exists());
    fs::write(acf(duplicate), original).unwrap();
    let check = f.cache.pending(&f.ids, Some(&f.remote), &f.cancel).unwrap();
    assert_eq!(check.backfilled_items, 1);
    assert_eq!(check.pending_items, [SECOND]);
    assert!(!f.cache.path(SECOND).unwrap().exists());
    assert_eq!(fs::read(&damaged).unwrap(), b"xyz");
    fs::write(damaged, b"abc").unwrap();
    assert!(f.pending(Some(&f.remote)).is_empty());
    assert_eq!(
        f.cache
            .pending(&f.ids, Some(&f.remote), &f.cancel)
            .unwrap()
            .backfilled_items,
        0
    );
}
