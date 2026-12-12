use super::commands_install_progress::{
    InstallationJobLease, apply_install_progress, complete_install_progress, fail_install_progress,
    queued_install_progress,
};
use super::commands_program_storage::{ProgramUpdateRequest, install_program_with_change_report};
use super::*;

#[path = "commands_runtime_prestart_console.rs"]
mod console;
#[path = "commands_runtime_prestart_fallback.rs"]
mod fallback;
#[path = "commands_runtime_prestart_progress.rs"]
mod progress;
#[path = "commands_runtime_steam_startup.rs"]
mod steam_startup;
pub(super) use console::PrestartConsole;

#[cfg(test)]
#[path = "commands_runtime_prestart_account_tests.rs"]
mod account_tests;
#[cfg(test)]
#[path = "commands_runtime_prestart_repair_tests.rs"]
mod repair_tests;
#[cfg(test)]
#[path = "commands_runtime_prestart_policy_tests.rs"]
mod tests;

pub(super) async fn acquire_prestart_program_roots(
    state: &DesktopState,
    module_id: &str,
    roots: &[PathBuf],
    reservation: &RuntimeStartReservationLease,
) -> Result<app_steamcmd::GameInstallLifecycleGuard, String> {
    tokio::select! {
        biased;
        _ = reservation.cancelled() => Err("启动已取消，实例未启动。".into()),
        guard = app_steamcmd::acquire_game_install_lifecycle(&state.install_locks, module_id, roots) => {
            guard.map_err(|error| steamcmd_error_message(&error))
        }
    }
}

pub(super) fn should_run_prestart_update(module: &ModuleDetails) -> bool {
    matches!(
        module.summary.install_state,
        InstallState::Installed
            | InstallState::Incomplete
            | InstallState::Corrupted
            | InstallState::NotInstalled
    ) && module_supports_automatic_prestart_update(module)
}

pub(super) fn module_supports_automatic_prestart_update(module: &ModuleDetails) -> bool {
    app_steamcmd::program_update_provider(module).is_some()
}

pub(super) struct PrestartUpdateLogContext<'a> {
    pub source: &'a str,
    pub console_log_path: Option<&'a str>,
}

pub(super) struct PrestartUpdateRequest<'a> {
    pub descriptor: &'a ModuleDescriptor,
    pub module: &'a ModuleDetails,
    pub instance: &'a InstanceDetails,
    pub install_guard: app_steamcmd::GameInstallLifecycleGuard,
    pub reservation: &'a RuntimeStartReservationLease,
    pub version_query: Option<app_steamcmd::StartupProgramQuery>,
    pub context: PrestartUpdateLogContext<'a>,
}

pub(super) struct PrestartUpdateOutcome {
    pub install_guard: app_steamcmd::GameInstallLifecycleGuard,
    pub report: PrestartProgramReport,
}

#[derive(Default)]
pub(super) struct PrestartProgramReport {
    pub warnings: Vec<app_core::RuntimeStartWarning>,
    pub program_changed: bool,
}

fn report(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    context: &PrestartUpdateLogContext<'_>,
    outcome: &str,
    message: &str,
) -> Result<(), String> {
    if let Some(path) = context.console_log_path {
        append_prestart_update_console_line(path, message, "")?;
    }
    append_desktop_app_log(
        storage,
        match outcome {
            "failed" => "error",
            "using_installed" => "warn",
            _ => "info",
        },
        &format!("instance.prestart_update.{outcome}"),
        message,
        json!({"source": context.source, "instance_id": instance.summary.id,
            "module_id": instance.summary.module_id, "outcome": outcome}),
    );
    Ok(())
}

/// Caller retains the instance mutation lock. The program lease is returned only
/// after both the original-file inventory and the matching install record settle.
pub(super) async fn run_prestart_update_if_needed(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    request: PrestartUpdateRequest<'_>,
) -> Result<PrestartUpdateOutcome, String> {
    run_prestart_update_with_repair(state, storage, request, false).await
}

