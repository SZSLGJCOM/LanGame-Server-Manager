use super::commands_program_storage::instance_root;
use super::*;

#[path = "ark_tools_blueprints.rs"]
mod blueprints;
#[path = "ark_tools_install.rs"]
mod install;
#[path = "ark_tools_progress.rs"]
pub(crate) mod progress;
#[path = "ark_tools_protocol.rs"]
pub(crate) mod protocol;
#[path = "commands_ark_tools_remove.rs"]
pub(crate) mod removal;
pub use protocol::SpawnInput;
#[path = "commands_ark_tools_spawn.rs"]
mod spawn;
#[cfg(test)]
pub(super) use spawn::execute_spawn;
pub(super) use spawn::{SpawnAudit, resolve_and_execute_spawn};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstanceInput {
    pub instance_id: String,
    pub process_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareInput {
    pub instance_id: String,
    pub allow_matching_symbols_download: bool,
    #[serde(default)]
    pub operation_id: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallProgressInput {
    pub instance_id: String,
    pub operation_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsStatus {
    pub installed: bool,
    pub update_available: bool,
    pub connected: bool,
    pub can_uninstall: bool,
    pub issue: Option<String>,
}

impl From<install::InstallStatus> for ToolsStatus {
    fn from(status: install::InstallStatus) -> Self {
        Self {
            installed: status.ready,
            update_available: status.ready && !status.matches_bundle,
            connected: false,
            can_uninstall: status.can_uninstall,
            issue: status.issue,
        }
    }
}

#[cfg(test)]
#[path = "commands_ark_tools_status_tests.rs"]
mod status_tests;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedToolsStatus {
    #[serde(flatten)]
    pub status: ToolsStatus,
    pub progress: progress::InstallSnapshot,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnResult {
    pub instance_id: String,
    pub process_key: String,
    pub run_id: i64,
    pub request_id: String,
    pub creature: protocol::Creature,
}

#[cfg(windows)]
fn embedded(module: &str) -> Result<install::EmbeddedArkTools, String> {
    match protocol::edition(module)? {
        "ase" => Ok(install::EmbeddedArkTools {
            plugin: include_bytes!(concat!(env!("OUT_DIR"), "/ark/LgsmArkTools-ase.dll")),
            proxy: None,
        }),
        _ => Ok(install::EmbeddedArkTools {
            plugin: include_bytes!(concat!(env!("OUT_DIR"), "/ark/LgsmArkTools-asa.dll")),
            proxy: Some(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/ark/asa-version.dll"
            ))),
        }),
    }
}

#[cfg(not(windows))]
fn embedded(_module: &str) -> Result<install::EmbeddedArkTools, String> {
    Err("ARK creature extensions require a Windows server host.".into())
}

pub(super) async fn instance(
    storage: &StorageBootstrap,
    id: &str,
) -> Result<InstanceDetails, String> {
    let details = read_instance_details(&storage.paths, id)
        .await
        .map_err(|e| e.to_string())?;
    protocol::edition(&details.summary.module_id)?;
    Ok(details)
}

pub(super) async fn owned_root(
    storage: &StorageBootstrap,
    details: &InstanceDetails,
) -> Result<PathBuf, String> {
    let instance_path = instance_root(details)?;
    if app_storage::instance_program_mode(instance_path).map_err(|e| e.to_string())?
        != app_storage::InstanceProgramMode::Independent
    {
        return Err("请先在实例维护中分离为独立服务器程序，再安装方舟生物工具扩展。".into());
    }
    let root = app_storage::resolve_instance_runtime_root(instance_root(details)?)
        .map_err(|e| e.to_string())?;
    let binding = app_storage::read_instance_program_install(&storage.paths, &details.summary.id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("Instance program ownership is missing.")?;
    // A first independent instance can exclusively reference the library in
    // place. The storage reader validates its sole database reference; the
    // marker validates the program identity. Shared libraries remain rejected.
    let ownership_matches = match binding.install.scope {
        app_storage::ProgramInstallScope::Instance => {
            binding.install.owner_instance_id.as_deref() == Some(details.summary.id.as_str())
        }
        app_storage::ProgramInstallScope::Library => {
            binding.install.owner_instance_id.is_none()
                && app_storage::instance_uses_exclusive_program(instance_path)
                    .map_err(|e| e.to_string())?
        }
    };
    if binding.runtime_mode != "independent"
        || !ownership_matches
        || binding.install.module_id != details.summary.module_id
        || fs::canonicalize(&binding.install.install_root).map_err(|e| e.to_string())?
            != fs::canonicalize(&root).map_err(|e| e.to_string())?
    {
        return Err("Instance program ownership does not match its runtime.".into());
    }
    Ok(root)
}

pub(super) async fn ensure_can_start_instance(details: &InstanceDetails) -> Result<(), String> {
    if !matches!(
        details.summary.module_id.as_str(),
        "arksurvivalevolved" | "arksurvivalascended"
    ) {
        return Ok(());
    }
    let root = app_storage::resolve_instance_runtime_root(instance_root(details)?)
        .map_err(|error| error.to_string())?;
    tokio::task::spawn_blocking(move || install::ensure_can_start(&root))
        .await
        .map_err(|error| format!("ARK extension recovery inspection failed: {error}"))?
}

pub(super) async fn refresh_owned_asa_proxy_for_start(
    details: &InstanceDetails,
) -> Result<(), String> {
    if details.summary.module_id != "arksurvivalascended" {
        return Ok(());
    }
    let root = app_storage::resolve_instance_runtime_root(instance_root(details)?)
        .map_err(|error| error.to_string())?;
    let payload = embedded("arksurvivalascended")?;
    tokio::task::spawn_blocking(move || install::refresh_owned_asa_proxy(&root, payload))
        .await
        .map_err(|error| format!("ASA loader safety preparation task failed: {error}"))?
}

/// Optional tools are maintained only when this instance already owns them.
pub(super) async fn check_owned_tools_after_update(
    details: &InstanceDetails,
) -> Result<Option<bool>, String> {
    let root = app_storage::resolve_instance_runtime_root(instance_root(details)?)
        .map_err(|error| error.to_string())?;
    let module = details.summary.module_id.clone();
    tokio::task::spawn_blocking(move || {
        let bundle = embedded(&module)?;
        let mut status = install::inspect(&root, &module, bundle)?;
        if !status.can_uninstall {
            return Ok(None);
        }
        if module == "arksurvivalascended" {
            install::refresh_owned_asa_proxy(&root, bundle)?;
            status = install::inspect(&root, &module, bundle)?;
        }
        Ok(Some(status.ready && status.matches_bundle))
    })
    .await
    .map_err(|error| format!("ARK tool maintenance worker failed: {error}"))?
}

pub(super) async fn ensure_endpoint(details: &InstanceDetails) -> Result<(), String> {
    let port = details
        .ports
        .iter()
        .find(|p| p.name == "rcon" && p.protocol.eq_ignore_ascii_case("tcp"))
        .ok_or("This instance has no TCP RCON binding.")?
        .port;
    let targets =
        commands_runtime_supervision::build_window_inspection_targets_from_instance(details);
    if targets.is_empty() {
        return Err("The ARK server is not running under this manager.".into());
    }
    let target = normalize_query_host(&details.summary.bind_ip)
        .parse::<std::net::IpAddr>()
        .map_err(|_| "RCON requires an IP-address endpoint")?;
    tokio::task::spawn_blocking(move || {
        let endpoints = WindowsPlatform::inspect_process_network_endpoints(&targets, &[port])?;
        let local_addresses = if_addrs::get_if_addrs()
            .map_err(|e| format!("Cannot verify the local RCON address: {e}"))?
            .into_iter()
            .map(|interface| interface.ip())
            .collect::<Vec<_>>();
        if !endpoints.endpoints.iter().any(|endpoint| {
            endpoint.local_port == port
                && endpoint.protocol.eq_ignore_ascii_case("tcp")
                && rcon_endpoint_covers(&endpoint.local_address, target, &local_addresses)
        }) {
            return Err(
                "The RCON listener does not belong to this instance's current server process."
                    .into(),
            );
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("RCON ownership inspection failed: {e}"))?
}

pub(super) fn rcon_endpoint_covers(
    local: &str,
    target: std::net::IpAddr,
    interfaces: &[std::net::IpAddr],
) -> bool {
    let Ok(local) = local.parse::<std::net::IpAddr>() else {
        return false;
    };
    let local = local.to_canonical();
    let target = target.to_canonical();
    if target.is_unspecified() {
        return false;
    }
    if local == target {
        return true;
    }
    // A wildcard listener covers only addresses on this host and in its own
    // family. A TCP6 wildcard alone does not prove IPv4 dual-stack acceptance.
    local.is_unspecified()
        && local.is_ipv4() == target.is_ipv4()
        && (target.is_loopback() || interfaces.iter().any(|ip| ip.to_canonical() == target))
}

pub(super) async fn dispatch(details: &InstanceDetails, command: &str) -> Result<String, String> {
    dispatch_source_rcon_command(
        details,
        command,
        Some("rcon"),
        Some("admin_password"),
        Some("rcon_enabled"),
    )
    .await
}

async fn handshake(details: &InstanceDetails) -> Result<(), String> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let response = dispatch(details, &format!("LgsmArkTools.Status {id}")).await?;
    protocol::status(&response, &details.summary.module_id, &id)
}

#[tauri::command]
pub async fn read_ark_tools_status(
    state: tauri::State<'_, DesktopState>,
    input: InstanceInput,
) -> Result<ToolsStatus, String> {
    let _operation = state.begin_storage_context_operation("ARK creature tool inspection")?;
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|e| e.to_string())?;
    reconcile_runtime_state(&state).await?;
    let _guard = state.acquire_instance_mutation(&input.instance_id).await;
    let details = instance(&storage, &input.instance_id).await?;
    let root = owned_root(&storage, &details).await?;
    let payload = embedded(&details.summary.module_id)?;
    let module = details.summary.module_id.clone();
    let status = tokio::task::spawn_blocking(move || install::inspect(&root, &module, payload))
        .await
        .map_err(|e| format!("ARK extension inspection failed: {e}"))??;
    let mut status = ToolsStatus::from(status);
    if !status.installed || details.active_run.is_none() {
        return Ok(status);
    }
    let connected = async {
        let process_key = input.process_key.as_deref().unwrap_or("main");
        let run = details
            .active_run
            .as_ref()
            .ok_or("ARK server is not running.")?;
        let run_id = run
            .processes
            .iter()
            .find(|process| process.process_key == process_key)
            .map(|process| process.run_id)
            .unwrap_or(run.run_id);
        let target = super::commands_ark_map::selected_target(&details, process_key, run_id)?;
        ensure_endpoint(&target).await?;
        handshake(&target).await
    }
    .await;
    status.connected = connected.is_ok();
    status.issue = connected.err();
    Ok(status)
}

#[tauri::command]
pub fn read_ark_tools_install_progress(
    state: tauri::State<'_, DesktopState>,
    input: InstallProgressInput,
) -> Result<Option<progress::InstallSnapshot>, String> {
    // Installation owns the instance mutation lock. Observers only read this
    // bounded in-memory snapshot, so progress remains available while it runs.
    state
        .ark_tools_progress
        .snapshot(&input.instance_id, input.operation_id.as_deref())
}

fn finish_installation(
    preparation: &mut progress::InstallLease,
    storage: &StorageBootstrap,
    instance_id: &str,
    operation_id: &str,
    error: Option<&str>,
) -> Option<progress::InstallSnapshot> {
    let snapshot = preparation.snapshot();
    let terminal = preparation.finish(error.map(str::to_owned));
    append_desktop_app_log(
        storage,
        if error.is_some() { "error" } else { "info" },
        if error.is_some() {
            "instance.ark_tools.install.failed"
        } else {
            "instance.ark_tools.install.ready"
        },
        error.unwrap_or("ARK server extension installed and verified"),
        json!({"instance_id": instance_id, "operation_id": operation_id,
            "phase": if error.is_some() { progress::InstallPhase::Failed } else { progress::InstallPhase::Ready },
            "last_phase": snapshot.as_ref().map(|value| value.update.phase),
            "source": snapshot.as_ref().and_then(|value| value.update.source.as_deref()), "error": error}),
    );
    terminal
}

#[tauri::command]
pub async fn prepare_ark_tools(
    state: tauri::State<'_, DesktopState>,
    input: PrepareInput,
) -> Result<PreparedToolsStatus, String> {
    let operation = state.begin_storage_context_operation("ARK creature extension installation")?;
    let storage = std::sync::Arc::new(state.bootstrap_storage()?);
    let operation_id = input
        .operation_id
        .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
    let mut preparation = state
        .ark_tools_progress
        .begin(input.instance_id.clone(), operation_id.clone())?;
    let reporter = preparation.reporter();
    append_desktop_app_log(
        &storage,
        "info",
        "instance.ark_tools.install.started",
        "ARK server extension installation started",
        json!({"instance_id": input.instance_id, "operation_id": operation_id, "phase": progress::InstallPhase::Queued}),
    );
    let prepared: Result<_, String> = async {
        initialize_database(&storage.paths).await.map_err(|e| e.to_string())?;
        reconcile_runtime_state(&state).await?;
        let guard = state.acquire_instance_mutation(&input.instance_id).await;
        reporter(progress::InstallUpdate { phase: progress::InstallPhase::Checking, source: None, downloaded_bytes: None, total_bytes: None });
        let details = instance(&storage, &input.instance_id).await?;
        if details.active_run.is_some()
            || state.runtime_supervisor.lock().map_err(|_| "Runtime supervisor lock poisoned.")?.is_tracked(&input.instance_id)
            || state.pending_runtime_start_instance_ids()?.contains(&input.instance_id)
        {
            return Err("请先停止实例并取消待启动操作，再安装方舟生物工具扩展。".into());
        }
        if details.summary.module_id == "arksurvivalascended" && !input.allow_matching_symbols_download {
            return Err("ASA requires permission to download server-version symbol offsets from the extension maintainer's CDN.".into());
        }
        let root = owned_root(&storage, &details).await?;
        let install_guard = app_steamcmd::acquire_game_install_lifecycle(&state.install_locks,
            &details.summary.module_id, std::slice::from_ref(&root)).await.map_err(|e| steamcmd_error_message(&e))?;
        app_storage::ensure_program_archive_dependencies(&storage.paths, &root).await.map_err(|e| e.to_string())?;
        let payload = embedded(&details.summary.module_id)?;
        Ok((guard, install_guard, root, details.summary.module_id, payload))
    }.await;
    let (guard, install_guard, root, module_id, payload) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            let _ = finish_installation(
                &mut preparation,
                &storage,
                &input.instance_id,
                &operation_id,
                Some(&error),
            );
            return Err(error);
        }
    };
    let source_preference = app_network::SourcePreference::from_locale(input.locale.as_deref());
    let task_storage = std::sync::Arc::clone(&storage);
    let instance_id = input.instance_id;
    let task_instance_id = instance_id.clone();
    let task_operation_id = operation_id.clone();
    // A closed tab must not release the instance lock halfway through publication.
    spawn_storage_context_task(&operation, async move {
        let (_instance, _install) = (guard, install_guard);
        let result = install::install(root, module_id, payload, source_preference, reporter).await.and_then(|status| {
            if !status.ready {
                return Err(status.issue.unwrap_or_else(|| "ARK extension installation did not pass verification.".into()));
            }
            Ok(ToolsStatus::from(status))
        });
        let terminal = finish_installation(&mut preparation, &task_storage, &task_instance_id, &task_operation_id, result.as_ref().err().map(String::as_str));
        result.and_then(|status| {
            let progress = terminal.ok_or("ARK installation completed without its final progress receipt")?;
            Ok(PreparedToolsStatus { status, progress })
        })
    })
    .await
    .map_err(|e| {
        let error = format!("ARK extension installation task failed: {e}");
        append_desktop_app_log(&storage, "error", "instance.ark_tools.install.failed", &error,
            json!({"instance_id": instance_id, "operation_id": operation_id, "phase": progress::InstallPhase::Failed}));
        error
    })?
}

#[tauri::command]
pub async fn spawn_ark_creature(
    state: tauri::State<'_, DesktopState>,
    mut input: SpawnInput,
) -> Result<SpawnResult, String> {
    let mut audit = SpawnAudit::new(
        state
            .storage_source()
            .resolve_paths()
            .ok()
            .map(|paths| paths.app_log_path()),
        &input,
    );
    protocol::spawn_command(&input).map_err(|error| audit.before_send("invalid_input", error))?;
    audit.advance("storage_lease");
    let operation = state
        .begin_storage_context_operation("ARK creature generation")
        .map_err(|error| audit.before_send("storage_operation_unavailable", error))?;
    audit.advance("storage");
    let storage = state
        .bootstrap_storage()
        .map_err(|error| audit.before_send("storage_unavailable", error))?;
    audit.path = Some(storage.paths.app_log_path());
    audit.advance("database");
    initialize_database(&storage.paths)
        .await
        .map_err(|error| audit.before_send("database_unavailable", error))?;
    audit.advance("runtime_reconciliation");
    reconcile_runtime_state(&state)
        .await
        .map_err(|error| audit.before_send("runtime_reconciliation_failed", error))?;
    audit.advance("instance_lock");
    let guard = state.acquire_instance_mutation(&input.instance_id).await;
    audit.advance("instance");
    let details = instance(&storage, &input.instance_id)
        .await
        .map_err(|error| audit.before_send("instance_unavailable", error))?;
    audit.context["module_id"] = json!(details.summary.module_id);
    audit.advance("target");
    let details =
        super::commands_ark_map::selected_target(&details, &input.process_key, input.run_id)
            .map_err(|error| audit.before_send("target_run_unavailable", error))?;
    audit.context["process_id"] = json!(details.active_run.as_ref().and_then(|run| run.pid));
    audit.advance("endpoint");
    ensure_endpoint(&details)
        .await
        .map_err(|error| audit.before_send("rcon_endpoint_unverified", error))?;
    audit.advance("program_ownership");
    let root = owned_root(&storage, &details)
        .await
        .map_err(|error| audit.before_send("program_ownership_unverified", error))?;
    // Retain ownership through both the mutation and independent read-back, even
    // if the IPC waiter disappears. Never automatically resend a mutation.
    spawn_storage_context_task(&operation, async move {
        let _instance = guard;
        let inspected = resolve_and_execute_spawn(
            &mut input,
            root,
            &details.summary.module_id,
            &mut audit,
            |command| {
                let details = &details;
                async move { dispatch(details, &command).await }
            },
        )
        .await?;
        audit.succeed(&inspected);
        Ok(SpawnResult {
            instance_id: input.instance_id,
            process_key: input.process_key,
            run_id: input.run_id,
            request_id: input.request_id,
            creature: inspected,
        })
    })
    .await
    .map_err(|_| "生成任务意外中止，结果未确认；请检查服务器和应用日志，勿重复生成。".to_owned())?
}
