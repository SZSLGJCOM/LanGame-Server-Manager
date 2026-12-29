use super::commands_dst_world_state::{
    DstWorldStartPreview, acquire_dst_world_preview_permit, validate_dst_world_start_confirmation,
};
use super::commands_stdin_dispatch::{
    RuntimeStdinDispatchBudget, RuntimeStdinDispatchConfirmation, RuntimeStdinWriteCompletion,
    dispatch_managed_stdin_command_with_budget,
};
use super::commands_terraria_world::TerrariaWorldConflict;
use super::runtime_exit::{ProcessExitIssue, StopRunError, stop_exit_issue};
use super::*;
use app_storage::{materialize_instance_configuration_for_start, update_instance_ports};

#[path = "commands_asa_mod_startup.rs"]
mod asa_mod_startup;
#[path = "commands_dragonwilds_lifecycle.rs"]
mod dragonwilds_lifecycle;
#[path = "commands_dst_lifecycle.rs"]
pub(super) mod dst_lifecycle;
#[path = "commands_left4dead2_startup.rs"]
mod left4dead2_startup;
#[path = "commands_runtime_log_stream.rs"]
mod runtime_logs;
#[path = "commands_rust_shutdown.rs"]
pub(super) mod rust_shutdown;
#[path = "commands_shutdown_batch.rs"]
mod shutdown_batch;
#[path = "commands_shutdown_wait.rs"]
mod shutdown_wait;
#[path = "commands_runtime_start_cleanup.rs"]
mod startup_cleanup;
#[path = "commands_startup_log_cursor.rs"]
mod startup_log_cursor;
#[path = "commands_startup_palworld.rs"]
mod startup_palworld;
#[path = "commands_startup_probe.rs"]
mod startup_probe;
#[path = "commands_startup_readiness.rs"]
mod startup_readiness;
#[path = "commands_startup_sources.rs"]
mod startup_sources;
#[path = "commands_startup_versions.rs"]
mod startup_versions;
use super::commands_native_status_readiness as startup_status;
#[cfg(all(test, windows))]
#[path = "commands_windrose_console_fixture.rs"]
mod native_console_fixture;
#[path = "commands_windrose_lifecycle.rs"]
mod windrose_lifecycle;

const APP_EXIT_MAX_ACTIVE_RUN_DRAIN_ATTEMPTS: usize = 128;
const APP_SHUTDOWN_FAILED_EVENT: &str = "app-shutdown-failed";
const APP_STORAGE_DRAIN_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) fn private_runtime_install_root(instance: &InstanceDetails) -> Result<String, String> {
    let config_path = Path::new(&instance.config_file_path);
    let instance_root = config_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| String::from("instance config path has no instance root"))?;
    app_storage::resolve_instance_runtime_root(instance_root)
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|error| error.to_string())
}

async fn check_terraria_world_before_start(
    instance: &InstanceDetails,
    reservation: &RuntimeStartReservationLease,
    fresh_file: Option<&str>,
) -> Result<(), String> {
    if instance.summary.module_id != "terraria" {
        return Ok(());
    }
    let instance = instance.clone();
    let fresh_file = fresh_file.map(str::to_owned);
    spawn_blocking_storage_context_task(reservation, move || match fresh_file {
        Some(name) => super::commands_terraria_world::ensure_fresh_for_start(&instance, &name),
        None => super::commands_terraria_world::ensure_compatible_for_start(&instance),
    })
    .await
    .map_err(|error| format!("Terraria world check failed: {error}"))?
}

fn failed_start_error_with_cleanup(
    primary_error: impl Into<String>,
    cleanup: &SpawnedProcessStopReport,
) -> String {
    let primary_error = primary_error.into();
    match cleanup.issue_summary() {
        Some(issue) => super::commands_asa_startup_budget::mod_failure_with_cleanup_note(
            primary_error,
            &format!("; failed-start cleanup: {issue}"),
        ),
        None => primary_error,
    }
}

fn runtime_start_cancelled_error(instance_id: &str) -> String {
    json!({
        "code": "runtime_start_cancelled",
        "instance_id": instance_id,
        "message": "Server startup was cancelled.",
    })
    .to_string()
}

#[tauri::command]
pub async fn preview_instance_launch(
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
) -> Result<LaunchPlan, String> {
    let storage_context_operation =
        state.begin_storage_context_operation("instance launch preview")?;
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;

    reconcile_runtime_state(&state).await?;
    let instance = commands_storage::read_instance_details_with_runtime_recovery(
        state.inner(),
        &storage_context_operation,
        &storage.paths,
        &instance_id,
    )
    .await?;
    let descriptor = launch_descriptor(&storage, &instance.summary.module_id)?;
    let mut preview = build_instance_launch_preview(&storage.settings, &descriptor, &instance)?;
    app_core::abiotic_output::redact_abiotic_launch_preview(&mut preview);
    Ok(preview)
}

fn launch_descriptor(
    storage: &StorageBootstrap,
    module_id: &str,
) -> Result<ModuleDescriptor, String> {
    app_modules::discover_module(&storage.paths.modules_root, module_id)
        .map_err(|error| error.to_string())?
        .filter(|descriptor| descriptor.summary.id == module_id)
        .ok_or_else(|| format!("module `{module_id}` not found in modules"))
}

pub(super) fn build_instance_launch_preview(
    settings: &app_core::AppSettings,
    descriptor: &ModuleDescriptor,
    instance: &InstanceDetails,
) -> Result<LaunchPlan, String> {
    let private_root = private_runtime_install_root(instance)?;
    let install_root_override = Some(private_root.as_str());
    let module = map_module_details_with_install_state(settings, descriptor, install_root_override);

    let projected = if app_core::ark_maps::is_ark(&instance.summary.module_id) {
        Some(app_core::ark_maps::project_process(instance, None)?)
    } else {
        None
    };
    let mut plan = build_launch_plan_with_override(
        settings,
        &module,
        projected.as_ref().unwrap_or(instance),
        install_root_override,
    )
    .map_err(|error| error.to_string())?;
    plan.uses_private_runtime = super::commands_program_storage::program_mode(instance)?
        == app_storage::InstanceProgramMode::Independent;
    plan.can_update_before_start = should_run_prestart_update(&module)
        && app_core::InstanceProgramUpdatePolicy::from_settings_json(&instance.settings_json)?
            != app_core::InstanceProgramUpdatePolicy::Pinned;
    Ok(plan)
}

// Preserve the existing DST preview on the wire. Terraria requires an explicit
// creation intent; returning its read-only preview alone never selects a world.
#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
pub enum WorldStartConfirmation {
    DontStarve(DstWorldStartPreview),
    CreateTerraria {
        create_terraria_world: TerrariaWorldConflict,
    },
}

#[tauri::command]
pub async fn start_instance_process(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
    expected_world_start: Option<WorldStartConfirmation>,
    startup_attempt_id: Option<String>,
) -> Result<StartInstanceResult, String> {
    start_instance_process_inner(
        app_handle,
        state,
        instance_id,
        expected_world_start,
        startup_attempt_id,
    )
    .await
}

pub(super) async fn start_instance_process_inner(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
    expected_world_start: Option<WorldStartConfirmation>,
    startup_attempt_id: Option<String>,
) -> Result<StartInstanceResult, String> {
    let _storage_context_operation = state.begin_storage_context_operation("runtime start")?;
    let storage = state.bootstrap_storage()?;
    // Publish the cancellable attempt before the first asynchronous setup step.
    let reservation = reserve_runtime_instance_start_for_attempt(
        &state,
        &storage,
        &instance_id,
        "manual",
        startup_attempt_id.as_deref(),
    )?;
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;
    reconcile_runtime_state(&state).await?;

    start_instance_process_with_reserved_evidence(
        Some(&app_handle),
        &state,
        &storage,
        instance_id,
        "manual",
        RuntimeStartPreconditions {
            world_start: expected_world_start,
            ..Default::default()
        },
        reservation,
    )
    .await
    .map_err(|failure| failure.message)
}

pub(super) async fn start_instance_process_after_reconcile(
    app_handle: Option<&tauri::AppHandle>,
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    instance_id: String,
    source: &str,
    expected_world_start: Option<DstWorldStartPreview>,
) -> Result<StartInstanceResult, String> {
    start_instance_process_with_preconditions(
        app_handle,
        state,
        storage,
        instance_id,
        source,
        RuntimeStartPreconditions {
            world_start: expected_world_start.map(WorldStartConfirmation::DontStarve),
            instance: None,
            file_changes: Vec::new(),
        },
    )
    .await
}

