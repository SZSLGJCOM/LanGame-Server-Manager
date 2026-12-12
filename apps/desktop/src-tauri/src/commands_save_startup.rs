//! Prepare save prerequisites under the same leases as the subsequent launch.
//! First installation and later refresh use one path; no game is hot-patched.
use super::*;
use crate::state::StorageContextTaskLease;

pub(super) fn requires_private_program(module: &str) -> bool {
    super::commands_managed_save_control::requires_automatic_setup(module)
        || crate::unreal_loader::supported(module)
        || matches!(
            module,
            "valheim" | "runescapedragonwilds" | "theforest" | "enshrouded"
        )
}

/// Reserve both roots together: lifecycle locks also contain the module key,
/// so acquiring a second root while retaining the first would deadlock.
pub(super) fn program_roots(
    instance: &InstanceDetails,
    current: &Path,
) -> Result<Vec<PathBuf>, String> {
    let mut roots = vec![current.to_owned()];
    if requires_private_program(&instance.summary.module_id) {
        let target = super::commands_program_storage::instance_root(instance)?.join("runtime");
        if !roots.contains(&target) {
            roots.push(target);
        }
    }
    Ok(roots)
}

pub(super) struct SharedProgramStart<'a> {
    pub descriptor: &'a ModuleDescriptor,
    pub instance: &'a InstanceDetails,
    pub reservation: &'a RuntimeStartReservationLease,
    pub version_query: &'a mut Option<app_steamcmd::StartupProgramQuery>,
    pub context: PrestartUpdateLogContext<'a>,
}

/// Repair the shared source before detachment requires a complete clean copy.
/// Healthy sources still detach first, avoiding unnecessary shared mutations.
pub(super) async fn repair_shared_program_before_detach(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    mut guards: super::commands_runtime_lifecycle::RuntimeProgramGuards,
    request: SharedProgramStart<'_>,
) -> Result<
    (
        super::commands_runtime_lifecycle::RuntimeProgramGuards,
        Option<PrestartProgramReport>,
    ),
    String,
