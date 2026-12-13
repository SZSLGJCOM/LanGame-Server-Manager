use super::*;

#[path = "runtime_native_health.rs"]
mod native_health;

pub(super) struct RuntimeLogHealth {
    pub health_scan: LogTailSnapshot,
    pub log_tail: LogTailSnapshot,
    pub health: app_core::RuntimeHealth,
    pub query_restriction: Option<(&'static str, &'static str)>,
}

/// Read current-run health without the independent live-player query.
pub(super) async fn read(
    paths: &StoragePaths,
    data: &InstanceRuntimeData,
    ark_health_instance: Option<InstanceDetails>,
) -> Result<RuntimeLogHealth, StorageError> {
    let record = &data.record;
    let log_source_path =
        resolve_instance_log_source_path(record, data.active_run.as_ref(), &data.recent_runs)
            .await?;
    let module_id = record.summary.module_id.clone();
    let status = record.summary.status.clone();
    let health_run = data.active_run.clone();
    let health_ports = data.ports.clone();
    let health_host = record.summary.bind_ip.clone();
    let module_paths = paths.clone();
    let config_file_path = record.config_dir.join("instance.json");
    let native = native_health::NativeRun::for_instance(paths, record)?;
    let forest_instance = if module_id == "theforest" && matches!(status, InstanceStatus::Running) {
        Some((
            crate::instance_reconciliation::checked_instance_root(paths, &record.config_dir)?,
            record.summary.id.clone(),
        ))
    } else {
        None
    };
    let status_health_root = if module_id == "returntomoria" {
        Some(effective_instance_install_root(record)?)
    } else {
        None
    };
    let ark_health_instance = if app_core::ark_maps::is_ark(&module_id) {
        Some(match ark_health_instance {
            Some(details) => details,
            None => data.details(paths)?,
        })
    } else {
        None
    };
    tokio::task::spawn_blocking(move || {
        let query_restriction =
            if matches!(module_id.as_str(), "valheim" | "vrising" | "abioticfactor") {
                let settings = crate::instances::read_instance_settings_json(&config_file_path)?;
                steam_player_query_visibility_restriction(&module_id, &settings)
            } else {
                None
            };
        let (health_scan, log_tail) =
            read_log_snapshot_pair(log_source_path, RUNTIME_HEALTH_SCAN_LINE_LIMIT, 32);
        let health = ark_health_instance
            .as_ref()
            .and_then(ark_readiness::analyze_ark_maps_runtime_health)
            .unwrap_or_else(|| {
                if module_id == "dontstarve" {
                    // DST's per-shard observer below retains the nonce proof
                    // across managed rotation; an expired startup head is not
                    // a missing current-run readiness observation.
                    analyze_runtime_health(
                        &module_id,
                        &status,
                        &health_scan,
                        health_run.as_ref(),
                        &health_ports,
                    )
                } else {
                    analyze_runtime_health_with_startup_evidence(
                        &module_id,
                        &status,
                        &health_scan,
                        health_run.as_ref(),
                        &health_ports,
                    )
                }
            });
        // Inactive overviews still show status and logs without requiring a
        // readable configuration; only a live run needs its shard settings.
        let health = if module_id == "dontstarve"
            && matches!(status, InstanceStatus::Running | InstanceStatus::Starting)
        {
            let settings = crate::instances::read_instance_settings_json(&config_file_path)?;
            dst_health::analyze(&settings, &status, health_run.as_ref(), health)
        } else {
            health
        };
        let health = if matches!(health.status.as_str(), "starting" | "ready") {
            status_health_root
                .as_ref()
                .and_then(|root| returntomoria_health::analyze(&status, root, health_run.as_ref()))
                .unwrap_or(health)
        } else {
            health
        };
        // Protocol readiness remains authoritative after the start barrier.
        // Player-count polling is independent and cannot supply ownership proof.
        // ARK already evaluates every map in its dedicated group health path.
        let health = if !app_core::ark_maps::is_ark(&module_id)
            && matches!(health.status.as_str(), "starting" | "ready")
        {
            let descriptor = load_module_descriptor(&module_paths, &module_id)?;
            let spec = descriptor
                .as_ref()
                .and_then(|module| module.runtime.startup_readiness.as_ref());
            let health = if let Some(native) = native {
                native.health(&module_id, spec, health_run.as_ref(), &health_scan)
            } else if spec.is_some_and(|spec| {
                matches!(
                    &spec.probe,
                    app_core::startup_readiness::StartupReadinessProbe::A2s {
                        ready_log: Some(_),
                        ..
                    }
                )
            }) {
                a2s_health::log_health(
                    &module_id,
                    &status,
                    &health_scan,
                    health_run.as_ref(),
                    &health_ports,
                    health,
                )
            } else {
                health
            };
            a2s_health::apply(
                spec,
                &status,
                &health_host,
                health_run.as_ref(),
                &health_ports,
                health,
            )
        } else {
            health
        };
        let health = match (forest_instance, health_run.as_ref()) {
            (Some((root, id)), Some(run)) if health.status == "starting" => {
                theforest_health::native_start_health(&root, &id, run.run_id, health)
            }
            _ => health,
        };
        Ok(RuntimeLogHealth {
            health_scan,
            log_tail,
            health,
            query_restriction,
        })
    })
    .await
    .map_err(|error| StorageError::BlockingTaskFailed {
        operation: "read runtime health logs",
        message: error.to_string(),
    })?
}