/// Detachment can require repair of non-entry files even when the installation
/// probe and launch entries are healthy. Its caller first proves that repair
/// will not overwrite an existing modified program file in the shared source.
pub(super) async fn run_prestart_update_with_repair(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    request: PrestartUpdateRequest<'_>,
    force_repair: bool,
) -> Result<PrestartUpdateOutcome, String> {
    let PrestartUpdateRequest {
        descriptor,
        module,
        instance,
        install_guard,
        reservation,
        version_query,
        context,
    } = request;
    let policy =
        app_core::InstanceProgramUpdatePolicy::from_settings_json(&instance.settings_json)?;
    if policy == app_core::InstanceProgramUpdatePolicy::Pinned {
        report(
            storage,
            instance,
            &context,
            "pinned",
            "当前版本已固定，使用现有服务器程序启动。",
        )?;
        return Ok(PrestartUpdateOutcome {
            install_guard,
            report: PrestartProgramReport::default(),
        });
    }
    if !should_run_prestart_update(module) {
        let message = if module_supports_automatic_prestart_update(module) {
            "服务器程序正在安装、更新或卸载，请等待当前操作完成后再启动。"
        } else {
            "此安装源不支持启动前自动更新，使用现有程序；需要更新时请手动维护。"
        };
        report(storage, instance, &context, "unavailable", message)?;
        return Ok(PrestartUpdateOutcome {
            install_guard,
            report: PrestartProgramReport::default(),
        });
    }
    let root =
        PathBuf::from(super::commands_runtime_lifecycle::private_runtime_install_root(instance)?);
    // Enter preparation with repairable files; only the post-update checks can
    // authorize process creation. A matching version must not bypass repair.
    let requires_repair = force_repair || module.summary.install_state != InstallState::Installed;
    let program_roots = super::commands_save_startup::program_roots(instance, &root)?;
    let uses_library = app_storage::instance_uses_library_program(
        super::commands_program_storage::instance_root(instance)?,
    )
    .map_err(|error| error.to_string())?;
    let job_id = new_background_job_id("instance-prestart-update", &instance.summary.id);
    let lease = InstallationJobLease::begin(state, job_id.clone())?;
    insert_background_job(
        state,
        storage,
        BackgroundJob {
            warnings: Vec::new(),
            id: job_id.clone(),
            kind: JobKind::ValidateGame,
            label: format!("启动前更新 {}", instance.summary.name),
            status: JobStatus::Running,
            progress_percent: 1.0,
            install_progress: Some(queued_install_progress()),
            cancellable: true,
            cancel_requested: false,
            target_id: Some(instance.summary.id.clone()),
            detail: Some("正在确认服务器程序版本…".into()),
            output_excerpt: None,
        },
    )?;
    if let Err(error) = report(
        storage,
        instance,
        &context,
        "started",
        "正在检查启动前更新…",
    ) {
        update_background_job(state, &job_id, |job| {
            fail_install_progress(job, 1.0);
            job.detail = Some(error.clone());
        })?;
        return Err(error);
    }
    let cancellation = lease.cancellation();
    let output_failed = std::sync::atomic::AtomicBool::new(false);
    let fallback = fallback::InstalledProgramFallback {
        storage,
        descriptor,
        module,
        instance,
        reservation,
        cancellation,
        context: &context,
    };
    // Keep preparation state out of the enclosing start/detach future. The
    // operation stays in this task and retains its leases until it settles.
    let mut update = Box::pin(async {
        let fast = policy == app_core::InstanceProgramUpdatePolicy::Fast;
        let provider = app_steamcmd::program_update_provider(module);
        if !requires_repair
            && !fast
            && provider == Some(app_steamcmd::ProgramUpdateProvider::VerifiedArchive)
        {
            let revision = app_steamcmd::read_program_install_revision(
                &storage.paths.instances_root,
                &descriptor.summary.id,
                &root,
            );
            match revision {
                Err(app_steamcmd::SteamCmdError::PackageRevisionPending { .. }) => {}
                Err(error) => return Err(steamcmd_error_message(&error)),
                Ok(_) => {
                    let checked_root = root.clone();
                    let checked_descriptor = descriptor.clone();
                    let current = super::commands_program_storage::run_baseline_worker(
                        reservation.storage_operation(),
                        cancellation,
                        &descriptor.summary.id,
                        |_| {},
                        move |cancel, _| {
                            app_storage::archive_program_is_current(
                                &checked_root,
                                &checked_descriptor,
                                Some(cancel),
                            )
                            .map_err(|error| error.to_string())
                        },
                    )
                    .await
                    .map_err(|error| steamcmd_error_message(&error))?;
                    if current {
                        return Ok((
                            PrestartUpdateOutcome {
                                install_guard,
                                report: PrestartProgramReport::default(),
                            },
                            "已确认服务器程序与当前模块发行包一致。".into(),
                        ));
                    }
                }
            }
        }
        if !requires_repair
            && fast
            && app_steamcmd::local_program_install_is_complete(
                &storage.settings,
                module,
                &root,
                &install_guard,
            )
            .map_err(|error| steamcmd_error_message(&error))?
        {
            return Ok((
                PrestartUpdateOutcome {
                    install_guard,
                    report: PrestartProgramReport::default(),
                },
                "快速启动使用已安装的服务器程序。".into(),
            ));
        }
        if !requires_repair && !fast {
            let release = match app_steamcmd::current_program_release_with_query(
                &storage.settings,
                module,
                &root,
                &install_guard,
                cancellation,
                version_query,
            )
            .await
            {
                Ok(release) => release,
                Err(error) if fallback::permits_installed_program(&error) => {
                    return fallback.recover(install_guard, &error).await;
                }
                Err(error) => return Err(steamcmd_error_message(&error)),
            };
            if let Some(release) = release {
                let checked_root = root.clone();
                let checked_descriptor = descriptor.clone();
                let servers = storage.paths.instances_root.clone();
                let steamcmd = storage.paths.steamcmd_root.clone();
                let verified = super::commands_program_storage::run_baseline_worker(
                    reservation.storage_operation(),
                    cancellation,
                    &descriptor.summary.id,
                    |_| {},
                    move |cancel, _| {
                        if let Some(steam) = &release.steam
                            && steam_startup::matches(
                                &servers,
                                &checked_root,
                                &checked_descriptor,
                                steam,
                                cancel,
                            )?
                        {
                            return Ok(true);
                        }
                        let apps = release
                            .steam
                            .as_ref()
                            .map(|steam| steam.app_ids())
                            .unwrap_or_default();
                        let cached = app_storage::program_startup_files_match(
                            &checked_root,
                            &checked_descriptor,
                            &apps,
                            Some(cancel),
                        )
                        .map_err(|error| error.to_string())?;
                        if let Some(matches) = cached {
                            return Ok(matches
                                && release
                                    .steam
                                    .as_ref()
                                    .is_none_or(|steam| steam.is_installed_at(&checked_root)));
                        }
                        if let Some(steam) = release.steam {
                            return steam_startup::record(
                                &servers,
                                &checked_root,
                                &steamcmd,
                                &checked_descriptor,
                                steam,
                                cancel,
                                steam_startup::VerificationSource::InstalledDepots,
                            );
                        }
                        Ok(false)
                    },
                )
                .await
                .map_err(|error| steamcmd_error_message(&error))?;
                if verified {
                    return Ok((
                        PrestartUpdateOutcome {
                            install_guard,
                            report: PrestartProgramReport::default(),
                        },
                        format!("已确认服务器程序为当前发布版本 {}。", release.version),
                    ));
                }
            }
        }
        // The Steam installer checks these launch files under this same lease before
        // choosing app_update or validate. Other providers need the decision here.
        let requires_repair = if !requires_repair
            && !matches!(
                provider,
                Some(app_steamcmd::ProgramUpdateProvider::Steam(_))
            ) {
            let checked_root = root.clone();
            let checked_descriptor = descriptor.clone();
            super::commands_program_storage::run_baseline_worker(
                reservation.storage_operation(),
                cancellation,
                &descriptor.summary.id,
                |_| {},
                move |cancel, _| {
                    app_storage::program_launch_files_match_baseline(
                        &checked_root,
                        &checked_descriptor,
                        Some(cancel),
                    )
                    .map(|matches| matches == Some(false))
                    .map_err(|error| error.to_string())
                },
            )
            .await
            .map_err(|error| steamcmd_error_message(&error))?
        } else {
            requires_repair
        };
        let mut install_guard = install_guard;
        let mut account_name = None;
        let (result, guard, program_changed) = loop {
            if uses_library {
                app_storage::ensure_library_program_target_available(&storage.paths, &root)
                    .await
                    .map_err(|error| error.to_string())?;
                super::commands_program_storage::ensure_shared_program_unused(
                    state,
                    storage,
                    &instance.summary.module_id,
                    &root,
                    Some(&instance.summary.id),
                )
                .await
                .map_err(|reason| format!("启动前更新无法完成：{reason}"))?;
            }
            app_storage::ensure_program_archive_dependencies(&storage.paths, &root)
                .await
                .map_err(|error| format!("启动前更新受归档版本保护：{error}"))?;

            let mut console = context
                .console_log_path
                .map(|path| PrestartConsole::open_for_startup(path, storage))
                .transpose()
                .map_err(|error| format!("启动日志无法打开：{error}"))?;
            let mut output_error = None;
            // Provider downloads and baseline callbacks form a large future;
            // isolate that state from the cancellation/reporting poll frame.
            let attempt = Box::pin(install_program_with_change_report(
                ProgramUpdateRequest {
                    storage,
                    descriptor,
                    module,
                    root: &root,
                    operation: reservation.storage_operation(),
                    guard: install_guard,
                    validate: requires_repair,
                    cancellation,
                    account_name: account_name.as_deref(),
                },
                |update: InstallProgressUpdate| {
                    if output_error.is_some() {
                        return;
                    }
                    if let Some(console) = &mut console
                        && let Err(error) = console.update(&update)
                    {
                        output_error = Some(format!("启动日志写入失败：{error}"));
                        output_failed.store(true, std::sync::atomic::Ordering::Relaxed);
                        cancellation.cancel();
                        return;
                    }
                    if matches!(
                        update.console_output,
                        Some(app_steamcmd::InstallConsoleOutput::Raw { .. })
                    ) {
                        return;
                    }
                    if let Err(error) = update_background_job(state, &job_id, |job| {
                        apply_install_progress(job, &update)
                    }) {
                        output_error = Some(error);
                        output_failed.store(true, std::sync::atomic::Ordering::Relaxed);
                        cancellation.cancel();
                    }
                },
            ))
            .await;
            if let Some(console) = console
                && let Err(error) = console.finish()
            {
                output_error.get_or_insert_with(|| format!("启动日志收尾失败：{error}"));
                output_failed.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(error) = output_error {
                return Err(error);
            }
            match attempt {
                Ok(result) => break result,
                Err(error)
                    if account_name.is_none()
                        && matches!(&error, app_steamcmd::SteamCmdError::SteamAppAccountRequired { app_id, .. }
                    if Some(*app_id) == module.summary.steam_app_id)
                        && !cancellation.is_cancelled()
                        && !reservation.is_cancelled() =>
                {
                    let original = steamcmd_error_message(&error);
                    let canonical_root = fs::canonicalize(&root).map_err(|_| original.clone())?;
                    let mut targets = vec![
                        crate::steam_workshop_account_sessions::SteamAccountLoginTarget::Instance(
                            instance.summary.id.clone(),
                        ),
                    ];
                    if uses_library {
                        targets.push(
                            crate::steam_workshop_account_sessions::SteamAccountLoginTarget::Module(
                                instance.summary.module_id.clone(),
                            ),
                        );
                    }
                    account_name = state
                        .steam_workshop_account_sessions
                        .server_download_account(
                            &targets,
                            &instance.summary.module_id,
                            &canonical_root,
                            &storage.paths.steamcmd_root,
                            &storage.paths.app_data_root,
                        )?;
                    if account_name.is_none() {
                        return Err(original);
                    }
                    // Failure released the provider and program lease. Reacquire
                    // under the original start reservation; never wait for UI here.
                    install_guard = acquire_prestart_program_roots(
                        state,
                        &instance.summary.module_id,
                        &program_roots,
                        reservation,
                    )
                    .await?;
                    let still_authorized = state
                        .steam_workshop_account_sessions
                        .server_download_account(
                            &targets,
                            &instance.summary.module_id,
                            &canonical_root,
                            &storage.paths.steamcmd_root,
                            &storage.paths.app_data_root,
                        )?;
                    if still_authorized != account_name {
                        return Err(original);
                    }
                }
                Err(error) if fallback::permits_installed_program(&error) => {
                    // The provider released its lease on failure. Recheck the
                    // exact program under a new lease; a pending revision is
                    // still fatal even when all old files happen to match.
                    let guard = acquire_prestart_program_roots(
                        state,
                        &instance.summary.module_id,
                        &program_roots,
                        reservation,
                    )
                    .await?;
                    return fallback.recover(guard, &error).await;
                }
                Err(error) => return Err(steamcmd_error_message(&error)),
            }
        };
        let record = GameInstallSyncRecord {
            module_id: result.module_id.clone(),
            install_root: result.install_root.clone(),
            install_state: result.install_state.clone(),
            current_version: result.current_version.clone(),
            mark_verified: true,
        };
        if uses_library {
            sync_game_installs(&storage.paths, &[record]).await
        } else {
            app_storage::sync_instance_game_install(&storage.paths, &instance.summary.id, &record)
                .await
        }
        .map_err(|error| error.to_string())?;
        if let Some(steam) = app_steamcmd::SteamStartupVersion::installed(module, &root)
            && result.current_version.as_deref() == Some(steam.build().to_string().as_str())
        {
            let checked_root = root.clone();
            let checked_descriptor = descriptor.clone();
            let servers = storage.paths.instances_root.clone();
            let steamcmd = PathBuf::from(app_steamcmd::steamcmd_status(&storage.settings).root);
            super::commands_program_storage::run_baseline_worker(
                reservation.storage_operation(),
                cancellation,
                &descriptor.summary.id,
                |_| {},
                move |cancel, _| {
                    if app_storage::program_startup_files_match(
                        &checked_root,
                        &checked_descriptor,
                        &steam.app_ids(),
                        Some(cancel),
                    )
                    .map_err(|e| e.to_string())?
                        == Some(true)
                        || app_storage::program_launch_files_match_baseline(
                            &checked_root,
                            &checked_descriptor,
                            Some(cancel),
                        )
                        .map_err(|e| e.to_string())?
                            == Some(false)
                    {
                        return Ok(());
                    }
                    steam_startup::record(
                        &servers,
                        &checked_root,
                        &steamcmd,
                        &checked_descriptor,
                        steam,
                        cancel,
                        steam_startup::VerificationSource::CompletedUpdate,
                    )
                    .map(|_| ())
                },
            )
            .await
            .map_err(|error| steamcmd_error_message(&error))?;
        }
        let message = match result.current_version {
            Some(version) => format!("服务器程序已更新并核验，当前版本 {version}。"),
            None => "服务器程序更新与核验已完成。".into(),
        };
        Ok::<_, String>((
            PrestartUpdateOutcome {
                install_guard: guard,
                report: PrestartProgramReport {
                    warnings: Vec::new(),
                    program_changed,
                },
            },
            message,
        ))
    });
    let result = tokio::select! {
        biased;
        _ = reservation.cancelled() => {
            cancellation.cancel();
            update.await
        },
        result = &mut update => result,
    };
    match result {
        Ok((outcome, message)) => {
            if cancellation.is_cancelled() || reservation.is_cancelled() {
                update_background_job(state, &job_id, |job| {
                    fail_install_progress(job, 1.0);
                    job.status = JobStatus::Cancelled;
                    job.detail = Some("启动前更新已取消，实例未启动。".into());
                })?;
                return Err("启动前更新已取消，实例未启动。".into());
            }
            update_background_job(state, &job_id, |job| {
                if outcome.report.warnings.is_empty() {
                    complete_install_progress(job);
                } else {
                    // The startup may continue, but the update check did not
                    // succeed and must not be presented as an installed update.
                    fail_install_progress(job, 1.0);
                }
                job.detail = Some(message.clone());
                job.warnings = outcome.report.warnings.clone();
            })?;
            report(
                storage,
                instance,
                &context,
                if outcome.report.warnings.is_empty() {
                    "completed"
                } else {
                    "using_installed"
                },
                &message,
            )?;
            Ok(outcome)
        }
        Err(error) => {
            update_background_job(state, &job_id, |job| {
                fail_install_progress(job, 1.0);
                if cancellation.is_cancelled()
                    && !output_failed.load(std::sync::atomic::Ordering::Relaxed)
                {
                    job.status = JobStatus::Cancelled;
                }
                job.detail = Some(error.clone());
            })?;
            match report(storage, instance, &context, "failed", &error) {
                Ok(()) => Err(error),
                Err(log_error) => Err(format!("{error}\n启动日志写入失败：{log_error}")),
            }
        }
    }
}
