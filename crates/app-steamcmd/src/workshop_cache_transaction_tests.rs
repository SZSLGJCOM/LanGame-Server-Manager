#![cfg(test)]

use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicU64;

// Independent SteamKit wire fixture with x.bin=abc (standard SHA1 vector),
// depot=7, manifest=9. This represents cached native metadata, not a live download.
const MANIFEST: &str = "d017f671230000000a210a05782e62696e100318002a14a9993e364706816aba3e25717850c26c9cd0d89dbe12481f0d000000080710092000280348b8e1fe5317b8811b00000000ab15c432";
const ID: &str = "123456";
static SEQUENCE: AtomicU64 = AtomicU64::new(1);

struct Fixture {
    root: PathBuf,
    install: PathBuf,
    native: PathBuf,
    roots: [PathBuf; 2],
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "lg-workshop-recovery-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let install = root.join("game");
        let native = root.join("steamcmd");
        let roots = [
            install.join("steamapps/workshop/content/7"),
            native.join("steamapps/workshop/content/7"),
        ];
        fs::create_dir_all(&roots[0]).unwrap();
        fs::create_dir_all(native.join("depotcache")).unwrap();
        let bytes = MANIFEST
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect::<Vec<_>>();
        fs::write(native.join("depotcache/7_9.manifest"), bytes).unwrap();
        let fixture = Self {
            root,
            install,
            native,
            roots,
        };
        fixture.item(0, b"abc");
        fs::write(fixture.install.join("operator.cfg"), b"keep configuration").unwrap();
        fs::create_dir(fixture.roots[0].join("999999")).unwrap();
        fs::write(
            fixture.roots[0].join("999999/disabled.bin"),
            b"keep disabled",
        )
        .unwrap();
        fixture
    }

    fn manifest(&self, index: usize) -> PathBuf {
        self.roots[index]
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("appworkshop_7.acf")
    }
    fn payload(&self, index: usize) -> PathBuf {
        self.roots[index].join(ID).join("x.bin")
    }
    fn item(&self, index: usize, payload: &[u8]) {
        fs::create_dir_all(self.roots[index].join(ID)).unwrap();
        fs::write(self.payload(index), payload).unwrap();
        fs::write(self.manifest(index), format!(r#""AppWorkshop" {{ "appid" "7" "WorkshopItemsInstalled" {{ "{ID}" {{ "manifest" "9" "size" "3" }} }} "WorkshopItemDetails" {{ "{ID}" {{ "manifest" "10" }} }} }}"#)).unwrap();
    }
    fn prepare(&self) -> WorkshopCacheTransaction {
        WorkshopCacheTransaction::capture(
            7,
            &self.install,
            &self.native,
            &self.roots,
            &[ID.into()],
            &InstallCancellation::new(),
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(self.root.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn legacy_native_manifest_verifies_in_place_and_only_changed_items_enter_recovery() {
    use crate::workshop_start_cache::{LoadingRoots, StartupCache};

    const CHANGED: &str = "123457";
    let f = Fixture::new();
    f.item(1, b"abc");
    let acf = format!(
        r#""AppWorkshop" {{ "appid" "7" "WorkshopItemsInstalled" {{ "{ID}" {{ "manifest" "9" "size" "3" }} "{CHANGED}" {{ "manifest" "12" "size" "3" }} }} }}"#
    );
    for (index, root) in f.roots.iter().enumerate() {
        fs::write(f.manifest(index), &acf).unwrap();
        fs::create_dir(root.join(CHANGED)).unwrap();
        fs::write(root.join(CHANGED).join("old.bin"), b"old").unwrap();
    }
    // An external update can leave the manager's receipt one revision behind.
    fs::write(f.manifest(0), acf.replace(r#""9""#, r#""8""#)).unwrap();
    integrity::record_item(&f.roots[0], 7, ID, &InstallCancellation::new()).unwrap();
    fs::write(f.manifest(0), &acf).unwrap();
    fs::write(f.native.join("steamcmd.exe"), b"inert").unwrap();
    let settings = app_core::AppSettings {
        steamcmd_root: f.native.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let cache = StartupCache::new(
        7,
        f.root.join("instance"),
        f.install.clone(),
        &settings,
        LoadingRoots::EngineManaged,
    );
    let ids = [ID.to_owned(), CHANGED.to_owned()];
    let remote = HashMap::from([(ID.to_owned(), 9), (CHANGED.to_owned(), 13)]);
    let cancel = InstallCancellation::new();
    #[cfg(windows)]
    let _unused_copy = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::File::options()
            .read(true)
            .share_mode(0)
            .open(f.payload(1))
            .unwrap()
    };
    let first = cache.pending(&ids, Some(&remote), &cancel).unwrap();
    assert_eq!(first.backfilled_items, 1);
    assert_eq!(first.pending_items, [CHANGED]);
    let mut tx = WorkshopCacheTransaction::capture(
        7,
        &f.install,
        &f.native,
        &f.roots,
        &first.pending_items,
        &cancel,
    )
    .unwrap();
    for root in &f.roots {
        assert!(
            tx.entries
                .iter()
                .any(|entry| entry.path == root.join(CHANGED))
        );
        assert!(!tx.entries.iter().any(|entry| entry.path == root.join(ID)));
    }
    assert!(cache.pending(&ids, Some(&remote), &cancel).is_err());
    fs::write(f.roots[0].join(CHANGED).join("old.bin"), b"bad").unwrap();
    tx.rollback().unwrap();
    assert_eq!(
        fs::read(f.roots[0].join(CHANGED).join("old.bin")).unwrap(),
        b"old"
    );
    fs::remove_file(f.native.join("depotcache/7_9.manifest")).unwrap();
    fs::File::options()
        .write(true)
        .open(f.payload(0))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(34))
        .unwrap();
    let touched = cache.pending(&ids, Some(&remote), &cancel).unwrap();
    assert_eq!(touched.pending_items, [CHANGED]);
    assert_eq!(touched.backfilled_items, 0);
    assert_eq!(touched.rechecked_files, 1);
    assert_eq!(
        cache
            .pending(&ids, Some(&remote), &cancel)
            .unwrap()
            .rechecked_files,
        0
    );
    fs::write(f.payload(0), b"xyz").unwrap();
    assert_eq!(
        cache
            .pending(&ids, Some(&remote), &cancel)
            .unwrap()
            .pending_items,
        ids
    );
}

#[test]
fn workshop_failed_update_restores_verified_old_bytes_metadata_and_preserves_other_data() {
    let fixture = Fixture::new();
    let metadata = fs::read(fixture.manifest(0)).unwrap();
    let mut transaction = fixture.prepare();
    fs::write(fixture.payload(0), b"new-partial").unwrap();
    fs::write(fixture.manifest(0), b"partial manifest").unwrap();
    fs::create_dir_all(fixture.roots[1].join(ID)).unwrap();
    fs::write(fixture.payload(1), b"new-partial").unwrap();
    let fallback = transaction.rollback().unwrap().unwrap();
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"abc");
    assert_eq!(fs::read(fixture.manifest(0)).unwrap(), metadata);
    assert!(!fixture.roots[1].join(ID).exists());
    assert!(!transaction.recovery_path().exists());
    assert_eq!(fallback.download_result().items.len(), 1);
    assert_eq!(
        fs::read(fixture.install.join("operator.cfg")).unwrap(),
        b"keep configuration"
    );
    assert_eq!(
        fs::read(fixture.roots[0].join("999999/disabled.bin")).unwrap(),
        b"keep disabled"
    );
}

#[test]
fn workshop_total_size_cannot_certify_same_size_corruption_or_missing_hash_evidence() {
    for fault in ["same_size", "missing_hash", "missing_file", "empty"] {
        let fixture = Fixture::new();
        match fault {
            "same_size" => fs::write(fixture.payload(0), b"xyz").unwrap(),
            "missing_hash" => {
                fs::remove_file(fixture.native.join("depotcache/7_9.manifest")).unwrap()
            }
            _ => fs::remove_file(fixture.payload(0)).unwrap(),
        }
        let mut transaction = fixture.prepare();
        assert!(
            transaction.rollback().unwrap().is_none(),
            "{fault} cannot authorize fallback"
        );
    }
}

#[test]
fn workshop_cache_recovery_certifies_complete_alternate_without_adopting_partial_primary() {
    let fixture = Fixture::new();
    fs::write(fixture.payload(0), b"xyz").unwrap();
    fixture.item(1, b"abc");
    let mut transaction = fixture.prepare();
    fs::write(fixture.payload(0), b"partial").unwrap();
    fs::write(fixture.payload(1), b"partial").unwrap();
    let fallback = transaction.rollback().unwrap().unwrap();
    assert_eq!(
        Path::new(&fallback.download_result().items[0].expected_path),
        fixture.roots[1].join(ID)
    );
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"xyz");
    assert_eq!(fs::read(fixture.payload(1)).unwrap(), b"abc");
}

#[test]
fn workshop_scoped_fallback_uses_only_adapter_selected_revision_and_can_disallow_fallback() {
    let fixture = Fixture::new();
    fixture.item(1, b"abc");
    for choices in [vec![fixture.roots[1].join(ID)], Vec::new()] {
        let ids = vec![ID.into()];
        let sources = BTreeMap::from([(ID.into(), choices.clone())]);
        let mut transaction = WorkshopCacheTransaction::capture_scoped(
            WorkshopCacheScope {
                consumer_app_id: 7,
                install_root: &fixture.install,
                ids: &ids,
                fallback_sources: Some(&sources),
            },
            &fixture.native,
            &fixture.roots,
            &InstallCancellation::new(),
        )
        .unwrap();
        fs::write(fixture.payload(0), b"partial").unwrap();
        fs::write(fixture.payload(1), b"partial").unwrap();
        let fallback = transaction.rollback().unwrap();
        if choices.is_empty() {
            assert!(fallback.is_none());
        } else {
            assert_eq!(
                Path::new(&fallback.unwrap().download_result().items[0].expected_path),
                &choices[0]
            );
        }
        assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"abc");
        assert_eq!(fs::read(fixture.payload(1)).unwrap(), b"abc");
    }
}

#[test]
fn workshop_transaction_restores_native_membership_with_the_prior_package() {
    let fixture = Fixture::new();
    let cancellation = InstallCancellation::new();
    crate::workshop_instance_membership::record_native_success(
        &fixture.install,
        7,
        ID,
        9,
        &cancellation,
    )
    .unwrap();
    let path =
        crate::workshop_instance_membership::membership_path(&fixture.install, 7, ID).unwrap();
    let old = fs::read(&path).unwrap();
    let mut transaction = fixture.prepare();
    crate::workshop_instance_membership::record_native_success(
        &fixture.install,
        7,
        ID,
        10,
        &cancellation,
    )
    .unwrap();
    assert_ne!(fs::read(&path).unwrap(), old);
    transaction.rollback().unwrap().unwrap();
    assert_eq!(fs::read(path).unwrap(), old);
}

#[test]
fn workshop_corrupted_backup_blocks_recovery_and_retains_both_evidence_and_live_paths() {
    let fixture = Fixture::new();
    let mut transaction = fixture.prepare();
    fs::write(transaction.entries[0].backup.join("x.bin"), b"xyz").unwrap();
    fs::write(fixture.payload(0), b"partial").unwrap();
    assert!(transaction.rollback().is_err());
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"partial");
    assert!(transaction.recovery_path().exists());
}

#[test]
fn workshop_actual_deployment_requires_exact_old_files_and_hashes() {
    let fixture = Fixture::new();
    let mut transaction = fixture.prepare();
    let fallback = transaction.rollback().unwrap().unwrap();
    let deployed = fixture.root.join("deployed");
    fs::create_dir(&deployed).unwrap();
    assert!(
        fallback
            .verify_deployed_item(ID, &deployed, &InstallCancellation::new())
            .is_err()
    );
    fs::write(deployed.join("x.bin"), b"xyz").unwrap();
    assert!(
        fallback
            .verify_deployed_item(ID, &deployed, &InstallCancellation::new())
            .is_err()
    );
    fs::write(deployed.join("x.bin"), b"abc").unwrap();
    fallback
        .verify_deployed_item(ID, &deployed, &InstallCancellation::new())
        .unwrap();
    fs::write(deployed.join("extra.bin"), b"extra").unwrap();
    assert!(
        fallback
            .verify_deployed_item(ID, &deployed, &InstallCancellation::new())
            .is_err()
    );
}

#[test]
fn tmodloader_updates_only_replace_verified_root_workshop_metadata() {
    let fixture = Fixture::new();
    let cancel = InstallCancellation::new();
    let workshop = fixture.install.join("steamapps/workshop");
    let content = workshop.join("content/1281930");
    let cached = content.join(ID);
    let deployed = fixture.root.join("deployed");
    for root in [&cached, &deployed] {
        fs::create_dir_all(root.join("2026.9")).unwrap();
        fs::write(root.join("2026.9/Example.tmod"), b"mod").unwrap();
        fs::write(root.join("workshop.json"), b"{}").unwrap();
    }
    fs::write(
        workshop.join("appworkshop_1281930.acf"),
        format!(
            r#""AppWorkshop" {{ "appid" "1281930" "WorkshopItemsInstalled" {{ "{ID}" {{ "manifest" "17" "size" "5" }} }} }}"#
        ),
    )
    .unwrap();
    let capture = |ids: &[String]| {
        WorkshopCacheTransaction::capture(
            1_281_930,
            &fixture.install,
            &fixture.native,
            std::slice::from_ref(&content),
            ids,
            &cancel,
        )
        .unwrap()
    };
    let retain = |path: &str| path.ends_with(".json");
    let protect = |tx: &WorkshopCacheTransaction| match tx.verified_cache() {
        Some(cache) => cache.protect_deployed_item_with_retained_files(
            ID,
            &deployed,
            retain,
            |_| false,
            &cancel,
        ),
        None => {
            tx.protect_uncertified_deployment_with_retained_files(ID, &deployed, retain, &cancel)
        }
    };
    let mut unverified = capture(&[ID.into()]);
    assert!(protect(&unverified).unwrap().is_some());
    unverified.commit().unwrap();

    integrity::record_item(&content, 1_281_930, ID, &cancel).unwrap();
    let mut verified = capture(&[ID.into()]);
    assert!(verified.verified_cache().is_some());
    assert!(protect(&verified).unwrap().is_none());
    fs::write(deployed.join("workshop.json"), b"[]").unwrap();
    assert!(protect(&verified).is_err());
    fs::write(deployed.join("workshop.json"), b"{}").unwrap();
    fs::write(deployed.join("2026.9/workshop.json"), b"user").unwrap();
    assert!(protect(&verified).unwrap().is_some());
    verified.commit().unwrap();

    fs::remove_file(deployed.join("2026.9/workshop.json")).unwrap();
    let mut mixed = capture(&[ID.into(), "123457".into()]);
    assert!(mixed.verified_cache().is_none());
    assert!(protect(&mixed).unwrap().is_none());
    fs::write(deployed.join("workshop.json"), b"[]").unwrap();
    assert!(protect(&mixed).unwrap().is_some());
    assert!(mixed.rollback().unwrap().is_none());
}

#[test]
fn workshop_original_operator_data_is_preserved_without_accepting_new_partial_payloads() {
    let fixture = Fixture::new();
    let mut transaction = fixture.prepare();
    let verified = transaction.rollback().unwrap().unwrap();
    let deployed = fixture.root.join("deployed");
    fs::create_dir_all(deployed.join("Config")).unwrap();
    fs::write(deployed.join("x.bin"), b"abc").unwrap();
    fs::write(deployed.join("Config/user.ini"), b"keep configuration").unwrap();
    let cancellation = InstallCancellation::new();
    let proof = verified
        .protect_deployed_item(ID, &deployed, &cancellation)
        .unwrap()
        .unwrap();
    assert!(
        verified
            .verify_deployed_item(ID, &deployed, &cancellation)
            .is_err(),
        "strict default proof is not weakened"
    );
    proof.verify(&deployed, &cancellation).unwrap();
    assert!(
        proof
            .payload_unchanged(&fixture.roots[0].join(ID), &cancellation)
            .unwrap()
    );
    fs::write(deployed.join("partial.pak"), b"new partial payload").unwrap();
    assert!(
        proof.verify(&deployed, &cancellation).is_err(),
        "later extras must not become operator baseline"
    );
    fs::remove_file(deployed.join("partial.pak")).unwrap();
    fs::write(deployed.join("x.bin"), b"xyz").unwrap();
    assert!(
        verified
            .protect_deployed_item(ID, &deployed, &cancellation)
            .is_err(),
        "ambiguous damaged payload plus user data must be retained, not replaced"
    );
    assert_eq!(
        fs::read(deployed.join("Config/user.ini")).unwrap(),
        b"keep configuration"
    );
}

#[test]
fn uncertified_old_cache_cannot_authorize_removing_unknown_actual_deployment_files() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.native.join("depotcache/7_9.manifest")).unwrap();
    let mut transaction = fixture.prepare();
    assert!(transaction.verified_cache().is_none());
    let deployed = fixture.root.join("deployed");
    fs::create_dir_all(&deployed).unwrap();
    fs::write(deployed.join("x.bin"), b"abc").unwrap();
    let cancellation = InstallCancellation::new();
    assert!(
        transaction
            .protect_uncertified_deployment(ID, &deployed, &cancellation)
            .unwrap()
            .is_none()
    );
    fs::write(deployed.join("user-note.txt"), b"keep original note").unwrap();
    let protection = transaction
        .protect_uncertified_deployment(ID, &deployed, &cancellation)
        .unwrap()
        .unwrap();
    assert!(
        !protection
            .payload_unchanged(&fixture.roots[0].join(ID), &cancellation)
            .unwrap(),
        "unknown file roles cannot authorize root replacement"
    );
    assert!(transaction.rollback().unwrap().is_none());
    assert_eq!(
        fs::read(deployed.join("user-note.txt")).unwrap(),
        b"keep original note"
    );
}

