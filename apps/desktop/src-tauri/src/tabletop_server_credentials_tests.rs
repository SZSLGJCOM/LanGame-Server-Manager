use super::*;

#[test]
fn tabletop_windows_addresses_are_unambiguous_and_instance_scoped() {
    let mut requested = Vec::new();
    let result = entries("game-001", |service, username, target| {
        assert_eq!(service, "LanGame.ServerManager.TabletopSimulator.game-001");
        requested.push((username.to_owned(), target.to_owned()));
        Ok(Some(username.to_owned()))
    })
    .unwrap();
    assert_eq!(result, ["TTS_SERVER_LOGIN_TOKEN", "TTS_SERVER_AUTH_TOKEN"]);
    assert_eq!(
        requested,
        [
            (
                "TTS_SERVER_LOGIN_TOKEN".into(),
                "TTS_SERVER_LOGIN_TOKEN.LanGame.ServerManager.TabletopSimulator.game-001".into()
            ),
            (
                "TTS_SERVER_AUTH_TOKEN".into(),
                "TTS_SERVER_AUTH_TOKEN.LanGame.ServerManager.TabletopSimulator.game-001".into()
            ),
        ]
    );
    let missing = entries::<()>("game-002", |_, _, _| Ok(None)).unwrap_err();
    let fields: serde_json::Value = serde_json::from_str(&missing).unwrap();
    assert_eq!(fields["code"], "tabletop_host_credentials_required");
    assert_eq!(
        fields["login_target"],
        "TTS_SERVER_LOGIN_TOKEN.LanGame.ServerManager.TabletopSimulator.game-002"
    );
    assert_eq!(
        fields["auth_target"],
        "TTS_SERVER_AUTH_TOKEN.LanGame.ServerManager.TabletopSimulator.game-002"
    );
    assert!(!missing.contains("game-001"));
    assert!(
        missing.contains("TTS_SERVER_LOGIN_TOKEN.LanGame.ServerManager.TabletopSimulator.game-002")
    );
    assert!(
        missing.contains("TTS_SERVER_AUTH_TOKEN.LanGame.ServerManager.TabletopSimulator.game-002")
    );
    assert!(missing.contains("286160") && missing.contains("tts.exe server token"));
    for id in ["", "game.001", "game/001", "GAME-001", "game\n001"] {
        assert!(entries::<()>(id, |_, _, _| panic!("invalid credential request")).is_err());
    }
}

#[test]
fn tabletop_partial_host_configuration_only_requests_the_missing_entry() {
    for (present, missing) in [
        (TabletopLaunch::LOGIN, TabletopLaunch::AUTH),
        (TabletopLaunch::AUTH, TabletopLaunch::LOGIN),
    ] {
        let error = entries("game-003", |_, username, _| {
            Ok((username == present).then_some("mock-credential"))
        })
        .unwrap_err();
        assert!(error.contains(missing));
        let fields: serde_json::Value = serde_json::from_str(&error).unwrap();
        assert_eq!(
            fields["login_target"].is_null(),
            present == TabletopLaunch::LOGIN
        );
        assert_eq!(
            fields["auth_target"].is_null(),
            present == TabletopLaunch::AUTH
        );
        assert!(!error.contains(present));
        assert!(!error.contains("mock-credential"));
    }
}

#[test]
fn tabletop_unverified_or_replaced_server_is_not_eligible_for_credentials() {
    let root = crate::commands::tests::temp_test_dir("tts-baseline");
    let mut module = app_modules::discover_module(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../modules"),
        TabletopLaunch::MODULE_ID,
    )
    .unwrap()
    .unwrap();
    let image = root.join("Tabletop Simulator.exe");
    let marker = root.join("DEDICATED-SERVER-QUICK-START.txt");
    fs::write(&image, b"synthetic original, never run").unwrap();
    fs::write(&marker, b"fixture dedicated package").unwrap();
    assert!(verify_install(&root, module.clone()).is_err());
    app_storage::record_library_program_baseline(&root, &module, true, None).unwrap();
    verify_install(&root, module.clone()).unwrap();
    fs::remove_file(&marker).unwrap();
    assert!(verify_install(&root, module.clone()).is_err());
    fs::write(&marker, b"altered marker").unwrap();
    assert!(verify_install(&root, module.clone()).is_err());
    fs::write(&marker, b"fixture dedicated package").unwrap();
    fs::write(&image, b"altered executable").unwrap();
    assert!(verify_install(&root, module.clone()).is_err());
    fs::write(&image, b"synthetic original, never run").unwrap();
    verify_install(&root, module.clone()).unwrap();
    module.summary.steam_app_id = Some(286160);
    assert!(verify_install(&root, module).is_err());
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(&root).unwrap();
}
