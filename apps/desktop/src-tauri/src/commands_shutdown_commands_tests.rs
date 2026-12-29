#![cfg(test)]

use super::*;

#[test]
fn vrising_immediate_stop_uses_native_console_exit_without_rcon_dependency() {
    let module_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../modules");
    let descriptor = app_modules::discover_modules(&module_root)
        .unwrap()
        .into_iter()
        .find(|module| module.summary.id == "vrising")
        .unwrap();
    let shutdown = descriptor.runtime.shutdown.unwrap();
    assert_eq!(shutdown.grace_period_ms, 15000);
    assert_eq!(shutdown.commands.len(), 1);
    let stop = &shutdown.commands[0];
    assert_eq!(stop.transport, "console_ctrl_c");
    assert!(stop.fallback_transport.is_none());
    assert!(stop.port_name.is_none());
    assert!(stop.password_setting_key.is_none());
    assert!(stop.enabled_setting_key.is_none());
}

fn unreal_console_details(module_id: &str) -> InstanceDetails {
    serde_json::from_value(json!({
        "summary": {
            "id": "untracked-unreal-fixture", "name": "Untracked Unreal fixture", "module_id": module_id,
            "status": app_core::InstanceStatus::Running, "bind_ip": "127.0.0.1", "port_count": 0, "autostart": false
        },
        "config_file_path": "", "saves_path": "", "auto_backup_on_stop": false,
        "backup_retention_count": 1, "settings_json": "{}", "ports": [], "active_run": null
    }))
    .unwrap()
}

#[test]
fn soulmask_shutdown_requires_native_save_exit_without_fallback() {
    let module_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../modules");
    let descriptor = app_modules::discover_modules(&module_root)
        .unwrap()
        .into_iter()
        .find(|module| module.summary.id == "soulmask")
        .unwrap();
    let shutdown = descriptor.runtime.shutdown.unwrap();
    let details = unreal_console_details("soulmask");
    assert_eq!(shutdown.grace_period_ms, 90000);
    assert_eq!(shutdown.commands.len(), 1);
    assert_eq!(shutdown.commands[0].transport, "soulmask_echo_shutdown");
    assert_eq!(shutdown.commands[0].command, "SaveAndExit 1");
    assert_eq!(shutdown.commands[0].port_name.as_deref(), Some("echo"));
    assert!(crate::live_players::soulmask::validate_shutdown_spec(&details, &shutdown).is_ok());
    for altered in 0..6 {
        let mut invalid = shutdown.clone();
        match altered {
            0 => invalid.commands[0].fallback_transport = Some("console_ctrl_c".into()),
            1 => invalid.commands[0].command = "SaveWorld 1".into(),
            2 => invalid.commands[0].port_name = Some("rcon".into()),
            3 => invalid.commands[0].password_setting_key = Some("rcon_password".into()),
            4 => invalid.commands[0].enabled_setting_key = Some("rcon_enabled".into()),
            _ => invalid.commands.push(invalid.commands[0].clone()),
        }
        assert!(crate::live_players::soulmask::validate_shutdown_spec(&details, &invalid).is_err());
    }
}

#[test]
fn soulmask_help_and_tree_exit_share_one_shutdown_allowance() {
    assert_eq!(
        shutdown_observation_budget("soulmask", 90000, 90000, Duration::from_secs(60)),
        Duration::from_secs(30)
    );
    assert_eq!(
        shutdown_observation_budget("soulmask", 90000, 90000, Duration::from_secs(95)),
        Duration::ZERO
    );
    assert_eq!(
        shutdown_observation_budget("returntomoria", 25000, 15000, Duration::from_secs(12)),
        Duration::from_secs(25)
    );
}

