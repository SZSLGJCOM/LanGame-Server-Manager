//! Mutate the program only under both lifecycle guards. Shared repair, game updates
//! and mod providers pass the same install lease forward in dependency order.
use super::start_preflight::CheckedStart;
use super::*;
use crate::commands::{
    commands_file_mods, commands_mods, commands_runtime_ark, commands_save_startup,
};

pub(super) struct UpdatedProgram {
    pub guards: RuntimeProgramGuards,
    pub instance: InstanceDetails,
    pub descriptor: ModuleDescriptor,
    pub remapped_ports: Option<Vec<PortBinding>>,
    pub windrose: Option<windrose_lifecycle::PreparedBootstrap>,
    pub startup_log_stamp: u128,
    pub program_changed: bool,
    pub warnings: Vec<app_core::RuntimeStartWarning>,
}

impl RuntimeStart<'_> {
    pub(super) async fn update_program(
        &self,
        checked: CheckedStart,
        log_path: Option<&str>,
    ) -> Result<UpdatedProgram, String> {
        let Self {
            state,
            storage,
            instance_id,
            source,
            reservation,
            ..
        } = *self;
        let CheckedStart {
            instance,
            guards,
            descriptor,
            mut versions,
            preserve_confirmed_ports,
            ..
        } = checked;
        let context = || PrestartUpdateLogContext {
            source,
            console_log_path: log_path,
        };
        let network_storage = storage.clone();
        let network_reservation = reservation.clone();
        let (guards, instance) = run_runtime_start_worker_to_completion(reservation, async move {
            let instance = crate::astroneer_public_ip::prepare_for_start(
                &network_storage,
                &network_reservation,
                instance,
            )
            .await?;
            Ok((guards, instance))
        })
        .await?;
        let guards = commands_file_mods::recover_before_start(
            storage,
            reservation,
            instance_id,
            &descriptor.manifest_toml,
            guards,
        )
        .await?;
        let (program_guards, update_before_detach) =
            Box::pin(commands_save_startup::repair_shared_program_before_detach(
                state,
                storage,
                guards,
                commands_save_startup::SharedProgramStart {
                    descriptor: &descriptor,
                    instance: &instance,
                    reservation,
                    version_query: &mut versions.program,
                    context: context(),
                },
            ))
            .await?;
        let ((instance_lock, shared_install_guard), instance) =
            commands_save_startup::ensure_private_program(
                storage,
                &descriptor,
                instance,
                reservation,
                program_guards,
            )
            .await?;
        let remapped_ports = plan_ports(&instance, &descriptor, preserve_confirmed_ports)?;
        // A pending native bootstrap may contain partial JSON. Acquire its recovery
        // session before ordinary rendering can parse or overwrite that evidence.
        let windrose_bootstrap = Box::pin(windrose_lifecycle::prepare_if_required(
            &storage.paths,
            &instance,
        ))
        .await?;
        let private_root = private_runtime_install_root(&instance)?;
        let module = map_module_details_with_install_state(
            &storage.settings,
            &descriptor,
            Some(private_root.as_str()),
        );
        let startup_log_stamp = current_unix_ms();
        let install_guard =
            shared_install_guard.ok_or("startup program lifecycle lock is missing")?;
        // Keep the installer state machine out of nested confirmation/start frames
        // so the default Windows thread stack can enter automatic update checks.
        let program_update = match update_before_detach {
            Some(report) => PrestartUpdateOutcome {
                install_guard,
                report,
            },
            None => {
                Box::pin(run_prestart_update_if_needed(
                    state,
                    storage,
                    PrestartUpdateRequest {
                        descriptor: &descriptor,
                        module: &module,
                        instance: &instance,
                        install_guard,
                        reservation,
                        version_query: versions.program,
                        context: context(),
                    },
                ))
                .await?
            }
        };
        let workshop_update = Box::pin(commands_mods::workshop_start::update_before_start(
            state,
            storage,
            commands_mods::workshop_start::WorkshopStartRequest {
                descriptor: &descriptor,
                instance: &instance,
                install_guard: program_update.install_guard,
                reservation,
                revisions: versions.workshop,
                context: context(),
            },
        ))
        .await?;
        let thunderstore_update = Box::pin(commands_mods::thunderstore_start::update_before_start(
            state,
            storage,
            commands_mods::thunderstore_start::ThunderstoreStartRequest {
                descriptor: &descriptor,
                instance: &instance,
                install_guard: workshop_update.install_guard,
                reservation,
                context: context(),
            },
        ))
        .await?;
        let program_guards = (instance_lock, Some(thunderstore_update.install_guard));
        let mut warnings = program_update.report.warnings;
        warnings.extend(workshop_update.warnings);
        warnings.extend(thunderstore_update.warnings);
        Ok(UpdatedProgram {
            guards: program_guards,
            instance,
            descriptor,
            remapped_ports,
            windrose: windrose_bootstrap,
            startup_log_stamp,
            program_changed: program_update.report.program_changed,
            warnings,
        })
    }
}

fn plan_ports(
    instance: &InstanceDetails,
    descriptor: &ModuleDescriptor,
    preserve_confirmed_ports: bool,
) -> Result<Option<Vec<PortBinding>>, String> {
    let instance_id = &instance.summary.id;
    let port_groups = commands_runtime_ark::port_groups(instance, &descriptor.runtime.port_groups)?;
    let remapped_ports = app_runtime::remap_taken_port_bindings_for_module(
        &instance.summary.module_id,
        &instance.summary.bind_ip,
        &instance.ports,
        &port_groups,
    )
    .map_err(|error| format!("failed to prepare startup ports for `{instance_id}`: {error}"))?;
    // The snapshot binds the confirmed configuration. Automatic conflict
    // recovery must not change its ports after CAS and before the actual start.
    if preserve_confirmed_ports && remapped_ports.is_some() {
        return Err(String::from(
            "The confirmed ports are no longer available without remapping. Request a new configuration preview before starting.",
        ));
    }
    Ok(remapped_ports)
}