#[test]
fn cancelled_workshop_cache_preparation_never_mutates_old_payload() {
    let fixture = Fixture::new();
    let cancellation = InstallCancellation::new();
    cancellation.cancel();
    let error = WorkshopCacheTransaction::capture(
        7,
        &fixture.install,
        &fixture.native,
        &fixture.roots,
        &[ID.into()],
        &cancellation,
    )
    .err()
    .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"abc");
}

#[test]
fn workshop_snapshot_reports_only_actual_work_and_restores_empty_directories() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.roots[0].join(ID).join("empty/nested")).unwrap();
    let expected = fs::metadata(fixture.manifest(0)).unwrap().len() + 3;
    let mut updates = Vec::new();
    let ids = vec![ID.into()];
    let scope = WorkshopCacheScope {
        consumer_app_id: 7,
        install_root: &fixture.install,
        ids: &ids,
        fallback_sources: None,
    };
    let mut transaction = WorkshopCacheTransaction::capture_with_progress(
        scope,
        &fixture.native,
        &fixture.roots,
        &InstallCancellation::new(),
        &mut Progress::new(&mut |update| updates.push(update)),
    )
    .unwrap();
    for stage in [
        InstallVerificationStage::CheckingSourceData,
        InstallVerificationStage::PreservingData,
        InstallVerificationStage::CheckingRecoveryData,
    ] {
        let done = updates
            .iter()
            .rfind(|update| update.stage == stage)
            .unwrap();
        assert_eq!(
            (done.completed_bytes, done.completed_files),
            (expected, 2),
            "{stage:?}"
        );
        if stage != InstallVerificationStage::CheckingSourceData {
            assert_eq!((done.total_bytes, done.total_files), (expected, 2));
        }
    }
    fs::remove_dir_all(fixture.roots[0].join(ID).join("empty")).unwrap();
    fs::write(fixture.payload(0), b"partial").unwrap();
    updates.clear();
    assert!(
        transaction
            .rollback_with_progress(&mut |update| updates.push(update))
            .unwrap()
            .is_some()
    );
    assert!(fixture.roots[0].join(ID).join("empty/nested").is_dir());
    assert!(updates.iter().any(|update| update.stage
        == InstallVerificationStage::CleaningRecoveryData
        && update.completed_files > 0));
}

