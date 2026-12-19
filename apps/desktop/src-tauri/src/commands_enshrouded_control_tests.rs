#![cfg(test)]

use super::*;

const START: Preparation = Preparation::Start {
    program_changed: false,
};

struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "lgsm-enshrouded-install-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn unknown_executable_never_installs_a_hook() {
    let root = Scratch::new();
    fs::write(root.0.join("enshrouded_server.exe"), b"unknown build").unwrap();
    install(&root.0, b"our extension").unwrap();
    assert!(!root.0.join(DLL).exists());
    assert!(!root.0.join(io::OWNER).exists());
}

#[test]
fn user_loader_is_never_replaced() {
    let root = Scratch::new();
    fs::write(root.0.join(DLL), b"user loader").unwrap();
    assert!(install_verified(&root.0, b"our extension").is_err());
    assert_eq!(fs::read(root.0.join(DLL)).unwrap(), b"user loader");
    assert!(!root.0.join(io::OWNER).exists());
}

#[test]
fn an_updated_unknown_executable_retires_only_the_owned_proxy() {
    let root = Scratch::new();
    install_verified(&root.0, b"our extension").unwrap();
    fs::write(
        root.0.join("enshrouded_server.exe"),
        b"updated unknown build",
    )
    .unwrap();
    install(&root.0, b"our extension").unwrap();
    assert!(!root.0.join(DLL).exists());
    assert!(root.0.join(io::OWNER).exists());
    fs::write(root.0.join(DLL), b"user replacement").unwrap();
    assert!(install(&root.0, b"our extension").is_err());
    assert_eq!(fs::read(root.0.join(DLL)).unwrap(), b"user replacement");
}

#[test]
fn interrupted_owned_publication_is_recovered_before_enable() {
    let root = Scratch::new();
    install_verified(&root.0, b"our extension").unwrap();
    let temporary = root.0.join(io::DIRECTORY).join("players.json.tmp");
    fs::write(&temporary, b"interrupted packet").unwrap();
    install_verified(&root.0, b"our extension").unwrap();
    assert!(!temporary.exists());
    assert_eq!(
        fs::read(root.0.join(io::DIRECTORY).join("enable")).unwrap(),
        io::ENABLE
    );
}

#[test]
fn owned_installation_is_recoverable_and_idempotent() {
    let root = Scratch::new();
    install_verified(&root.0, b"first extension").unwrap();
    install_verified(&root.0, b"next extension").unwrap();
    install_verified(&root.0, b"next extension").unwrap();
    assert_eq!(fs::read(root.0.join(DLL)).unwrap(), b"next extension");
    assert_eq!(
        fs::read(root.0.join(io::DIRECTORY).join("enable")).unwrap(),
        io::ENABLE
    );
    let owner: Ownership =
        serde_json::from_slice(&fs::read(root.0.join(io::OWNER)).unwrap()).unwrap();
    assert_eq!(owner.plugin_sha256, Some(io::digest(b"next extension")));
    assert!(owner.pending_plugin_sha256.is_none());
    fs::write(root.0.join(DLL), b"external change").unwrap();
    assert!(install_verified(&root.0, b"next extension").is_err());
    assert_eq!(fs::read(root.0.join(DLL)).unwrap(), b"external change");
}

#[test]
fn unowned_control_directory_is_preserved() {
    let root = Scratch::new();
    fs::create_dir(root.0.join(io::DIRECTORY)).unwrap();
    fs::write(root.0.join(io::DIRECTORY).join("keep"), b"data").unwrap();
    assert!(install_verified(&root.0, b"extension").is_err());
    assert_eq!(
        fs::read(root.0.join(io::DIRECTORY).join("keep")).unwrap(),
        b"data"
    );
    assert!(!root.0.join(DLL).exists());
}

#[test]
fn optional_preparation_failure_preserves_a_user_loader_and_blocks_unsafe_startup() {
    let root = Scratch::new();
    fs::write(root.0.join(DLL), b"user loader").unwrap();
    assert!(prepare_optional_install(&root.0, &"f".repeat(64), None).is_err());
    assert_eq!(fs::read(root.0.join(DLL)).unwrap(), b"user loader");
    assert!(
        !root
            .0
            .join(".langame-enshrouded-control-state.json")
            .exists()
    );
}

