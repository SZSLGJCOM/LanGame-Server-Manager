#![cfg(test)]

use super::*;

#[path = "commands_native_ark_shutdown_observation.rs"]
mod ark_shutdown_observation;

#[path = "commands_native_astroneer_public_ip.rs"]
pub(super) mod astroneer_public_ip;

#[path = "commands_native_rust_configuration.rs"]
mod rust_configuration;

pub(super) struct NativeRuntime<'a, 's, R: tauri::Runtime> {
    pub app: &'a tauri::AppHandle<R>,
    pub state: &'a tauri::State<'s, DesktopState>,
    pub storage: &'a StorageBootstrap,
    pub descriptor: &'a ModuleDescriptor,
    pub smoke: &'a readiness::SmokeManifest,
    pub package: &'a package::NativePackage,
    pub settings: &'a serde_json::Map<String, Value>,
    pub effective_install_root: &'a Path,
    pub offline_dst: bool,
    pub elevated_fixture: bool,
    pub satisfactory_world: Option<&'a NativeWorld>,
    pub satisfactory_frm: Option<&'a satisfactory_frm::Fixture>,
}

impl<R: tauri::Runtime> NativeRuntime<'_, '_, R> {
    pub async fn run_cycle(
        &self,
        details: &InstanceDetails,
        cycle: &str,
        observation_seconds: u64,
    ) -> Result<i64, Box<dyn std::error::Error>> {
        let Self {
            state,
            storage,
            descriptor,
            smoke,
            package,
            settings,
            effective_install_root,
            offline_dst,
            elevated_fixture,
            ..
        } = self;
        let state = *state;
        let offline_dst = *offline_dst;
        let elevated_fixture = *elevated_fixture;
        let id = details.summary.id.as_str();
        let module_id = &details.summary.module_id;
        if cycle == "initial" {
            smoke.require_fresh_world(effective_install_root, &package.root)?;
            Box::pin(sons_world_fixture::prepare(self, details)).await?;
            if std::env::var("LANGAME_NATIVE_ARK_CREATURES").as_deref() == Ok("true")
                && matches!(
                    module_id.as_str(),
                    "arksurvivalevolved" | "arksurvivalascended"
                )
            {
                let result = crate::commands::commands_ark_tools::prepare_ark_tools(
                    state.clone(),
                    crate::commands::commands_ark_tools::PrepareInput {
                        instance_id: id.into(),
                        allow_matching_symbols_download: true,
                        operation_id: None,
                        locale: None,
                    },
                )
                .await?;
                if !result.status.installed {
                    return Err("Native ARK extension preparation did not complete".into());
                }
                println!(
                    "NATIVE_ARK_CREATURE module={module_id} phase=extension_installed isolated=true"
                );
            }
        }
        Box::pin(manual_save_probe::before_start(self, details, cycle)).await?;
        let offsets = smoke.log_baselines(details, effective_install_root)?;
        let preview = if offline_dst {
            Some(
                crate::commands::commands_dst_world_state::preview_dontstarve_world_start(
                    state.clone(),
                    id.to_owned(),
                )
                .await?,
            )
        } else {
            None
        };
        let prestart_probe = prestart_probe::PrestartProbe::begin(storage, details, descriptor)?;
        let repair_probe =
            program_repair::EntryRepairProbe::prepare(details, descriptor, &package.root, cycle)?;
        package.cleanup_allowed.store(false, Ordering::SeqCst);
        let start_requested = Instant::now();
        // Keep the production startup future off the nested native test stack.
        let started = match Box::pin(start_instance_process_after_reconcile(
            None,
            state,
            storage,
            id.to_owned(),
            "manual",
            preview,
        ))
        .await
        {
            Ok(started) => started,
            Err(error) => {
                eprintln!(
                    "NATIVE_DIAGNOSTIC module={module_id} phase=start_failed elapsed_ms={}",
                    start_requested.elapsed().as_millis(),
                );
                let mut logs = pending_start_console_log_snapshot(state, id, 80)
                    .into_iter()
                    .collect::<Vec<_>>();
                match diagnostics::failed_run_logs(details, effective_install_root, &package.root) {
                    Ok(recorded) => logs.extend(recorded),
                    Err(detail) => eprintln!("NATIVE_DIAGNOSTIC phase=start log_read={detail}"),
                }
                print_native_failure("start", &error, &logs, settings, &package.root);
                return Err(
                    "native startup failed; bounded redacted diagnostics printed above".into(),
                );
            }
        };
        prestart_probe.verify(storage, details, cycle)?;
        if let Some(probe) = repair_probe {
            probe.verify(descriptor)?;
        }
        let bind = match details.summary.bind_ip.as_str() {
            "0.0.0.0" => "default",
            address => address,
        };
        println!(
            "NATIVE_LIFECYCLE module={module_id} phase=started cycle={cycle} processes={} bind={bind} firewall={} elapsed_ms={}",
            started.process_count,
            if elevated_fixture {
                "owned_elevated_rules"
            } else if firewall::loopback::applies(storage, details)? {
                "loopback_test_double"
            } else {
                "non_elevated_policy"
            },
            start_requested.elapsed().as_millis(),
        );
        for warning in &started.warnings {
            if warning.code == app_core::RuntimeStartWarningCode::WorldInitializationIncomplete {
                println!(
                    "NATIVE_LIFECYCLE module={module_id} phase=world_initialization_warning message={}",
                    warning.message
                );
            }
        }
        let running = read_instance_details(&storage.paths, id).await?;
        astroneer_public_ip::verify(details, &running, cycle, effective_install_root)?;
        let readiness_started = Instant::now();
        if let Err(error) = smoke
            .wait_ready(
                descriptor,
                &running,
                effective_install_root,
                &package.root,
                offsets,
            )
            .await
        {
            eprintln!(
                "NATIVE_DIAGNOSTIC module={module_id} phase=readiness_failed elapsed_ms={}",
                readiness_started.elapsed().as_millis(),
            );
            diagnostics::report_failed_readiness(
                descriptor,
                &running,
                effective_install_root,
                &package.root,
            )
            .await;
            let mut logs = started
                .processes
                .iter()
                .take(8)
                .map(|process| app_storage::read_log_path_snapshot(process.log_path.clone(), 80))
                .collect::<Vec<_>>();
            match diagnostics::failed_run_logs(details, effective_install_root, &package.root) {
                Ok(recorded) => logs.extend(recorded),
                Err(detail) => eprintln!("NATIVE_DIAGNOSTIC phase=readiness log_read={detail}"),
            }
            print_native_failure("readiness", &error, &logs, settings, &package.root);
            return Err(
                "native readiness failed; bounded redacted diagnostics printed above".into(),
            );
        }
        println!(
            "NATIVE_LIFECYCLE module={module_id} phase=native_ready cycle={cycle} declared_probes=passed variant={}",
            if offline_dst {
                "offline_lan"
            } else {
                "isolated"
            }
        );
        if let Err(error) = Box::pin(rust_configuration::verify(self, &running, cycle)).await {
            print_native_failure(
                "rust_configuration_readback",
                &error.to_string(),
                &[],
                settings,
                &package.root,
            );
            return Err(
                "native Rust configuration readback failed; redacted diagnostics printed above"
                    .into(),
            );
        }
        Box::pin(
            crate::commands::commands_enshrouded_control::verify_selected_local_connector(
                self.state, &running,
            ),
        )
        .await?;
        let sons_backup_snapshot;
        if std::env::var("LANGAME_NATIVE_MANUAL_SAVE").as_deref() == Ok("true") {
            let prepared: Result<(), Box<dyn std::error::Error>> = async {
                Box::pin(barotrauma_campaign::prepare(self, &running, cycle)).await?;
                if let Some(world) = self.satisfactory_world {
                    Box::pin(world.prepare(state, &running, cycle)).await?;
                }
                if let Some(frm) = self.satisfactory_frm {
                    Box::pin(frm.verify(self, &running, cycle)).await?;
                }
                Ok(())
            }
            .await;
            if let Err(error) = prepared {
                let mut logs = started
                    .processes
                    .iter()
                    .take(8)
                    .map(|process| {
                        app_storage::read_log_path_snapshot(process.log_path.clone(), 80)
                    })
                    .collect::<Vec<_>>();
                match diagnostics::failed_run_logs(&running, effective_install_root, &package.root)
                {
                    Ok(recorded) => logs.extend(recorded),
                    Err(detail) => {
                        eprintln!("NATIVE_DIAGNOSTIC phase=manual_save_prepare log_read={detail}")
                    }
                }
                print_native_failure(
                    "manual_save_prepare",
                    &error.to_string(),
                    &logs,
                    settings,
                    &package.root,
                );
                return Err(error);
            }
            Box::pin(save_failure_probe::verify(self, &running, cycle)).await?;
            sons_backup_snapshot = sons_backup_probe::capture(self, &running).await?;
            if let Err(error) = Box::pin(manual_save_probe::verify(self, &running, cycle)).await {
                let logs =
                    diagnostics::failed_run_logs(&running, effective_install_root, &package.root)
                        .unwrap_or_else(|detail| {
                            eprintln!(
                                "NATIVE_DIAGNOSTIC phase=manual_save_readback log_read={detail}"
                            );
                            Vec::new()
                        });
                print_native_failure(
                    "manual_save_readback",
                    &error.to_string(),
                    &logs,
                    settings,
                    &package.root,
                );
                return Err(error);
            }
        } else {
            sons_backup_snapshot = sons_backup_probe::capture(self, &running).await?;
            Box::pin(gm_tools::verify(self, &running, cycle)).await?;
            Box::pin(theforest_probe::verify(self, &running)).await?;
        }
        if let Err(error) =
            Box::pin(player_counts::verify(self.app, state, descriptor, &running)).await
        {
            // These paths belong to the newly started generation. Reading all
            // fixture console files could mix the initial and restart logs.
            let logs = started
                .processes
                .iter()
                .take(8)
                .map(|process| app_storage::read_log_path_snapshot(process.log_path.clone(), 80))
                .collect::<Vec<_>>();
            print_native_failure(
                &format!("player_count_{cycle}"),
                &error,
                &logs,
                settings,
                &package.root,
            );
            return Err(
                "native player-count verification failed; bounded redacted diagnostics printed above"
                    .into(),
            );
        }
        diagnostics::report_success(
            "ready",
            details,
            effective_install_root,
            &package.root,
            settings,
        )
        .await?;
        if observation_seconds > 0 {
            println!(
                "NATIVE_LIFECYCLE module={module_id} phase=diagnostic_observation cycle={cycle} seconds={observation_seconds}"
            );
            tokio::time::sleep(Duration::from_secs(observation_seconds)).await;
            diagnostics::report_success(
                "observed",
                details,
                effective_install_root,
                &package.root,
                settings,
            )
            .await?;
        }
        let stop_started = Instant::now();
        let stopped = match stop_instance_process(state.clone(), id.to_owned(), None).await {
            Ok(stopped) => stopped,
            Err(error) => {
                if module_id == "conanexiles" {
                    let verified = verify_conan_recovery(storage, &running, &error)
                        .await
                        .unwrap_or(false);
                    eprintln!(
                        "NATIVE_CONAN_RECOVERY verified={verified} original_stop_error=retained"
                    );
                }
                theforest_probe::report_stop_failure(state, &running);
                if let Err(category) =
                    ark_shutdown_observation::observe(self, &running, stop_started.elapsed()).await
                {
                    eprintln!(
                        "NATIVE_ASA_STOP_OBSERVATION outcome=diagnostic_failed category={category} original_stop_error=retained"
                    );
                }
                let logs =
                    diagnostics::failed_run_logs(&running, effective_install_root, &package.root)
                        .unwrap_or_else(|detail| {
                            eprintln!("NATIVE_DIAGNOSTIC phase=stop log_read={detail}");
                            Vec::new()
                        });
                print_native_failure("stop", &error, &logs, settings, &package.root);
                return Err(error.into());
            }
        };
        theforest_probe::verify_stopped(&running, &stopped, stop_started.elapsed())?;
        sons_backup_probe::verify_stopped(sons_backup_snapshot, cycle).await?;
        diagnostics::report_success(
            "stopped",
            details,
            effective_install_root,
            &package.root,
            settings,
        )
        .await?;
        if read_active_instance_run(&storage.paths, id)
            .await?
            .is_some()
        {
            return Err("native stop left an active run".into());
        }
        if state
            .runtime_supervisor
            .lock()
            .map_err(|_| "runtime supervisor lock poisoned")?
            .is_tracked(id)
            || state
                .pending_runtime_start_instance_ids()?
                .iter()
                .any(|pending| pending == id)
        {
            return Err("native stop left a tracked or pending process".into());
        }
        package.cleanup_allowed.store(true, Ordering::SeqCst);
        let run_id = running
            .active_run
            .as_ref()
            .ok_or("native ready run has no persisted identity")?
            .run_id;
        let overview = app_storage::read_instance_runtime_overview(&storage.paths, id).await?;
        let completed = overview
            .recent_runs
            .iter()
            .find(|record| record.run_id == run_id)
            .ok_or("Native stopped run was not preserved in runtime history")?;
        for process in &completed.processes {
            println!(
                "NATIVE_STOP_RESULT module={module_id} cycle={cycle} run_id={} process={} exit_code={:?} crash_flag={} status={}",
                process.run_id,
                process.process_key,
                process.exit_code,
                process.crash_flag,
                process.status,
            );
        }
        if completed.crash_flag || completed.processes.iter().any(|process| process.crash_flag) {
            return Err(
                "Native stop recorded a process crash instead of a clean managed stop".into(),
            );
        }
        Box::pin(manual_save_probe::after_stop(self, &running, cycle)).await?;
        println!(
            "NATIVE_LIFECYCLE module={module_id} phase=cycle_stopped cycle={cycle} run_id={run_id} active_run=none"
        );
        Ok(run_id)
    }
}

