//! Every failure after the first spawn passes through one process-tree cleanup.
//! Only verified launches or retained survivors can reach registration.
use super::start_admission::Admission;
use super::start_extensions::PreparedLaunch;
use super::*;
use crate::commands::{
    commands_asa_startup_budget as asa,
    commands_runtime_supervision::{StartupVerificationContext, vrising_startup},
};

type SpawnedProcesses = Vec<(ProcessLaunchPlan, app_runtime::SpawnedProcess)>;

pub(super) struct ProcessGroup {
    pub processes: SpawnedProcesses,
    pub failure: Option<String>,
}

enum LaunchFailure {
    Start(String),
    Bind(String),
    Readiness(String),
}

impl RuntimeStart<'_> {
    pub(super) async fn launch_processes(
        &self,
        launch: &mut PreparedLaunch,
        admission: &Admission,
        session_id: &str,
    ) -> Result<ProcessGroup, String> {
        let mut vrising = vrising_startup::StartupSession::prepare(
            &launch.module.summary.id,
            &mut launch.plans,
            self.reservation,
        )
        .await?;
        asa::validate_mod_start_plans(&launch.instance, &launch.plans)?;
        let readiness = startup_readiness::StartupSession::prepare(
            &launch.instance,
            launch.module.runtime.startup_readiness.as_ref(),
            &launch.plans,
            launch.native_extension_prepared,
            self.reservation,
        )
        .await?;
        let mut processes = Vec::with_capacity(launch.plans.len());
        let mut images = asa::StartupSession::default();
        if let Err(error) = self
            .spawn_group(launch, admission, &mut processes, &mut images)
            .await
        {
            let group = self
                .recover_group(processes, LaunchFailure::Start(error))
                .await?;
            self.observe_started(launch, admission, &group.processes);
            return Ok(group);
        }
        self.observe_started(launch, admission, &processes);
        match self
            .verify_group(
                launch,
                &mut processes,
                &mut images,
                vrising.as_mut(),
                readiness,
                session_id,
            )
            .await
        {
            Ok(()) => Ok(ProcessGroup {
                processes,
                failure: None,
            }),
            Err(error) => self.recover_group(processes, error).await,
        }
    }

    pub(super) fn observe_started(
        &self,
        launch: &PreparedLaunch,
        admission: &Admission,
        processes: &[(ProcessLaunchPlan, app_runtime::SpawnedProcess)],
    ) {
        admission.group.mark_started();
        try_startup_window_guard_background_windows(
            self.storage,
            &launch.instance,
            &launch.module,
            build_window_inspection_targets_from_spawned_processes(processes),
        );
    }

    async fn spawn_group(
        &self,
        launch: &PreparedLaunch,
        admission: &Admission,
        processes: &mut SpawnedProcesses,
        images: &mut asa::StartupSession,
    ) -> Result<(), String> {
        let plans = &launch.plans;
        let mut tabletop =
            if launch.instance.summary.module_id == app_runtime::TabletopLaunch::MODULE_ID {
                self.ensure_allowed()?;
                Some(tabletop_server_credentials::prepare(self, launch).await?)
            } else {
                None
            };
        let serialize = asa_mod_startup::requires_barrier(
            &launch.module.summary.id,
            plans.len(),
            plans.iter().flat_map(|plan| &plan.launch_plan.args),
        );
        for (index, plan) in plans.iter().enumerate() {
            if index > 0 && serialize {
                asa_mod_startup::wait_until_previous_map_ready(
                    self.state,
                    self.storage,
                    asa_mod_startup::StartupTarget {
                        instance: &launch.instance,
                        process_key: &plan.process_key,
                    },
                    &launch.module.runtime.bind_address,
                    processes,
                    self.verification_context(images),
                )
                .await?;
            }
            let delay = admission.schedule.child_process_stagger_ms;
            if index > 0 && delay > 0 {
                wait_for_runtime_start_delay(self.reservation, Duration::from_millis(delay)).await;
            }
            self.ensure_allowed()?;
            let credentials = tabletop.take();
            let spawn = || spawn_process(plan, &admission.group, credentials);
            let spawned = if launch.instance.summary.module_id == "left4dead2" {
                left4dead2_startup::launch(&launch.instance, plans, spawn)
            } else {
                spawn()
            }?;
            processes.push((plan.clone(), spawned));
        }
        Ok(())
    }

    fn verification_context<'a>(
        &'a self,
        images: &'a mut asa::StartupSession,
    ) -> StartupVerificationContext<'a> {
        StartupVerificationContext {
            source: self.source,
            reservation: self.reservation,
            asa_session: images,
        }
    }

    async fn verify_group(
        &self,
        launch: &mut PreparedLaunch,
        processes: &mut [(ProcessLaunchPlan, app_runtime::SpawnedProcess)],
        images: &mut asa::StartupSession,
        vrising: Option<&mut vrising_startup::StartupSession>,
        readiness: startup_readiness::StartupSession,
        session_id: &str,
    ) -> Result<(), LaunchFailure> {
        // The observer only borrows the group. Cancellation returns every live
        // handle to recover_group, including scripts still handing off their PID.
        let exit = tokio::select! {
            biased;
            _ = self.reservation.cancelled() => return Err(LaunchFailure::Start(self.cancellation_error())),
            result = detect_startup_exit(processes, Duration::from_millis(1500)) => result.map_err(LaunchFailure::Start)?,
        };
        if let Some((index, code)) = exit {
            let plan = &processes[index].0;
            let label = code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "unknown".into());
            return Err(LaunchFailure::Start(format!(
                "instance `{}` process `{}` exited during startup with code {label}; see log {}",
                self.instance_id, plan.display_name, plan.log_path,
            )));
        }
        let vrising_started = match vrising.as_deref() {
            Some(session) => session
                .wildcard_start(&launch.instance.summary.bind_ip, processes)
                .map_err(LaunchFailure::Readiness)?,
            None => None,
        };
        verify_spawned_process_bind_address(
            self.state,
            self.storage,
            &launch.instance,
            &launch.module.runtime.bind_address,
            processes,
            self.verification_context(images),
            vrising,
        )
        .await
        .map_err(|error| {
            LaunchFailure::Bind(asa::mod_failure_for_instance(error, self.instance_id))
        })?;
        readiness
            .wait_until_ready(
                processes,
                startup_readiness::StartupContext {
                    state: self.state,
                    storage: self.storage,
                    instance: &launch.instance,
                    source: self.source,
                    session_id,
                    reservation: self.reservation,
                    first_world_plan: launch.first_world.take(),
                    vrising_started,
                },
            )
            .await
            .map_err(LaunchFailure::Readiness)?;
        if !self
            .reservation
            .confirm_ready()
            .map_err(LaunchFailure::Readiness)?
        {
            return Err(LaunchFailure::Readiness(runtime_start_cancelled_error(
                self.instance_id,
            )));
        }
        Ok(())
    }

    async fn recover_group(
        &self,
        mut processes: SpawnedProcesses,
        failure: LaunchFailure,
    ) -> Result<ProcessGroup, String> {
        let cleanup = startup_cleanup::cleanup(&mut processes, self.reservation).await?;
        let message = match failure {
            LaunchFailure::Readiness(_)
                if !cleanup.has_survivors() && self.reservation.cancelled_by_user() =>
            {
                return Err(runtime_start_cancelled_error(self.instance_id));
            }
            LaunchFailure::Bind(error) if cleanup.has_survivors() => {
                let targets = cleanup
                    .statuses
                    .iter()
                    .filter(|status| status.still_running)
                    .map(|status| format!("{} pid {}", status.process_key, status.pid))
                    .collect::<Vec<_>>()
                    .join(", ");
                asa::mod_failure_with_cleanup_note(
                    error,
                    &format!(
                        "; emergency cleanup could not stop {targets}. The surviving process remains registered as running so it can be stopped from the server controls."
                    ),
                )
            }
            LaunchFailure::Start(error)
            | LaunchFailure::Bind(error)
            | LaunchFailure::Readiness(error) => failed_start_error_with_cleanup(error, &cleanup),
        };
        if !cleanup.has_survivors() {
            return Err(message);
        }
        startup_cleanup::retain_survivors(&mut processes, &cleanup);
        Ok(ProcessGroup {
            processes,
            failure: Some(message),
        })
    }
}

fn spawn_process(
    plan: &ProcessLaunchPlan,
    group: &app_runtime::RuntimeResourceGroup,
    tabletop: Option<app_runtime::TabletopLaunch>,
) -> Result<app_runtime::SpawnedProcess, String> {
    let writer = if plan.launch_plan.requires_admin || !cfg!(windows) {
        None
    } else {
        let log = app_storage::managed_console_log::ManagedConsoleLog::open(&plan.log_path)
            .map_err(|error| {
                format!(
                    "Failed to open managed console log {}: {error}",
                    plan.log_path
                )
            })?;
        Some(Box::new(log) as _)
    };
    match tabletop {
        Some(launch) => launch.spawn(&plan.log_path, writer, group),
        None => app_runtime::spawn_launch_plan_in_resource_group(
            &plan.launch_plan,
            &plan.log_path,
            writer,
            group,
        ),
    }
    .map_err(|error| error.to_string())
}
