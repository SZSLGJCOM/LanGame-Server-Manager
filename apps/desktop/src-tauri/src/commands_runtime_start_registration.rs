//! Persist each process identity before transferring the live handles to the supervisor.
use super::start_extensions::PreparedLaunch;
use super::start_processes::ProcessGroup;
use super::*;
use crate::commands::commands_asa_startup_budget;

impl RuntimeStart<'_> {
    pub(super) async fn register(
        &self,
        launch: PreparedLaunch,
        group: ProcessGroup,
        startup_schedule: RuntimeStartupSchedule,
        session_id: String,
        program_guards: RuntimeProgramGuards,
    ) -> Result<StartInstanceResult, String> {
        let Self {
            state,
            storage,
            instance_id,
            source,
            ..
        } = *self;
        let PreparedLaunch {
            instance,
            module,
            plans: launch_plans,
            warnings: start_warnings,
            save_available,
            ..
        } = launch;
        let ProcessGroup {
            processes: mut spawned_processes,
            failure,
        } = group;
        let performance_applications = self.apply_performance(&instance, &spawned_processes);
        let registered_processes = self
            .persist_runs(&session_id, &mut spawned_processes)
            .await?;
        // A summary refresh must not drop child handles after their runs are committed.
        let refreshed = list_instances(&storage.paths).await;
        let summary = refreshed
            .as_ref()
            .ok()
            .and_then(|instances| find_instance_summary(instances, instance_id))
            .unwrap_or_else(|| InstanceSummary {
                status: InstanceStatus::Running,
                active_process_count: registered_processes.len(),
                ..instance.summary.clone()
            });
        let mut started_processes = Vec::with_capacity(registered_processes.len());
        let mut managed_processes = Vec::with_capacity(registered_processes.len());
        // Persistence preserves spawn order. Build the response and the supervisor's
        // owned entry from the same live process, including a surviving secondary.
        for (((plan, spawned), process), performance) in spawned_processes
            .into_iter()
            .zip(&registered_processes)
            .zip(performance_applications)
        {
            started_processes.push(app_core::StartedProcess {
                run_id: process.run_id,
                process_key: plan.process_key.clone(),
                display_name: plan.display_name.clone(),
                pid: spawned.pid,
                log_path: spawned.log_path.clone(),
                performance: performance.clone(),
            });
            managed_processes.push(ManagedProcess {
                run_id: process.run_id,
                process_key: plan.process_key,
                display_name: plan.display_name,
                pid: spawned.pid,
                process_identity: spawned.process_identity,
                root_process_identity: spawned.root_process_identity,
                log_path: spawned.log_path,
                is_primary: process.is_primary,
                uses_script_entrypoint: spawned.uses_script_entrypoint,
                performance_policy: plan.launch_plan.performance_policy,
                last_performance_refresh: Some(Instant::now()),
                last_performance_target_count: Some(performance.targeted_process_count),
                last_performance_application: Some(performance),
                child: spawned.child,
                hidden_desktop: spawned.hidden_desktop,
            });
        }

        {
            let mut runtime = state
                .runtime_supervisor
                .lock()
                .map_err(|_| String::from("runtime supervisor lock poisoned"))?;
            runtime.insert_running_with_save_preparation(
                summary.clone(),
                Some(session_id.clone()),
                managed_processes,
                Some(save_available),
            );
        }

        self.refresh_instances(refreshed);
        if let Some(message) = failure {
            append_desktop_app_log(
                storage,
                "error",
                "instance.bind_address.cleanup_survivor_tracked",
                &commands_asa_startup_budget::mod_failure_readable(&message),
                json!({
                    "source": source,
                    "instance_id": instance_id,
                    "instance_name": instance.summary.name.as_str(),
                    "started_processes": &started_processes,
                }),
            );
            return Err(message);
        }
        try_auto_suppress_background_windows(storage, &instance, &module, &registered_processes);
        if source == "manual" {
            cancel_pending_runtime_restart(state, storage, instance_id, &instance.summary.name);
        }
        drop(program_guards);
        if source == "auto_restart" && !start_warnings.is_empty() {
            self.publish_restart_warnings(&instance, &start_warnings);
        }
        let primary_process = started_processes
            .first()
            .ok_or_else(|| String::from("no started processes were recorded"))?;
        let mut result = StartInstanceResult {
            warnings: start_warnings,
            summary,
            run_id: primary_process.run_id,
            session_id: Some(session_id),
            pid: primary_process.pid,
            log_path: primary_process.log_path.clone(),
            launch_plan: launch_plans[0].launch_plan.clone(),
            process_count: started_processes.len(),
            processes: started_processes,
            launch_plans,
            startup_schedule,
        };
        app_core::abiotic_output::redact_abiotic_start_result(&mut result);
        Ok(result)
    }

    // The recorded process identities determine the outcome. A stale UI cache
    // must not turn a running server into a failed attempt or mask a cleanup error.
    fn refresh_instances(
        &self,
        instances: Result<Vec<InstanceSummary>, app_storage::StorageError>,
    ) {
        if let Err(error) = instances
            .map_err(|error| error.to_string())
            .and_then(|instances| update_state_instances(self.state, instances))
        {
            append_desktop_app_log(
                self.storage,
                "warn",
                "instance.startup.refresh_failed",
                &error,
                json!({"instance_id": self.instance_id}),
            );
        }
    }

    fn apply_performance(
        &self,
        instance: &InstanceDetails,
        spawned_processes: &[(ProcessLaunchPlan, app_runtime::SpawnedProcess)],
    ) -> Vec<RuntimePerformanceApplication> {
        let mut applications = Vec::with_capacity(spawned_processes.len());
        for (plan, spawned) in spawned_processes {
            let application = apply_runtime_performance_policy(
                spawned.pid,
                &spawned.process_identity,
                &plan.launch_plan.performance_policy,
            );
            append_desktop_app_log(
                self.storage,
                "info",
                "instance.runtime_performance.applied",
                "Runtime performance policy applied to started process tree",
                json!({
                    "source": self.source,
                    "instance_id": self.instance_id,
                    "instance_name": instance.summary.name.as_str(),
                    "process_key": plan.process_key,
                    "pid": application.pid,
                    "priority_class": &application.priority_class,
                    "cpu_affinity_mask": application.cpu_affinity_mask,
                    "apply_to_child_processes": application.apply_to_child_processes,
                    "targeted_process_count": application.targeted_process_count,
                    "priority_applied_count": application.priority_applied_count,
                    "affinity_applied_count": application.affinity_applied_count,
                    "warnings": &application.warnings,
                }),
            );

            applications.push(application);
        }
        applications
    }

    async fn persist_runs(
        &self,
        session_id: &str,
        spawned_processes: &mut Vec<(ProcessLaunchPlan, app_runtime::SpawnedProcess)>,
    ) -> Result<Vec<app_core::InstanceProcessState>, String> {
        let Self {
            state,
            storage,
            instance_id,
            app_handle,
            ..
        } = *self;
        let mut registered_processes = Vec::with_capacity(spawned_processes.len());
        for (index, (plan, spawned)) in spawned_processes.iter_mut().enumerate() {
            match mark_instance_process_started_with_identity(
                &storage.paths,
                &StartedInstanceProcess {
                    instance_id,
                    session_id: Some(session_id),
                    process_key: &plan.process_key,
                    display_name: &plan.display_name,
                    pid: spawned.pid,
                    log_path: &spawned.log_path,
                    is_primary: index == 0,
                },
                Some(&spawned.process_identity),
            )
            .await
            {
                Ok(process) => {
                    // Log observers are optional once a server is running. A failed
                    // observer must not abort registration of the remaining worlds.
                    if let Err(error) = start_runtime_log_stream(
                        app_handle,
                        state,
                        instance_id,
                        Some(&plan.process_key),
                        Some(&plan.display_name),
                        Some(process.run_id),
                        &spawned.log_path,
                    ) {
                        append_desktop_app_log(
                            storage,
                            "warn",
                            "instance.startup.log_stream_failed",
                            &error,
                            json!({"instance_id": instance_id, "run_id":process.run_id}),
                        );
                    }
                    registered_processes.push(process);
                }
                Err(error) => {
                    let cleanup =
                        startup_cleanup::cleanup(spawned_processes, self.reservation).await?;
                    for (process, status) in
                        registered_processes.iter().zip(cleanup.statuses.iter())
                    {
                        if status.still_running {
                            continue;
                        }
                        if let Err(error) = mark_instance_process_stopped(
                            &storage.paths,
                            instance_id,
                            process.run_id,
                            status.exit_code,
                            true,
                        )
                        .await
                        {
                            append_desktop_app_log(
                                storage,
                                "error",
                                "instance.startup.rollback_failed",
                                &error.to_string(),
                                json!({"instance_id": instance_id, "run_id": process.run_id}),
                            );
                        }
                    }
                    self.refresh_instances(list_instances(&storage.paths).await);
                    return Err(failed_start_error_with_cleanup(error.to_string(), &cleanup));
                }
            }
        }
        Ok(registered_processes)
    }

    fn publish_restart_warnings(
        &self,
        instance: &InstanceDetails,
        warnings: &[app_core::RuntimeStartWarning],
    ) {
        let Self {
            state,
            storage,
            instance_id,
            source,
            ..
        } = *self;
        let warning_job = BackgroundJob {
            warnings: warnings.to_vec(),
            id: new_background_job_id("instance-restart", instance_id),
            kind: JobKind::StartInstance,
            label: format!("Restart {}", instance.summary.name),
            status: JobStatus::Completed,
            progress_percent: 100.0,
            install_progress: None,
            cancellable: false,
            cancel_requested: false,
            target_id: Some(instance_id.to_owned()),
            detail: Some("Server restarted; review the startup preparation warnings.".into()),
            output_excerpt: None,
        };
        if let Err(error) = insert_background_job(state, storage, warning_job) {
            // Publishing a notice cannot change an already-running server into
            // a failed start. The provider's startup log retains the warning.
            append_desktop_app_log(
                storage,
                "error",
                "instance.start_warning.publish_failed",
                &error,
                json!({"instance_id":instance_id, "source":source}),
            );
        }
    }
}
