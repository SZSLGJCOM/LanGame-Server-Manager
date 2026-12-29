//! Native file publication, runtime selection and launch environment composition.
use super::start_program::UpdatedProgram;
use super::*;
use crate::commands::{
    commands_ark_tools, commands_astroneer_startup, commands_dragonwilds_player_control,
    commands_dragonwilds_player_query, commands_enshrouded_control, commands_managed_save_control,
    commands_runtime_environment, commands_save_startup, commands_theforest_control,
};

pub(super) struct PreparedLaunch {
    pub instance: InstanceDetails,
    pub module: ModuleDetails,
    pub plans: Vec<ProcessLaunchPlan>,
    pub warnings: Vec<app_core::RuntimeStartWarning>,
    pub native_extension_prepared: bool,
    pub save_available: bool,
    pub first_world: Option<commands_astroneer_startup::Plan>,
    pub windrose: Option<DeferredConfiguration>,
}

pub(super) struct DeferredConfiguration {
    pub bootstrap: windrose_lifecycle::PreparedBootstrap,
    pub ports: Option<Vec<PortBinding>>,
    pub log_stamp: u128,
}

impl RuntimeStart<'_> {
    pub(super) async fn prepare_launch(
        &self,
        program: UpdatedProgram,
        log_path: Option<String>,
    ) -> Result<(RuntimeProgramGuards, PreparedLaunch), String> {
        let Self {
            state,
            storage,
            reservation,
            ..
        } = *self;
        let UpdatedProgram {
            guards,
            instance,
            descriptor,
            mut remapped_ports,
            windrose,
            startup_log_stamp,
            program_changed,
            mut warnings,
        } = program;
        let windrose = windrose.map(|bootstrap| DeferredConfiguration {
            bootstrap,
            ports: remapped_ports.take(),
            log_stamp: startup_log_stamp,
        });
        let defer_materialization = windrose.is_some();
        let worker_storage = storage.clone();
        let operation = reservation.clone();
        let worker_log = log_path.clone();
        // Keep both locks with the worker across every filesystem mutation even
        // if the caller stops waiting. Re-read the installed module after updates.
        let (guards, instance, module, native_extension_prepared) =
            run_runtime_start_worker_to_completion(reservation, async move {
                let log = worker_log.as_deref();
                commands_ark_tools::refresh_owned_asa_proxy_for_start(&instance).await?;
                Box::pin(commands_dragonwilds_player_query::prepare(
                    &instance,
                    operation.storage_operation(),
                    log.map(Path::new),
                ))
                .await?;
                Box::pin(commands_dragonwilds_player_control::prepare(
                    &instance,
                    log.map(Path::new),
                ))
                .await?;
                let instance = if defer_materialization {
                    instance
                } else {
                    let id = instance.summary.id.clone();
                    materialize_runtime_start_configuration(
                        worker_storage.paths.clone(),
                        instance,
                        remapped_ports,
                        id,
                    )
                    .await?
                };
                let private_root = private_runtime_install_root(&instance)?;
                app_steamcmd::read_program_install_revision(
                    Path::new(&worker_storage.settings.servers_root),
                    &instance.summary.module_id,
                    Path::new(&private_root),
                )
                .map_err(|error| steamcmd_error_message(&error))?;
                let module = map_module_details_with_install_state(
                    &worker_storage.settings,
                    &descriptor,
                    Some(&private_root),
                );
                crate::astroneer_console::validate_start_settings(&instance)?;
                let forest =
                    commands_theforest_control::prepare(&worker_storage, &instance).await?;
                let enshrouded = commands_enshrouded_control::prepare(
                    &worker_storage,
                    &instance,
                    log,
                    program_changed,
                )
                .await?;
                Ok((guards, instance, module, forest && enshrouded))
            })
            .await?;
        let (module, mut plans) = Box::pin(commands_runtime_environment::prepare(
            state,
            storage,
            &instance,
            module,
            reservation,
            log_path.as_deref(),
        ))
        .await?;
        configure_environment(&instance, &mut plans)?;
        let save_storage = storage.clone();
        let operation = reservation.clone();
        let save_log = log_path.clone();
        let (guards, instance, save) =
            run_runtime_start_worker_to_completion(reservation, async move {
                let save = commands_save_startup::ensure_for_start(
                    &save_storage,
                    &instance,
                    &operation,
                    save_log.as_deref(),
                    native_extension_prepared,
                )
                .await?;
                Ok((guards, instance, save))
            })
            .await?;
        if !save.available {
            warnings.push(app_core::RuntimeStartWarning::manual_save_unavailable(
                log_path.clone(),
            ));
            if instance.summary.module_id == "theforest" {
                warnings.push(app_core::RuntimeStartWarning::graceful_stop_unavailable(
                    log_path,
                ));
            }
        }
        let (guards, instance, first_world) =
            spawn_blocking_storage_context_task(reservation, move || {
                let result = commands_astroneer_startup::prepare(&instance);
                (guards, instance, result)
            })
            .await
            .map_err(|error| format!("First-world preparation task failed: {error}"))?;
        let first_world = first_world?;
        for (key, value) in save.environment {
            if key == "DOTNET_STARTUP_HOOKS" {
                commands_managed_save_control::validate_startup_hook_environment(
                    plans.iter().flat_map(|plan| &plan.launch_plan.environment),
                )?;
            }
            set_launch_environment(&mut plans, &key, &value);
        }
        assign_process_log_paths_with_stamp(&instance, &mut plans, startup_log_stamp)?;
        Ok((
            guards,
            PreparedLaunch {
                instance,
                module,
                plans,
                warnings,
                native_extension_prepared,
                save_available: save.available,
                first_world,
                windrose,
            },
        ))
    }
}

