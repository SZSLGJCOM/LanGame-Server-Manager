//! Admission and snapshot validation precede any program update or file rendering.
use super::*;
use crate::commands::{
    commands_ark_tools, commands_autostart, commands_program_storage,
    commands_runtime_prestart_update, commands_save_startup, commands_terraria_world,
    runtime_exit::conan_recovery_exit,
};

pub(super) struct CheckedStart {
    pub instance: InstanceDetails,
    pub descriptor: ModuleDescriptor,
    pub versions: startup_versions::StartupVersions,
    pub guards: RuntimeProgramGuards,
    pub fresh_world: Option<String>,
    pub preserve_confirmed_ports: bool,
}

impl RuntimeStart<'_> {
    pub(super) async fn preflight(
        &self,
        preconditions: RuntimeStartPreconditions,
    ) -> Result<CheckedStart, String> {
        let Self {
            state,
            storage,
            instance_id,
            source,
            reservation,
            app_handle,
        } = *self;
        let RuntimeStartPreconditions {
            world_start: expected_world_start,
            instance: expected_instance,
            file_changes: expected_file_changes,
        } = preconditions;
        let preserve_confirmed_ports = expected_instance.is_some();
        ensure_storage_context_snapshot_current(state, storage, "runtime start")?;
        // The preview permit must precede the instance lock. Only interrupt admission:
        // once a worker owns a mutation, its leases must follow it to completion.
        let admission = async {
            let permit = if matches!(
                &expected_world_start,
                Some(WorldStartConfirmation::DontStarve(_))
            ) {
                Some(acquire_dst_world_preview_permit().await?)
            } else {
                None
            };
            let lock = state.acquire_instance_mutation(instance_id).await;
            Ok::<_, String>((permit, lock))
        };
        let (world_preview_permit, instance_lock) = tokio::select! {
            biased;
            _ = reservation.cancelled() => return Err(self.cancellation_error()),
            result = admission => result?,
        };
        self.ensure_allowed()?;
        self.check_idle().await?;
        let recovery_paths = storage.paths.clone();
        let recovery_instance_id = instance_id.to_owned();
        let instance_lock = run_runtime_start_worker_to_completion(reservation, async move {
            app_storage::recover_interrupted_instance_runtime(
                &recovery_paths,
                &recovery_instance_id,
            )
            .await
            .map_err(|error| error.to_string())?;
            Ok(instance_lock)
        })
        .await?;
        let instance = read_instance_details(&storage.paths, instance_id)
            .await
            .map_err(|error| error.to_string())?;
        // A new desktop session has no in-memory stop request. Check only the
        // latest run, before an unattended start can update the program or world.
        if source == commands_autostart::AUTOSTART_SOURCE
            && instance.summary.autostart
            && instance.summary.module_id == "conanexiles"
            && let Some(last) = app_storage::read_latest_instance_run(&storage.paths, instance_id)
                .await
                .map_err(|error| error.to_string())?
            && last.crash_flag
            && conan_recovery_exit(last.exit_code)
        {
            return Err(json!({
                "code": "conan_autostart_review_required",
                "instance_id": instance_id,
                "exit_code": last.exit_code,
                "message": "Conan Exiles exited abnormally. Check the world and backups, then start the server manually."
            }).to_string());
        }
        begin_owned_startup_session(app_handle, state, &instance, reservation).await?;
        let root = commands_program_storage::instance_root(&instance)?;
        let program_root =
            app_storage::resolve_instance_runtime_root(root).map_err(|error| error.to_string())?;
        if let Some(expected) = expected_instance
            && serde_json::to_value(&instance).map_err(|error| error.to_string())?
                != serde_json::to_value(&expected).map_err(|error| error.to_string())?
        {
            return Err(String::from(
                "The server changed after the start operation was prepared. Request a new preview before starting.",
            ));
        }
        let descriptor = launch_descriptor(storage, &instance.summary.module_id)?;
        if instance.summary.module_id == app_runtime::TabletopLaunch::MODULE_ID {
            tabletop_server_credentials::check_presence(&instance.summary.id, reservation).await?;
            self.ensure_allowed()?;
        }
        // Query before locking program roots so separate instances can share upstream reads.
        let versions = Box::pin(startup_versions::query(
            state,
            storage,
            &descriptor,
            &instance,
            &program_root,
            reservation,
        ))
        .await?;
        let program_roots = commands_save_startup::program_roots(&instance, &program_root)?;
        let shared_install_guard = Some(
            commands_runtime_prestart_update::acquire_prestart_program_roots(
                state,
                &instance.summary.module_id,
                &program_roots,
                reservation,
            )
            .await?,
        );
        // Never render or launch against a partially published native extension.
        commands_ark_tools::ensure_can_start_instance(&instance).await?;
        app_storage::ensure_instance_backup_ready(&storage.paths, instance_id)
            .await
            .map_err(|error| error.to_string())?;
        if app_storage::instance_uses_exclusive_program(root).map_err(|error| error.to_string())? {
            app_storage::ensure_program_archive_dependencies(&storage.paths, &program_root)
                .await
                .map_err(|error| error.to_string())?;
        }
        self.validate_patched_files(&expected_file_changes).await?;
        let (instance_lock, shared_install_guard, instance, fresh_world) =
            match expected_world_start {
                Some(WorldStartConfirmation::DontStarve(expected)) => {
                    let (instance_lock, instance, validation) =
                        spawn_blocking_storage_context_task(reservation, move || {
                            let _permit = world_preview_permit;
                            let validation =
                                validate_dst_world_start_confirmation(&expected, &instance);
                            (instance_lock, instance, validation)
                        })
                        .await
                        .map_err(|error| format!("DST start confirmation task failed: {error}"))?;
                    validation?;
                    (instance_lock, shared_install_guard, instance, None)
                }
                Some(WorldStartConfirmation::CreateTerraria {
                    create_terraria_world,
                }) => {
                    let paths = storage.paths.clone();
                    run_runtime_start_worker_to_completion(reservation, async move {
                        let updated = commands_terraria_world::select_new_for_start(
                            &paths,
                            &instance,
                            &create_terraria_world,
                        )
                        .await?;
                        Ok((
                            instance_lock,
                            shared_install_guard,
                            updated,
                            Some(create_terraria_world.suggested_world_file),
                        ))
                    })
                    .await?
                }
                None => (instance_lock, shared_install_guard, instance, None),
            };
        if source == commands_autostart::AUTOSTART_SOURCE
            && (!instance.summary.autostart || !state.autostart.is_eligible(instance_id)?)
        {
            return Err(String::from(commands_autostart::AUTOSTART_CANCELLED));
        }
        check_terraria_world_before_start(&instance, reservation, fresh_world.as_deref()).await?;
        ensure_instance_bind_policy_allowed(&instance, &descriptor.runtime.bind_address)?;
        Ok(CheckedStart {
            guards: (instance_lock, shared_install_guard),
            instance,
            descriptor,
            versions,
            fresh_world,
            preserve_confirmed_ports,
        })
    }

    async fn check_idle(&self) -> Result<(), String> {
        let Self {
            state,
            storage,
            instance_id,
            ..
        } = *self;
        if read_active_instance_run(&storage.paths, instance_id)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            return Err(InstanceRunConflict::ActiveRunRecord.into_error(instance_id));
        }

        {
            let runtime = state
                .runtime_supervisor
                .lock()
                .map_err(|_| String::from("runtime supervisor lock poisoned"))?;
            if runtime.is_tracked(instance_id) {
                return Err(InstanceRunConflict::TrackedRunning.into_error(instance_id));
            }
        }

        if app_storage::read_pending_ark_cluster_restore(&storage.paths, instance_id)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            return Err("This instance belongs to an interrupted ARK cluster restore. Open cluster maintenance and resolve that restore before starting any member.".into());
        }
        Ok(())
    }

    async fn validate_patched_files(
        &self,
        expected_file_changes: &[app_storage::InstanceFilePatchResult],
    ) -> Result<(), String> {
        let Self {
            storage,
            instance_id,
            ..
        } = *self;
        // A queued start must observe file changes made by the previous mutation
        // lock owner. InstanceDetails alone does not include private Mod file bytes.
        for expected in expected_file_changes {
            let current = app_storage::read_instance_patch_file(
                &storage.paths,
                instance_id,
                &expected.file,
            )
            .await
            .map_err(|error| {
                format!(
                    "Cannot verify confirmed instance file `{}` before starting: {error}. Backup {} remains available.",
                    expected.file, expected.backup_id
                )
            })?;
            if !expected.read_back_verified || current.source_sha256 != expected.result_sha256 {
                return Err(format!(
                    "Confirmed instance file `{}` changed after its patch. Request a new preview before starting; backup {} remains available.",
                    expected.file, expected.backup_id
                ));
            }
        }
        Ok(())
    }
}
