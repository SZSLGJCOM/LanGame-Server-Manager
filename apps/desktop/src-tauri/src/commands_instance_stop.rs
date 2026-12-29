use super::commands_runtime_lifecycle::{
    InstanceRunConflict, InstanceShutdownSource, dst_lifecycle, load_module_shutdown_specs,
    request_instance_graceful_shutdown, stop_active_instance_processes,
};
use super::runtime_exit::{RecoveryBackup, StopRunError, conan_recovery_exit};
use super::*;

#[cfg(test)]
#[path = "commands_instance_stop_tests.rs"]
mod tests;

async fn cancel_startup(
    state: &DesktopState,
    storage: &StorageBootstrap,
    instance_id: &str,
    cancellation: Arc<crate::state::RuntimeStartControl>,
) -> Result<StopInstanceResult, String> {
    append_desktop_app_log(
        storage,
        "info",
        "instance.startup.cancel_requested",
        "Cancelling this startup and waiting for its owned workers and processes to exit.",
        json!({"instance_id": instance_id}),
    );
    // Cancellation is signalled before acquiring the mutation lock held by the
    // startup worker. Its last lease releases only after cleanup has settled.
    cancellation
        .wait_until_settled(Duration::from_secs(120))
        .await?;
    let _instance_lock = state.acquire_instance_mutation(instance_id).await;
    if state
        .pending_runtime_start_instance_ids()?
        .iter()
        .any(|id| id == instance_id)
    {
        return Err("A newer startup owns this instance; the cancelled request did not stop that replacement.".into());
    }
    if read_active_instance_run(&storage.paths, instance_id)
        .await
        .map_err(|error| error.to_string())?
        .is_some()
        || state
            .runtime_supervisor
            .lock()
            .map_err(|_| "runtime supervisor lock poisoned")?
            .is_tracked(instance_id)
    {
        return Err("Startup cancellation could not confirm complete process cleanup; surviving processes remain managed.".into());
    }
    let instances = list_instances(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;
    let summary = instances
        .iter()
        .find(|instance| instance.id == instance_id)
        .cloned()
        .ok_or("Cancelled instance is no longer present")?;
    update_desktop_state_instances(state, instances)?;
    append_desktop_app_log(
        storage,
        "info",
        "instance.startup.cancelled",
        "Startup cancelled and its resources released. No graceful world save was claimed.",
        json!({"instance_id": instance_id}),
    );
    Ok(StopInstanceResult {
        summary,
        outcome: app_core::StopInstanceOutcome::StartupCancelled,
        auto_backup_error: None,
        run_id: None,
        session_id: None,
        pid: None,
        log_path: None,
        exit_code: None,
        process_count: 0,
        processes: Vec::new(),
    })
}

// Both native Windows pipe writes and ConPTY input have a two-second budget.
// Wait only for an already accepted writer; the final exit watchdog still owns
// the overall deadline, including workers delayed before their native write.
const PENDING_STDIN_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
const PENDING_STDIN_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Callers hold the instance mutation lock. Every stop uses the same ordered
/// save/graceful-stop path, regardless of whether a desktop is still attached.
pub(super) async fn stop_run<L: StorageContextTaskLease>(
    state: &DesktopState,
    storage: &StorageBootstrap,
    storage_lease: &L,
    details: &InstanceDetails,
    active_run: &ActiveInstanceRun,
    shutdown: Option<&ModuleShutdownSpec>,
    source: InstanceShutdownSource,
) -> Result<Vec<app_core::StoppedProcess>, StopRunError> {
    wait_for_pending_stdin(
        state,
        &details.summary.id,
        active_run.run_id,
        active_run.session_id.as_deref(),
    )
    .await?;
    request_instance_graceful_shutdown(state, storage, storage_lease, details, shutdown, source)
        .await?;
    if details.summary.module_id == "dontstarve" {
        return dst_lifecycle::finish_confirmed_stop(
            state,
            storage,
            &details.summary.id,
            active_run,
        )
        .await;
    }
    let mut result = stop_active_instance_processes(
        state,
        storage,
        storage_lease,
        &details.summary.id,
        active_run,
    )
    .await;
    // Conan can crash during native teardown after closing its database.
    // Keep the failed stop and its original exit code even if a copy verifies.
    if details.summary.module_id == "conanexiles"
        && details.auto_backup_on_stop
        && let Err(StopRunError::AbnormalExit {
            issues,
            active_process_count: 0,
            recovery,
            ..
        }) = &mut result
        && let [issue] = issues.as_slice()
        && conan_recovery_exit(issue.exit_code)
    {
        *recovery = Some(match source {
            InstanceShutdownSource::Manual => {
                backup_after_crash(storage, &details.summary.id).await
            }
            InstanceShutdownSource::AppExit => RecoveryBackup::Deferred(Box::new(details.clone())),
        });
    }
    result
}

pub(super) async fn backup_after_crash(storage: &StorageBootstrap, id: &str) -> RecoveryBackup {
    match app_storage::create_conan_recovery_backup(&storage.paths, id).await {
        Ok(backup) => {
            append_desktop_app_log(
                storage,
                "info",
                "instance.stop.recovery_backup_created",
                "Conan recovery copy passed SQLite quick_check. Latest player progress is unconfirmed.",
                json!({"instance_id": id, "backup_id": backup.backup_id}),
            );
            RecoveryBackup::Created
        }
        Err(error) => {
            append_desktop_app_log(
                storage,
                "error",
                "instance.stop.recovery_backup_failed",
                &error.to_string(),
                json!({"instance_id": id}),
            );
            RecoveryBackup::Failed
        }
    }
}

async fn wait_for_pending_stdin(
    state: &DesktopState,
    instance_id: &str,
    run_id: i64,
    session_id: Option<&str>,
) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + PENDING_STDIN_DRAIN_TIMEOUT;
    loop {
        let pending = state
            .runtime_supervisor
            .lock()
            .map_err(|_| String::from("runtime supervisor lock poisoned"))?
            .has_pending_command_dispatches(instance_id, run_id, session_id)
            .map_err(|error| error.to_string())?;
        if !pending {
            return Ok(());
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Err(format!(
                "Instance `{instance_id}` still has an accepted stdin write after two seconds; save/stop commands were not dispatched."
            ));
        }
        tokio::time::sleep_until((now + PENDING_STDIN_POLL_INTERVAL).min(deadline)).await;
    }
}

