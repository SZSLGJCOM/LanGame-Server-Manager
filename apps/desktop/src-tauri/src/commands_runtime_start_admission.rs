//! Keep the per-instance process budget alive through bootstrap and registration.
use super::start_extensions::PreparedLaunch;
use super::*;
use crate::commands::commands_ark_map_availability;

pub(super) struct Admission {
    pub group: app_runtime::RuntimeResourceGroup,
    pub schedule: RuntimeStartupSchedule,
    pub fixture_firewall_boundary: bool,
}

impl RuntimeStart<'_> {
    pub(super) async fn admit(
        &self,
        launch: &PreparedLaunch,
        log: Option<&str>,
    ) -> Result<Admission, String> {
        let Self {
            state,
            storage,
            instance_id,
            source,
            reservation,
            app_handle,
        } = *self;
        let PreparedLaunch {
            instance,
            module,
            plans: launch_plans,
            ..
        } = launch;
        if let Some(primary_plan) = launch_plans.first() {
            self.publish_primary(primary_plan)?;
            if log != Some(primary_plan.log_path.as_str()) {
                let _ = append_startup_console_line(
                    &primary_plan.log_path,
                    &format!("Preparing {} startup...", instance.summary.name),
                    "",
                );
            }
        }
        // Generation happens before run records are published. Attach every shard
        // now so a failed secondary world remains visible in the startup console.
        for plan in launch_plans.iter().skip(1) {
            start_runtime_log_stream(
                app_handle,
                state,
                instance_id,
                Some(&plan.process_key),
                Some(&plan.display_name),
                None,
                &plan.log_path,
            )?;
        }
        ensure_launch_plans_ready(launch_plans)?;
        commands_ark_map_availability::ensure_asa_map_content(instance, module, launch_plans)
            .await?;
        self.ensure_allowed()?;
        let resource_limits = &launch_plans
            .first()
            .ok_or("Instance has no process launch plans")?
            .launch_plan
            .performance_policy
            .resource_limits;
        if launch_plans
            .iter()
            .any(|plan| &plan.launch_plan.performance_policy.resource_limits != resource_limits)
        {
            return Err("All worlds in an instance must use the same resource limits".into());
        }
        let resource_group = state
            .runtime_resource_admission
            .reserve(instance_id, resource_limits)
            .map_err(|error| error.to_string())?;
        append_desktop_app_log(
            storage,
            "info",
            "instance.resources.reserved",
            "Reserved the instance process-group resource budget",
            json!({
                "instance_id": instance_id, "resource_limits": resource_limits,
                "process_count": launch_plans.len(),
            }),
        );
        #[cfg(all(windows, feature = "desktop-reliability"))]
        let fixture_firewall_boundary = crate::runtime_service::try_fixture_firewall_boundary(
            app_handle,
            &storage.paths,
            instance,
            launch_plans,
        )
        .await?;
        #[cfg(not(all(windows, feature = "desktop-reliability")))]
        let fixture_firewall_boundary = false;
        if !fixture_firewall_boundary && launch.windrose.is_none() {
            ensure_firewall_rules_for_start(
                storage,
                instance,
                source,
                launch_plans.first().map(|plan| plan.log_path.as_str()),
            )
            .await?;
        }
        let active_runs = list_active_instance_runs(&storage.paths)
            .await
            .map_err(|error| error.to_string())?;
        let (running_instance_count, active_process_count) =
            summarize_active_runtime_entries(&active_runs);
        let startup_schedule = reserve_runtime_startup_slot(
            state,
            launch_plans,
            running_instance_count,
            active_process_count,
        )?;
        append_desktop_app_log(
            storage,
            "info",
            "instance.startup.scheduled",
            &startup_schedule.reason,
            json!({
                "source": source,
                "instance_id": instance_id,
                "instance_name": instance.summary.name.as_str(),
                "delay_ms": startup_schedule.delay_ms,
                "instance_stagger_ms": startup_schedule.instance_stagger_ms,
                "effective_stagger_ms": startup_schedule.effective_stagger_ms,
                "child_process_stagger_ms": startup_schedule.child_process_stagger_ms,
                "running_instance_count": startup_schedule.running_instance_count,
                "active_process_count": startup_schedule.active_process_count,
                "process_count": startup_schedule.process_count,
                "queued_start_count": startup_schedule.queued_start_count,
            }),
        );
        if startup_schedule.delay_ms > 0 {
            wait_for_runtime_start_delay(
                reservation,
                Duration::from_millis(startup_schedule.delay_ms),
            )
            .await;
            self.ensure_allowed()?;
        }
        Ok(Admission {
            group: resource_group,
            schedule: startup_schedule,
            fixture_firewall_boundary,
        })
    }

    pub(super) fn publish_primary(&self, primary: &ProcessLaunchPlan) -> Result<(), String> {
        publish_pending_start_console_log_path(
            self.app_handle,
            self.state,
            self.instance_id,
            &primary.log_path,
            Some(&primary.process_key),
            Some(&primary.display_name),
            None,
        )
    }
}