#[tokio::test]
async fn soulmask_shutdown_is_unavailable_through_ordinary_runtime_transport() {
    for (module, command) in [
        ("returntomoria", "SaveAndExit 1"),
        ("soulmask", "SaveAndExit 1"),
        ("soulmask", "SaveWorld 1"),
        ("soulmask", "SaveAndExit 0"),
        ("soulmask", "SaveAndExit 1\nCTRL_C"),
    ] {
        let error = dispatch_instance_runtime_transport(
            &DesktopState::default(),
            &unreal_console_details(module),
            &RuntimeTransportRequest {
                command,
                transport: "soulmask_echo_shutdown",
                process_key: None,
                port_name: None,
                password_setting_key: None,
                enabled_setting_key: None,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(
            error,
            "unsupported runtime command transport `soulmask_echo_shutdown`"
        );
    }
}

#[tokio::test]
async fn unreal_console_supported_modules_reach_runtime_ownership_validation() {
    for module_id in ["windrose", "runescapedragonwilds", "starrupture", "theisle"] {
        let details = unreal_console_details(module_id);
        let error = dispatch_instance_runtime_transport(
            &DesktopState::default(),
            &details,
            &RuntimeTransportRequest {
                command: "quit",
                transport: "unreal_console",
                process_key: None,
                port_name: None,
                password_setting_key: None,
                enabled_setting_key: None,
            },
        )
        .await
        .expect_err("a declared transport must still require an owned running instance");
        assert_eq!(
            error, "tracked instance `untracked-unreal-fixture` is not running",
            "{module_id} must pass the module gate and fail runtime ownership"
        );
    }
}

#[tokio::test]
async fn unreal_console_rejects_every_other_catalog_module_before_runtime_dispatch() {
    let module_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../modules");
    let modules =
        app_modules::discover_modules(&module_root).expect("discover current module catalog");
    let mut rejected = 0;
    for module in modules {
        let module_id = module.summary.id;
        if matches!(
            module_id.as_str(),
            "windrose" | "runescapedragonwilds" | "starrupture" | "theisle"
        ) {
            continue;
        }
        let details = unreal_console_details(&module_id);
        let error = dispatch_instance_runtime_transport(
            &DesktopState::default(),
            &details,
            &RuntimeTransportRequest {
                command: "quit",
                transport: "unreal_console",
                process_key: None,
                port_name: None,
                password_setting_key: None,
                enabled_setting_key: None,
            },
        )
        .await
        .expect_err("undeclared native console transports must fail at the module gate");
        assert_eq!(
            error, "Unreal GUI console is not declared for this module",
            "{module_id} must never reach the runtime console dispatcher"
        );
        rejected += 1;
    }
    assert_eq!(rejected, 38);
}

#[tokio::test]
async fn shutdown_only_unreal_consoles_reject_other_commands() {
    for (module_id, title) in [("starrupture", "StarRupture"), ("theisle", "The Isle")] {
        for command in ["save", "quit\nplayers", "quit; players", "quit "] {
            let error = dispatch_instance_runtime_transport(
                &DesktopState::default(),
                &unreal_console_details(module_id),
                &RuntimeTransportRequest {
                    command,
                    transport: "unreal_console",
                    process_key: None,
                    port_name: None,
                    password_setting_key: None,
                    enabled_setting_key: None,
                },
            )
            .await
            .expect_err("unverified console commands must fail before dispatch");
            assert_eq!(
                error,
                format!("{title} console transport only accepts quit")
            );
        }
    }
}

#[tokio::test]
async fn moria_console_exit_requires_runtime_ownership_and_preserves_shutdown_budget() {
    let details = unreal_console_details("returntomoria");
    let error = dispatch_instance_runtime_transport(
        &DesktopState::default(),
        &details,
        &RuntimeTransportRequest {
            command: "exit",
            transport: "moria_console",
            process_key: None,
            port_name: None,
            password_setting_key: None,
            enabled_setting_key: None,
        },
    )
    .await
    .expect_err("Moria exit still requires the tracked launch owner");
    assert_eq!(
        error,
        "tracked instance `untracked-unreal-fixture` is not running"
    );
    let module_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../modules");
    let descriptor = app_modules::discover_modules(&module_root)
        .unwrap()
        .into_iter()
        .find(|module| module.summary.id == "returntomoria")
        .unwrap();
    let shutdown = descriptor.runtime.shutdown.unwrap();
    assert_eq!(shutdown.grace_period_ms, 15000);
    assert_eq!(shutdown.commands.len(), 1);
    assert_eq!(shutdown.commands[0].transport, "moria_console");
    assert_eq!(shutdown.commands[0].command, "exit");
    assert_eq!(shutdown.commands[0].wait_after_ms, 12000);
    assert!(shutdown.commands[0].fallback_transport.is_none());
}

#[tokio::test]
async fn moria_console_rejects_other_modules_and_every_other_command() {
    let module_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../modules");
    for descriptor in app_modules::discover_modules(&module_root).unwrap() {
        let module_id = descriptor.summary.id;
        if module_id == "returntomoria" {
            continue;
        }
        let error = dispatch_instance_runtime_transport(
            &DesktopState::default(),
            &unreal_console_details(&module_id),
            &RuntimeTransportRequest {
                command: "exit",
                transport: "moria_console",
                process_key: None,
                port_name: None,
                password_setting_key: None,
                enabled_setting_key: None,
            },
        )
        .await
        .expect_err("Moria exit cannot control another module");
        assert_eq!(error, "Moria console exit is not declared for this module");
    }
    for command in [
        "",
        "quit",
        "players",
        "save",
        "EXIT",
        "exit\nplayers",
        "exit; players",
    ] {
        let error = dispatch_instance_runtime_transport(
            &DesktopState::default(),
            &unreal_console_details("returntomoria"),
            &RuntimeTransportRequest {
                command,
                transport: "moria_console",
                process_key: None,
                port_name: None,
                password_setting_key: None,
                enabled_setting_key: None,
            },
        )
        .await
        .expect_err("the native Moria channel has a fixed command allowlist");
        assert_eq!(error, "Moria console transport only accepts exit");
    }
}

#[tokio::test]
async fn shutdown_failed_save_prevents_quit_and_reports_both_transport_failures() {
    for source in [
        InstanceShutdownSource::Manual,
        InstanceShutdownSource::AppExit,
    ] {
        assert_failed_save_prevents_quit(source).await;
    }
}

async fn assert_failed_save_prevents_quit(source: InstanceShutdownSource) {
    let root = std::env::temp_dir().join(format!("langame-shutdown-{}", uuid::Uuid::new_v4()));
    let paths = app_storage::StoragePaths {
        app_data_root: root.clone(),
        settings_path: root.join("settings.json"),
        database_path: root.join("db/lgs.db"),
        logs_root: root.join("logs"),
        modules_root: root.join("modules"),
        migrations_root: root.join("migrations"),
        steamcmd_root: root.join("steamcmd"),
        games_root: root.join("games"),
        instances_root: root.join("instances"),
        archives_root: root.join("archives"),
    };
    let storage = StorageBootstrap {
        settings: paths.settings(),
        storage_status: paths.probe_status(),
        paths,
    };
    let details: InstanceDetails = serde_json::from_value(json!({
        "summary": {
            "id": "shutdown-fixture", "name": "Shutdown fixture", "module_id": "fixture",
            "status": app_core::InstanceStatus::Running, "bind_ip": "127.0.0.1", "port_count": 0, "autostart": false
        },
        "config_file_path": "", "saves_path": "", "auto_backup_on_stop": false,
        "backup_retention_count": 1, "settings_json": "{}", "ports": [], "active_run": null
    }))
    .unwrap();
    let shutdown: ModuleShutdownSpec = serde_json::from_value(json!({
        "grace_period_ms": 0,
        "commands": [
            {"transport": "unavailable-save", "fallback_transport": "unavailable-fallback", "command": "save"},
            {"transport": "stdin", "command": "quit"}
        ]
    })).unwrap();
    let result = dispatch_instance_shutdown_commands(
        &DesktopState::default(),
        &storage,
        &details,
        &shutdown,
        source,
    )
    .await;
    let audit = fs::read_to_string(storage.paths.app_log_path()).unwrap();
    fs::remove_dir_all(&root).unwrap();

    let error = result.expect_err("failed save must not be reported as successful shutdown");
    assert!(error.contains("unavailable-fallback"), "{error}");
    assert!(error.contains("not forcibly stopped"), "{error}");
    assert!(audit.contains("unavailable-save"));
    assert!(audit.contains("unavailable-fallback"));
    assert!(
        !audit.contains("\"quit\""),
        "quit must not follow a failed save"
    );
}