/// Back up only after stop, following the instance's existing operator policy.
/// Game save commands belong to stop_run and are independent of this archive.
pub(super) async fn backup_after_stop(
    storage: &StorageBootstrap,
    details: &InstanceDetails,
    source: InstanceShutdownSource,
) -> Option<String> {
    if !details.auto_backup_on_stop
        || !app_storage::supports_instance_save_backups(&details.summary.module_id)
    {
        return None;
    }
    match create_instance_auto_stop_backup_snapshot(&storage.paths, &details.summary.id).await {
        Ok(backup) => {
            append_desktop_app_log(
                storage,
                "info",
                "instance.stop.auto_backup_created",
                "Automatic save backup created after stop.",
                json!({
                    "instance_id": details.summary.id,
                    "instance_name": details.summary.name,
                    "source": source.as_str(),
                    "backup_id": backup.backup_id,
                    "backup_path": backup.backup_path,
                    "file_count": backup.file_count,
                    "total_bytes": backup.total_bytes,
                    "retention_count": details.backup_retention_count,
                }),
            );
            None
        }
        Err(error) => {
            let message = error.to_string();
            append_desktop_app_log(
                storage,
                "error",
                "instance.stop.auto_backup_failed",
                &message,
                json!({"instance_id": details.summary.id, "source": source.as_str()}),
            );
            Some(message)
        }
    }
}

async fn finish_manual_stop(
    storage: &StorageBootstrap,
    details: &InstanceDetails,
    refresh_summary: impl std::future::Future<Output = Result<InstanceSummary, String>>,
) -> Result<(InstanceSummary, Option<String>), String> {
    // The process has already stopped. A failed UI-state refresh must not skip
    // the operator's automatic backup policy or conceal a backup failure.
    let auto_backup_error =
        backup_after_stop(storage, details, InstanceShutdownSource::Manual).await;
    let summary = refresh_summary.await.map_err(|refresh_error| {
        let mut message =
            format!("The server stopped, but refreshing the server list failed: {refresh_error}");
        if let Some(error) = &auto_backup_error {
            message.push_str(&format!(". Automatic backup also failed: {error}"));
        }
        append_desktop_app_log(
            storage,
            "error",
            "instance.stop.refresh_failed",
            &message,
            json!({"instance_id": details.summary.id, "auto_backup_error": auto_backup_error}),
        );
        message
    })?;
    Ok((summary, auto_backup_error))
}

pub(super) async fn stop_instance(
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
    expected_instance: Option<InstanceDetails>,
    startup_attempt_id: Option<String>,
) -> Result<StopInstanceResult, String> {
    stop_if_running(state, &instance_id, expected_instance, startup_attempt_id)
        .await?
        .ok_or_else(|| InstanceRunConflict::NotRunning.into_error(&instance_id))
}

