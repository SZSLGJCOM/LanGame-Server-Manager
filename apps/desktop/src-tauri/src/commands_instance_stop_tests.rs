#![cfg(test)]

use super::*;
use crate::commands::tests::{prepare_fake_registered_program, temp_test_dir};
use crate::state::RuntimeStartReservationAttempt;
use tauri::Manager;

async fn fixture(module_id: &str) -> (PathBuf, StorageBootstrap, String) {
    let root = temp_test_dir("cancel-start");
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let paths = app_storage::StoragePaths {
        app_data_root: root.join("app-data"),
        settings_path: root.join("app-data/settings.json"),
        database_path: root.join("app-data/db/lgs.db"),
        logs_root: root.join("app-data/logs"),
        modules_root: workspace.join("modules"),
        migrations_root: workspace.join("migrations"),
        steamcmd_root: root.join("steamcmd"),
        games_root: root.join("games"),
        instances_root: root.join("instances"),
        archives_root: root.join("instances/.trash"),
    };
    let storage = app_storage::bootstrap_storage_with_paths(paths.clone()).unwrap();
    initialize_database(&paths).await.unwrap();
    let modules = discover_modules(&paths.modules_root).unwrap();
    let descriptor = modules
        .iter()
        .find(|module| module.summary.id == module_id)
        .unwrap();
    sync_modules(&paths, std::slice::from_ref(descriptor))
        .await
        .unwrap();
    prepare_fake_registered_program(&paths, descriptor)
        .await
        .unwrap();
    let instance = app_storage::create_instance(
        &paths,
        descriptor,
        app_core::CreateInstanceInput {
            name: "Cancelled startup fixture".into(),
            module_id: descriptor.summary.id.clone(),
        },
    )
    .await
    .unwrap();
    (root, storage, instance.summary.id)
}