#[derive(Default)]
pub(super) struct RuntimeStartPreconditions {
    pub(super) world_start: Option<WorldStartConfirmation>,
    pub(super) instance: Option<InstanceDetails>,
    pub(super) file_changes: Vec<app_storage::InstanceFilePatchResult>,
}

pub(super) type RuntimeProgramGuards = (
    tokio::sync::OwnedMutexGuard<()>,
    Option<app_steamcmd::GameInstallLifecycleGuard>,
);

include!("commands_runtime_start_evidence.rs");

async fn run_runtime_start_worker_to_completion<T, F>(
    runtime_start_reservation: &RuntimeStartReservationLease,
    worker: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: std::future::Future<Output = Result<T, String>> + Send + 'static,
{
    spawn_storage_context_task(runtime_start_reservation, worker)
        .await
        .map_err(|error| format!("runtime start worker failed: {error}"))?
}

async fn wait_for_runtime_start_delay(reservation: &RuntimeStartReservationLease, delay: Duration) {
    tokio::select! {
        biased;
        _ = reservation.cancelled() => {}
        _ = tokio::time::sleep(delay) => {}
    }
}

#[cfg(test)]
#[path = "commands_runtime_start_cancellation_tests.rs"]
mod runtime_start_cancellation_tests;

pub(super) enum InstanceRunConflict {
    ActiveRunRecord,
    TrackedRunning,
    NotRunning,
}

impl InstanceRunConflict {
    pub(super) fn into_error(self, instance_id: &str) -> String {
        let (code, reason, message) = match self {
            Self::ActiveRunRecord => (
                "instance_already_running",
                Some("active_run_record"),
                format!("instance `{instance_id}` already has an active run record"),
            ),
            Self::TrackedRunning => (
                "instance_already_running",
                Some("tracked_running"),
                format!("instance `{instance_id}` is already tracked as running"),
            ),
            Self::NotRunning => (
                "instance_not_running",
                None,
                format!("instance `{instance_id}` is not marked as running"),
            ),
        };
        let mut error = serde_json::json!({
            "code": code,
            "instance_id": instance_id,
            "message": message,
        });
        if let Some(reason) = reason {
            error["reason"] = serde_json::json!(reason);
        }
        error.to_string()
    }
}

#[path = "commands_runtime_start_admission.rs"]
mod start_admission;
#[path = "commands_runtime_start_bootstrap.rs"]
mod start_bootstrap;
#[path = "commands_runtime_start_extensions.rs"]
mod start_extensions;
#[path = "commands_runtime_start_preflight.rs"]
mod start_preflight;
#[path = "commands_runtime_start_processes.rs"]
mod start_processes;
#[path = "commands_runtime_start_program.rs"]
mod start_program;
#[path = "commands_runtime_start_registration.rs"]
mod start_registration;
#[path = "tabletop_server_credentials.rs"]
mod tabletop_server_credentials;
use start_bootstrap::{BootstrapOutcome, PendingBootstrapCleanup};
use start_extensions::materialize_runtime_start_configuration;
use start_processes::ProcessGroup;

struct RuntimeStart<'a> {
    app_handle: Option<&'a tauri::AppHandle>,
    state: &'a tauri::State<'a, DesktopState>,
    storage: &'a StorageBootstrap,
    instance_id: &'a str,
    source: &'a str,
    reservation: &'a RuntimeStartReservationLease,
}

pub(super) async fn start_instance_process_after_reconcile_reserved(
    app_handle: Option<&tauri::AppHandle>,
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    instance_id: String,
    source: &str,
    runtime_start_reservation: &RuntimeStartReservationLease,
    preconditions: RuntimeStartPreconditions,
) -> Result<StartInstanceResult, String> {
    RuntimeStart {
        app_handle,
        state,
        storage,
        instance_id: &instance_id,
        source,
        reservation: runtime_start_reservation,
    }
    .run(preconditions)
    .await
}

impl RuntimeStart<'_> {
    async fn run(
        &self,
        preconditions: RuntimeStartPreconditions,
    ) -> Result<StartInstanceResult, String> {
        // Heap-pin the large preparation futures to bound the Windows command stack.
        let mut checked = Box::pin(self.preflight(preconditions)).await?;
        let fresh_world = checked.fresh_world.take();
        let log = self
            .reservation
            .startup_session()?
            .map(|(_, session)| session.source_path);
        // Keep installer futures out of the Send proof for every caller that
        // can reconcile an instance and schedule a restart.
        let update: std::pin::Pin<Box<dyn Future<Output = _> + Send + '_>> =
            Box::pin(self.update_program(checked, log.as_deref()));
        let program = update.await?;
        let (guards, mut launch) = Box::pin(self.prepare_launch(program, log.clone())).await?;
        let admission = self.admit(&launch, log.as_deref()).await?;
        let session_id = generate_session_id(self.instance_id);
        // Installation and the scheduled wait can both outlive a world replacement.
        check_terraria_world_before_start(
            &launch.instance,
            self.reservation,
            fresh_world.as_deref(),
        )
        .await?;
        let (guards, bootstrap) = Box::pin(self.bootstrap(&mut launch, guards, &admission)).await?;
        let (group, _bootstrap_guard) = match bootstrap {
            BootstrapOutcome::Ready => (
                Box::pin(self.launch_processes(&mut launch, &admission, &session_id)).await?,
                None,
            ),
            BootstrapOutcome::CleanupPending(pending) => {
                // Keep the bootstrap journal and its permit until the survivor
                // has a run identity and is reachable from Stop.
                let PendingBootstrapCleanup {
                    plan,
                    spawned,
                    guard,
                    message,
                } = *pending;
                let group = ProcessGroup {
                    processes: vec![(plan, spawned)],
                    failure: Some(message),
                };
                self.observe_started(&launch, &admission, &group.processes);
                (group, Some(guard))
            }
        };
        self.register(launch, group, admission.schedule, session_id, guards)
            .await
    }

    fn ensure_allowed(&self) -> Result<(), String> {
        ensure_runtime_start_allowed(
            self.state,
            self.storage,
            self.instance_id,
            self.source,
            self.reservation,
        )
    }

    fn cancellation_error(&self) -> String {
        if self.reservation.cancelled_by_user() {
            runtime_start_cancelled_error(self.instance_id)
        } else {
            runtime_start_blocked_by_app_exit_error(self.storage, self.instance_id, self.source)
        }
    }
}

pub(super) fn reserve_runtime_instance_start(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    instance_id: &str,
    source: &str,
) -> Result<RuntimeStartReservationLease, String> {
    reserve_runtime_instance_start_for_attempt(state, storage, instance_id, source, None)
}

fn reserve_runtime_instance_start_for_attempt(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    instance_id: &str,
    source: &str,
    attempt_id: Option<&str>,
) -> Result<RuntimeStartReservationLease, String> {
    match state.try_reserve_runtime_start_for_attempt(instance_id, source, attempt_id)? {
        RuntimeStartReservationAttempt::Reserved(reservation) => Ok(reservation),
        RuntimeStartReservationAttempt::ShutdownInProgress => Err(
            runtime_start_blocked_by_app_exit_error(storage, instance_id, source),
        ),
        RuntimeStartReservationAttempt::Conflict(conflict) => {
            if source == super::commands_autostart::AUTOSTART_SOURCE {
                return Err(String::from(
                    super::commands_autostart::AUTOSTART_ALREADY_ACTIVE,
                ));
            }
            let message = format!(
                "instance `{}` is already starting from `{}` ({} ms pending)",
                conflict.instance_id, conflict.source, conflict.pending_ms
            );
            append_desktop_app_log(
                storage,
                "warn",
                "instance.startup.blocked_pending_start",
                &message,
                json!({
                    "instance_id": instance_id,
                    "source": source,
                    "pending_source": conflict.source.as_str(),
                    "pending_ms": conflict.pending_ms,
                }),
            );
            Err(message)
        }
    }
}