#[test]
fn optional_preparation_failure_retires_only_the_verified_owned_proxy() {
    let root = Scratch::new();
    install_verified(&root.0, b"our extension").unwrap();
    assert!(prepare_optional_install(&root.0, &"f".repeat(64), None).is_err());
    assert!(!root.0.join(DLL).exists());
    assert!(root.0.join(io::OWNER).exists());
}

#[test]
#[ignore = "requires a supported Enshrouded executable and matching connector ZIP"]
fn takaro_archive_repairs_an_owned_instance_without_touching_its_world_or_foreign_files() {
    use crate::enshrouded_extension::takaro_package;
    let (_scratch, storage, mut details, binding) = startup_fixture();
    let server = std::env::var_os("LANGAME_ENSHROUDED_TEST_EXE").expect("native server fixture");
    let archive = std::path::PathBuf::from(
        std::env::var_os("LANGAME_ENSHROUDED_TEST_CONNECTOR_ZIP")
            .expect("upstream archive fixture"),
    );
    let store = storage.paths.app_data_root.join("extensions/enshrouded");
    fs::create_dir_all(&store).unwrap();
    fs::copy(&archive, store.join(archive.file_name().unwrap())).unwrap();
    let root = &binding.install.install_root;
    fs::copy(server, root.join("enshrouded_server.exe")).unwrap();
    fs::create_dir(root.join("savegame")).unwrap();
    let save = root.join("savegame/world0.ksd");
    fs::write(&save, b"existing world").unwrap();
    details.settings_json = r#"{"takaro_local_management":true}"#.into();
    let prepare = |details: &InstanceDetails| {
        prepare_local(&storage, details, Ok(Some(binding.clone())), None, START)
    };
    let dll = root.join(DLL);
    assert!(!dll.exists());
    assert!(prepare(&details).unwrap().1.is_prepared());
    let payload = fs::read(&dll).unwrap();
    let build = takaro_package::Build::for_executable(
        &io::executable_digest(&root.join("enshrouded_server.exe")).unwrap(),
    )
    .unwrap();
    assert!(build.reviewed_version(&payload).is_some());
    let owner: Ownership =
        serde_json::from_slice(&fs::read(root.join(io::OWNER)).unwrap()).unwrap();
    assert_eq!(
        owner.plugin_sha256.as_deref(),
        Some(io::digest(&payload).as_str())
    );
    assert!(owner.pending_plugin_sha256.is_none());
    fs::remove_file(&dll).unwrap();
    assert!(prepare(&details).unwrap().1.is_prepared());
    assert_eq!(fs::read(&dll).unwrap(), payload);
    details.settings_json = "{}".into();
    assert!(!prepare(&details).unwrap().1.is_prepared());
    assert!(!dll.exists());
    assert_eq!(fs::read(&save).unwrap(), b"existing world");
    fs::write(&dll, b"operator replacement").unwrap();
    details.settings_json = r#"{"takaro_local_management":true}"#.into();
    assert!(prepare(&details).is_err());
    assert_eq!(fs::read(&dll).unwrap(), b"operator replacement");
}

