use super::*;

#[derive(Clone, Copy)]
pub(super) enum Retirement {
    Archive,
    Delete,
}

impl Retirement {
    fn name(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Delete => "delete",
        }
    }

    fn running_error(self) -> &'static str {
        match self {
            Self::Archive => "Stop the server before archiving the instance.",
            Self::Delete => "Stop the server before deleting the instance.",
        }
    }
}

#[tauri::command]
pub async fn archive_instance_record<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    instance_id: String,
) -> Result<app_core::InstanceArchiveResult, String> {
    retire_instance(
        app,
        instance_id,
        Retirement::Archive,
        |paths, id, _install| async move { app_storage::archive_instance(&paths, &id).await },
    )
    .await
}

#[tauri::command]
pub async fn delete_instance_record<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    instance_id: String,
) -> Result<app_core::InstanceDeletionResult, String> {
    retire_instance(
        app,
        instance_id,
        Retirement::Delete,
        |paths, id, install| async move {
            let mut result = app_storage::delete_instance(&paths, &id).await?;
            result.program_cleanup =
                super::commands_mods::after_instance_deletion(&paths, &result.module_id, &install)
                    .await;
            Ok(result)
        },
    )
    .await
}

pub(super) async fn retire_instance<R, T, F, Fut>(
    app: tauri::AppHandle<R>,
    instance_id: String,
    action: Retirement,
    retire: F,
) -> Result<T, String>
where
    R: tauri::Runtime,
    T: Serialize + Send + 'static,
    F: FnOnce(
            app_storage::StoragePaths,
            String,
            std::sync::Arc<app_steamcmd::GameInstallLifecycleGuard>,
        ) -> Fut
        + Send
        + 'static,
    Fut: std::future::Future<Output = Result<T, app_storage::StorageError>> + Send + 'static,
{
    let state = app.state::<DesktopState>();
    let operation = state.begin_storage_context_operation("instance retirement")?;
    let lease = state.storage_management.acquire()?;
    let storage = state.bootstrap_storage()?;
    let event = format!("instance.{}", action.name());
    append_desktop_app_log(
        &storage,
        "info",
        &format!("{event}.request"),
        "Instance retirement requested",
        json!({ "instance_id": instance_id, "operation": action.name() }),
    );
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;
    reconcile_runtime_state(&state).await?;
    let instance = state.acquire_instance_mutation(&instance_id).await;
    let tracked = state
        .runtime_supervisor
        .lock()
        .map_err(|_| "Runtime supervisor lock poisoned")?
        .is_tracked(&instance_id);
    if tracked
        || state
            .pending_runtime_start_instance_ids()?
            .contains(&instance_id)
    {
        append_desktop_app_log(
            &storage,
            "error",
            &format!("{event}.blocked_running"),
            action.running_error(),
            json!({ "instance_id": instance_id }),
        );
        return Err(action.running_error().into());
    }
    // A retried deletion may already have removed its active database row. The
    // storage transaction validates the durable intent as well as process state.
    let install = std::sync::Arc::new(
        super::commands_storage_lifecycle::acquire_retirement(
            &state.install_locks,
            &storage.paths,
            &instance_id,
        )
        .await?,
    );
    let paths = storage.paths.clone();
    let worker_id = instance_id.clone();
    let worker_app = app.clone();
    spawn_storage_context_task(&operation, async move {
        let _guards = (lease, instance, install.clone());
        let result = retire(paths, worker_id, install).await;
        let state = worker_app.state::<DesktopState>();

        // Cleanup can fail after removing the active row. Only that ambiguous
        // case needs another storage read before retiring the cached instance.
        state.live_player_registry.invalidate_instance(&instance_id);
        let removed = if result.is_ok() {
            Ok(true)
        } else {
            list_instances(&storage.paths)
                .await
                .map(|rows| !rows.iter().any(|row| row.id == instance_id))
        };
        // Restoration reuses the ID. Revoke work owned by the old instance
        // before releasing its mutation lock, including an already claimed retry.
        let (cancelled, refreshed) = match removed {
            Ok(true) => {
                let cancelled = cancel_retired_starts(&state, &instance_id);
                let refreshed = mutate_app_state(&state, |app| {
                    app.instances.retain(|row| row.id != instance_id);
                    app.snapshot.running_instances = app
                        .instances
                        .iter()
                        .filter(|row| matches!(row.status, InstanceStatus::Running))
                        .count();
                });
                (cancelled, refreshed)
            }
            Ok(false) => (Ok(()), Ok(())),
            Err(error) => (Ok(()), Err(error.to_string())),
        };
        let result = result.map_err(|error| {
            let message = error.to_string();
            append_desktop_app_log(
                &storage,
                "error",
                &format!("{event}.failed"),
                &message,
                json!({ "instance_id": instance_id, "refresh_error": refreshed.as_ref().err(),
                    "cancellation_error": cancelled.as_ref().err() }),
            );
            logged_error_message(&storage, message)
        })?;
        append_desktop_app_log(
            &storage,
            if refreshed.is_ok() { "info" } else { "warn" },
            &format!("{event}.success"),
            "Instance retirement completed",
            json!({ "instance_id": instance_id, "result": result,
                "refresh_error": refreshed.as_ref().err(),
                "cancellation_error": cancelled.as_ref().err() }),
        );
        cancelled.map_err(|error| {
            format!(
                "Instance {} completed, but cancelling automatic starts failed: {error}",
                action.name()
            )
        })?;
        Ok(result)
    })
    .await
    .map_err(|error| format!("Instance {} task failed: {error}", action.name()))?
}

pub(super) fn cancel_retired_starts(state: &DesktopState, instance_id: &str) -> Result<(), String> {
    state
        .runtime_restart_scheduler
        .lock()
        .map_err(|_| "runtime restart scheduler lock poisoned")?
        .invalidate(instance_id);
    state.autostart.cancel(instance_id)
}