#[tokio::test]
async fn theisle_reports_missing_host_configuration_before_launch() {
    let (root, storage, id) = fixture("theisle").await;
    let details = read_instance_details(&storage.paths, &id).await.unwrap();
    let mut settings: Value = serde_json::from_str(&details.settings_json).unwrap();
    settings["program_update"] = json!({"policy": "pinned"});
    app_storage::update_instance(
        &storage.paths,
        UpdateInstanceInput {
            id: id.clone(),
            bind_ip: details.summary.bind_ip,
            ports: details.ports,
            auto_backup_on_stop: details.auto_backup_on_stop,
            backup_retention_count: details.backup_retention_count,
            settings_json: settings.to_string(),
        },
    )
    .await
    .unwrap();
    let app = tauri::test::mock_builder()
        .manage(DesktopState::from_storage(&storage))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    let state = app.state::<DesktopState>();
    let reservation = match state.try_reserve_runtime_start(&id, "manual").unwrap() {
        RuntimeStartReservationAttempt::Reserved(reservation) => reservation,
        other => panic!("unexpected reservation: {other:?}"),
    };
    let error = Box::pin(
        super::super::commands_runtime_lifecycle::start_instance_process_after_reconcile_reserved(
            None,
            &state,
            &storage,
            id.clone(),
            "manual",
            &reservation,
            Default::default(),
        ),
    )
    .await
    .expect_err("Evrima must not start with missing hosting configuration");
    let payload: Value = serde_json::from_str(&error).unwrap_or_else(|_| panic!("{error}"));
    assert_eq!(payload["code"], "theisle_host_configuration_required");
    assert!(
        payload["message"]
            .as_str()
            .unwrap()
            .contains("data/Engine.ini")
    );
    assert!(
        app_storage::read_active_instance_run(&storage.paths, &id)
            .await
            .unwrap()
            .is_none()
    );
    drop(reservation);
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn theisle_rejects_raw_console_and_remote_commands_before_dispatch() {
    let (root, storage, id) = fixture("theisle").await;
    let app = tauri::test::mock_builder()
        .manage(DesktopState::from_storage(&storage))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    for (transport, expected) in [
        ("stdin", "The Isle reserves its console for shutdown"),
        ("source_rcon", "The Isle reserves its console for shutdown"),
        ("unreal_console", "unsupported runtime command transport"),
    ] {
        let input = serde_json::from_value(serde_json::json!({
            "instanceId": id,
            "command": "quit",
            "transport": transport,
        }))
        .unwrap();
        let error = crate::commands::send_instance_runtime_command(app.state(), input)
            .await
            .unwrap_err();
        assert!(error.contains(expected), "{transport}: {error}");
    }
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn stop_does_not_wait_for_another_instances_due_restart() {
    let (root, storage, id) = fixture("terraria").await;
    let app = tauri::test::mock_builder()
        .manage(DesktopState::from_storage(&storage))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    let state = app.state::<DesktopState>();
    let other = "another-world";
    let busy = state.acquire_instance_mutation(other).await;
    state
        .runtime_restart_scheduler
        .lock()
        .unwrap()
        .schedule(RuntimeRestartScheduleRequest {
            instance_id: other.into(),
            instance_name: "Other world".into(),
            backoff: Duration::ZERO,
            recent_crash_count: 1,
            exit_code: Some(7),
        })
        .unwrap();

    let stop = tokio::time::timeout(
        Duration::from_secs(5),
        stop_if_running(state.clone(), &id, None, None),
    )
    .await;
    let pending = state
        .runtime_restart_scheduler
        .lock()
        .unwrap()
        .pending_restart_for(other);
    drop(busy);
    drop(app);
    fs::remove_dir_all(root).unwrap();
    assert!(
        stop.expect("Stop must not wait for a different instance's restart lock")
            .unwrap()
            .is_none()
    );
    assert!(
        pending.is_some(),
        "only the heartbeat may claim this restart"
    );
}

#[tokio::test]
async fn cluster_stop_invalidates_unclaimed_members_only_for_the_stopped_batch() {
    use crate::commands::commands_ark_clusters::{
        ArkClusterAction, register_cluster_action, reserve_cluster_member,
    };

    let (root, storage, id) = fixture("arksurvivalascended").await;
    let app = tauri::test::mock_builder()
        .manage(DesktopState::from_storage(&storage))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    let state = app.state::<DesktopState>();
    let cluster = app_storage::ArkClusterIdentity {
        module_id: "arksurvivalascended".into(),
        cluster_id: "islands".into(),
        directory_key: "shared".into(),
        member_ids: vec!["first".into(), id.clone()],
    };
    let begin = |identity: &app_storage::ArkClusterIdentity, action| {
        let lease = state
            .begin_storage_context_operation("ARK cluster operation")
            .unwrap();
        register_cluster_action(&state, identity, action, &lease).unwrap();
        lease
    };
    let earlier = begin(&cluster, ArkClusterAction::Start);
    let other = app_storage::ArkClusterIdentity {
        member_ids: vec!["unrelated".into()],
        ..cluster.clone()
    };
    let independent = begin(&other, ArkClusterAction::Start);
    let stop = begin(&cluster, ArkClusterAction::Stop);
    // The stop client visits an idle map before the older loop reaches it.
    assert!(
        stop_if_running(state.clone(), &id, None, None)
            .await
            .unwrap()
            .is_none()
    );
    drop(stop);
    assert!(
        reserve_cluster_member(&state, &storage, &id, &earlier)
            .unwrap_err()
            .contains("cancelled")
    );
    assert!(
        state
            .pending_runtime_start_instance_ids()
            .unwrap()
            .is_empty()
    );
    let unrelated = reserve_cluster_member(&state, &storage, "unrelated", &independent).unwrap();
    let later = begin(&cluster, ArkClusterAction::Start);
    let next = reserve_cluster_member(&state, &storage, &id, &later).unwrap();
    drop((unrelated, next, earlier, independent, later));
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn stop_cancels_pending_start_before_waiting_for_its_mutation_lock() {
    use crate::commands::commands_ark_clusters::{ReadArkClusterInput, read_ark_cluster};

    let (root, storage, id) = fixture("arksurvivalascended").await;
    let details = read_instance_details(&storage.paths, &id).await.unwrap();
    let mut settings: Value = serde_json::from_str(&details.settings_json).unwrap();
    settings["cluster_id"] = json!("cluster");
    app_storage::update_instance(
        &storage.paths,
        UpdateInstanceInput {
            id: id.clone(),
            bind_ip: details.summary.bind_ip,
            ports: details.ports,
            auto_backup_on_stop: details.auto_backup_on_stop,
            backup_retention_count: details.backup_retention_count,
            settings_json: settings.to_string(),
        },
    )
    .await
    .unwrap();
    let app = tauri::test::mock_builder()
        .manage(DesktopState::from_storage(&storage))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    let state = app.state::<DesktopState>();
    let reservation = match state.try_reserve_runtime_start(&id, "manual").unwrap() {
        RuntimeStartReservationAttempt::Reserved(reservation) => reservation,
        other => panic!("unexpected reservation: {other:?}"),
    };
    let mutation = state.acquire_instance_mutation(&id).await;
    let report = read_ark_cluster(
        state.clone(),
        ReadArkClusterInput {
            instance_id: id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(report.members.len(), 1, "{:?}", report.issues);
    let member = &report.members[0].summary;
    assert_eq!(member.active_process_count, 0);
    assert!(matches!(member.status, InstanceStatus::Starting));
    let worker = reservation.clone();
    let handle = app.handle().clone();
    let target = id.clone();
    let stop = tokio::spawn(async move {
        stop_if_running(handle.state::<DesktopState>(), &target, None, None).await
    });
    tokio::time::timeout(Duration::from_secs(3), reservation.cancelled())
        .await
        .unwrap();
    assert!(reservation.cancelled_by_user());
    assert!(
        !stop.is_finished(),
        "a cancellation receipt is not cleanup completion"
    );
    drop(reservation);
    assert!(
        !stop.is_finished(),
        "the preparatory worker still owns its lease"
    );
    drop(worker);
    drop(mutation);
    let result = tokio::time::timeout(Duration::from_secs(3), stop)
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .expect("a pending member cannot be skipped as idle");
    assert_eq!(
        result.outcome,
        app_core::StopInstanceOutcome::StartupCancelled
    );
    assert!(result.run_id.is_none());
    assert!(result.auto_backup_error.is_none());
    assert_eq!(result.process_count, 0);
    assert!(matches!(result.summary.status, InstanceStatus::Stopped));
    assert!(
        state
            .pending_runtime_start_instance_ids()
            .unwrap()
            .is_empty()
    );
    assert!(
        read_active_instance_run(&storage.paths, &id)
            .await
            .unwrap()
            .is_none()
    );
    let log = fs::read_to_string(storage.paths.app_log_path()).unwrap();
    assert!(log.contains("instance.startup.cancelled"));
    assert!(!log.contains("instance.stop.auto_backup_created"));
    assert!(!log.contains("instance.stop.completed"));
    {
        let mut scheduler = state.runtime_restart_scheduler.lock().unwrap();
        scheduler.reset_for_manual_start(&id);
        scheduler
            .schedule(RuntimeRestartScheduleRequest {
                instance_id: id.clone(),
                instance_name: member.name.clone(),
                backoff: Duration::from_secs(60),
                recent_crash_count: 1,
                exit_code: Some(1),
            })
            .unwrap();
    }
    assert!(
        stop_if_running(state.clone(), &id, None, None)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        state
            .runtime_restart_scheduler
            .lock()
            .unwrap()
            .pending_restart_for(&id)
            .is_none()
    );
    let idle = stop_instance(state.clone(), id.clone(), None, None)
        .await
        .unwrap_err();
    assert_eq!(idle, InstanceRunConflict::NotRunning.into_error(&id));
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn automatic_backup_failure_returns_warning_and_preserves_stopped_world() {
    let (root, storage, id) = fixture("terraria").await;
    let mut details = read_instance_details(&storage.paths, &id).await.unwrap();
    details.auto_backup_on_stop = true;
    let saves = Path::new(&details.saves_path);
    fs::create_dir_all(saves).unwrap();
    let world = saves.join("world.fixture");
    fs::write(&world, b"stopped world bytes").unwrap();
    let backups = crate::commands::commands_program_storage::instance_root(&details)
        .unwrap()
        .join("backups");
    if backups.is_dir() {
        fs::remove_dir(&backups).unwrap();
    }
    fs::write(&backups, b"blocked destination").unwrap();

    let (summary, warning) =
        finish_manual_stop(&storage, &details, async { Ok(details.summary.clone()) })
            .await
            .unwrap();
    let warning = warning.expect("backup destination failure must reach the stop response");
    assert!(matches!(summary.status, InstanceStatus::Stopped));
    assert!(!warning.is_empty());
    assert_eq!(fs::read(&world).unwrap(), b"stopped world bytes");
    let current = read_instance_details(&storage.paths, &id).await.unwrap();
    assert!(matches!(current.summary.status, InstanceStatus::Stopped));
    assert!(current.active_run.is_none());
    let log = fs::read_to_string(storage.paths.app_log_path()).unwrap();
    assert!(log.contains("instance.stop.auto_backup_failed"));
    assert!(!log.contains("instance.stop.auto_backup_created"));

    let error = finish_manual_stop(&storage, &details, async {
        Err("injected list refresh failure".into())
    })
    .await
    .unwrap_err();
    assert!(error.contains("The server stopped"));
    assert!(error.contains("injected list refresh failure"));
    assert!(error.contains("Automatic backup also failed"));
    assert!(error.contains(&warning));
    assert_eq!(fs::read(&world).unwrap(), b"stopped world bytes");
    let log = fs::read_to_string(storage.paths.app_log_path()).unwrap();
    assert!(log.contains("instance.stop.refresh_failed"));
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn stopped_instance_refresh_failure_still_publishes_automatic_backup() {
    let (root, storage, id) = fixture("terraria").await;
    let mut details = read_instance_details(&storage.paths, &id).await.unwrap();
    details.auto_backup_on_stop = true;
    let saves = Path::new(&details.saves_path);
    fs::create_dir_all(saves).unwrap();
    let world = saves.join("world.fixture");
    fs::write(&world, b"stopped world bytes").unwrap();

    let error = finish_manual_stop(&storage, &details, async {
        let backups = app_storage::list_instance_backups(&storage.paths, &id)
            .await
            .unwrap();
        assert_eq!(backups.len(), 1, "backup must publish before refreshing");
        assert_eq!(
            fs::read(Path::new(&backups[0].backup_path).join("saves/world.fixture")).unwrap(),
            b"stopped world bytes"
        );
        Err("injected list refresh failure".into())
    })
    .await
    .unwrap_err();

    assert!(error.contains("The server stopped"));
    assert!(error.contains("injected list refresh failure"));
    assert!(!error.contains("Automatic backup also failed"));
    assert_eq!(fs::read(&world).unwrap(), b"stopped world bytes");
    let log = fs::read_to_string(storage.paths.app_log_path()).unwrap();
    assert!(log.contains("instance.stop.auto_backup_created"));
    assert!(log.contains("instance.stop.refresh_failed"));
    assert!(!log.contains("instance.stop.auto_backup_failed"));
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn tabletop_simulator_stop_skips_stale_backup_requests_without_logging_a_result() {
    let (root, storage, id) = fixture("tabletopsimulator").await;
    let mut details = read_instance_details(&storage.paths, &id).await.unwrap();
    assert!(!details.auto_backup_on_stop);
    details.auto_backup_on_stop = true;
    for source in [
        InstanceShutdownSource::Manual,
        InstanceShutdownSource::AppExit,
    ] {
        assert!(
            backup_after_stop(&storage, &details, source)
                .await
                .is_none()
        );
    }
    let log_path = storage.paths.app_log_path();
    if log_path.try_exists().unwrap() {
        assert!(
            !fs::read_to_string(log_path)
                .unwrap()
                .contains("instance.stop.auto_backup_")
        );
    }
    assert!(
        app_storage::list_instance_backups(&storage.paths, &id)
            .await
            .unwrap()
            .is_empty()
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn disabled_automatic_backup_returns_no_warning_or_backup() {
    let (root, storage, id) = fixture("terraria").await;
    let mut details = read_instance_details(&storage.paths, &id).await.unwrap();
    details.auto_backup_on_stop = false;
    assert!(
        backup_after_stop(&storage, &details, InstanceShutdownSource::Manual)
            .await
            .is_none()
    );
    assert!(
        app_storage::list_instance_backups(&storage.paths, &id)
            .await
            .unwrap()
            .is_empty()
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn stop_cancelled_start_keeps_cleanup_survivor_record_and_reports_failure() {
    let (root, storage, id) = fixture("terraria").await;
    let state = DesktopState::from_storage(&storage);
    let reservation = match state.try_reserve_runtime_start(&id, "manual").unwrap() {
        RuntimeStartReservationAttempt::Reserved(reservation) => reservation,
        other => panic!("unexpected reservation: {other:?}"),
    };
    let cancellation = state
        .request_runtime_start_cancellation(&id)
        .unwrap()
        .unwrap();
    let active = mark_instance_process_started_with_identity(
        &storage.paths,
        &StartedInstanceProcess {
            instance_id: &id,
            session_id: Some("cleanup-survivor"),
            process_key: "main",
            display_name: "Retained cleanup survivor",
            pid: u32::MAX,
            log_path: "fixture.log",
            is_primary: true,
        },
        None,
    )
    .await
    .unwrap();
    drop(reservation);
    let error = cancel_startup(&state, &storage, &id, cancellation)
        .await
        .unwrap_err();
    assert!(error.contains("could not confirm complete process cleanup"));
    assert_eq!(
        read_active_instance_run(&storage.paths, &id)
            .await
            .unwrap()
            .unwrap()
            .run_id,
        active.run_id
    );
    assert!(
        !fs::read_to_string(storage.paths.app_log_path())
            .unwrap()
            .contains("\"instance.startup.cancelled\"")
    );
    drop(state);
    fs::remove_dir_all(root).unwrap();
}