#[test]
#[ignore = "requires build 27235125, a cached preview ZIP and the stable connector ZIP"]
fn stopped_maintenance_upgrades_the_owned_connector_and_preserves_an_external_copy() {
    use crate::enshrouded_extension::takaro_package;
    let (_scratch, storage, mut details, binding) = startup_fixture();
    let archive =
        |key| std::path::PathBuf::from(std::env::var_os(key).expect("official test archive"));
    let old = archive("LANGAME_ENSHROUDED_TEST_CONNECTOR_ZIP");
    let preferred = archive("LANGAME_ENSHROUDED_TEST_PREFERRED_ZIP");
    let store = storage.paths.app_data_root.join("extensions/enshrouded");
    fs::create_dir_all(&store).unwrap();
    fs::copy(&old, store.join(old.file_name().unwrap())).unwrap();
    let root = &binding.install.install_root;
    fs::copy(
        archive("LANGAME_ENSHROUDED_TEST_EXE"),
        root.join("enshrouded_server.exe"),
    )
    .unwrap();
    details.settings_json = r#"{"takaro_local_management":true}"#.into();
    let run = |preparation| {
        prepare_local(
            &storage,
            &details,
            Ok(Some(binding.clone())),
            None,
            preparation,
        )
        .unwrap()
        .1
    };
    assert_eq!(run(START), ManagedExtensionSync::Prepared);
    let dll = root.join(DLL);
    let previous = fs::read(&dll).unwrap();
    assert!(
        takaro_package::GAME_1321983
            .reviewed_version(&previous)
            .is_some()
    );
    assert_ne!(io::digest(&previous), takaro_package::PREFERRED_HASH);
    // A failed upgrade must leave the installed, compatible preview intact.
    let path = store.join(preferred.file_name().unwrap());
    fs::write(&path, b"damaged archive").unwrap();
    assert_eq!(
        run(Preparation::Maintenance),
        ManagedExtensionSync::UsingVerifiedFiles
    );
    assert_eq!(fs::read(&dll).unwrap(), previous);
    fs::copy(&preferred, &path).unwrap();
    assert_eq!(run(START), ManagedExtensionSync::Prepared);
    assert_eq!(fs::read(&dll).unwrap(), previous);
    assert_eq!(
        run(Preparation::Maintenance),
        ManagedExtensionSync::Prepared
    );
    assert_eq!(
        io::digest(&fs::read(&dll).unwrap()),
        takaro_package::PREFERRED_HASH
    );
    let owned: Ownership =
        serde_json::from_slice(&fs::read(root.join(io::OWNER)).unwrap()).unwrap();
    assert_eq!(
        owned.plugin_sha256.as_deref(),
        Some(takaro_package::PREFERRED_HASH)
    );
    fs::remove_file(root.join(io::OWNER)).unwrap();
    fs::write(&dll, &previous).unwrap();
    assert_eq!(
        run(Preparation::Maintenance),
        ManagedExtensionSync::UsingVerifiedFiles
    );
    assert_eq!(fs::read(&dll).unwrap(), previous);
    assert!(!root.join(io::OWNER).exists());
}

fn startup_fixture() -> (
    Scratch,
    StorageBootstrap,
    InstanceDetails,
    app_storage::InstanceProgramInstall,
) {
    let scratch = Scratch::new();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let storage = app_storage::bootstrap_storage_with_paths(app_storage::StoragePaths {
        app_data_root: scratch.0.join("app-data"),
        settings_path: scratch.0.join("app-data/settings.json"),
        database_path: scratch.0.join("app-data/db/test.db"),
        logs_root: scratch.0.join("logs"),
        modules_root: workspace.join("modules"),
        migrations_root: workspace.join("migrations"),
        steamcmd_root: scratch.0.join("steamcmd"),
        games_root: scratch.0.join("games"),
        instances_root: scratch.0.join("instances"),
        archives_root: scratch.0.join("instances/.trash"),
    })
    .unwrap();
    let instance_root = scratch.0.join("instances/server");
    let runtime = instance_root.join("runtime");
    fs::create_dir_all(&runtime).unwrap();
    fs::write(runtime.join(".langame-private-runtime"), b"managed\n").unwrap();
    fs::write(runtime.join("enshrouded_server.exe"), b"unknown build").unwrap();
    let details: InstanceDetails = serde_json::from_value(serde_json::json!({
        "summary": {"id":"optional-save", "name":"Optional save", "module_id":"enshrouded",
            "status":"Stopped", "bind_ip":"127.0.0.1", "port_count":0, "autostart":false},
        "config_file_path": instance_root.join("config/instance.json"),
        "saves_path": instance_root.join("saves"), "auto_backup_on_stop":false,
        "backup_retention_count":0, "settings_json":"{}", "ports":[], "active_run":null
    }))
    .unwrap();
    let binding = app_storage::InstanceProgramInstall {
        instance_id: details.summary.id.clone(),
        instance_name: details.summary.name.clone(),
        runtime_mode: "independent".into(),
        install: app_storage::ProgramInstallRecord {
            id: 1,
            module_id: "enshrouded".into(),
            install_root: runtime,
            install_state: app_core::InstallState::Installed,
            current_version: None,
            scope: ProgramInstallScope::Instance,
            owner_instance_id: Some(details.summary.id.clone()),
        },
    };
    (scratch, storage, details, binding)
}

