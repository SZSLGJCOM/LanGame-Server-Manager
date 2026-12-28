#![cfg(test)]

use super::*;
use crate::commands::commands_runtime_lifecycle::shutdown_instances_and_drain_storage;
use crate::state::DesktopState;
use app_core::{CreateInstanceInput, InstanceStatus, InstanceSummary};
use app_modules::discover_modules;
use app_storage::{
    StartedInstanceProcess, StoragePaths, create_instance, initialize_database,
    mark_instance_process_started_with_identity, read_instance_details,
    read_instance_runtime_overview, sync_modules,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tauri::Manager;

struct Fixture {
    root: PathBuf,
    storage: StorageBootstrap,
    summary: InstanceSummary,
}

impl Fixture {
    async fn new() -> Self {
        Self::for_module("dontstarve").await
    }

    async fn for_module(module_id: &str) -> Self {
        let root = std::env::temp_dir().join(format!("lg-exit-reconcile-{}", uuid::Uuid::new_v4()));
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let paths = StoragePaths {
            app_data_root: root.clone(),
            settings_path: root.join("settings.json"),
            database_path: root.join("db/lgs.db"),
            logs_root: root.join("logs"),
            modules_root: workspace.join("modules"),
            migrations_root: workspace.join("migrations"),
            steamcmd_root: root.join("steamcmd"),
            games_root: root.join("games"),
            instances_root: root.join("instances"),
            archives_root: root.join("instances").join(".trash"),
        };
        let mut storage = app_storage::bootstrap_storage_with_paths(paths.clone()).unwrap();
        storage.storage_status = initialize_database(&paths).await.unwrap();
        let descriptors = discover_modules(&paths.modules_root).unwrap();
        let descriptor = descriptors
            .iter()
            .find(|module| module.summary.id == module_id)
            .unwrap();
        sync_modules(&paths, std::slice::from_ref(descriptor))
            .await
            .unwrap();
        crate::commands::tests::prepare_fake_registered_program(&paths, descriptor)
            .await
            .unwrap();
        let created = create_instance(
            &paths,
            descriptor,
            CreateInstanceInput {
                name: String::from("Exit reconciliation fixture"),
                module_id: module_id.to_owned(),
            },
        )
        .await
        .unwrap();
        Self {
            root,
            summary: created.summary,
            storage,
        }
    }

    async fn process(&self, session: Option<&str>, key: &str) -> ExitedManagedProcess {
        let process = mark_instance_process_started_with_identity(
            &self.storage.paths,
            &StartedInstanceProcess {
                instance_id: &self.summary.id,
                session_id: session,
                process_key: key,
                display_name: key,
                pid: 1234,
                log_path: "isolated-exit-fixture.log",
                is_primary: matches!(key, "master" | "main"),
            },
            None,
        )
        .await
        .unwrap();
        ExitedManagedProcess {
            summary: self.summary.clone(),
            session_id: session.map(String::from),
            run_id: process.run_id,
            process_key: key.into(),
            display_name: key.into(),
            pid: 1234,
            log_path: "isolated-exit-fixture.log".into(),
            is_primary: matches!(key, "master" | "main"),
            exit_code: Some(7),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).expect("remove isolated exit reconciliation fixture");
    }
}

async fn collect_exit(state: &DesktopState, exited: ExitedManagedProcess) {
    let queue = &state.runtime_reconciliation;
    let id = exited.summary.id.clone();
    let mutation = state.acquire_instance_mutation(&id).await;
    // A cancelled status request left the reaped process awaiting persistence.
    queue
        .collect(
            queue.acquire().await,
            state
                .begin_storage_context_operation("reconciliation")
                .unwrap(),
            HashMap::from([(id.clone(), Arc::new(mutation))]),
            move || Ok((vec![exited], Vec::new())),
        )
        .await
        .unwrap();
    assert!(state.try_acquire_instance_mutation(&id).await.is_none());
}

async fn app_with_collected_exit() -> (Fixture, tauri::App<tauri::test::MockRuntime>) {
    let fixture = Fixture::new().await;
    let exited = fixture.process(Some("current"), "master").await;
    let app = tauri::test::mock_builder()
        .manage(DesktopState::from_storage(&fixture.storage))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    collect_exit(&app.state::<DesktopState>(), exited).await;
    (fixture, app)
}

#[tokio::test]
async fn runtime_reconciliation_backs_up_only_the_timed_out_conan_run_once()
-> Result<(), Box<dyn std::error::Error>> {
    use super::super::reconcile_runtime_state;
    use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

    let fixture = Fixture::for_module("conanexiles").await;
    let paths = &fixture.storage.paths;
    let id = &fixture.summary.id;
    let mut db =
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&paths.database_path))
            .await?;
    sqlx::query("UPDATE instances SET auto_backup_on_stop=1 WHERE id=?1")
        .bind(id)
        .execute(&mut db)
        .await?;
    db.close().await?;
    let saves = PathBuf::from(read_instance_details(paths, id).await?.saves_path);
    fs::create_dir_all(&saves)?;
    let mut world = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(saves.join("game_0.db"))
            .create_if_missing(true),
    )
    .await?;
    sqlx::query("CREATE TABLE actor_position (id INTEGER PRIMARY KEY)")
        .execute(&mut world)
        .await?;
    world.close().await?;

    let app = tauri::test::mock_builder()
        .manage(DesktopState::from_storage(&fixture.storage))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))?;
    let state = app.state::<DesktopState>();
    state
        .runtime_restart_scheduler
        .lock()
        .unwrap()
        .request_stop(id);
    let mut unsent = fixture.process(Some("unsent"), "main").await;
    unsent.exit_code = Some(777_003);
    collect_exit(&state, unsent).await;
    reconcile_runtime_state(&state).await?;
    assert!(
        app_storage::list_instance_backups(paths, id)
            .await?
            .is_empty()
    );

    let mut late = fixture.process(Some("late"), "main").await;
    late.exit_code = Some(777_003);
    state
        .runtime_restart_scheduler
        .lock()
        .unwrap()
        .record_stop_timeout(id, late.run_id);
    collect_exit(&state, late.clone()).await;
    reconcile_runtime_state(&state).await?;
    // Recovery holds this instance until the checked copy is published.
    drop(state.acquire_instance_mutation(id).await);
    let last = app_storage::read_latest_instance_run(paths, id)
        .await?
        .unwrap();
    assert!(last.crash_flag);
    assert_eq!(last.exit_code, Some(777_003));
    let backups = app_storage::list_instance_backups(paths, id).await?;
    assert_eq!(backups.len(), 1);
    assert!(backups[0].crash_recovery);

    collect_exit(&state, late).await;
    reconcile_runtime_state(&state).await?;
    let mut replacement = fixture.process(Some("replacement"), "main").await;
    replacement.exit_code = Some(777_003);
    collect_exit(&state, replacement).await;
    reconcile_runtime_state(&state).await?;
    let after = app_storage::list_instance_backups(paths, id).await?;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].backup_id, backups[0].backup_id);
    Ok(())
}

