use super::*;
use app_core::DragonwildsBanRoster;

#[tauri::command]
pub async fn read_instance_dragonwilds_bans(
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
) -> Result<DragonwildsBanRoster, String> {
    let operation = state.begin_storage_context_operation("Dragonwilds saved ban roster read")?;
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;
    let permit = state.acquire_instance_mutation(&instance_id).await;
    let instance = read_instance_details(&storage.paths, &instance_id)
        .await
        .map_err(|error| error.to_string())?;
    if instance.summary.module_id != "runescapedragonwilds" {
        return Err("The saved ban roster requires a Dragonwilds instance.".into());
    }
    spawn_roster_read(&operation, permit, move || {
        let root = app_storage::resolve_instance_runtime_root(
            super::commands_program_storage::instance_root(&instance)?,
        )
        .map_err(|error| error.to_string())?;
        app_storage::read_dragonwilds_ban_roster(&root, &instance.summary.id)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|_| "The Dragonwilds saved ban roster worker failed.".to_owned())?
}

fn spawn_roster_read<T: Send + 'static>(
    operation: &StorageContextOperationGuard,
    permit: tokio::sync::OwnedMutexGuard<()>,
    read: impl FnOnce() -> T + Send + 'static,
) -> tokio::task::JoinHandle<T> {
    spawn_blocking_storage_context_task(operation, move || {
        // A cancelled UI/LAN waiter cannot release either the instance permit
        // or storage context while runtime-path resolution or file I/O continues.
        let _permit = permit;
        read()
    })
}

#[tauri::command]
pub async fn ban_stopped_dragonwilds_player(
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
    account_id: String,
) -> Result<app_core::ExecuteInstancePlayerActionResult, String> {
    let operation = state.begin_storage_context_operation("Dragonwilds saved ban")?;
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|e| e.to_string())?;
    reconcile_runtime_state(&state).await?;
    let permit = state.acquire_instance_mutation(&instance_id).await;
    let details = read_instance_details(&storage.paths, &instance_id)
        .await
        .map_err(|e| e.to_string())?;
    let result = set_stopped_ban(
        &operation,
        permit,
        storage.paths.clone(),
        details,
        account_id,
        true,
    )
    .await;
    append_desktop_app_log(
        &storage,
        if result.is_ok() { "info" } else { "warning" },
        "instance.dragonwilds.saved_ban",
        "Dragonwilds saved ban edit",
        json!({"instance_id": instance_id, "outcome": if result.is_ok() { "persisted" } else { "failed_or_unknown" }}),
    );
    Ok(app_core::ExecuteInstancePlayerActionResult {
        action_id: "ban_player".into(),
        status: app_core::RuntimeLivePlayerActionStatus::Sent,
        executed_at_unix_ms: state.live_player_registry.now_unix_ms(),
        summary: result?,
    })
}

pub(super) async fn set_stopped_ban(
    operation: &StorageContextOperationGuard,
    permit: tokio::sync::OwnedMutexGuard<()>,
    paths: app_storage::StoragePaths,
    details: InstanceDetails,
    account_id: String,
    banned: bool,
) -> Result<String, String> {
    if details.summary.module_id != "runescapedragonwilds" {
        return Err("Saved Dragonwilds bans require a Dragonwilds instance.".into());
    }
    if account_id.len() != 32
        || !account_id
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
    {
        return Err("A complete lowercase 32-digit EOS account ID is required.".into());
    }
    if !matches!(details.summary.status, app_core::InstanceStatus::Stopped)
        || details.summary.active_process_count != 0
        || details.active_run.is_some()
    {
        return Err("Stop the Dragonwilds instance before editing its saved bans.".into());
    }
    spawn_roster_read(operation, permit, move || {
        let instance_root = super::commands_program_storage::instance_root(&details)?;
        let runtime =
            app_storage::resolve_instance_runtime_root(instance_root).map_err(|e| e.to_string())?;
        super::commands_dragonwilds_player_query::ensure_program_stopped(&runtime)?;
        let backup = app_storage::set_dragonwilds_saved_ban(
            &paths,
            &details.summary.id,
            instance_root,
            &account_id,
            banned,
        )
        .map_err(|e| e.to_string())?;
        let change = if banned { "added" } else { "removed" };
        Ok(format!(
            "Saved ban {change}. It takes effect on the next server start. Original retained at {}.",
            backup.display()
        ))
    })
    .await
    .map_err(|_| {
        "The Dragonwilds saved ban worker failed. Refresh the roster before retrying.".to_owned()
    })?
}

#[cfg(test)]
#[path = "commands_dragonwilds_bans_tests.rs"]
mod tests;