> {
    let SharedProgramStart {
        descriptor,
        instance,
        reservation,
        version_query,
        context,
    } = request;
    if !requires_private_program(&instance.summary.module_id)
        || super::commands_program_storage::program_mode(instance)?
            != app_storage::InstanceProgramMode::Shared
        || app_core::InstanceProgramUpdatePolicy::from_settings_json(&instance.settings_json)?
            == app_core::InstanceProgramUpdatePolicy::Pinned
    {
        return Ok((guards, None));
    }
    let root = super::commands_runtime_lifecycle::private_runtime_install_root(instance)?;
    let module =
        map_module_details_with_install_state(&storage.settings, descriptor, Some(root.as_str()));
    if !should_run_prestart_update(&module) {
        return Ok((guards, None));
    }
    let mut force_repair = false;
    if module.summary.install_state == InstallState::Installed {
        let checked_root = PathBuf::from(&root);
        let checked_descriptor = descriptor.clone();
        let cancellation = reservation.storage_operation().cancellation_token();
        let requires_repair = spawn_blocking_storage_context_task(reservation, move || {
            app_storage::program_copy_requires_repair(
                &checked_root,
                &checked_descriptor,
                Some(&cancellation),
            )
            .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("Program readiness worker failed: {error}"))??;
        match requires_repair {
            Some(false) => return Ok((guards, None)),
            Some(true) => force_repair = true,
            None => {}
        }
    }
    let install_guard = guards
        .1
        .take()
        .ok_or("startup program lifecycle lock is missing")?;
    let outcome = Box::pin(
        super::commands_runtime_prestart_update::run_prestart_update_with_repair(
            state,
            storage,
            PrestartUpdateRequest {
                descriptor,
                module: &module,
                instance,
                install_guard,
                reservation,
                version_query: version_query.take(),
                context,
            },
            force_repair,
        ),
    )
    .await?;
    guards.1 = Some(outcome.install_guard);
    Ok((guards, Some(outcome.report)))
}

pub(super) async fn ensure_private_program(
    storage: &StorageBootstrap,
    descriptor: &ModuleDescriptor,
    instance: InstanceDetails,
    reservation: &RuntimeStartReservationLease,
    guards: super::commands_runtime_lifecycle::RuntimeProgramGuards,
) -> Result<
    (
        super::commands_runtime_lifecycle::RuntimeProgramGuards,
        InstanceDetails,
    ),
    String,
> {
    if !requires_private_program(&instance.summary.module_id)
        || super::commands_program_storage::program_mode(&instance)?
            == app_storage::InstanceProgramMode::Independent
    {
        return Ok((guards, instance));
    }
    let storage = storage.clone();
    let descriptor = descriptor.clone();
    let cancellation = reservation.storage_operation().cancellation_token();
    let (guards, result) = spawn_storage_context_task(reservation, async move {
        let result = async {
            let target = super::commands_program_storage::instance_root(&instance)?.join("runtime");
            guards
                .1
                .as_ref()
                .ok_or("startup program lifecycle lock is missing")?
                .ensure_scope(&instance.summary.module_id, &target)
                .map_err(|error| steamcmd_error_message(&error))?;
            let current = app_storage::resolve_instance_runtime_root(
                super::commands_program_storage::instance_root(&instance)?,
            )
            .map_err(|error| error.to_string())?;
            guards
                .1
                .as_ref()
                .ok_or("startup program lifecycle lock is missing")?
                .ensure_scope(&instance.summary.module_id, &current)
                .map_err(|error| steamcmd_error_message(&error))?;
            app_storage::ensure_program_archive_dependencies(&storage.paths, &current)
                .await
                .map_err(|error| error.to_string())?;
            app_storage::detach_instance_program(
                &storage.paths,
                &descriptor,
                &instance.summary.id,
                Some(cancellation),
            )
            .await
            .map_err(|error| error.to_string())?;
            read_instance_details(&storage.paths, &instance.summary.id)
                .await
                .map_err(|error| error.to_string())
        }
        .await;
        (guards, result)
    })
    .await
    .map_err(|error| format!("Automatic save program preparation failed: {error}"))?;
    Ok((guards, result?))
}

#[derive(Debug)]
pub(super) struct SavePreparation {
    pub environment: Vec<(String, String)>,
    pub available: bool,
}

pub(super) async fn cleanup_retired_files<L: StorageContextTaskLease>(
    instance: &InstanceDetails,
    operation: &L,
) -> Result<(), String> {
    super::commands_managed_save_control::cleanup_for_start(instance, operation).await?;
    let retired = instance.clone();
    spawn_blocking_storage_context_task(operation, move || {
        crate::live_players::file_ipc::unreal_world_save::cleanup_retired(&retired)
    })
    .await
    .map_err(|error| format!("Retired Unreal save cleanup failed: {error}"))?
}

pub(super) async fn ensure_for_start<L: StorageContextTaskLease>(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    operation: &L,
    log_path: Option<&str>,
    native_extension_prepared: bool,
) -> Result<SavePreparation, String> {
    cleanup_retired_files(instance, operation).await?;
    let module = instance.summary.module_id.as_str();
    if !crate::unreal_loader::supported(module)
        && module != "runescapedragonwilds"
        && module != "valheim"
        && module != "enshrouded"
        && module != "theforest"
        && !super::commands_managed_save_control::requires_automatic_setup(module)
    {
        return Ok(SavePreparation {
            environment: Vec::new(),
            available: true,
        });
    }
    if let Some(path) = log_path {
        let _ = append_startup_console_line(path, "正在检查并自动准备保存扩展及所需加载器…", "");
    }
    let environment = if matches!(module, "enshrouded" | "theforest") {
        native_extension_prepared.then(Vec::new)
    } else if module == "runescapedragonwilds" {
        validate_unreal_environment(std::iter::empty())?;
        let details = instance.clone();
        let environment = spawn_blocking_storage_context_task(operation, move || {
            let root = crate::live_players::dragonwilds_control::preparation_root(&details)?;
            if !super::commands_dragonwilds_player_query::owns_compatible_loader(&root)? {
                return Ok(None);
            }
            super::commands_dragonwilds_player_query::ensure_program_stopped(&root)?;
            crate::live_players::dragonwilds_control::startup_environment(&details).map(Some)
        })
        .await
        .map_err(|error| format!("Dragonwilds save session preparation failed: {error}"))??;
        environment.map(|value| vec![value])
    } else if crate::unreal_loader::supported(module) {
        ensure_unreal(instance, operation).await?
    } else if module == "valheim" {
        super::commands_valheim_control::ensure_for_start(storage, instance, operation)
            .await?
            .map(|value| vec![value])
    } else {
        super::commands_managed_save_control::ensure_for_start(storage, instance, operation).await?
    };
    let Some(environment) = environment else {
        if let Some(path) = log_path {
            let _ = append_startup_console_line(
                path,
                "本次未能准备保存扩展，手动保存暂不可用；游戏服务器将继续原生启动。",
                "",
            );
        }
        return Ok(SavePreparation {
            environment: Vec::new(),
            available: false,
        });
    };
    if let Some(path) = log_path {
        let _ = append_startup_console_line(path, "保存扩展及加载器检查完成。", "");
    }
    Ok(SavePreparation {
        environment,
        available: true,
    })
}

/// Caller owns the stopped instance and its independent program lifecycle lock.
pub(super) async fn ensure_unreal<L: StorageContextTaskLease>(
    instance: &InstanceDetails,
    operation: &L,
) -> Result<Option<Vec<(String, String)>>, String> {
    if !ensure_unreal_files(instance, operation).await? {
        return Ok(None);
    }
    if instance.summary.module_id == "windrose" {
        return Ok(Some(Vec::new()));
    }
    let details = instance.clone();
    spawn_blocking_storage_context_task(operation, move || {
        crate::live_players::file_ipc::unreal_world_save::startup_environment(&details)
            .map(|environment| Some(environment.into_iter().collect()))
    })
    .await
    .map_err(|error| format!("Save session preparation failed: {error}"))?
}

/// Updating a stopped program prepares compatible files without minting a run session.
pub(super) async fn ensure_unreal_files<L: StorageContextTaskLease>(
    instance: &InstanceDetails,
    operation: &L,
) -> Result<bool, String> {
    validate_unreal_environment(std::iter::empty())?;
    let details = instance.clone();
    let (root, preparation) = spawn_blocking_storage_context_task(operation, move || {
        let root = if details.summary.module_id == "windrose" {
            crate::live_players::file_ipc::windrose_world_save::validate_preparation(&details)?
        } else {
            crate::live_players::file_ipc::unreal_world_save::validate_preparation(&details)?
        };
        let preparation = crate::unreal_loader::prepare_startup(&root, &details.summary.module_id)?;
        Ok::<_, String>((root, preparation))
    })
    .await
    .map_err(|error| format!("Save loader inspection failed: {error}"))??;
    let prepared = match preparation {
        crate::unreal_loader::StartupState::Unavailable => return Ok(false),
        crate::unreal_loader::StartupState::Ready => None,
        crate::unreal_loader::StartupState::NeedsInstall => {
            Some(crate::unreal_loader::prepare(&instance.summary.module_id).await?)
        }
    };
    let details = instance.clone();
    spawn_blocking_storage_context_task(operation, move || {
        let current = if details.summary.module_id == "windrose" {
            crate::live_players::file_ipc::windrose_world_save::validate_preparation(&details)?
        } else {
            crate::live_players::file_ipc::unreal_world_save::validate_preparation(&details)?
        };
        if current != root {
            return Err("The native save program changed during loader preparation.".into());
        }
        if let Some(prepared) = prepared {
            crate::unreal_loader::install(&root, &details.summary.module_id, &prepared)?;
        }
        if details.summary.module_id == "windrose" {
            crate::live_players::file_ipc::windrose_world_save::ensure_prepared(&details)?;
        } else {
            crate::live_players::file_ipc::unreal_world_save::ensure_prepared(&details)?;
        }
        Ok(true)
    })
    .await
    .map_err(|error| format!("Automatic save loader installation failed: {error}"))?
}

pub(super) fn validate_unreal_environment<'a>(
    environment: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> Result<(), String> {
    if std::env::var_os("UE4SS_MODS_PATHS").is_some_and(|value| !value.is_empty())
        || environment
            .into_iter()
            .any(|(key, value)| key.eq_ignore_ascii_case("UE4SS_MODS_PATHS") && !value.is_empty())
    {
        return Err("An existing UE4SS_MODS_PATHS override can replace the managed save mod. It was preserved; resolve that configuration conflict before starting this native save extension.".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "commands_save_startup_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "commands_unreal_startup_tests.rs"]
mod unreal_startup_tests;