#[tokio::test]
async fn runtime_reconciliation_shutdown_settles_collected_exits_before_waiting_for_instance_locks()
{
    let (fixture, app) = app_with_collected_exit().await;
    let state = app.state::<DesktopState>();
    let queue = &state.runtime_reconciliation;
    let id = &fixture.summary.id;
    assert!(state.begin_app_shutdown(false).unwrap());
    let (stop, storage) = tokio::time::timeout(
        Duration::from_secs(5),
        shutdown_instances_and_drain_storage(app.handle()),
    )
    .await
    .expect("shutdown waited on the pending exit's own instance lock or storage lease");
    stop.unwrap();
    let _exclusive = storage.unwrap();
    assert!(queue.next().unwrap().is_none());
    let overview = read_instance_runtime_overview(&fixture.storage.paths, id)
        .await
        .unwrap();
    assert_eq!(overview.recent_runs[0].processes[0].exit_code, Some(7));
}

#[tokio::test]
async fn runtime_reconciliation_shutdown_rejects_failed_writes_without_waiting_on_the_batch() {
    let (fixture, app) = app_with_collected_exit().await;
    let state = app.state::<DesktopState>();
    let pool = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(&fixture.storage.paths.database_path),
    )
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER reject_exit BEFORE UPDATE OF exit_code ON instance_runs
         BEGIN SELECT RAISE(ABORT, 'exit write failed'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    for final_exit in [false, true] {
        assert!(state.begin_app_shutdown(final_exit).unwrap());
        let (stop, storage) = tokio::time::timeout(
            Duration::from_secs(5),
            shutdown_instances_and_drain_storage(app.handle()),
        )
        .await
        .expect("a failed exit write must not block shutdown on its own lease");
        let error = storage
            .err()
            .expect("an uncommitted exit must block installation");
        assert!(error.contains("exit write failed"), "{error}");
        assert!(
            !state
                .runtime_reconciliation
                .next()
                .unwrap()
                .unwrap()
                .persisted
        );
        if final_exit {
            let error = stop.unwrap_err();
            assert!(error.contains(&fixture.summary.id), "{error}");
        } else {
            stop.unwrap();
            assert!(state.release_app_shutdown_for_retry().unwrap());
            assert!(state.begin_storage_context_operation("retry").is_ok());
        }
    }
}

