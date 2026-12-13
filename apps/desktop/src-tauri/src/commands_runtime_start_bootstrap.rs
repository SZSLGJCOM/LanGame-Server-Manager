//! First-world bootstrap runs under the same admission and program guards as
//! the formal launch. An unconfirmed process is handed straight to registration.
use super::start_admission::Admission;
use super::start_extensions::{DeferredConfiguration, PreparedLaunch, set_launch_environment};
use super::*;

pub(super) struct BootstrapAdmission<T> {
    pub prepared: T,
    pub program_guards: RuntimeProgramGuards,
}

pub(super) enum BootstrapOutcome {
    Ready,
    CleanupPending(Box<PendingBootstrapCleanup>),
}

pub(super) struct PendingBootstrapCleanup {
    pub plan: ProcessLaunchPlan,
    pub spawned: app_runtime::SpawnedProcess,
    pub guard: BootstrapGuard,
    pub message: String,
}

pub(super) enum BootstrapGuard {
    Windrose {
        _session: Option<Box<app_storage::WindroseBootstrap>>,
        _permit: tokio::sync::OwnedSemaphorePermit,
    },
    Dragonwilds {
        _guard: Option<app_storage::DragonwildsBootstrap>,
    },
}

impl RuntimeStart<'_> {
    pub(super) async fn bootstrap(
        &self,
        launch: &mut PreparedLaunch,
        guards: RuntimeProgramGuards,
        admission: &Admission,
    ) -> Result<(RuntimeProgramGuards, BootstrapOutcome), String> {
        if let Some(deferred) = launch.windrose.take() {
            self.ensure_allowed()?;
            return self
                .bootstrap_windrose(launch, guards, admission, deferred)
                .await;
        }
        if launch.instance.summary.module_id == "runescapedragonwilds" {
            self.ensure_allowed()?;
            return self.bootstrap_dragonwilds(launch, guards, admission).await;
        }
        Ok((guards, BootstrapOutcome::Ready))
    }

    async fn bootstrap_windrose(
        &self,
        launch: &mut PreparedLaunch,
        program_guards: RuntimeProgramGuards,
        admission: &Admission,
        deferred: DeferredConfiguration,
    ) -> Result<(RuntimeProgramGuards, BootstrapOutcome), String> {
        let primary = launch.plans.first().ok_or("Windrose has no launch plan")?;
        let (guards, outcome) = Box::pin(windrose_lifecycle::initialize_if_required(
            self.app_handle,
            self.state,
            &launch.instance,
            primary,
            self.reservation,
            &admission.group,
            BootstrapAdmission {
                prepared: deferred.bootstrap,
                program_guards,
            },
        ))
        .await?;
        if let BootstrapOutcome::CleanupPending(_) = outcome {
            return Ok((guards, outcome));
        }
        // Bootstrap postpones port remapping. Publish rules only for the final ports.
        let paths = self.storage.paths.clone();
        let id = self.instance_id.to_owned();
        let instance = launch.instance.clone();
        let (guards, instance) =
            run_runtime_start_worker_to_completion(self.reservation, async move {
                let instance =
                    materialize_runtime_start_configuration(paths, instance, deferred.ports, id)
                        .await?;
                Ok((guards, instance))
            })
            .await?;
        launch.instance = instance;
        launch.plans = build_process_launch_plans_for_instance(
            &self.storage.settings,
            &launch.module,
            &launch.instance,
        )?;
        assign_process_log_paths_with_stamp(
            &launch.instance,
            &mut launch.plans,
            deferred.log_stamp,
        )?;
        ensure_launch_plans_ready(&launch.plans)?;
        let primary = launch
            .plans
            .first()
            .ok_or("Windrose has no final launch plan")?;
        if !admission.fixture_firewall_boundary {
            self.ensure_allowed()?;
            ensure_firewall_rules_for_start(
                self.storage,
                &launch.instance,
                self.source,
                Some(&primary.log_path),
            )
            .await?;
        }
        self.publish_primary(primary)?;
        Ok((guards, BootstrapOutcome::Ready))
    }

    async fn bootstrap_dragonwilds(
        &self,
        launch: &mut PreparedLaunch,
        program_guards: RuntimeProgramGuards,
        admission: &Admission,
    ) -> Result<(RuntimeProgramGuards, BootstrapOutcome), String> {
        let primary = launch
            .plans
            .first()
            .ok_or("Dragonwilds has no launch plan")?;
        let paths = self.storage.paths.clone();
        let id = self.instance_id.to_owned();
        // The temporary password and recovery journal must follow the native INI write.
        let (program_guards, prepared) =
            run_runtime_start_worker_to_completion(self.reservation, async move {
                let prepared = app_storage::prepare_dragonwilds_bootstrap(&paths, &id)
                    .await
                    .map_err(|error| error.to_string())?;
                Ok((program_guards, prepared))
            })
            .await?;
        let Some(prepared) = prepared else {
            return Ok((program_guards, BootstrapOutcome::Ready));
        };
        let (mut guards, outcome) = Box::pin(dragonwilds_lifecycle::initialize_if_required(
            self.app_handle,
            self.state,
            &launch.instance,
            primary,
            self.reservation,
            &admission.group,
            BootstrapAdmission {
                prepared,
                program_guards,
            },
        ))
        .await?;
        if let BootstrapOutcome::CleanupPending(_) = outcome {
            return Ok((guards, outcome));
        }
        if launch.save_available {
            let details = launch.instance.clone();
            let (retained, environment) =
                spawn_blocking_storage_context_task(self.reservation, move || {
                    let environment =
                        crate::live_players::dragonwilds_control::startup_environment(&details);
                    (guards, environment)
                })
                .await
                .map_err(|error| {
                    format!("Dragonwilds final save session preparation failed: {error}")
                })?;
            guards = retained;
            let (key, value) = environment?;
            set_launch_environment(&mut launch.plans, &key, &value);
        }
        self.publish_primary(
            launch
                .plans
                .first()
                .ok_or("Dragonwilds has no final launch plan")?,
        )?;
        Ok((guards, BootstrapOutcome::Ready))
    }
}