#[test]
fn workshop_changed_source_after_hashing_cannot_be_published_as_a_backup() {
    let fixture = Fixture::new();
    let ids = vec![ID.into()];
    let scope = WorkshopCacheScope {
        consumer_app_id: 7,
        install_root: &fixture.install,
        ids: &ids,
        fallback_sources: None,
    };
    let mut changed = false;
    let result = WorkshopCacheTransaction::capture_with_progress(
        scope,
        &fixture.native,
        &fixture.roots,
        &InstallCancellation::new(),
        &mut Progress::new(&mut |update| {
            if !changed && update.stage == InstallVerificationStage::PreservingData {
                fs::write(fixture.payload(0), b"xyz").unwrap();
                changed = true;
            }
        }),
    );
    assert!(changed && result.is_err());
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"xyz");
    require_no_unconfirmed_recovery(&fixture.install).unwrap();
}

#[test]
fn large_workshop_files_report_bytes_before_completing_and_cancel_before_native_start() {
    for stage in [
        InstallVerificationStage::CheckingSourceData,
        InstallVerificationStage::PreservingData,
        InstallVerificationStage::CheckingRecoveryData,
    ] {
        let fixture = Fixture::new();
        let bytes = vec![0x36; 3 * 1024 * 1024];
        fs::write(fixture.payload(0), &bytes).unwrap();
        let ids = vec![ID.into()];
        let scope = WorkshopCacheScope {
            consumer_app_id: 7,
            install_root: &fixture.install,
            ids: &ids,
            fallback_sources: None,
        };
        let cancellation = InstallCancellation::new();
        let mut saw_bytes = false;
        let mut observe = |update: InstallVerificationProgress| {
            if update.stage == stage && update.completed_files == 0 && update.completed_bytes > 0 {
                saw_bytes = true;
                cancellation.cancel();
            }
        };
        let mut progress = Progress::new(&mut observe);
        progress.report_every_chunk();
        let result = WorkshopCacheTransaction::capture_with_progress(
            scope,
            &fixture.native,
            &fixture.roots,
            &cancellation,
            &mut progress,
        );
        drop(progress);
        assert!(saw_bytes, "{stage:?}");
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(fixture.payload(0)).unwrap(), bytes);
        assert!(fs::read_dir(&fixture.install).unwrap().all(|e| {
            !e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".langame-workshop-recovery-")
        }));
    }
}

