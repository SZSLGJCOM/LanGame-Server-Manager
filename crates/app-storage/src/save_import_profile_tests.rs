#![cfg(test)]

use super::*;

#[test]
fn save_import_necesse_keeps_native_zip_and_requires_selected_world() {
    let mut fixture = Fixture::new();
    fs::remove_dir_all(&fixture.source).unwrap();
    fs::create_dir(&fixture.source).unwrap();
    fixture.context.record.summary.module_id = "necesse".into();
    fixture.context.settings =
        serde_json::from_value(json!({"world_name":"Colony","zip_saves":true})).unwrap();
    let native = b"PK\x03\x04synthetic native world container";
    fs::write(fixture.source.join("Colony.zip"), native).unwrap();
    let checked = fixture.preview();
    fixture.import(&checked.fingerprint).unwrap();
    assert_eq!(
        fs::read(fixture.context.target.join("Colony.zip")).unwrap(),
        native
    );
    assert_eq!(fs::read(fixture.source.join("Colony.zip")).unwrap(), native);
    fixture
        .context
        .settings
        .insert("world_name".into(), json!("Different"));
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fixture
        .context
        .settings
        .insert("world_name".into(), json!("Colony"));
    fs::write(fixture.source.join("Colony.zip"), b"not a native ZIP").unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
}