fn ensure_runtime_start_allowed(
    state: &DesktopState,
    storage: &StorageBootstrap,
    instance_id: &str,
    source: &str,
    reservation: &RuntimeStartReservationLease,
) -> Result<(), String> {
    if reservation.cancelled_by_user() {
        return Err(runtime_start_cancelled_error(instance_id));
    }
    // A failed shutdown reopens admission, but must never revive its old starts.
    if state.shutdown_in_progress.load(Ordering::SeqCst) || reservation.is_cancelled() {
        return Err(runtime_start_blocked_by_app_exit_error(
            storage,
            instance_id,
            source,
        ));
    }
    if source == "auto_restart"
        && !state
            .runtime_restart_scheduler
            .lock()
            .map_err(|_| String::from("runtime restart scheduler lock poisoned"))?
            .restart_allowed(instance_id)
    {
        return Err(String::from(
            "Automatic restart was cancelled by a newer runtime action.",
        ));
    }
    if source == super::commands_autostart::AUTOSTART_SOURCE
        && !state.autostart.is_eligible(instance_id)?
    {
        return Err(String::from(super::commands_autostart::AUTOSTART_CANCELLED));
    }
    Ok(())
}

fn runtime_start_blocked_by_app_exit_error(
    storage: &StorageBootstrap,
    instance_id: &str,
    source: &str,
) -> String {
    let message =
        format!("instance `{instance_id}` cannot start because application shutdown was requested");
    append_desktop_app_log(
        storage,
        "warn",
        "instance.startup.blocked_app_exit",
        &message,
        json!({
            "instance_id": instance_id,
            "source": source,
        }),
    );
    message
}

pub(super) fn publish_pending_start_console_log_path(
    app_handle: Option<&tauri::AppHandle>,
    state: &tauri::State<'_, DesktopState>,
    instance_id: &str,
    log_path: &str,
    process_key: Option<&str>,
    display_name: Option<&str>,
    run_id: Option<i64>,
) -> Result<(), String> {
    state
        .runtime_start_reservations
        .lock()
        .map_err(|_| String::from("runtime start reservation lock poisoned"))?
        .set_console_log_path(instance_id, log_path);
    start_runtime_log_stream(
        app_handle,
        state,
        instance_id,
        process_key,
        display_name,
        run_id,
        log_path,
    )?;
    Ok(())
}

pub(super) use runtime_logs::{
    finish_runtime_log_stream_for_process, start_runtime_game_log_stream, start_runtime_log_stream,
    stop_runtime_log_stream_for_process,
};

pub(super) fn pending_start_console_log_path(
    state: &tauri::State<'_, DesktopState>,
    instance_id: &str,
) -> Option<String> {
    state
        .runtime_start_reservations
        .lock()
        .ok()
        .and_then(|reservations| reservations.pending_console_log_path(instance_id))
}

pub(super) fn pending_start_console_log_snapshot(
    state: &tauri::State<'_, DesktopState>,
    instance_id: &str,
    max_lines: usize,
) -> Option<LogTailSnapshot> {
    pending_start_console_log_path(state, instance_id)
        .map(|log_path| read_log_path_snapshot(log_path, max_lines))
}

/// The restart coordinator owns the instance lock and the recovery ticket.
/// Failed save confirmation leaves the survivor managed; never force cleanup.
pub(super) async fn stop_dst_survivors_for_restart(
    state: &DesktopState,
    storage: &StorageBootstrap,
    instance_id: &str,
    active: &ActiveInstanceRun,
) -> Result<(), String> {
    let details = read_instance_details(&storage.paths, instance_id)
        .await
        .map_err(|error| error.to_string())?;
    if details.summary.module_id != "dontstarve" {
        return Err(String::from(
            "Shard recovery is only supported for DST instances.",
        ));
    }
    dst_lifecycle::save_and_shutdown(state, storage, &details).await?;
    dst_lifecycle::finish_confirmed_stop(state, storage, instance_id, active)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn stop_instance_process(
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
    startup_attempt_id: Option<String>,
) -> Result<StopInstanceResult, String> {
    super::commands_instance_stop::stop_instance(state, instance_id, None, startup_attempt_id).await
}

pub(super) async fn stop_instance_process_with_precondition(
    state: tauri::State<'_, DesktopState>,
    instance_id: String,
    expected_instance: Option<InstanceDetails>,
) -> Result<StopInstanceResult, String> {
    super::commands_instance_stop::stop_instance(state, instance_id, expected_instance, None).await
}

#[derive(Clone, Copy)]
pub(super) enum InstanceShutdownSource {
    Manual,
    AppExit,
}

impl InstanceShutdownSource {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::AppExit => "app_exit",
        }
    }
}

pub(super) fn load_module_shutdown_specs(
    storage: &StorageBootstrap,
    source: InstanceShutdownSource,
) -> HashMap<String, ModuleShutdownSpec> {
    match discover_modules(&storage.paths.modules_root) {
        Ok(descriptors) => descriptors
            .into_iter()
            .filter_map(|descriptor| {
                descriptor
                    .runtime
                    .shutdown
                    .map(|shutdown| (descriptor.summary.id, shutdown))
            })
            .collect(),
        Err(error) => {
            append_desktop_app_log(
                storage,
                "warning",
                "instance.shutdown.strategy_load_failed",
                &error.to_string(),
                json!({
                    "source": source.as_str(),
                    "modules_root": storage.paths.modules_root.to_string_lossy(),
                }),
            );
            HashMap::new()
        }
    }
}

pub(super) async fn join_lan_host_for_app_exit(state: &DesktopState) -> Result<(), String> {
    let Some(host_thread) = state.take_lan_host_thread()? else {
        return Ok(());
    };

    match tokio::task::spawn_blocking(move || host_thread.join()).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) => Err(String::from("LAN host thread panicked during app exit")),
        Err(error) => Err(format!("failed to join LAN host thread: {error}")),
    }
}

pub(super) async fn join_lan_directory_for_app_exit(
    state: &DesktopState,
) -> Result<Option<String>, String> {
    let Some(directory_worker) = state.take_lan_directory_worker()? else {
        return Ok(None);
    };
    let directory_thread = directory_worker.cancel_and_take_thread();

    match tokio::task::spawn_blocking(move || directory_thread.join()).await {
        Ok(Ok(())) => Ok(None),
        // Joining a panicked discovery worker still proves that it has exited.
        // Preserve its cause as a diagnostic; it owns no server or save data.
        Ok(Err(payload)) => {
            let cause = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("non-text panic payload");
            Ok(Some(format!(
                "LanGame LAN directory worker panicked: {cause}"
            )))
        }
        Err(error) => Err(format!(
            "failed to join LanGame LAN directory thread: {error}"
        )),
    }
}

#[derive(Debug, Clone, Copy)]
enum AppShutdownCompletion {
    Exit,
    #[cfg(windows)]
    FinalExit,
    #[cfg(not(windows))]
    Restart,
}