#[test]
fn workshop_recovery_stages_each_cache_on_its_own_root_for_cross_volume_safe_renames() {
    let fixture = Fixture::new();
    fixture.item(1, b"abc");
    let mut transaction = fixture.prepare();
    for entry in &transaction.entries {
        let base = if entry.path.starts_with(&fixture.native) {
            &fixture.native
        } else {
            &fixture.install
        };
        assert!(
            entry.backup.starts_with(base),
            "both rollback rename endpoints must remain on the target root's volume"
        );
    }
    fs::write(fixture.payload(0), b"partial primary").unwrap();
    fs::write(fixture.payload(1), b"partial alternate").unwrap();
    let stages = transaction.stages.clone();
    transaction.rollback().unwrap().unwrap();
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"abc");
    assert_eq!(fs::read(fixture.payload(1)).unwrap(), b"abc");
    assert!(stages.iter().all(|stage| !stage.exists()));
}

#[test]
fn workshop_copy_errors_keep_native_error_code_for_storage_full_policy() {
    let source = io::Error::from_raw_os_error(112);
    let wrapped = crate::DstWorkshopCacheError::Io {
        operation: "copy file",
        path: PathBuf::from("owned-fixture"),
        source,
    };
    let error = cache_fs_error(wrapped);
    assert_eq!(
        error.raw_os_error(),
        Some(112),
        "IO wrapping must not hide the native disk-full signal"
    );
}