#[test]
fn save_import_necesse_directory_keeps_world_settings_but_refuses_server_configuration() {
    let mut fixture = Fixture::new();
    fs::remove_dir_all(&fixture.source).unwrap();
    fs::create_dir_all(fixture.source.join("Colony/levels")).unwrap();
    fixture.context.record.summary.module_id = "necesse".into();
    fixture.context.settings =
        serde_json::from_value(json!({"world_name":"Colony","zip_saves":false})).unwrap();
    for (path, bytes) in [
        ("Colony/world.dat", "world"),
        ("Colony/worldSettings.cfg", "native world rules"),
        ("Colony/levels/island.dat", "island"),
    ] {
        fs::write(fixture.source.join(path), bytes).unwrap();
    }
    fixture.import(&fixture.preview().fingerprint).unwrap();
    assert_eq!(
        fs::read(fixture.context.target.join("Colony/worldSettings.cfg")).unwrap(),
        b"native world rules"
    );
    fs::write(
        fixture.source.join("server.cfg"),
        b"unrelated server configuration",
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fs::remove_file(fixture.source.join("server.cfg")).unwrap();
    fs::remove_file(fixture.source.join("Colony/world.dat")).unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
}

#[test]
fn save_import_barotrauma_keeps_campaign_character_pair_and_matching_backup_pair() {
    let mut fixture = Fixture::new();
    fs::remove_dir_all(&fixture.source).unwrap();
    fs::create_dir(&fixture.source).unwrap();
    fixture.context.record.summary.module_id = "barotrauma".into();
    for prefix in ["Campaign", ".Campaign"] {
        let suffix = if prefix.starts_with('.') { ".bk0" } else { "" };
        fs::write(
            fixture.source.join(format!("{prefix}.save{suffix}")),
            b"\x1f\x8b\x08synthetic campaign container",
        )
        .unwrap();
        fs::write(
            fixture
                .source
                .join(format!("{prefix}_CharacterData.xml{suffix}")),
            b"<?xml version=\"1.0\"?><CharacterData />",
        )
        .unwrap();
    }
    let expected = io::inventory(&fixture.source, None).unwrap();
    let checked = fixture.preview();
    assert!(
        checked
            .warnings
            .iter()
            .any(|warning| warning.contains("campaign"))
    );
    fixture.import(&checked.fingerprint).unwrap();
    assert_eq!(
        io::inventory(&fixture.context.target, None).unwrap(),
        expected
    );
    assert_eq!(io::inventory(&fixture.source, None).unwrap(), expected);
}

#[test]
fn save_import_barotrauma_refuses_missing_characters_and_unrelated_xml() {
    let mut fixture = Fixture::new();
    fs::remove_dir_all(&fixture.source).unwrap();
    fs::create_dir(&fixture.source).unwrap();
    fixture.context.record.summary.module_id = "barotrauma".into();
    fs::write(
        fixture.source.join("Campaign.save"),
        b"\x1f\x8b\x08synthetic campaign container",
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fs::write(
        fixture.source.join("Campaign_CharacterData.xml"),
        b"<ServerSettings />",
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fs::write(
        fixture.source.join("Campaign_CharacterData.xml"),
        b"<CharacterData />",
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_ok());
    fs::write(
        fixture.source.join("serversettings.xml"),
        b"<ServerSettings />",
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
}

fn prepared_native_save(module: &str, settings: Value) -> Fixture {
    let mut fixture = Fixture::new();
    fs::remove_dir_all(&fixture.source).unwrap();
    fs::create_dir(&fixture.source).unwrap();
    fixture.context.record.summary.module_id = module.into();
    fixture.context.settings = serde_json::from_value(settings).unwrap();
    fixture
}

#[test]
fn save_import_bellwright_requires_the_selected_autosave_and_keeps_backups() {
    let fixture = prepared_native_save("bellwright", json!({"world_save_name":"Village"}));
    fs::write(fixture.source.join("Village_auto.sav_backup0"), b"old").unwrap();
    fs::write(fixture.source.join("Different_auto.sav"), b"wrong world").unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fs::write(fixture.source.join("Village_auto.sav"), b"current").unwrap();
    fixture.import(&fixture.preview().fingerprint).unwrap();
    assert_eq!(
        fs::read(fixture.context.target.join("Village_auto.sav_backup0")).unwrap(),
        b"old"
    );
}

#[test]
fn save_import_icarus_preserves_prospect_identity_and_original_bytes() {
    let mut fixture = prepared_native_save(
        "icarus",
        json!({"load_prospect":"Olympus","resume_prospect":true}),
    );
    let path = fixture.source.join("Olympus.json");
    fs::write(
        &path,
        br#"{"ProspectInfo":{"ProspectID":"Renamed"},"ProspectBlob":{}}"#,
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    let data = br#"{"ProspectInfo":{"ProspectID":"Olympus"}, "ProspectBlob":{"Data":"test"}}"#;
    fs::write(&path, data).unwrap();
    let checked = fixture.preview();
    let warns_about_resume = |preview: &InstanceSaveImportPreview| {
        preview
            .warnings
            .iter()
            .any(|line| line.contains("ResumeProspect"))
    };
    assert!(!warns_about_resume(&checked));
    fixture.import(&checked.fingerprint).unwrap();
    assert_eq!(
        fs::read(fixture.context.target.join("Olympus.json")).unwrap(),
        data
    );
    fixture
        .context
        .settings
        .insert("load_prospect".into(), json!("Other"));
    let error = preview(&fixture.context, &fixture.source).unwrap_err();
    for message in [
        error.to_string(),
        profiles::support(&fixture.context).source_hint,
    ] {
        assert!(message.contains("clear LoadProspect and disable ResumeProspect"));
    }
    fixture
        .context
        .settings
        .insert("load_prospect".into(), json!(""));
    assert!(warns_about_resume(&fixture.preview()));
    fixture
        .context
        .settings
        .insert("resume_prospect".into(), json!(false));
    assert!(!warns_about_resume(&fixture.preview()));
}

#[test]
fn save_import_armareforger_checks_scenario_world_state_and_owner_token() {
    let mut fixture = prepared_native_save(
        "armareforger",
        json!({"scenario_id":"{ECC61978EDCC2B5A}Missions/23_Campaign.conf","load_session_save":true}),
    );
    let point = "ECC61978EDCC2B5A-23-Campaign/playthrough000/savepoint003";
    let dir = fixture.source.join(point);
    fs::create_dir_all(dir.join("WorldState")).unwrap();
    fs::write(
        dir.join("meta-info.json"),
        br#"{"m_sMissionResource":"{ECC61978EDCC2B5A}Missions/23_Campaign.conf"}"#,
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fs::write(dir.join("WorldState/world.blob"), b"state").unwrap();
    let checked = fixture.preview();
    fixture
        .context
        .settings
        .insert("load_session_save".into(), json!(false));
    let before = io::inventory(&fixture.context.target, None).unwrap();
    for error in [
        preview(&fixture.context, &fixture.source).unwrap_err(),
        fixture.import(&checked.fingerprint).unwrap_err(),
    ] {
        assert!(error.to_string().contains("load_session_save"));
    }
    assert_eq!(
        io::inventory(&fixture.context.target, None).unwrap(),
        before
    );
    fixture
        .context
        .settings
        .insert("load_session_save".into(), json!(true));
    fixture.import(&fixture.preview().fingerprint).unwrap();
    assert_eq!(
        fs::read(
            fixture
                .context
                .target
                .join(point)
                .join("WorldState/world.blob")
        )
        .unwrap(),
        b"state"
    );
    fs::write(fixture.source.join("ownerToken.bin"), b"unrelated").unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fs::remove_file(fixture.source.join("ownerToken.bin")).unwrap();
    fs::write(
        dir.join("meta-info.json"),
        br#"{"m_sMissionResource":"other"}"#,
    )
    .unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
}

#[test]
fn save_import_starrupture_preserves_checkpoint_order_and_rejects_a_changed_choice() {
    let fixture = prepared_native_save(
        "starrupture",
        json!({"session_name":"Base","save_game_name":""}),
    );
    let dir = fixture.source.join("Base");
    fs::create_dir(&dir).unwrap();
    let checkpoint = |name: &str, time: u64| {
        let file = fs::OpenOptions::new()
            .write(true)
            .open(dir.join(name))
            .unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(time))
            .unwrap();
    };
    fs::write(dir.join("A.sav"), b"first").unwrap();
    assert!(preview(&fixture.context, &fixture.source).is_err());
    fs::write(dir.join("A.met"), b"metadata").unwrap();
    fs::write(dir.join("B.sav"), b"second").unwrap();
    fs::write(dir.join("B.met"), b"metadata").unwrap();
    checkpoint("A.sav", 1_700_000_001);
    checkpoint("B.sav", 1_700_000_002);
    let preview = fixture.preview();
    checkpoint("A.sav", 1_700_000_003);
    assert!(fixture.import(&preview.fingerprint).is_err());
    fixture.import(&fixture.preview().fingerprint).unwrap();
    assert_eq!(
        profiles::star_checkpoint(&fixture.context, &fixture.context.target).unwrap(),
        Path::new("Base/A.sav")
    );
}

async fn import_destination(
    root: &Path,
    module: &str,
) -> (StoragePaths, crate::CreateInstanceResult) {
    let (paths, descriptor) = module_database(root, module).await;
    let install = paths
        .games_root
        .join(&descriptor.install.as_ref().unwrap().shared_game_dir);
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("package.fixture"), b"program").unwrap();
    crate::sync_game_installs(
        &paths,
        &[crate::GameInstallSyncRecord {
            module_id: descriptor.summary.id.clone(),
            install_root: install.to_string_lossy().into_owned(),
            install_state: app_core::InstallState::Installed,
            current_version: Some("fixture".into()),
            mark_verified: true,
        }],
    )
    .await
    .unwrap();
    let created = crate::create_instance_with_options(
        &paths,
        &descriptor,
        app_core::CreateInstanceInput {
            name: "First import".into(),
            module_id: descriptor.summary.id.clone(),
        },
        Default::default(),
    )
    .await
    .unwrap();
    (paths, created)
}

async fn set_import_selector(
    paths: &StoragePaths,
    instance: &app_core::InstanceDetails,
    key: &str,
    value: &str,
) {
    let mut settings: Value = serde_json::from_str(&instance.settings_json).unwrap();
    settings[key] = json!(value);
    crate::update_instance(
        paths,
        app_core::UpdateInstanceInput {
            id: instance.summary.id.clone(),
            bind_ip: instance.summary.bind_ip.clone(),
            auto_backup_on_stop: instance.auto_backup_on_stop,
            backup_retention_count: instance.backup_retention_count,
            settings_json: settings.to_string(),
            ports: instance.ports.clone(),
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn save_import_guide_only_servers_leave_shared_user_data_outside_the_instance() {
    for module in ["left4dead2", "tabletopsimulator", "squad"] {
        let fixture = Fixture::new();
        let (paths, created) = import_destination(&fixture.root, module).await;
        let id = &created.provisioning.summary.id;
        let support = read_instance_save_import_support(&paths, id).await.unwrap();
        assert!(!support.supported, "{module}");
        assert_eq!(support.mode, "guide");
        let listing = crate::list_instance_save_files(&paths, id, None)
            .await
            .unwrap();
        assert!(Path::new(&listing.root_path).starts_with(&paths.instances_root));
        assert_eq!(listing.slot_model, "fallback");
        let error = preview_instance_save_import(&paths, id, &fixture.source)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Native directory import is not available")
        );
    }
}

#[tokio::test]
async fn save_import_theisle_keeps_player_backups_separate_from_configuration_and_logs() {
    let fixture = prepared_native_save("theisle", json!({}));
    fs::write(
        fixture.source.join("TheIslePersistence.db"),
        b"opaque player data",
    )
    .unwrap();
    fs::write(
        fixture.source.join("TheIslePersistence.counter"),
        b"counter",
    )
    .unwrap();
    fs::write(fixture.source.join("PlayerBans.json"), b"foreign bans").unwrap();
    let original = io::inventory(&fixture.source, None).unwrap();
    theisle_roundtrip(&fixture, &fixture.source).await;
    assert_eq!(io::inventory(&fixture.source, None).unwrap(), original);
}

#[tokio::test]
#[ignore = "requires a stopped, disposable Evrima server's isolated PlayerData directory"]
async fn native_theisle_player_import_roundtrip() {
    let source = PathBuf::from(std::env::var_os("LANGAME_THEISLE_PLAYER_DATA").unwrap());
    assert!(source.is_absolute() && source.is_dir());
    let fixture = prepared_native_save("theisle", json!({}));
    theisle_roundtrip(&fixture, &source).await;
}

async fn assert_theisle_backup_stops_at_active_run(paths: &StoragePaths, id: &str) {
    // A stale stopped summary cannot authorize copying an active database.
    let pool = connect_pool(paths).await.unwrap();
    let run =
        sqlx::query("INSERT INTO instance_runs(instance_id,status,pid) VALUES(?1,'running',123)")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    pool.close().await;
    for result in [
        crate::create_instance_backup(paths, id).await,
        crate::create_instance_auto_stop_backup(paths, id).await,
    ] {
        assert!(result.unwrap_err().to_string().contains("Stop the server"));
    }
    assert!(
        crate::list_instance_backups(paths, id)
            .await
            .unwrap()
            .is_empty()
    );
    crate::mark_instance_process_stopped(paths, id, run.last_insert_rowid(), Some(0), false)
        .await
        .unwrap();
}

async fn theisle_roundtrip(fixture: &Fixture, source: &Path) {
    let (paths, created) = import_destination(&fixture.root, "theisle").await;
    let id = &created.provisioning.summary.id;
    let instance = crate::read_instance_details(&paths, id).await.unwrap();
    let root = Path::new(&instance.saves_path);
    assert!(root.starts_with(&paths.instances_root) && root.ends_with("data/Saved/PlayerData"));
    let saved = root.parent().unwrap();
    for name in ["Config/WindowsServer/HostOnly.ini", "Logs/host.log"] {
        let path = saved.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"not player data").unwrap();
    }
    fs::create_dir_all(root).unwrap();
    fs::write(root.join("TheIslePersistence.db"), b"previous").unwrap();
    fs::write(root.join("TheIslePersistence.counter"), b"previous counter").unwrap();
    fs::write(root.join("TheIslePersistence.db-wal"), b"previous journal").unwrap();
    fs::write(root.join("TheIslePersistence.db-shm"), b"previous index").unwrap();
    fs::write(root.join("PlayerBans.json"), b"local bans").unwrap();
    let previous = io::inventory(root, None).unwrap();
    assert_theisle_backup_stops_at_active_run(&paths, id).await;
    assert_eq!(io::inventory(root, None).unwrap(), previous);
    let original = source_inventory(&fixture.context, source).unwrap();
    let support = read_instance_save_import_support(&paths, id).await.unwrap();
    assert!(support.supported && support.source_hint.contains("PlayerData"));
    let checked = preview_instance_save_import(&paths, id, source)
        .await
        .unwrap();
    assert_eq!(checked.file_count, 2);
    assert_eq!(Path::new(&checked.target_path), root);
    let imported = import_instance_save(&paths, id, source, &checked.fingerprint)
        .await
        .unwrap();
    assert_eq!(imported.copied_file_count, 2);
    assert_eq!(source_inventory(&fixture.context, root).unwrap(), original);
    assert_eq!(
        fs::read(root.join("PlayerBans.json")).unwrap(),
        b"local bans"
    );
    assert!(!root.join("TheIslePersistence.db-wal").exists());
    assert!(!root.join("TheIslePersistence.db-shm").exists());
    let listing = crate::list_instance_save_files(&paths, id, None)
        .await
        .unwrap();
    assert_eq!(listing.slot_model, "fallback");
    assert_eq!(listing.entries.len(), 3);
    let backups = crate::list_instance_backups(&paths, id).await.unwrap();
    assert_eq!(backups[0].backup_path, imported.safeguard_backup_path);
    assert_eq!(
        io::inventory(&Path::new(&backups[0].backup_path).join("saves"), None).unwrap(),
        previous
    );
    fs::write(root.join("PlayerBans.json"), b"changed after import").unwrap();
    let restore = crate::prepare_instance_backup_restore(&paths, id, &backups[0].backup_id)
        .await
        .unwrap();
    crate::restore_prepared_instance_backup(&paths, id, restore)
        .await
        .unwrap();
    assert_eq!(io::inventory(root, None).unwrap(), previous);
    let verify = |backup: InstanceBackupResult| {
        assert_eq!(
            io::inventory(&Path::new(&backup.backup_path).join("saves"), None).unwrap(),
            previous
        );
    };
    verify(crate::create_instance_backup(&paths, id).await.unwrap());
    verify(
        crate::create_instance_auto_stop_backup(&paths, id)
            .await
            .unwrap(),
    );
    assert_eq!(
        source_inventory(&fixture.context, source).unwrap(),
        original
    );
    for name in ["Config/WindowsServer/HostOnly.ini", "Logs/host.log"] {
        assert_eq!(fs::read(saved.join(name)).unwrap(), b"not player data");
    }
}

#[tokio::test]
#[ignore = "requires one complete world or a single Sandbox page from a stopped, disposable server"]
async fn native_world_import_roundtrip() {
    let module = std::env::var("LANGAME_NATIVE_MODULE_ID").unwrap();
    let source = PathBuf::from(std::env::var_os("LANGAME_NATIVE_IMPORT_WORLD").unwrap());
    assert!(matches!(
        module.as_str(),
        "minecraftbedrock" | "spaceengineers" | "garrysmod"
    ));
    assert!(source.is_absolute() && source.is_dir());
    let fixture = Fixture::new();
    let (paths, created) = import_destination(&fixture.root, &module).await;
    let id = &created.provisioning.summary.id;
    let instance = crate::read_instance_details(&paths, id).await.unwrap();
    let settings: Value = serde_json::from_str(&instance.settings_json).unwrap();
    let original = io::inventory(&source, None).unwrap();
    let (selected, folder) = if module == "garrysmod" {
        // Supply a directory containing only the page for the default map.
        assert_eq!(original.entries.len(), 1);
        let file = original.entries.keys().next().unwrap();
        let name = file.file_stem().unwrap().to_str().unwrap();
        let prefix = format!("{}_", settings["map"].as_str().unwrap());
        let page = name.strip_prefix(&prefix).unwrap();
        set_import_selector(&paths, &instance, "sbox_persist", page).await;
        (name, "persist")
    } else {
        let key = if module == "spaceengineers" {
            "world_name"
        } else {
            "level_name"
        };
        let name = settings[key].as_str().unwrap();
        assert!(app_core::is_windows_save_name(name));
        (name, name)
    };
    let root = Path::new(&instance.saves_path);
    assert!(root.starts_with(&fixture.root));
    let sibling = root.join("Unselected");
    fs::create_dir_all(&sibling).unwrap();
    fs::write(sibling.join("keep"), b"other world").unwrap();
    let previous = io::inventory(root, None).unwrap();
    assert!(
        read_instance_save_import_support(&paths, id)
            .await
            .unwrap()
            .supported
    );
    let checked = preview_instance_save_import(&paths, id, &source)
        .await
        .unwrap();
    let imported = import_instance_save(&paths, id, &source, &checked.fingerprint)
        .await
        .unwrap();
    assert_eq!(imported.copied_file_count, original.files);
    assert_eq!(io::inventory(&root.join(folder), None).unwrap(), original);
    assert_eq!(fs::read(sibling.join("keep")).unwrap(), b"other world");
    let listing = crate::list_instance_save_files(&paths, id, None)
        .await
        .unwrap();
    assert!(
        listing
            .slots
            .iter()
            .any(|s| s.current && s.name == selected)
    );
    let backups = crate::list_instance_backups(&paths, id).await.unwrap();
    assert_eq!(backups[0].backup_path, imported.safeguard_backup_path);
    crate::restore_instance_backup(&paths, id, &backups[0].backup_id)
        .await
        .unwrap();
    assert_eq!(io::inventory(root, None).unwrap(), previous);
    assert_eq!(io::inventory(&source, None).unwrap(), original);
    println!(
        "Verified {module} world import and restore ({} files, {} bytes)",
        original.files, original.bytes
    );
}

#[tokio::test]
async fn save_import_starrupture_accepts_a_pending_pin_but_requires_the_pair_at_startup() {
    let fixture = prepared_native_save("starrupture", json!({}));
    let (paths, created) = import_destination(&fixture.root, "starrupture").await;
    let id = &created.provisioning.summary.id;
    let instance = crate::read_instance_details(&paths, id).await.unwrap();
    let source = &fixture.source;
    let session = source.join("LanGame");
    fs::create_dir(&session).unwrap();
    for file in ["A.sav", "A.met", "B.sav", "B.met"] {
        let path = session.join(file);
        fs::write(&path, file).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
            .unwrap();
    }
    assert!(matches!(
        preview_instance_save_import(&paths, id, source).await,
        Err(StorageError::InvalidModuleSetting { field, message, .. })
            if field == "save_game_name" && message.contains("identical")
    ));

    set_import_selector(&paths, &instance, "save_game_name", "A.sav").await;
    let target = Path::new(&instance.saves_path).join("LanGame");
    let start = || crate::materialize_instance_configuration_for_start(&paths, id);
    let missing_pair = |error: StorageError| {
        assert!(matches!(
            error, StorageError::InvalidModuleSetting { field, message, .. }
                if field == "save_game_name" && message.contains(".sav and .met")
        ));
    };
    missing_pair(start().await.unwrap_err());
    assert!(!target.exists());
    fs::remove_file(session.join("A.met")).unwrap();
    missing_pair(
        preview_instance_save_import(&paths, id, source)
            .await
            .unwrap_err(),
    );
    fs::write(session.join("A.met"), b"metadata").unwrap();
    let checked = preview_instance_save_import(&paths, id, source)
        .await
        .unwrap();
    import_instance_save(&paths, id, source, &checked.fingerprint)
        .await
        .unwrap();
    start().await.unwrap();
    let config: Value = serde_json::from_slice(
        &fs::read(created.effective_install_root.join("DSSettings.txt")).unwrap(),
    )
    .unwrap();
    assert_eq!(config["StartNewGame"], "false");
    assert_eq!(config["LoadSavedGame"], "true");
    assert_eq!(config["SaveGameName"], "A.sav");

    // Only the live listing identifies the selected StarRupture session.
    let live = crate::list_instance_save_files(&paths, id, None)
        .await
        .unwrap();
    assert!(
        live.slots
            .iter()
            .any(|slot| slot.name == "LanGame" && slot.current)
    );
    let backup = crate::create_instance_backup(&paths, id).await.unwrap();
    let listing = crate::list_instance_save_files(&paths, id, Some(&backup.backup_id))
        .await
        .unwrap();
    assert_eq!(listing.slot_model, "fallback");
    assert!(
        listing
            .slots
            .iter()
            .all(|slot| !slot.current && slot.kind != "native")
    );
    assert!(
        listing
            .entries
            .iter()
            .any(|entry| entry.relative_path == "saves/LanGame/A.sav")
    );

    // The other complete pair must not become a fallback if the pin breaks.
    fs::remove_file(target.join("A.met")).unwrap();
    missing_pair(start().await.unwrap_err());
    assert_eq!(fs::read(target.join("B.sav")).unwrap(), b"B.sav");
}
