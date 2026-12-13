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

#[tokio::test]
async fn save_import_starrupture_accepts_a_pending_pin_but_requires_the_pair_at_startup() {
    let fixture = prepared_native_save("starrupture", json!({}));
    let (paths, descriptor) = module_database(&fixture.root, "starrupture").await;
    let install = paths.games_root.join("starrupture");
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

    let mut settings: Value = serde_json::from_str(&instance.settings_json).unwrap();
    settings["save_game_name"] = json!("A.sav");
    crate::update_instance(
        &paths,
        app_core::UpdateInstanceInput {
            id: id.clone(),
            bind_ip: instance.summary.bind_ip,
            auto_backup_on_stop: instance.auto_backup_on_stop,
            backup_retention_count: instance.backup_retention_count,
            settings_json: settings.to_string(),
            ports: instance.ports,
        },
    )
    .await
    .unwrap();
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

    // The other complete pair must not become a fallback if the pin breaks.
    fs::remove_file(target.join("A.met")).unwrap();
    missing_pair(start().await.unwrap_err());
    assert_eq!(fs::read(target.join("B.sav")).unwrap(), b"B.sav");
}