#[test]
fn partial_disk_full_copy_cleans_both_stages_and_leaves_certified_source_available() {
    let fixture = Fixture::new();
    let ids = vec![ID.into()];
    let scope = WorkshopCacheScope {
        consumer_app_id: 7,
        install_root: &fixture.install,
        ids: &ids,
        fallback_sources: None,
    };
    let cancellation = InstallCancellation::new();
    let error = WorkshopCacheTransaction::capture_using(
        scope,
        &fixture.native,
        &fixture.roots,
        &cancellation,
        &mut Progress::new(&mut |_| {}),
        |_, destination, _, _, _| {
            fs::write(destination, b"partial data before disk filled")?;
            Err(io::Error::from_raw_os_error(112))
        },
    )
    .err()
    .unwrap();
    assert_eq!(error.raw_os_error(), Some(112));
    for root in [&fixture.install, &fixture.native] {
        assert!(fs::read_dir(root).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".langame-workshop-recovery-")
        }));
    }
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"abc");
    let mut verification = Vec::new();
    assert!(
        verify_existing_cache(
            scope,
            &fixture.native,
            &fixture.roots,
            &cancellation,
            &mut Progress::new(&mut |update| verification.push(update))
        )
        .unwrap()
        .is_some()
    );
    let completed = verification.last().unwrap();
    assert_eq!(
        completed.stage,
        InstallVerificationStage::CheckingSourceData
    );
    assert_eq!(
        (completed.completed_bytes, completed.completed_files),
        (3, 1)
    );
}