async fn verify_conan_recovery(
    storage: &StorageBootstrap,
    running: &InstanceDetails,
    error: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let id = running.summary.id.as_str();
    let receipt: Value = serde_json::from_str(error)?;
    let Some([crash]) = receipt["crashes"].as_array().map(Vec::as_slice) else {
        return Ok(false);
    };
    let exit_code = crash["exit_code"]
        .as_i64()
        .and_then(|code| i32::try_from(code).ok());
    if receipt["instance_id"] != id
        || receipt["code"] != "native_shutdown_crash"
        || receipt["module_id"] != "conanexiles"
        || receipt["active_process_count"] != 0
        || !crate::commands::runtime_exit::conan_recovery_exit(exit_code)
        || receipt["recovery_backup_created"] != true
        || read_active_instance_run(&storage.paths, id)
            .await?
            .is_some()
    {
        return Ok(false);
    }
    let backups = app_storage::list_instance_backups(&storage.paths, id).await?;
    let mut recoveries = backups.iter().filter(|backup| backup.crash_recovery);
    let recovery = recoveries.next().ok_or("missing Conan recovery backup")?;
    let mut original = save_inventory(Path::new(&running.saves_path))?;
    original.remove(Path::new("game_0.db-shm"));
    Ok(recoveries.next().is_none()
        && original.contains_key(Path::new("game_0.db"))
        && save_inventory(&Path::new(&recovery.backup_path).join("saves"))? == original)
}