fn configure_environment(
    instance: &InstanceDetails,
    plans: &mut [ProcessLaunchPlan],
) -> Result<(), String> {
    let module = instance.summary.module_id.as_str();
    if module == "enshrouded" {
        crate::live_players::enshrouded_native::takaro::configure_launch(instance, plans)?;
    }
    let variables = || plans.iter().flat_map(|plan| &plan.launch_plan.environment);
    match module {
        "runescapedragonwilds" => {
            crate::live_players::dragonwilds_control::validate_save_environment(variables())?
        }
        "barotrauma" => {
            commands_managed_save_control::validate_startup_hook_environment(variables())?
        }
        _ => {}
    }
    if crate::unreal_loader::supported(module) {
        commands_save_startup::validate_unreal_environment(variables())?;
    }
    Ok(())
}

pub(super) fn set_launch_environment(plans: &mut [ProcessLaunchPlan], key: &str, value: &str) {
    for plan in plans {
        let environment = &mut plan.launch_plan.environment;
        environment.retain(|existing, _| !existing.eq_ignore_ascii_case(key));
        environment.insert(key.to_owned(), value.to_owned());
    }
}

pub(super) async fn materialize_runtime_start_configuration(
    paths: app_storage::StoragePaths,
    instance: InstanceDetails,
    remapped_ports: Option<Vec<PortBinding>>,
    instance_id: String,
) -> Result<InstanceDetails, String> {
    let previous_ports = if let Some(remapped_ports) = remapped_ports {
        let previous_ports = instance.ports.clone();
        let probe = app_runtime::port_availability_probe(&instance.summary.bind_ip)?;
        app_storage::update_instance_ports_with_probe(
            &paths,
            &instance.summary.id,
            &remapped_ports,
            probe,
        )
        .await
        .map_err(|error| {
            format!("failed to persist startup port remap for `{instance_id}`: {error}")
        })?;
        Some(previous_ports)
    } else {
        None
    };

    match materialize_instance_configuration_for_start(&paths, &instance.summary.id).await {
        Ok(materialized) => Ok(materialized),
        Err(error) => {
            let failure = |action: &str| {
                if matches!(
                    error,
                    app_storage::StorageError::TheIsleHostConfigurationRequired
                ) {
                    return json!({
                        "code": "theisle_host_configuration_required",
                        "message": error.to_string(),
                    })
                    .to_string();
                }
                format!("failed to {action} for `{instance_id}`: {error}")
            };
            let Some(previous_ports) = previous_ports else {
                return Err(failure("materialize startup configuration"));
            };
            let rollback =
                match update_instance_ports(&paths, &instance.summary.id, &previous_ports).await {
                    Ok(_) => materialize_instance_configuration(&paths, &instance.summary.id)
                        .await
                        .map(|_| ()),
                    Err(rollback_error) => Err(rollback_error),
                };
            Err(match rollback {
                Ok(()) => failure("render remapped startup ports"),
                Err(rollback_error) => format!(
                    "failed to render remapped startup ports for `{instance_id}`: {error}; rollback failed: {rollback_error}"
                ),
            })
        }
    }
}