#[cfg(windows)]
#[test]
fn workshop_reparse_cache_and_private_cleanup_refuse_links_before_any_removed_file() {
    use std::os::windows::process::CommandExt;
    let fixture = Fixture::new();
    let outside = fixture.root.join("unrelated");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("live.bin"), b"keep").unwrap();
    let mut transaction = fixture.prepare();
    let link = transaction.entries[0].backup.join("junction");
    let create_link = |link: &Path| {
        let status = std::process::Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(link.to_string_lossy().replace('/', "\\"))
            .arg(outside.to_string_lossy().replace('/', "\\"))
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "{}",
            String::from_utf8_lossy(&status.stderr)
        );
    };
    create_link(&link);
    assert!(transaction.commit().is_err());
    assert!(transaction.stages.iter().all(|stage| stage.is_dir()));
    fs::remove_dir(&link).unwrap();
    transaction.commit().unwrap();
    let live_link = fixture.roots[0].join(ID).join("junction");
    create_link(&live_link);
    let cancelled = InstallCancellation::new();
    assert!(integrity::inventory(&fixture.roots[0].join(ID), &cancelled).is_err());
    assert_eq!(fs::read(outside.join("live.bin")).unwrap(), b"keep");
    fs::remove_dir(&live_link).unwrap();
}

#[cfg(windows)]
#[test]
fn workshop_recovery_preserves_metadata_readonly_and_cleans_only_private_readonly_copies() {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY, SetFileAttributesW,
    };

    let fixture = Fixture::new();
    let path = fixture.manifest(0);
    let attributes = fs::metadata(&path).unwrap().file_attributes()
        | FILE_ATTRIBUTE_READONLY
        | FILE_ATTRIBUTE_HIDDEN;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // The fixture owns the file and the NUL-terminated path buffer.
    assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(), attributes) }, 0);
    let mut transaction = fixture.prepare();
    transaction.rollback().unwrap().unwrap();
    assert!(fs::metadata(&path).unwrap().permissions().readonly());
    let mut transaction = fixture.prepare();
    transaction.commit().unwrap();
    assert!(
        fs::metadata(&path).unwrap().permissions().readonly(),
        "cleanup may change only its private copies"
    );
    let attributes = fs::metadata(&path).unwrap().file_attributes();
    assert_ne!(attributes & FILE_ATTRIBUTE_HIDDEN, 0);
    // Release the disposable fixture's attribute using the same cleanup path.
    clear_private_readonly_files(path.parent().unwrap()).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().file_attributes(),
        attributes & !FILE_ATTRIBUTE_READONLY,
        "read-only cleanup must preserve the other Windows attributes"
    );
}