fn cancel_automatic_starts(state: &DesktopState, instance_id: &str) -> Result<(), String> {
    state
        .runtime_restart_scheduler
        .lock()
        .map_err(|_| "runtime restart scheduler lock poisoned")?
        .request_stop(instance_id);
    state.autostart.cancel(instance_id)
}

/// Cluster stop treats an idle member as a no-op only after cancelling pending
/// starts and checking the current run under its mutation lock.
pub(super) async fn stop_if_running(
    state: tauri::State<'_, DesktopState>,
    instance_id: &str,
    expected_instance: Option<InstanceDetails>,
    startup_attempt_id: Option<String>,
) -> Result<Option<StopInstanceResult>, String> {
    if expected_instance.is_none() && startup_attempt_id.is_none() {
        cancel_automatic_starts(&state, instance_id)?;
    }
    let storage_context_operation = state.begin_storage_context_operation("runtime stop")?;
    let cancellation = if expected_instance.is_none() {
        state.request_runtime_start_cancellation_for_attempt(
            instance_id,
            startup_attempt_id.as_deref(),
        )?
    } else {
        None
    };
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(cancellation) = cancellation {
        return cancel_startup(&state, &storage, instance_id, cancellation)
            .await
            .map(Some);
    }
    reconcile_runtime_state(&state).await?;
    let _instance_lock = state.acquire_instance_mutation(instance_id).await;

    if let Some(attempt_id) = startup_attempt_id.as_deref() {
        state.validate_runtime_start_attempt(instance_id, attempt_id)?;
        cancel_automatic_starts(&state, instance_id)?;
    }

    let Some(active_run) = read_active_instance_run(&storage.paths, instance_id)
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let details = read_instance_details(&storage.paths, instance_id)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(expected) = expected_instance {
        if serde_json::to_value(&details).map_err(|error| error.to_string())?
            != serde_json::to_value(&expected).map_err(|error| error.to_string())?
        {
            return Err(
                "The server changed after the stop preview. Request a new confirmation.".into(),
            );
        }
        cancel_automatic_starts(&state, instance_id)?;
    }
    let shutdown_by_module = load_module_shutdown_specs(&storage, InstanceShutdownSource::Manual);
    let shutdown = shutdown_by_module.get(&details.summary.module_id);

    append_desktop_app_log(
        &storage,
        "info",
        "instance.stop.started",
        "Stopping managed instance with its declared shutdown strategy.",
        json!({
            "instance_id": instance_id,
            "instance_name": details.summary.name.as_str(),
            "module_id": details.summary.module_id.as_str(),
            "has_shutdown_strategy": shutdown.is_some(),
        }),
    );

    let stop_result = stop_run(
        &state,
        &storage,
        &storage_context_operation,
        &details,
        &active_run,
        shutdown,
        InstanceShutdownSource::Manual,
    )
    .await;
    let stopped_processes = match stop_result {
        Ok(stopped) => stopped,
        Err(error) => {
            append_desktop_app_log(
                &storage,
                "error",
                error.log_event(),
                &error.to_string(),
                json!({
                    "instance_id": instance_id,
                    "instance_name": details.summary.name.as_str(),
                    "module_id": details.summary.module_id.as_str(),
                }),
            );
            return Err(error.into_command_error(&details));
        }
    };

    let (summary, auto_backup_error) = finish_manual_stop(&storage, &details, async {
        let instances = list_instances(&storage.paths)
            .await
            .map_err(|error| error.to_string())?;
        let summary = find_instance_summary(&instances, instance_id)
            .ok_or_else(|| format!("Instance `{instance_id}` disappeared after stopping"))?;
        update_state_instances(&state, instances)?;
        Ok(summary)
    })
    .await?;

    let primary_process = stopped_processes
        .iter()
        .find(|process| process.run_id == active_run.run_id)
        .or_else(|| stopped_processes.first())
        .cloned();

    let result = StopInstanceResult {
        summary,
        outcome: app_core::StopInstanceOutcome::Stopped,
        auto_backup_error,
        run_id: Some(active_run.run_id),
        session_id: active_run.session_id.clone(),
        pid: primary_process.as_ref().and_then(|process| process.pid),
        log_path: primary_process
            .as_ref()
            .and_then(|process| process.log_path.clone()),
        exit_code: primary_process
            .as_ref()
            .and_then(|process| process.exit_code),
        process_count: stopped_processes.len(),
        processes: stopped_processes,
    };

    append_desktop_app_log(
        &storage,
        "info",
        "instance.stop.completed",
        "Managed instance stopped successfully.",
        json!({
            "instance_id": instance_id,
            "instance_name": details.summary.name.as_str(),
            "module_id": details.summary.module_id.as_str(),
            "process_count": result.process_count,
        }),
    );

    Ok(Some(result))
}