#[test]
fn unavailable_takaro_package_allows_only_a_clean_native_runtime() {
    let (_scratch, storage, details, binding) = startup_fixture();
    let root = &binding.install.install_root;
    let store = storage.paths.app_data_root.join("extensions");
    fs::create_dir_all(&store).unwrap();
    fs::write(store.join("enshrouded"), b"unavailable package store").unwrap();
    let prepare = || {
        prepare_takaro(
            &storage,
            &details.summary.id,
            root,
            package::GAME_1326332.executable,
            None,
            Preparation::Maintenance,
        )
    };
    for owned in [false, true] {
        if owned {
            install_verified(root, b"previous owned extension").unwrap();
        }
        assert_eq!(prepare().unwrap(), ManagedExtensionSync::Unavailable);
        assert!(!root.join(DLL).exists());
        let manager: serde_json::Value = serde_json::from_slice(
            &fs::read(root.join(".langame-enshrouded-control-state.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manager["extension_status"], "not_installed");
    }
    fs::write(root.join(DLL), b"operator loader").unwrap();
    assert!(prepare().is_err());
    assert_eq!(fs::read(root.join(DLL)).unwrap(), b"operator loader");
}

#[cfg(windows)]
#[test]
fn occupied_takaro_port_disables_only_the_second_instances_managed_proxy() {
    let listener = match std::net::TcpListener::bind("127.0.0.1:18890") {
        Ok(listener) => Some(listener),
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => None,
        Err(error) => panic!("{error}"),
    };
    let (_scratch, storage, details, binding) = startup_fixture();
    let root = &binding.install.install_root;
    install_verified(root, b"owned extension").unwrap();
    let status = prepare_takaro(
        &storage,
        &details.summary.id,
        root,
        package::GAME_1326332.executable,
        None,
        START,
    )
    .unwrap();
    assert_eq!(status, ManagedExtensionSync::Unavailable);
    assert!(!root.join(DLL).exists());
    let log = fs::read_to_string(storage.paths.app_log_path()).unwrap();
    assert!(log.contains("18890"));
    if let Some(listener) = listener {
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn enshrouded_start_refuses_unknown_injection_or_failed_owned_cleanup() {
    for scenario in [
        "operator",
        "modified",
        "invalid_owner",
        "blocked_proxy",
        "locked_proxy",
    ] {
        if scenario == "locked_proxy" && !cfg!(windows) {
            continue;
        }
        let (_scratch, storage, details, binding) = startup_fixture();
        let runtime = binding.install.install_root.clone();
        if scenario != "operator" {
            install_verified(&runtime, b"owned extension").unwrap();
        }
        match scenario {
            "operator" | "modified" => fs::write(runtime.join(DLL), b"operator content").unwrap(),
            "invalid_owner" => fs::write(runtime.join(io::OWNER), b"invalid receipt").unwrap(),
            "blocked_proxy" => {
                fs::remove_file(runtime.join(DLL)).unwrap();
                fs::create_dir(runtime.join(DLL)).unwrap();
            }
            "locked_proxy" => {}
            _ => unreachable!(),
        }
        #[cfg(windows)]
        let _locked_proxy = if scenario == "locked_proxy" {
            use std::os::windows::fs::OpenOptionsExt;
            Some(
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1)
                    .open(runtime.join(DLL))
                    .unwrap(),
            )
        } else {
            None
        };
        let owner_before = fs::read(runtime.join(io::OWNER)).ok();
        assert!(
            prepare_local(&storage, &details, Ok(Some(binding)), None, START).is_err(),
            "{scenario}"
        );
        assert!(runtime.join(DLL).exists(), "{scenario}");
        assert_eq!(fs::read(runtime.join(io::OWNER)).ok(), owner_before);
    }
}

#[tokio::test]
async fn optional_enshrouded_save_start_preserves_native_start_without_save_readiness() {
    for loader in ["absent", "owned", "takaro"] {
        let (_scratch, storage, mut details, binding) = startup_fixture();
        if loader == "takaro" {
            details.settings_json = r#"{"takaro_local_management":true}"#.into();
        }
        let runtime = binding.install.install_root.clone();
        let expected_digest = if loader != "absent" {
            install_verified(&runtime, b"previous owned extension").unwrap();
            fs::File::create(runtime.join("enshrouded_server.exe"))
                .unwrap()
                .set_len(32 * 1024 * 1024 + 1)
                .unwrap();
            "bdf7fbb54387c24608fd757a1b31c32cabcd7b6bee8ff3345c897139fffc072a".to_owned()
        } else {
            io::digest(b"unknown build")
        };
        let (_, native_extension_prepared) =
            prepare_local(&storage, &details, Ok(Some(binding)), None, START)
                .expect("an unsupported optional extension must preserve native startup");
        let manager: serde_json::Value = serde_json::from_slice(
            &fs::read(runtime.join(".langame-enshrouded-control-state.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manager["extension_status"], "unsupported_game_build");
        assert_eq!(manager["executable_sha256"], expected_digest);
        assert_eq!(
            io::extension_status(&runtime, 42, 0),
            Some(RuntimePlayerExtensionStatus::UnsupportedGameBuild)
        );
        assert!(!runtime.join(DLL).exists());
        let state = crate::state::DesktopState::default();
        let operation = state
            .begin_storage_context_operation("optional save startup")
            .unwrap();
        let save = super::super::commands_save_startup::ensure_for_start(
            &storage,
            &details,
            &operation,
            None,
            native_extension_prepared.is_prepared(),
        )
        .await
        .expect("optional extension unavailability must not block the native server");
        assert!(
            !save.available,
            "{loader}: an unavailable extension must not enable manual save"
        );
        assert!(save.environment.is_empty());
    }
}

#[tokio::test]
async fn enshrouded_save_readiness_uses_owned_payload_publication() {
    for operator_loader in [false, true] {
        let (_scratch, storage, details, binding) = startup_fixture();
        let runtime = &binding.install.install_root;
        if operator_loader {
            fs::write(runtime.join(DLL), b"operator loader").unwrap();
            assert!(install_payload(runtime, b"verified payload", None).is_err());
            assert_eq!(fs::read(runtime.join(DLL)).unwrap(), b"operator loader");
            continue;
        }
        // Exercise the installer result used after payload compatibility has
        // been verified; the fixture is not a supported game executable.
        let native_extension_prepared =
            install_payload(runtime, b"verified payload", None).unwrap();
        assert!(native_extension_prepared);
        let state = crate::state::DesktopState::default();
        let operation = state
            .begin_storage_context_operation("prepared save startup")
            .unwrap();
        let save = super::super::commands_save_startup::ensure_for_start(
            &storage,
            &details,
            &operation,
            None,
            native_extension_prepared,
        )
        .await
        .unwrap();
        assert!(save.available);
        assert!(save.environment.is_empty());
        assert_eq!(fs::read(runtime.join(DLL)).unwrap(), b"verified payload");
    }
}

#[tokio::test]
async fn enshrouded_preparation_rejects_unknown_program_ownership() {
    let (_scratch, storage, details, binding) = startup_fixture();
    let runtime = binding.install.install_root;
    fs::write(runtime.join(DLL), b"operator loader").unwrap();
    // This instance has no database program binding, so preparation cannot
    // establish exclusive ownership or safely retire the existing injection.
    for program_changed in [false, true] {
        assert!(
            prepare(&storage, &details, None, program_changed)
                .await
                .is_err()
        );
    }
    assert_eq!(fs::read(runtime.join(DLL)).unwrap(), b"operator loader");
}

#[tokio::test]
async fn enshrouded_prestart_checks_the_signed_source_inline_only_after_program_changes()
-> Result<(), Box<dyn std::error::Error>> {
    let (_scratch, storage, _, _) = startup_fixture();
    app_storage::initialize_database(&storage.paths).await?;
    let descriptor = app_modules::discover_modules(&storage.paths.modules_root)?
        .into_iter()
        .find(|module| module.summary.id == "enshrouded")
        .unwrap();
    app_storage::sync_modules(&storage.paths, std::slice::from_ref(&descriptor)).await?;
    let library = storage.paths.games_root.join("enshrouded");
    fs::create_dir_all(library.join("steamapps"))?;
    fs::write(library.join("enshrouded_server.exe"), b"fixture game")?;
    fs::write(
        library.join("steamapps/appmanifest_2278520.acf"),
        r#""AppState" { "appid" "2278520" "StateFlags" "4" "buildid" "1" }"#,
    )?;
    app_storage::record_library_program_baseline(&library, &descriptor, true, None)?;
    app_storage::sync_game_installs(
        &storage.paths,
        &[app_storage::GameInstallSyncRecord {
            module_id: "enshrouded".into(),
            install_root: library.to_string_lossy().into_owned(),
            install_state: app_core::InstallState::Installed,
            current_version: Some("1".into()),
            mark_verified: true,
        }],
    )
    .await?;
    let created = app_storage::create_instance_with_options(
        &storage.paths,
        &descriptor,
        app_core::CreateInstanceInput {
            module_id: "enshrouded".into(),
            name: "Enshrouded extension sync".into(),
        },
        app_storage::InstanceCreationOptions {
            program_mode: Some(app_core::InstanceProgramMode::Independent),
            require_clean_program: true,
            ..Default::default()
        },
    )
    .await?;
    let details =
        app_storage::read_instance_details(&storage.paths, &created.provisioning.summary.id)
            .await?;
    // The signed updater fails at its real cache boundary before requesting a release.
    let cache = storage.paths.app_data_root.join("cache");
    fs::create_dir_all(&cache)?;
    fs::write(cache.join("enshrouded-control"), b"unavailable cache")?;
    for program_changed in [false, true] {
        assert!(!prepare(&storage, &details, None, program_changed).await?);
        let log = fs::read_to_string(storage.paths.app_log_path())?;
        let checked_before_start = log.lines().any(|line| {
            serde_json::from_str::<serde_json::Value>(line).is_ok_and(|entry| {
                entry["action"] == "instance.enshrouded_extension.update_failed"
                    && entry["context"]["applies_on_next_start"] == false
            })
        });
        assert_eq!(checked_before_start, program_changed);
    }
    Ok(())
}

#[tokio::test]
async fn enshrouded_maintenance_distinguishes_verified_local_files_from_a_confirmed_release() {
    use crate::enshrouded_extension::RefreshResult;

    let (_scratch, storage, details, _) = startup_fixture();
    for (installed, refresh, expected) in [
        (
            true,
            Err("offline".into()),
            ManagedExtensionSync::UsingVerifiedFiles,
        ),
        (
            false,
            Err("offline".into()),
            ManagedExtensionSync::Unavailable,
        ),
        (
            true,
            Ok(RefreshResult::Unsupported),
            ManagedExtensionSync::Prepared,
        ),
        (
            false,
            Ok(RefreshResult::Unsupported),
            ManagedExtensionSync::Unavailable,
        ),
    ] {
        assert_eq!(
            finish_synchronization(&storage, &details, None, installed, refresh)
                .await
                .unwrap(),
            expected
        );
    }
    // A freshly cached package must pass this instance's live ownership and
    // publication checks again before the caller can report it as prepared.
    assert!(
        finish_synchronization(
            &storage,
            &details,
            None,
            true,
            Ok(RefreshResult::Cached {
                version: "1.0.0".into(),
            }),
        )
        .await
        .is_err()
    );
}