#[cfg(windows)]
#[test]
fn workshop_native_copy_preserves_large_readonly_payload_and_alternate_stream() {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY};
    let fixture = Fixture::new();
    let file = fixture.payload(0);
    let data = vec![0x4C; 128 * 1024 + 7];
    fs::write(&file, &data).unwrap();
    let stream = |file: &Path| {
        let mut name = file.as_os_str().to_owned();
        name.push(":sidecar");
        PathBuf::from(name)
    };
    fs::write(stream(&file), b"private attributes").unwrap();
    let wide = file
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    assert_ne!(
        unsafe {
            SetFileAttributesW(
                wide.as_ptr(),
                fs::metadata(&file).unwrap().file_attributes()
                    | FILE_ATTRIBUTE_HIDDEN
                    | FILE_ATTRIBUTE_READONLY,
            )
        },
        0
    );
    let mut transaction = fixture.prepare();
    fs::rename(&file, fixture.root.join("before")).unwrap();
    fs::write(&file, b"changed by native validator").unwrap();
    transaction.rollback().unwrap();
    assert_eq!(fs::read(&file).unwrap(), data);
    assert_eq!(fs::read(stream(&file)).unwrap(), b"private attributes");
    assert_eq!(
        fs::metadata(&file).unwrap().file_attributes()
            & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_READONLY),
        FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_READONLY
    );
    // The throwaway original and restored file belong to this disposable test.
    clear_private_readonly_files(&fixture.root).unwrap();
}

#[test]
fn workshop_unconfirmed_prior_operation_preserves_recovery_and_blocks_another_mutation() {
    let fixture = Fixture::new();
    let transaction = fixture.prepare();
    let pending = transaction.recovery_path().to_path_buf();
    drop(transaction);
    let error = WorkshopCacheTransaction::capture(
        7,
        &fixture.install,
        &fixture.native,
        &fixture.roots,
        &[ID.into()],
        &InstallCancellation::new(),
    )
    .err()
    .unwrap();
    assert!(error.to_string().contains("恢复未确认"));
    assert!(pending.exists());
    assert_eq!(fs::read(fixture.payload(0)).unwrap(), b"abc");
}

fn verified_dst_fixture() -> (Fixture, VerifiedWorkshopCache) {
    let fixture = Fixture::new();
    let workshop = fixture.install.join("steamapps/workshop");
    let payload = workshop.join("content/322330").join(ID);
    fs::create_dir_all(&payload).unwrap();
    fs::write(payload.join("modinfo.lua"), b"abc").unwrap();
    let metadata = format!(
        r#""AppWorkshop" {{ "appid" "322330" "WorkshopItemsInstalled" {{ "{ID}" {{ "manifest" "9" "size" "3" }} }} "WorkshopItemDetails" {{ "{ID}" {{ "manifest" "10" }} }} }}"#
    );
    fs::write(workshop.join("appworkshop_322330.acf"), &metadata).unwrap();
    let verified = VerifiedWorkshopCache {
        result: SteamWorkshopDownloadResult {
            consumer_app_id: 322330,
            install_root: fixture.install.to_string_lossy().into_owned(),
            workshop_root: workshop
                .join("content/322330")
                .to_string_lossy()
                .into_owned(),
            items: vec![SteamWorkshopDownloadItemResult {
                item_id: ID.into(),
                expected_path: payload.to_string_lossy().into_owned(),
                expected_path_exists: true,
            }],
            output_excerpt: String::new(),
        },
        items: vec![VerifiedItem {
            id: ID.into(),
            path: payload,
            files: BTreeMap::from([(
                "modinfo.lua".into(),
                integrity::FileDigest {
                    size: 3,
                    sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                        .into(),
                },
            )]),
        }],
    };
    (fixture, verified)
}