pub(super) fn print_native_failure(
    phase: &str,
    error: &str,
    logs: &[LogTailSnapshot],
    settings: &serde_json::Map<String, Value>,
    root: &Path,
) {
    let secret_keys = [
        "password",
        "secret",
        "token",
        "api_key",
        "apikey",
        "authorization",
        "ticket",
        "gameid",
        "game_id",
        "game id",
    ];
    let secrets = settings
        .iter()
        .filter(|(key, _)| {
            secret_keys
                .iter()
                .any(|name| key.to_ascii_lowercase().contains(name))
        })
        .filter_map(|(_, value)| value.as_str())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    for (index, text) in std::iter::once(error.to_owned())
        .chain(logs.iter().map(|log| log.lines.join("\n")))
        .enumerate()
    {
        let mut redacted = text
            .lines()
            .map(|line| {
                let lower = line.to_ascii_lowercase();
                if secret_keys.iter().any(|key| lower.contains(key))
                    || lower.contains("settings_json")
                    || diagnostics::contains_private_runtime_identity(line)
                {
                    "[sensitive diagnostic line omitted]".to_owned()
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        for secret in &secrets {
            redacted = redacted.replace(secret, "[redacted]");
        }
        redacted = diagnostics::redact_fixture_paths(redacted, root);
        let mut start = redacted.len().saturating_sub(16 * 1024);
        while !redacted.is_char_boundary(start) {
            start += 1;
        }
        eprintln!(
            "NATIVE_DIAGNOSTIC phase={phase} stream={index}\n{}",
            &redacted[start..]
        );
    }
}