impl AppShutdownCompletion {
    fn as_str(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            #[cfg(windows)]
            Self::FinalExit => "tray_exit",
            #[cfg(not(windows))]
            Self::Restart => "restart",
        }
    }

    fn is_final(self) -> bool {
        match self {
            #[cfg(windows)]
            Self::FinalExit => true,
            _ => false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum AppShutdownDecision {
    Complete,
    Retry(String),
    AwaitDeadline(String),
}

pub fn request_app_exit_shutdown(app_handle: tauri::AppHandle) {
    request_app_shutdown(app_handle, AppShutdownCompletion::Exit);
}

#[cfg(not(windows))]
pub fn request_app_restart_shutdown(app_handle: tauri::AppHandle) {
    request_app_shutdown(app_handle, AppShutdownCompletion::Restart);
}

fn request_app_shutdown(app_handle: tauri::AppHandle, completion: AppShutdownCompletion) {
    tauri::async_runtime::spawn(async move {
        if prepare_app_shutdown(&app_handle, completion).await.is_ok() {
            match completion {
                AppShutdownCompletion::Exit => app_handle.exit(0),
                #[cfg(windows)]
                AppShutdownCompletion::FinalExit => app_handle.exit(0),
                #[cfg(not(windows))]
                AppShutdownCompletion::Restart => app_handle.restart(),
            }
        }
    });
}

/// The runtime service sends the completed result before exiting its event loop.
/// This future belongs to the service connection task, not the desktop client.
#[cfg(windows)]
pub(crate) async fn prepare_runtime_service_shutdown(
    app_handle: &tauri::AppHandle,
) -> Result<(), String> {
    prepare_app_shutdown(app_handle, AppShutdownCompletion::Exit).await
}

#[cfg(windows)]
pub(crate) async fn prepare_runtime_service_tray_exit(
    app_handle: &tauri::AppHandle,
) -> Result<(), String> {
    prepare_app_shutdown(app_handle, AppShutdownCompletion::FinalExit).await
}

async fn prepare_app_shutdown(
    app_handle: &tauri::AppHandle,
    completion: AppShutdownCompletion,
) -> Result<(), String> {
    let state = app_handle.state::<DesktopState>();
    if !state.begin_app_shutdown(completion.is_final())? {
        return Err("Application shutdown is already in progress".into());
    }

    let (instance_result, storage_result) = shutdown_instances_and_drain_storage(app_handle).await;
    let storage_shutdown = match storage_result {
        Ok(storage_shutdown) => storage_shutdown,
        Err(error) => {
            let decision = decide_app_shutdown_completion(
                &state,
                Err(match instance_result {
                    Ok(()) => {
                        format!("application shutdown could not seal storage operations: {error}")
                    }
                    Err(stop_error) => format!(
                        "{stop_error}; application shutdown could not seal storage operations: {error}"
                    ),
                }),
                completion.is_final(),
            );
            if let AppShutdownDecision::AwaitDeadline(error) = decision {
                return Err(error);
            }
            if let AppShutdownDecision::Retry(error) = decision {
                report_app_shutdown_failure(app_handle, &state, completion, &error);
                return Err(error);
            }
            return Err("Application shutdown could not acquire storage exclusivity".into());
        }
    };

    // Discovery and LAN joins must not delay delivery of game save commands.
    let (lan_directory_result, lan_host_result) = tokio::join!(
        join_lan_directory_for_app_exit(&state),
        join_lan_host_for_app_exit(&state),
    );
    if let Ok(Some(warning)) = &lan_directory_result {
        crate::lan_directory::report_shutdown_warning(&state, warning);
    }
    let attempt_result = aggregate_app_shutdown_phase_results(
        lan_directory_result.map(|_| ()),
        lan_host_result,
        instance_result,
    );

    match attempt_result {
        Ok(()) => {
            runtime_logs::wait_for_shutdown(app_handle).await;
            state.knowledge.shutdown().await;
            let decision = decide_app_shutdown_completion(&state, Ok(()), completion.is_final());
            debug_assert_eq!(decision, AppShutdownDecision::Complete);
            storage_shutdown.commit_for_process_exit();
            Ok(())
        }
        Err(error) => {
            if completion.is_final() || state.is_final_exit_requested() {
                // Keep admission sealed until the independent watchdog finishes.
                // This commits exclusivity only, never a successful save receipt.
                storage_shutdown.commit_for_process_exit();
                return match decide_app_shutdown_completion(&state, Err(error), true) {
                    AppShutdownDecision::AwaitDeadline(error)
                    | AppShutdownDecision::Retry(error) => Err(error),
                    AppShutdownDecision::Complete => Ok(()),
                };
            }
            drop(storage_shutdown);
            let error = recover_lan_directory_after_failed_shutdown(&state, error, || {
                crate::lan_directory::spawn_lan_directory_broadcaster(app_handle.clone())
            });
            let decision = decide_app_shutdown_completion(&state, Err(error), false);
            if let AppShutdownDecision::Retry(error) = decision {
                report_app_shutdown_failure(app_handle, &state, completion, &error);
                return Err(error);
            }
            if let AppShutdownDecision::AwaitDeadline(error) = decision {
                return Err(error);
            }
            Err("Application shutdown did not complete".into())
        }
    }
}

fn recover_lan_directory_after_failed_shutdown(
    state: &DesktopState,
    shutdown_error: String,
    restart: impl FnOnce() -> Result<(), String>,
) -> String {
    if state.is_final_exit_requested() {
        return shutdown_error;
    }
    match restart() {
        Ok(()) => shutdown_error,
        Err(restart_error) => {
            format!("{shutdown_error}; LanGame LAN directory recovery failed: {restart_error}")
        }
    }
}

fn aggregate_app_shutdown_phase_results(
    lan_directory_result: Result<(), String>,
    lan_host_result: Result<(), String>,
    instance_result: Result<(), String>,
) -> Result<(), String> {
    let mut failures = Vec::new();
    if let Err(error) = lan_directory_result {
        failures.push(format!("LanGame LAN directory shutdown: {error}"));
    }
    if let Err(error) = lan_host_result {
        failures.push(format!("LAN host shutdown: {error}"));
    }
    if let Err(error) = instance_result {
        failures.push(format!("managed instance shutdown: {error}"));
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "application shutdown did not complete ({})",
            failures.join("; ")
        ))
    }
}

fn decide_app_shutdown_completion(
    state: &DesktopState,
    attempt_result: Result<(), String>,
    final_exit: bool,
) -> AppShutdownDecision {
    if final_exit {
        state.request_final_exit();
    }
    match attempt_result {
        Ok(()) => {
            state.shutdown_completed.store(true, Ordering::SeqCst);
            AppShutdownDecision::Complete
        }
        Err(error) => {
            state.shutdown_completed.store(false, Ordering::SeqCst);
            match state.release_app_shutdown_for_retry() {
                Ok(true) => AppShutdownDecision::Retry(error),
                Ok(false) => AppShutdownDecision::AwaitDeadline(error),
                Err(coordination_error) => {
                    AppShutdownDecision::AwaitDeadline(format!("{error}; {coordination_error}"))
                }
            }
        }
    }
}

fn report_app_shutdown_failure(
    app_handle: &tauri::AppHandle,
    state: &DesktopState,
    completion: AppShutdownCompletion,
    error: &str,
) {
    if state.is_final_exit_requested() {
        return;
    }
    record_app_shutdown_failure(state, completion, error);
    if state.is_final_exit_requested() {
        return;
    }
    if let Some(window) = crate::curseforge_browser::main_window(app_handle) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    if let Err(emit_error) = app_handle.emit(
        APP_SHUTDOWN_FAILED_EVENT,
        json!({
            "completion": completion.as_str(),
            "message": error,
        }),
    ) {
        eprintln!(
            "failed to surface aborted application {}: {error}; event emission failed: {emit_error}",
            completion.as_str()
        );
    }
}

fn record_app_shutdown_failure(
    state: &DesktopState,
    completion: AppShutdownCompletion,
    error: &str,
) {
    let _storage_context_operation = match state
        .begin_storage_context_operation("app shutdown failure logging")
    {
        Ok(operation) => operation,
        Err(coordinator_error) => {
            eprintln!(
                "failed to record aborted application {}: {error}; storage coordinator rejected failure logging: {coordinator_error}",
                completion.as_str()
            );
            return;
        }
    };
    match state.bootstrap_storage() {
        Ok(storage) => append_desktop_app_log(
            &storage,
            "error",
            "app.exit.shutdown_aborted",
            error,
            json!({
                "requested_completion": completion.as_str(),
            }),
        ),
        Err(storage_error) => eprintln!(
            "failed to record aborted application {}: {error}; storage bootstrap failed: {storage_error}",
            completion.as_str()
        ),
    }
}

pub fn app_exit_shutdown_completed(app_handle: &tauri::AppHandle) -> bool {
    app_handle
        .state::<DesktopState>()
        .shutdown_completed
        .load(Ordering::SeqCst)
}

pub(super) async fn shutdown_instances_and_drain_storage(
    app_handle: &tauri::AppHandle<impl tauri::Runtime>,
) -> (
    Result<(), String>,
    Result<crate::state::StorageContextShutdownGuard, String>,
) {
    let state = app_handle.state::<DesktopState>();
    // Reserve stable paths before drain can take exclusivity. The unified stop
    // owns a normal lease and each instance lock, so unrelated admitted writes
    // can settle concurrently without delaying every game's save command.
    let lease = match state
        .reserve_storage_shutdown_operation(APP_STORAGE_DRAIN_TIMEOUT)
        .await
    {
        Ok(lease) => lease,
        Err(error) => return (Ok(()), Err(error)),
    };

    // Collected exits retain both their instance locks and a storage lease.
    // Normal reconciliation can no longer run after admission closes.
    let exits =
        super::commands_runtime_supervision::settle_runtime_exits_for_shutdown(&state, &lease)
            .await
            .map_err(|error| format!("could not reconcile pending runtime exits: {error}"));
    let drain_timeout = if exits.is_ok() {
        APP_STORAGE_DRAIN_TIMEOUT
    } else {
        // Still signal cancellation, but the retained batch cannot drain until retry.
        Duration::ZERO
    };
    // Long game shutdowns have their own deadlines. Only unrelated writers
    // share the storage drain timeout, and neither side can grant exclusivity.
    let (stop, drain) = tokio::join!(
        async {
            if exits.is_ok() || state.is_final_exit_requested() {
                shutdown_all_running_instances_for_app_exit(app_handle, &lease).await
            } else {
                Ok(())
            }
        },
        state.wait_for_storage_writers(drain_timeout, Some(&lease)),
    );
    drop(lease);
    let storage = exits
        .and(drain)
        .and_then(|()| state.begin_storage_shutdown_exclusive());
    (stop, storage)
}