#[test]
fn verified_dst_fallback_publishes_installed_revision_and_repairs_same_size_corrupt_target() {
    let (fixture, verified) = verified_dst_fixture();
    let workshop = fixture.install.join("steamapps/workshop");
    let metadata = fs::read_to_string(workshop.join("appworkshop_322330.acf")).unwrap();
    let target = fixture.root.join("ugc");
    assert!(
        crate::deploy_dst_workshop_cache(&workshop, &target, &[ID.into()]).is_err(),
        "normal current-version publication remains strict"
    );
    crate::deploy_verified_dst_workshop_cache(&workshop, &target, &[ID.into()], &verified).unwrap();
    assert_eq!(
        fs::read_to_string(workshop.join("appworkshop_322330.acf")).unwrap(),
        metadata,
        "source's latest-known metadata is preserved"
    );
    let deployed = target.join("content/322330").join(ID);
    let mut checked = Vec::new();
    verified
        .verify_deployed_item_with_progress(ID, &deployed, &InstallCancellation::new(), &mut |p| {
            checked.push(p)
        })
        .unwrap();
    assert!(checked.iter().any(
        |p| p.stage == InstallVerificationStage::CheckingRecoveryData
            && (p.completed_bytes, p.completed_files) == (3, 1)
    ));
    let mut warm = Vec::new();
    assert!(
        crate::deploy_verified_dst_workshop_cache_with_progress(
            &workshop,
            &target,
            &[ID.into()],
            &verified,
            &InstallCancellation::new(),
            &mut |p| warm.push(p)
        )
        .unwrap()
        .unchanged
    );
    assert!(
        warm.iter()
            .all(|p| p.stage != InstallVerificationStage::DeployingWorkshopData)
    );
    for stage in [
        InstallVerificationStage::CheckingSourceData,
        InstallVerificationStage::CheckingRecoveryData,
    ] {
        assert!(
            warm.iter()
                .any(|p| p.stage == stage && (p.completed_bytes, p.completed_files) == (3, 1))
        );
    }
    fs::write(deployed.join("modinfo.lua"), b"xyz").unwrap();
    let repaired =
        crate::deploy_verified_dst_workshop_cache(&workshop, &target, &[ID.into()], &verified)
            .unwrap();
    assert!(
        !repaired.unchanged,
        "byte count alone cannot skip a corrupt deployment"
    );
    assert_eq!(fs::read(deployed.join("modinfo.lua")).unwrap(), b"abc");
}

#[test]
fn verified_dst_rejects_corrupt_or_cancelled_staging_before_replacing_live_data() {
    let (fixture, verified) = verified_dst_fixture();
    let workshop = fixture.install.join("steamapps/workshop");
    let target = fixture.root.join("ugc");
    crate::deploy_verified_dst_workshop_cache(&workshop, &target, &[ID.into()], &verified).unwrap();
    let deployed = target.join("content/322330").join(ID);
    fs::write(deployed.join("modinfo.lua"), b"xyz").unwrap();
    let target_manifest = target.join("appworkshop_322330.acf");
    let original_manifest = fs::read(&target_manifest).unwrap();
    let cancellation = InstallCancellation::new();
    let mut copied = false;
    let error = crate::deploy_verified_dst_workshop_cache_with_progress(
        &workshop,
        &target,
        &[ID.into()],
        &verified,
        &cancellation,
        &mut |p| {
            copied |= p.stage == InstallVerificationStage::DeployingWorkshopData
                && p.completed_files == 1;
            if copied
                && p.stage == InstallVerificationStage::CheckingRecoveryData
                && p.completed_bytes > 0
            {
                cancellation.cancel();
            }
        },
    )
    .expect_err("cancelling the staged hash must abort publication");
    assert!(
        matches!(error, crate::DstWorkshopCacheError::Io { source, .. } if source.kind() == io::ErrorKind::Interrupted)
    );
    assert_eq!(fs::read(deployed.join("modinfo.lua")).unwrap(), b"xyz");
    assert_eq!(fs::read(&target_manifest).unwrap(), original_manifest);
    let mut changed_staged = false;
    let error = crate::deploy_verified_dst_workshop_cache_with_progress(
        &workshop,
        &target,
        &[ID.into()],
        &verified,
        &InstallCancellation::new(),
        &mut |p| {
            if !changed_staged
                && p.stage == InstallVerificationStage::DeployingWorkshopData
                && p.completed_files == 1
            {
                let stage = fs::read_dir(&target)
                    .unwrap()
                    .map(|entry| entry.unwrap())
                    .find(|entry| {
                        entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with(".lgsm-dst-workshop-")
                    })
                    .unwrap();
                fs::write(
                    stage
                        .path()
                        .join("content/322330")
                        .join(ID)
                        .join("modinfo.lua"),
                    b"bad",
                )
                .unwrap();
                changed_staged = true;
            }
        },
    )
    .expect_err("staging must rehash the bytes it would publish");
    assert!(changed_staged);
    assert!(matches!(
        error,
        crate::DstWorkshopCacheError::IncompleteSource { .. }
    ));
    assert_eq!(fs::read(deployed.join("modinfo.lua")).unwrap(), b"xyz");
    assert_eq!(fs::read(&target_manifest).unwrap(), original_manifest);
    assert!(!fs::read_dir(&target).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".lgsm-dst-workshop-")
    }));
}