#[tokio::test]
async fn runtime_reconciliation_persists_the_current_exit() {
    let fixture = Fixture::new().await;
    let exited = fixture.process(Some("current"), "master").await;
    assert!(
        persist_current_exit(&fixture.storage, &exited, true)
            .await
            .unwrap()
    );
    assert!(
        list_active_instance_runs(&fixture.storage.paths)
            .await
            .unwrap()
            .is_empty()
    );
    let overview = read_instance_runtime_overview(&fixture.storage.paths, &fixture.summary.id)
        .await
        .unwrap();
    let process = &overview.recent_runs[0].processes[0];
    assert_eq!(process.run_id, exited.run_id);
    assert_eq!(process.exit_code, Some(7));
    assert!(process.crash_flag);
}

#[tokio::test]
async fn runtime_reconciliation_does_not_rewrite_an_already_persisted_exit() {
    let fixture = Fixture::new().await;
    let exited = fixture.process(Some("current"), "master").await;
    assert!(
        persist_current_exit(&fixture.storage, &exited, true)
            .await
            .unwrap()
    );
    let before = read_instance_runtime_overview(&fixture.storage.paths, &fixture.summary.id)
        .await
        .unwrap();
    assert!(
        !persist_current_exit(&fixture.storage, &exited, true)
            .await
            .unwrap()
    );
    let mut conflicting_replay = exited.clone();
    conflicting_replay.exit_code = Some(0);
    assert!(
        !persist_current_exit(&fixture.storage, &conflicting_replay, false)
            .await
            .unwrap()
    );
    let after = read_instance_runtime_overview(&fixture.storage.paths, &fixture.summary.id)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(after.recent_runs).unwrap(),
        serde_json::to_value(before.recent_runs).unwrap()
    );
}

#[tokio::test]
async fn runtime_reconciliation_old_exit_does_not_overwrite_a_new_session() {
    let fixture = Fixture::new().await;
    let old = fixture.process(Some("old"), "master").await;
    let current = fixture.process(Some("replacement"), "master").await;
    assert!(
        !persist_current_exit(&fixture.storage, &old, true)
            .await
            .unwrap()
    );
    let active = list_active_instance_runs(&fixture.storage.paths)
        .await
        .unwrap();
    assert!(active.iter().any(|run| run.run_id == old.run_id));
    assert!(active.iter().any(|run| run.run_id == current.run_id));
    let details = read_instance_details(&fixture.storage.paths, &fixture.summary.id)
        .await
        .unwrap();
    assert!(matches!(details.summary.status, InstanceStatus::Running));
    assert_eq!(
        details.active_run.unwrap().session_id.as_deref(),
        Some("replacement")
    );
}

#[tokio::test]
async fn runtime_reconciliation_allows_other_shards_in_the_same_session() {
    use super::super::{reconcile_untracked_runs, untracked_runs};

    let fixture = Fixture::new().await;
    let state = DesktopState::from_storage(&fixture.storage);
    let master = fixture.process(Some("shared"), "master").await;
    let caves = fixture.process(Some("shared"), "caves").await;
    let mutation = state.acquire_instance_mutation(&fixture.summary.id).await;
    let snapshot = untracked_runs(&state, &fixture.storage).await.unwrap();
    assert_eq!(snapshot.len(), 2);
    assert!(
        persist_current_exit(&fixture.storage, &caves, true)
            .await
            .unwrap()
    );
    reconcile_untracked_runs(&state, &fixture.storage, snapshot.clone())
        .await
        .unwrap();
    let active = list_active_instance_runs(&fixture.storage.paths)
        .await
        .unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].run_id, master.run_id);

    // The old snapshot still shows both shards running. Only Master is stale.
    drop(mutation);
    reconcile_untracked_runs(&state, &fixture.storage, snapshot)
        .await
        .unwrap();
    let overview = read_instance_runtime_overview(&fixture.storage.paths, &fixture.summary.id)
        .await
        .unwrap();
    let processes = &overview.recent_runs[0].processes;
    let saved = processes
        .iter()
        .find(|run| run.run_id == caves.run_id)
        .unwrap();
    assert_eq!(saved.exit_code, Some(7));
    assert!(saved.crash_flag);
    let stale = processes
        .iter()
        .find(|run| run.run_id == master.run_id)
        .unwrap();
    assert_eq!(stale.status, "stopped");
    assert_eq!(stale.exit_code, None);
}

#[tokio::test]
async fn runtime_reconciliation_without_a_session_uses_exact_run_identity() {
    let fixture = Fixture::new().await;
    let first = fixture.process(None, "master").await;
    assert!(
        persist_current_exit(&fixture.storage, &first, true)
            .await
            .unwrap()
    );
    let old = fixture.process(None, "master").await;
    let current = fixture.process(None, "master").await;
    assert!(
        !persist_current_exit(&fixture.storage, &old, true)
            .await
            .unwrap()
    );
    let active = list_active_instance_runs(&fixture.storage.paths)
        .await
        .unwrap();
    assert!(active.iter().any(|run| run.run_id == current.run_id));
}