async fn shutdown_all_running_instances_for_app_exit<L: StorageContextTaskLease>(
    app_handle: &tauri::AppHandle<impl tauri::Runtime>,
    storage_lease: &L,
) -> Result<(), String> {
    let state = app_handle.state::<DesktopState>();
    // Capture reservations before active runs: a start may publish its run and
    // release its reservation between these reads, but cannot evade both.
    // Shutdown admission prevents registration after this reservation snapshot.
    let pending_start_instance_ids = state.pending_runtime_start_instance_ids()?;
    // Shutdown admission is sealed and the caller retains the stable storage paths.
    // A desktop that never initialized storage and owns no processes has no instance cleanup.
    if pending_start_instance_ids.is_empty() && !app_exit_requires_instance_storage(&state)? {
        return Ok(());
    }
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;

    let mut active_instance_ids = list_active_instance_runs(&storage.paths)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|active_run| active_run.instance_id)
        .collect::<Vec<_>>();
    active_instance_ids.sort();
    active_instance_ids.dedup();
    let running_instance_count = active_instance_ids.len();
    // Existing running servers receive stop slots before starts still settling.
    // Each stop worker waits only for its own instance mutation lock.
    for instance_id in &pending_start_instance_ids {
        if !active_instance_ids.contains(instance_id) {
            active_instance_ids.push(instance_id.clone());
        }
    }
    if active_instance_ids.is_empty() {
        append_desktop_app_log(
            &storage,
            "info",
            "app.exit.no_running_instances",
            "LanGame is exiting with no running managed instances.",
            json!({}),
        );
        return Ok(());
    }

    let shutdown_by_module = load_module_shutdown_specs(&storage, InstanceShutdownSource::AppExit);

    append_desktop_app_log(
        &storage,
        "info",
        "app.exit.shutdown_started",
        "LanGame is stopping all running managed instances before exit.",
        json!({
            "running_instance_count": running_instance_count,
            "pending_start_count": pending_start_instance_ids.len(),
        }),
    );

    let shutdown_failures = shutdown_batch::run(
        app_handle,
        &storage,
        storage_lease,
        active_instance_ids,
        shutdown_by_module,
    )
    .await;

    let state_refresh_error = match list_instances(&storage.paths).await {
        Ok(instances) => update_desktop_state_instances(&state, instances).err(),
        Err(error) => Some(error.to_string()),
    };
    let residual_active_run_error = match list_active_instance_runs(&storage.paths).await {
        Ok(active_runs) if active_runs.is_empty() => None,
        Ok(active_runs) => Some(format!(
            "{} active process record(s) remain: {}",
            active_runs.len(),
            active_runs
                .iter()
                .map(|run| format!(
                    "{} run {} session {} process {}",
                    run.instance_id,
                    run.run_id,
                    run.session_id.as_deref().unwrap_or("unknown"),
                    run.process_key
                ))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Err(error) => Some(format!("final active-run verification failed: {error}")),
    };
    aggregate_app_exit_shutdown_failures(
        &shutdown_failures,
        residual_active_run_error.as_deref(),
        state_refresh_error.as_deref(),
    )?;

    append_desktop_app_log(
        &storage,
        "info",
        "app.exit.shutdown_completed",
        "LanGame finished stopping managed instances before exit.",
        json!({}),
    );

    Ok(())
}

fn app_exit_requires_instance_storage(state: &DesktopState) -> Result<bool, String> {
    let storage_initialized = state
        .app_state
        .read()
        .map_err(|_| String::from("desktop state lock poisoned"))?
        .storage
        .migrations_applied;
    // Successful initialization remains recorded even if the database later becomes unavailable.
    if storage_initialized {
        return Ok(true);
    }

    let runtime = state
        .runtime_supervisor
        .lock()
        .map_err(|_| String::from("runtime supervisor lock poisoned"))?;
    Ok(!runtime.tracked_instances().is_empty())
}

fn aggregate_app_exit_shutdown_failures(
    shutdown_failures: &[(String, String)],
    residual_active_run_error: Option<&str>,
    state_refresh_error: Option<&str>,
) -> Result<(), String> {
    let mut failures = Vec::new();
    if !shutdown_failures.is_empty() {
        failures.push(format!(
            "failed to stop {} managed instance(s): {}",
            shutdown_failures.len(),
            shutdown_failures
                .iter()
                .map(|(instance_id, error)| format!("{instance_id}: {error}"))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    if let Some(error) = residual_active_run_error {
        failures.push(format!("active runtime records remain: {error}"));
    }
    if let Some(error) = state_refresh_error {
        failures.push(format!("desktop state refresh failed: {error}"));
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

pub(super) async fn shutdown_one_running_instance_for_app_exit<L: StorageContextTaskLease>(
    state: &DesktopState,
    storage: &StorageBootstrap,
    storage_lease: &L,
    instance_id: &str,
    shutdown_by_module: &HashMap<String, ModuleShutdownSpec>,
) -> Result<Option<InstanceDetails>, StopRunError> {
    // A final tray exit must keep stop slots available for unaffected servers
    // even when an earlier exit cannot be persisted before the deadline.
    if state
        .runtime_reconciliation
        .holds_instance_lock(instance_id)?
    {
        return Err(StopRunError::Failed(
            "An earlier process exit is still awaiting reconciliation".into(),
        ));
    }
    let _instance_lock = state.acquire_instance_mutation(instance_id).await;
    let mut next_active_run = read_active_instance_run(&storage.paths, instance_id)
        .await
        .map_err(|error| error.to_string())?;
    if next_active_run.is_none() {
        return Ok(None);
    }
    let details = read_instance_details(&storage.paths, instance_id)
        .await
        .map_err(|error| error.to_string())?;
    let shutdown = shutdown_by_module.get(&details.summary.module_id);
    let mut stopped_process_count = 0usize;
    let mut previous_active_run = None;
    for attempt in 0..APP_EXIT_MAX_ACTIVE_RUN_DRAIN_ATTEMPTS {
        let Some(active_run) = next_active_run.take() else {
            break;
        };
        let active_run_key = (active_run.run_id, active_run.session_id.clone());
        if previous_active_run.as_ref() == Some(&active_run_key) {
            return Err(format!(
                "active run {} for instance `{instance_id}` made no progress during app-exit shutdown",
                active_run.run_id
            ).into());
        }
        previous_active_run = Some(active_run_key);

        let stopped_processes = super::commands_instance_stop::stop_run(
            state,
            storage,
            storage_lease,
            &details,
            &active_run,
            shutdown,
            InstanceShutdownSource::AppExit,
        )
        .await?;
        stopped_process_count = stopped_process_count.saturating_add(stopped_processes.len());

        next_active_run = read_active_instance_run(&storage.paths, instance_id)
            .await
            .map_err(|error| error.to_string())?;
        if attempt + 1 == APP_EXIT_MAX_ACTIVE_RUN_DRAIN_ATTEMPTS && next_active_run.is_some() {
            return Err(format!(
                "instance `{instance_id}` still has active runs after {APP_EXIT_MAX_ACTIVE_RUN_DRAIN_ATTEMPTS} shutdown attempts"
            ).into());
        }
    }

    if stopped_process_count == 0 {
        return Ok(None);
    }

    append_desktop_app_log(
        storage,
        "info",
        "app.exit.instance_stopped",
        "Managed instance stopped during app exit.",
        json!({
            "instance_id": instance_id,
            "process_count": stopped_process_count,
        }),
    );

    Ok(Some(details))
}

pub(super) async fn request_instance_graceful_shutdown<L: StorageContextTaskLease>(
    state: &DesktopState,
    storage: &StorageBootstrap,
    storage_lease: &L,
    details: &InstanceDetails,
    shutdown: Option<&ModuleShutdownSpec>,
    source: InstanceShutdownSource,
) -> Result<(), String> {
    let started = Instant::now();
    let already_exited =
        shutdown_wait::wait_for_instance_exit(state, &details.summary.id, Duration::ZERO).await?;
    if details.summary.module_id == "dontstarve" {
        // Retrying after a missing save acknowledgement must not turn a dead
        // shard into a successful save and authorize a backup or restart.
        let result = if already_exited {
            Err(String::from(
                "DST exited before its save could be confirmed. Automatic backup was skipped.",
            ))
        } else {
            dst_lifecycle::save_and_shutdown(state, storage, details).await
        };
        if let Err(error) = &result {
            append_desktop_app_log(
                storage,
                "error",
                "instance.dst.stop_unconfirmed",
                error,
                json!({"instance_id": details.summary.id, "source": source.as_str()}),
            );
        }
        return result;
    }
    if already_exited {
        return Ok(());
    }
    let Some(shutdown) = shutdown else {
        append_desktop_app_log(
            storage,
            "warning",
            "instance.shutdown.strategy_missing",
            "Module has no declared shutdown strategy; managed process ownership is retained without forcing the instance to stop.",
            json!({
                "source": source.as_str(),
                "instance_id": details.summary.id.as_str(),
                "module_id": details.summary.module_id.as_str(),
            }),
        );
        return Err("Module has no declared shutdown strategy; managed process ownership is retained and no forced stop was attempted.".into());
    };

    if details.summary.module_id == "soulmask" {
        crate::live_players::soulmask::validate_shutdown_spec(details, shutdown)?;
        let command = &shutdown.commands[0];
        let result = tokio::time::timeout(
            shutdown_observation_budget(
                "soulmask", shutdown.grace_period_ms, shutdown.grace_period_ms, started.elapsed(),
            ),
            crate::live_players::soulmask::save_and_exit(
                storage_lease, details, command.process_key.as_deref(),
            ),
        )
        .await
        .unwrap_or_else(|_| Err("Soulmask native shutdown reached its total deadline; the command may have been sent and was not resent.".into()));
        append_desktop_app_log(
            storage,
            if result.is_ok() { "info" } else { "error" },
            if result.is_ok() {
                "instance.shutdown.command_sent"
            } else {
                "instance.shutdown.command_failed"
            },
            result
                .as_ref()
                .err()
                .map(String::as_str)
                .unwrap_or("Native shutdown sent; awaiting the complete managed process tree."),
            json!({"source": source.as_str(), "instance_id": details.summary.id,
                "module_id": "soulmask", "transport": command.transport,
                "command": command.command, "process_key": command.process_key}),
        );
        if shutdown_wait::wait_for_instance_exit(
            state,
            &details.summary.id,
            shutdown_observation_budget(
                "soulmask",
                shutdown.grace_period_ms,
                shutdown.grace_period_ms,
                started.elapsed(),
            ),
        )
        .await?
        {
            return Ok(());
        }
        return Err(format!(
            "Soulmask's complete managed process tree did not exit: {}. Managed process ownership is retained; no fallback or forced stop was attempted.",
            result
                .err()
                .unwrap_or_else(|| "native shutdown was delivered".into()),
        ));
    }

    let mapped_shutdown = if app_core::ark_maps::is_ark(&details.summary.module_id) {
        Some(super::commands_runtime_ark::shutdown_for_running_maps(
            details, shutdown,
        )?)
    } else {
        None
    };
    dispatch_instance_shutdown_commands(
        state,
        storage,
        details,
        mapped_shutdown.as_ref().unwrap_or(shutdown),
        source,
    )
    .await?;
    if !shutdown_wait::wait_for_instance_exit(
        state,
        &details.summary.id,
        shutdown_observation_budget(
            &details.summary.module_id,
            shutdown.grace_period_ms,
            shutdown.grace_period_ms,
            started.elapsed(),
        ),
    )
    .await?
    {
        // With no fallback, a failed Conan RCON exchange returns above unless
        // the entire owned tree has already exited. Only a reply can reach this timeout.
        if details.summary.module_id == "conanexiles"
            && details.auto_backup_on_stop
            && let [command] = shutdown.commands.as_slice()
            && command.transport.eq_ignore_ascii_case("source_rcon")
            && command.fallback_transport.is_none()
            && let Some(run) = &details.active_run
        {
            match state.runtime_restart_scheduler.lock() {
                Ok(mut scheduler) => scheduler.record_stop_timeout(&details.summary.id, run.run_id),
                Err(_) => append_desktop_app_log(
                    storage,
                    "error",
                    "instance.stop.recovery_tracking_failed",
                    "Could not track a late Conan exit because the runtime restart scheduler lock is poisoned.",
                    json!({"instance_id": details.summary.id, "run_id": run.run_id}),
                ),
            }
        }
        return Err("The complete managed process tree did not exit after the shutdown commands; managed process ownership is retained and no forced stop was attempted.".into());
    }
    Ok(())
}

fn shutdown_observation_budget(
    module_id: &str,
    requested_ms: u64,
    configured_ms: u64,
    elapsed: Duration,
) -> Duration {
    let requested = Duration::from_millis(requested_ms);
    if module_id == "soulmask" {
        // Cold-world help and native exit share a single instance allowance.
        requested.min(Duration::from_millis(configured_ms).saturating_sub(elapsed))
    } else {
        requested
    }
}

pub(super) async fn dispatch_instance_shutdown_commands(
    state: &DesktopState,
    storage: &StorageBootstrap,
    details: &InstanceDetails,
    shutdown: &ModuleShutdownSpec,
    source: InstanceShutdownSource,
) -> Result<(), String> {
    let started = Instant::now();
    crate::live_players::soulmask::validate_shutdown_spec(details, shutdown)?;
    let shutdown = rust_shutdown::resolve(details, shutdown).inspect_err(|error| {
        append_desktop_app_log(
            storage,
            "error",
            "instance.shutdown.configuration_invalid",
            error,
            json!({
                "source": source.as_str(),
                "instance_id": details.summary.id,
                "module_id": details.summary.module_id,
            }),
        );
    })?;
    for (index, command) in shutdown.commands.iter().enumerate() {
        let normalized = match normalize_runtime_command_input(&command.command) {
            Ok(command) => command,
            Err(error) => {
                append_desktop_app_log(
                    storage,
                    "error",
                    "instance.shutdown.command_invalid",
                    &error,
                    json!({
                        "source": source.as_str(),
                        "instance_id": details.summary.id,
                        "module_id": details.summary.module_id,
                        "command": command.command,
                    }),
                );
                return Err(format!(
                    "Invalid shutdown command: {error}. Server processes were not forcibly stopped."
                ));
            }
        };

        let mut transport_used = command.transport.clone();
        let mut primary_transport_error = None;
        let mut rcon_delivery_attempted = None;
        let primary_result = if command.transport.eq_ignore_ascii_case("source_rcon") {
            let projected = super::commands_runtime_ark::project_running_command(
                details,
                command.process_key.as_deref(),
            )?;
            super::commands_assistant_ops::dispatch_source_rcon_shutdown_command(
                projected.as_ref().unwrap_or(details),
                &normalized,
                command.port_name.as_deref(),
                command.password_setting_key.as_deref(),
                command.enabled_setting_key.as_deref(),
            )
            .await
            .map(|_| ())
            .map_err(|error| {
                rcon_delivery_attempted = Some(error.command_may_have_been_sent);
                error.message
            })
        } else {
            dispatch_instance_runtime_transport(
                state,
                details,
                &RuntimeTransportRequest {
                    command: &normalized,
                    transport: &command.transport,
                    process_key: command.process_key.as_deref(),
                    port_name: command.port_name.as_deref(),
                    password_setting_key: command.password_setting_key.as_deref(),
                    enabled_setting_key: command.enabled_setting_key.as_deref(),
                },
            )
            .await
            .map(|_| ())
        };
        let mut unsent_to_running_target = false;
        let result = match primary_result {
            Ok(()) => Ok(()),
            Err(error) => {
                // Once RCON delivery was attempted, a lost response is not
                // permission to send another shutdown through another channel.
                let observation_ms = match rcon_delivery_attempted {
                    Some(true) => shutdown.grace_period_ms,
                    Some(false) => 0,
                    None => command.wait_after_ms,
                };
                let observed = shutdown_wait::wait_for_command_exit(
                    state,
                    details,
                    command.process_key.as_deref(),
                    shutdown_observation_budget(
                        &details.summary.module_id,
                        observation_ms,
                        shutdown.grace_period_ms,
                        started.elapsed(),
                    ),
                )
                .await?;
                if observed == shutdown_wait::TreeState::Exited {
                    append_desktop_app_log(
                        storage,
                        "warning",
                        "instance.shutdown.command_exit_confirmed",
                        "Shutdown response failed, but the command target's complete process tree exited; the command was not replayed.",
                        json!({
                            "source": source.as_str(),
                            "instance_id": details.summary.id,
                            "module_id": details.summary.module_id,
                            "transport": command.transport,
                            "command": normalized,
                            "process_key": command.process_key,
                            "error": error,
                        }),
                    );
                    if app_core::ark_maps::is_ark(&details.summary.module_id) {
                        // Other maps still need their own command. Finalization
                        // separately confirms the complete instance tree.
                        continue;
                    }
                    return Ok(());
                }
                if rcon_delivery_attempted == Some(true) {
                    append_desktop_app_log(
                        storage,
                        "error",
                        "instance.shutdown.command_failed",
                        &error,
                        json!({
                            "source": source.as_str(), "instance_id": details.summary.id,
                            "module_id": details.summary.module_id, "transport": command.transport,
                            "command": normalized, "command_may_have_been_sent": true,
                            "process_key": command.process_key,
                            "owned_target_tree_exit_confirmed": false,
                        }),
                    );
                    return Err(format!(
                        "Shutdown command `{normalized}` may have been sent, but its complete target process tree did not exit during its grace period: {error}. Managed process ownership is retained; no fallback or forced stop was attempted."
                    ));
                }
                let fallback_transport = command
                    .fallback_transport
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                if let Some(fallback_transport) = fallback_transport {
                    primary_transport_error = Some(error.clone());
                    transport_used = fallback_transport.to_string();
                    append_desktop_app_log(
                        storage,
                        "warning",
                        "instance.shutdown.command_fallback",
                        "Primary shutdown command transport failed; trying fallback transport.",
                        json!({
                            "source": source.as_str(),
                            "instance_id": details.summary.id.as_str(),
                            "module_id": details.summary.module_id.as_str(),
                            "primary_transport": command.transport.as_str(),
                            "fallback_transport": fallback_transport,
                            "command": normalized.as_str(),
                            "process_key": command.process_key,
                            "error": error.as_str(),
                        }),
                    );
                    dispatch_instance_runtime_transport(
                        state,
                        details,
                        &RuntimeTransportRequest {
                            command: &normalized,
                            transport: fallback_transport,
                            process_key: command.process_key.as_deref(),
                            port_name: command.port_name.as_deref(),
                            password_setting_key: command.password_setting_key.as_deref(),
                            enabled_setting_key: command.enabled_setting_key.as_deref(),
                        },
                    )
                    .await
                    .map(|_| ())
                } else {
                    // No command could have initiated shutdown. Unknown ownership
                    // and earlier commands still require the full exit allowance.
                    unsent_to_running_target = index == 0
                        && rcon_delivery_attempted == Some(false)
                        && observed == shutdown_wait::TreeState::Running;
                    Err(error)
                }
            }
        };

        match result {
            Ok(()) => append_desktop_app_log(
                storage,
                "info",
                "instance.shutdown.command_sent",
                "Shutdown command sent before stopping managed instance.",
                json!({
                    "source": source.as_str(),
                    "instance_id": details.summary.id.as_str(),
                    "module_id": details.summary.module_id.as_str(),
                    "transport": transport_used.as_str(),
                    "primary_transport_error": primary_transport_error.as_deref(),
                    "command": normalized.as_str(),
                    "process_key": command.process_key,
                }),
            ),
            Err(error) => {
                append_desktop_app_log(
                    storage,
                    "error",
                    "instance.shutdown.command_failed",
                    &error,
                    json!({
                        "source": source.as_str(),
                        "instance_id": details.summary.id.as_str(),
                        "module_id": details.summary.module_id.as_str(),
                        "transport": transport_used.as_str(),
                        "primary_transport_error": primary_transport_error.as_deref(),
                        "command": normalized.as_str(),
                        "process_key": command.process_key,
                    }),
                );
                // The fallback may race the final pipe closure too. Spend only
                // the existing final grace budget, without another delivery.
                if !unsent_to_running_target
                    && shutdown_wait::wait_for_command_exit(
                        state,
                        details,
                        command.process_key.as_deref(),
                        shutdown_observation_budget(
                            &details.summary.module_id,
                            shutdown.grace_period_ms,
                            shutdown.grace_period_ms,
                            started.elapsed(),
                        ),
                    )
                    .await?
                        == shutdown_wait::TreeState::Exited
                {
                    append_desktop_app_log(
                        storage,
                        "warning",
                        "instance.shutdown.command_exit_confirmed",
                        "Shutdown transport reported an error, but the command target's complete process tree exited during its grace period.",
                        json!({
                            "source": source.as_str(),
                            "instance_id": details.summary.id,
                            "module_id": details.summary.module_id,
                            "transport": transport_used,
                            "command": normalized,
                            "process_key": command.process_key,
                            "error": error,
                        }),
                    );
                    if app_core::ark_maps::is_ark(&details.summary.module_id) {
                        continue;
                    }
                    return Ok(());
                }
                return Err(format!(
                    "Shutdown command `{normalized}` failed: {error}. Server processes were not forcibly stopped; check the server console and retry."
                ));
            }
        }

        if shutdown_wait::wait_for_instance_exit(
            state,
            &details.summary.id,
            shutdown_observation_budget(
                &details.summary.module_id,
                command.wait_after_ms,
                shutdown.grace_period_ms,
                started.elapsed(),
            ),
        )
        .await?
        {
            break;
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct RuntimeTransportRequest<'a> {
    pub command: &'a str,
    pub transport: &'a str,
    pub process_key: Option<&'a str>,
    pub port_name: Option<&'a str>,
    pub password_setting_key: Option<&'a str>,
    pub enabled_setting_key: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub(super) enum RuntimeTransportDispatch {
    Confirmed,
    Pending(RuntimeStdinWriteCompletion),
}

pub(super) async fn dispatch_instance_runtime_transport(
    state: &DesktopState,
    details: &InstanceDetails,
    request: &RuntimeTransportRequest<'_>,
) -> Result<RuntimeTransportDispatch, String> {
    let RuntimeTransportRequest {
        command,
        transport,
        process_key,
        port_name,
        password_setting_key,
        enabled_setting_key,
    } = *request;
    if transport.eq_ignore_ascii_case("palworld_rest") {
        return crate::live_players::palworld_rest::execute(details, command)
            .await
            .map(|_| RuntimeTransportDispatch::Confirmed);
    }
    if transport.eq_ignore_ascii_case("stdin") {
        let completion = RuntimeStdinWriteCompletion::default();
        return dispatch_managed_stdin_command_with_budget(
            state,
            &details.summary.id,
            process_key,
            command,
            details.active_run.as_ref().map(|run| run.run_id),
            RuntimeStdinDispatchBudget::observed(completion.clone()),
        )
        .await
        .map(|receipt| match receipt.confirmation {
            RuntimeStdinDispatchConfirmation::Confirmed => RuntimeTransportDispatch::Confirmed,
            RuntimeStdinDispatchConfirmation::Pending => {
                RuntimeTransportDispatch::Pending(completion)
            }
        });
    }

    if transport.eq_ignore_ascii_case("console_ctrl_c") || transport.eq_ignore_ascii_case("ctrl_c")
    {
        return state
            .runtime_supervisor
            .lock()
            .map_err(|_| String::from("runtime supervisor lock poisoned"))
            .and_then(|mut runtime| {
                runtime
                    .request_console_interrupt(&details.summary.id, process_key)
                    .map(|_| RuntimeTransportDispatch::Confirmed)
                    .map_err(|error| error.to_string())
            });
    }

    if transport.eq_ignore_ascii_case("moria_console") {
        if details.summary.module_id != "returntomoria" {
            return Err("Moria console exit is not declared for this module".into());
        }
        if command != "exit" {
            return Err("Moria console transport only accepts exit".into());
        }
        let runtime = state.runtime_supervisor.clone();
        let instance_id = details.summary.id.clone();
        let process_key = process_key.map(str::to_owned);
        return tokio::task::spawn_blocking(move || {
            runtime
                .lock()
                .map_err(|_| String::from("runtime supervisor lock poisoned"))?
                .request_moria_console_exit(&instance_id, process_key.as_deref())
                .map(|_| RuntimeTransportDispatch::Confirmed)
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("Moria console exit worker failed: {error}"))?;
    }

    if transport.eq_ignore_ascii_case("unreal_console") {
        match details.summary.module_id.as_str() {
            "windrose" | "runescapedragonwilds" => {}
            "starrupture" | "theisle" if command == "quit" => {}
            "starrupture" => return Err("StarRupture console transport only accepts quit".into()),
            "theisle" => return Err("The Isle console transport only accepts quit".into()),
            _ => return Err("Unreal GUI console is not declared for this module".into()),
        }
        let runtime = state.runtime_supervisor.clone();
        let instance_id = details.summary.id.clone();
        let process_key = process_key.map(str::to_owned);
        let command = normalize_runtime_command_input(command)?;
        return tokio::task::spawn_blocking(move || {
            runtime
                .lock()
                .map_err(|_| String::from("runtime supervisor lock poisoned"))?
                .request_unreal_console_command(&instance_id, process_key.as_deref(), &command)
                .map(|_| RuntimeTransportDispatch::Confirmed)
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("Unreal console worker failed: {error}"))?;
    }

    if transport.eq_ignore_ascii_case("window_close") {
        if command != "WM_CLOSE" {
            return Err("window_close transport only accepts WM_CLOSE".into());
        }
        return state
            .runtime_supervisor
            .lock()
            .map_err(|_| String::from("runtime supervisor lock poisoned"))
            .and_then(|mut runtime| {
                runtime
                    .request_window_close(&details.summary.id, process_key)
                    .map(|_| RuntimeTransportDispatch::Confirmed)
                    .map_err(|error| error.to_string())
            });
    }

    if transport.eq_ignore_ascii_case("source_rcon") {
        let projected = super::commands_runtime_ark::project_running_command(details, process_key)?;
        return dispatch_source_rcon_command(
            projected.as_ref().unwrap_or(details),
            command,
            port_name,
            password_setting_key,
            enabled_setting_key,
        )
        .await
        .map(|_| RuntimeTransportDispatch::Confirmed);
    }

    if transport.eq_ignore_ascii_case("websocket_rcon") {
        return dispatch_websocket_rcon_command(
            details,
            command,
            port_name,
            password_setting_key,
            enabled_setting_key,
        )
        .await
        .map(|_| RuntimeTransportDispatch::Confirmed);
    }

    if transport.eq_ignore_ascii_case("battleye_rcon") {
        return dispatch_battleye_rcon_command(
            details,
            command,
            port_name,
            password_setting_key,
            enabled_setting_key,
        )
        .await
        .map(|_| RuntimeTransportDispatch::Confirmed);
    }

    if transport.eq_ignore_ascii_case("telnet") {
        return dispatch_telnet_command(
            details,
            command,
            port_name,
            password_setting_key,
            enabled_setting_key,
        )
        .await
        .map(|_| RuntimeTransportDispatch::Confirmed);
    }

    Err(format!(
        "unsupported runtime command transport `{transport}`"
    ))
}

pub(super) async fn stop_active_instance_processes<L: StorageContextTaskLease>(
    state: &DesktopState,
    storage: &StorageBootstrap,
    storage_context_lease: &L,
    instance_id: &str,
    active_run: &ActiveInstanceRun,
) -> Result<Vec<app_core::StoppedProcess>, StopRunError> {
    state.live_player_registry.invalidate_instance(instance_id);
    let (managed, stopped) = {
        let mut runtime = state
            .runtime_supervisor
            .lock()
            .map_err(|_| String::from("runtime supervisor lock poisoned"))?;
        if !runtime.is_tracked(instance_id) {
            ensure_untracked_running_process_identities(instance_id, active_run)?;
        }
        runtime
            .take_exited_for_stop(instance_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| String::from("The complete managed process tree has not been confirmed exited; managed process ownership is retained and normal-stop finalization was not attempted."))?
    };

    // Closing the output owner joins its pipe/ConPTY reader. Publish EOF
    // only after the producer has appended any final crash diagnostics.
    let module_id = managed.summary.module_id.clone();
    spawn_blocking_storage_context_task(storage_context_lease, move || drop(managed))
        .await
        .map_err(|error| format!("managed output cleanup task failed: {error}"))?;
    let stopped = stopped
        .into_iter()
        .map(stopped_managed_process_result)
        .collect();
    persist_confirmed_stop(state, storage, instance_id, &module_id, stopped).await
}

async fn persist_confirmed_stop(
    state: &DesktopState,
    storage: &StorageBootstrap,
    instance_id: &str,
    module_id: &str,
    stopped: Vec<app_core::StoppedProcess>,
) -> Result<Vec<app_core::StoppedProcess>, StopRunError> {
    let mut issues = Vec::new();
    let mut active_process_count = 0;
    for process in &stopped {
        if let Some(path) = process.log_path.as_deref() {
            finish_runtime_log_stream_for_process(state, instance_id, path);
        }
        let reason = stop_exit_issue(module_id, process.exit_code);
        active_process_count = mark_instance_process_stopped(
            &storage.paths,
            instance_id,
            process.run_id,
            process.exit_code,
            reason.is_some(),
        )
        .await
        .map_err(|error| error.to_string())?
        .active_process_count;
        if let Some(reason) = reason {
            issues.push(ProcessExitIssue {
                run_id: process.run_id,
                process_key: process.process_key.clone(),
                exit_code: process.exit_code,
                reason,
            });
        }
    }
    if issues.is_empty() {
        if stopped.is_empty() || active_process_count != 0 {
            return Err(StopRunError::Failed(
                "The runtime records do not confirm a complete stop.".into(),
            ));
        }
        return Ok(stopped);
    }
    // Refresh failure cannot undo the exits already committed to storage.
    let refresh_error = list_instances(&storage.paths)
        .await
        .map_err(|error| error.to_string())
        .and_then(|instances| update_desktop_state_instances(state, instances))
        .err();
    Err(StopRunError::AbnormalExit {
        issues,
        active_process_count,
        refresh_error,
        recovery: None,
    })
}

fn ensure_untracked_running_process_identities(
    instance_id: &str,
    active_run: &ActiveInstanceRun,
) -> Result<(), String> {
    for process in active_run
        .processes
        .iter()
        .filter(|process| process.status == "running")
    {
        let Some(pid) = process.pid else {
            return Err(format!(
                "cannot safely stop untracked process `{}` for instance `{instance_id}`: the running process has no recorded PID; the active runtime record was preserved",
                process.display_name
            ));
        };
        if process.process_identity.is_none() {
            return Err(format!(
                "cannot safely stop untracked process `{}` for instance `{instance_id}`: PID {pid} has no recorded process identity; the active runtime record was preserved",
                process.display_name
            ));
        }
    }
    Ok(())
}

fn stopped_managed_process_result(process: StoppedManagedProcess) -> app_core::StoppedProcess {
    app_core::StoppedProcess {
        run_id: process.run_id,
        process_key: process.process_key,
        display_name: process.display_name,
        pid: Some(process.pid),
        log_path: Some(process.log_path),
        exit_code: process.exit_code,
    }
}

pub(super) fn normalize_runtime_command_input(command: &str) -> Result<String, String> {
    let normalized = command.replace("\r\n", "\n").replace('\r', "\n");
    let lines = normalized
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();

    if lines.is_empty() {
        return Err(String::from("Enter one runtime command line first."));
    }

    if lines.len() > 1 {
        return Err(String::from(
            "Send one runtime command at a time. Multiline command batches are not supported.",
        ));
    }

    let line = lines[0];
    if line.len() > 512 {
        return Err(String::from(
            "Runtime commands are limited to 512 characters per dispatch.",
        ));
    }

    Ok(line.to_string())
}

#[cfg(test)]
#[path = "commands_app_exit_tests.rs"]
mod app_exit_tests;

#[cfg(all(test, windows))]
#[path = "commands_normal_stop_tests.rs"]
mod normal_stop_tests;
#[cfg(test)]
#[path = "commands_shutdown_commands_tests.rs"]
mod shutdown_commands_tests;
