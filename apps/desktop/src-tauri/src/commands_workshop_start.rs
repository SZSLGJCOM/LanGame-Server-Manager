//! Refresh only this instance's active Workshop packages before native loading.
use super::workshop_start_plan::collect_start_workshop_item_ids;
use super::*;
use crate::steam_workshop_account_sessions::SteamAccountLoginTarget;
use app_steamcmd::workshop_start_cache::{CheckedSources, LoadingRoots, StartupCache};
use std::collections::{HashMap, HashSet};

#[path = "commands_workshop_start_cache.rs"]
mod cache;
#[path = "commands_workshop_start_missing.rs"]
mod missing;
#[path = "commands_workshop_start_policy.rs"]
mod policy;
#[path = "commands_workshop_start_progress.rs"]
mod progress;
use policy::{UpdateFailure, cache_warning, download_failure};

pub(in crate::commands) struct WorkshopStartOutcome {
    pub install_guard: app_steamcmd::GameInstallLifecycleGuard,
    pub warnings: Vec<app_core::RuntimeStartWarning>,
}

pub(in crate::commands) struct WorkshopStartRequest<'a> {
    pub descriptor: &'a ModuleDescriptor,
    pub instance: &'a InstanceDetails,
    pub install_guard: app_steamcmd::GameInstallLifecycleGuard,
    pub reservation: &'a RuntimeStartReservationLease,
    pub revisions: Option<WorkshopRevisions>,
    pub context: super::super::commands_runtime_prestart_update::PrestartUpdateLogContext<'a>,
}

pub(in crate::commands) struct WorkshopRevisions {
    app: u32,
    requested: HashSet<String>,
    manifests: HashMap<String, u64>,
}

async fn selected_items(
    storage: &StorageBootstrap,
    reservation: &RuntimeStartReservationLease,
    instance: &InstanceDetails,
    settings: &Value,
) -> Result<(Vec<String>, Option<ManualModInventoryResult>), String> {
    let module = &instance.summary.module_id;
    let inventory = if matches!(module.as_str(), "palworld" | "squad") {
        Some(
            read_manual_mod_inventory_inner(
                storage,
                reservation.storage_operation(),
                instance.summary.id.clone(),
            )
            .await?,
        )
    } else {
        None
    };
    let ids = collect_start_workshop_item_ids(module, settings, inventory.as_ref())?;
    Ok((ids, inventory))
}

/// Only discover public versions here. The locked deployment checks its actual
/// load list again after program repair, detachment and any inventory recovery.
pub(in crate::commands) async fn query_revisions(
    storage: &StorageBootstrap,
    descriptor: &ModuleDescriptor,
    instance: &InstanceDetails,
    reservation: &RuntimeStartReservationLease,
) -> Option<WorkshopRevisions> {
    let spec = descriptor
        .workshop
        .as_ref()
        .filter(|spec| spec.provider.eq_ignore_ascii_case("steam"))?;
    let app = spec.consumer_app_id.filter(|app| *app > 0)?;
    let settings = serde_json::from_str(&instance.settings_json).ok()?;
    let (ids, _) = selected_items(storage, reservation, instance, &settings)
        .await
        .ok()?;
    if ids.is_empty() {
        return None;
    }
    let manifests = crate::steam_workshop::startup_manifests(app, &ids).await;
    Some(WorkshopRevisions {
        app,
        requested: ids.into_iter().collect(),
        manifests,
    })
}

async fn versions_for_items(
    app: u32,
    ids: &[String],
    prepared: Option<WorkshopRevisions>,
    lookup: impl AsyncFn(u32, &[String]) -> HashMap<String, u64>,
) -> HashMap<String, u64> {
    let Some(mut revisions) = prepared.filter(|revisions| revisions.app == app) else {
        return lookup(app, ids).await;
    };
    let missing: Vec<_> = ids
        .iter()
        .filter(|id| !revisions.requested.contains(*id))
        .cloned()
        .collect();
    if !missing.is_empty() {
        revisions.manifests.extend(lookup(app, &missing).await);
    }
    ids.iter()
        .filter_map(|id| revisions.manifests.remove_entry(id))
        .collect()
}

fn report(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    context: &super::super::commands_runtime_prestart_update::PrestartUpdateLogContext<'_>,
    outcome: &str,
    message: &str,
) {
    if let Some(path) = context.console_log_path {
        let _ = append_prestart_update_console_line(path, message, "");
    }
    append_desktop_app_log(
        storage,
        match outcome {
            "failed" => "error",
            "using_cache" => "warn",
            _ => "info",
        },
        &format!("instance.prestart_workshop.{outcome}"),
        message,
        json!({"source": context.source, "instance_id": instance.summary.id,
            "module_id": instance.summary.module_id, "outcome": outcome}),
    );
}

/// The start owner already holds instance/program leases. Never enter the public
/// Mod command here: it would reacquire those locks and could detach the program.
pub(in crate::commands) async fn update_before_start(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    request: WorkshopStartRequest<'_>,
) -> Result<WorkshopStartOutcome, String> {
    update_with_manifest_lookup(
        state,
        storage,
        request,
        crate::steam_workshop::startup_manifests,
    )
    .await
}

async fn update_with_manifest_lookup(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    request: WorkshopStartRequest<'_>,
    lookup: impl AsyncFn(u32, &[String]) -> std::collections::HashMap<String, u64>,
) -> Result<WorkshopStartOutcome, String> {
    let Some(workshop) = request
        .descriptor
        .workshop
        .as_ref()
        .filter(|spec| spec.provider.eq_ignore_ascii_case("steam"))
    else {
        return Ok(WorkshopStartOutcome {
            install_guard: request.install_guard,
            warnings: Vec::new(),
        });
    };
    let consumer_app_id = workshop
        .consumer_app_id
        .filter(|id| *id > 0)
        .ok_or("Steam Workshop module is missing its consumer app ID")?;
    let settings: Value = serde_json::from_str(&request.instance.settings_json)
        .map_err(|error| format!("Cannot read Workshop startup settings: {error}"))?;
    let prefer_installed =
        app_core::InstanceUpdatePolicies::from_settings_json(&request.instance.settings_json)?.mods
            == app_core::InstanceModUpdatePolicy::Fast;
    let root = PathBuf::from(
        super::super::commands_runtime_lifecycle::private_runtime_install_root(request.instance)?,
    );
    let install_guard = Arc::new(request.install_guard);
    let deployment_target = cache::DeploymentTarget {
        descriptor: request.descriptor,
        instance: request.instance,
        reservation: request.reservation,
    };
    install_guard
        .ensure_scope(&request.instance.summary.module_id, &root)
        .map_err(|error| steamcmd_error_message(&error))?;
    let (mut ids, inventory) =
        selected_items(storage, request.reservation, request.instance, &settings).await?;
    let mut early_steamcmd = None;
    if request.instance.summary.module_id == "palworld"
        && let Some(inventory) = &inventory
    {
        let wanted = missing::missing_names(&settings, inventory)?;
        if !wanted.is_empty() {
            let steamcmd = tokio::select! {
                biased;
                _=request.reservation.cancelled()=>return Err("启动前模组更新已取消，实例未启动。".into()),
                guard=install_guard.acquire_steamcmd(&storage.settings)=>guard.map_err(|error|steamcmd_error_message(&error))?,
            };
            let steamcmd = Arc::new(steamcmd);
            let cancellation = app_steamcmd::InstallCancellation::new();
            let mut excluded = super::workshop_start_plan::read_markers(
                &settings,
                "steam_workshop_removed_mod_ids",
            )?;
            excluded.extend(super::workshop_start_plan::read_markers(
                &settings,
                "steam_workshop_disabled_mod_ids",
            )?);
            let inspect = missing::resolve(
                request.reservation.storage_operation(),
                install_guard.clone(),
                steamcmd.clone(),
                missing::Request {
                    settings: storage.settings.clone(),
                    root: root.clone(),
                    app: consumer_app_id,
                    wanted,
                    removed: excluded,
                },
                cancellation.clone(),
            );
            tokio::pin!(inspect);
            let recovered = tokio::select! {
                biased;
                _=request.reservation.cancelled()=> { cancellation.cancel(); let _=inspect.await;return Err("启动前模组更新已取消，实例未启动。".into()); },
                result=&mut inspect=>result?,
            };
            ids.extend(recovered);
            ids.sort();
            ids.dedup();
            early_steamcmd = Some(steamcmd);
        }
    }
    if ids.is_empty() {
        return Ok(WorkshopStartOutcome {
            install_guard: Arc::try_unwrap(install_guard).map_err(|_| {
                "Workshop inspection has not released its lifecycle lease".to_owned()
            })?,
            warnings: Vec::new(),
        });
    }
    let job_id = new_background_job_id("instance-workshop-update", &request.instance.summary.id);
    let lease = InstallationJobLease::begin(state, job_id.clone())?;
    insert_background_job(
        state,
        storage,
        BackgroundJob {
            id: job_id.clone(),
            kind: JobKind::DownloadWorkshop,
            label: format!(
                "启动前检查 {} 的创意工坊模组",
                request.instance.summary.name
            ),
            status: JobStatus::Running,
            progress_percent: 1.0,
            install_progress: Some(queued_install_progress()),
            cancellable: true,
            cancel_requested: false,
            target_id: Some(request.instance.summary.id.clone()),
            detail: Some(format!("正在检查 {} 个创意工坊模组的本地缓存…", ids.len())),
            output_excerpt: None,
            warnings: Vec::new(),
        },
    )?;
    report(
        storage,
        request.instance,
        &request.context,
        "started",
        &format!("正在检查 {} 个已启用的创意工坊模组…", ids.len()),
    );
    let cancellation = lease.cancellation();
    let operation = request.reservation.storage_operation();
    let account_target = SteamAccountLoginTarget::Instance(request.instance.summary.id.clone());
    let update = async {
        let remote = if prefer_installed {
            None
        } else {
            tokio::select! {
                biased;
                _ = cancellation.cancelled() => return Err("启动前模组检查已取消，实例未启动。".into()),
                revisions = versions_for_items(consumer_app_id, &ids, request.revisions, lookup) => Some(Arc::new(revisions)),
            }
        };
        let steamcmd = if let Some(steamcmd) = early_steamcmd {
            Arc::try_unwrap(steamcmd).map_err(|_| {
                "Workshop cache inspection has not released its SteamCMD lease".to_owned()
            })?
        } else {
            tokio::select! {
                biased;
                _ = request.reservation.cancelled() => return Err("启动前模组更新已取消，实例未启动。".into()),
                _ = cancellation.cancelled() => return Err("启动前模组更新已取消，实例未启动。".into()),
                guard = install_guard.acquire_steamcmd(&storage.settings) =>
                    guard.map_err(|error| steamcmd_error_message(&error))?,
            }
        };
        let mutation =
            std::sync::Arc::new(workshop_download::WorkshopMutation::for_locked_install(
                Arc::try_unwrap(install_guard).map_err(|_| {
                    "Workshop cache inspection has not released its lifecycle lease".to_owned()
                })?,
                steamcmd,
            ));
        let fallback_names = if request.instance.summary.module_id == "palworld" {
            Some(super::workshop_start_plan::enabled_palworld_package_names(
                &settings,
            )?)
        } else {
            None
        };
        let manual_target =
            if should_stage_downloaded_workshop_items(&request.descriptor.manifest_toml) {
                Some(
                    resolve_manual_mod_target(storage, request.instance.summary.id.clone(), false)
                        .await?
                        .target_path,
                )
            } else {
                None
            };
        let instance_root =
            super::super::commands_program_storage::instance_root(request.instance)?;
        let loading = if let Some(target) = &manual_target {
            LoadingRoots::Staged(target.clone())
        } else if request.instance.summary.module_id == "dontstarve" {
            LoadingRoots::Dst(instance_root.join("data/ugc"))
        } else {
            LoadingRoots::EngineManaged
        };
        let startup = StartupCache::new(
            consumer_app_id,
            instance_root.into(),
            root.clone(),
            &storage.settings,
            loading,
        );
        let total = ids.len();
        let (ids, backfilled) = {
            let check = startup.clone();
            let guard = mutation.clone();
            let cancel = cancellation.clone();
            let revisions = remote.clone();
            let checked = spawn_blocking_storage_context_task(operation, move || {
                let _guard = guard;
                check
                    .pending(&ids, revisions.as_deref(), &cancel)
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| format!("Workshop startup inspection failed: {error}"))??;
            if checked.rechecked_files > 0 {
                report(
                    storage,
                    request.instance,
                    &request.context,
                    "rechecked",
                    &format!(
                        "已按内容摘要复核 {} 个修改时间变化的工坊文件。",
                        checked.rechecked_files
                    ),
                );
            }
            if checked.backfilled_items > 0 {
                report(
                    storage,
                    request.instance,
                    &request.context,
                    "backfilled",
                    &format!(
                        "已按可信清单原地校验 {} 个工坊模组，并补全启动记录。",
                        checked.backfilled_items
                    ),
                );
            }
            (checked.pending_items, checked.backfilled_items)
        };
        let skipped = total - ids.len() - backfilled;
        if skipped > 0 {
            let detail = if prefer_installed {
                format!(
                    "已使用 {skipped} 个本地工坊模组，{} 个需要安装或部署。",
                    ids.len()
                )
            } else {
                format!(
                    "{skipped} 个工坊模组的版本和本地文件未变化，{} 个需要验证或更新。",
                    ids.len()
                )
            };
            report(
                storage,
                request.instance,
                &request.context,
                "reused",
                &detail,
            );
        }
        if ids.is_empty() {
            if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                return Err("启动前模组检查已取消，实例未启动。".into());
            }
            return Ok(WorkshopStartOutcome {
                install_guard: Arc::try_unwrap(mutation)
                    .map_err(|_| "Workshop inspection still owns the installation lease")?
                    .into_locked_install()?,
                warnings: Vec::new(),
            });
        }
        // Mutation requires a private program. Already usable packages above are read-only.
        if super::super::commands_program_storage::program_mode(request.instance)?
            != app_core::InstanceProgramMode::Independent
            && !app_storage::instance_uses_exclusive_program(instance_root)
                .map_err(|error| error.to_string())?
        {
            return Err(
                "启动前模组更新需要独立程序；请先在程序管理中将此实例切换为独立程序。".into(),
            );
        }
        app_storage::ensure_program_archive_dependencies(&storage.paths, &root)
            .await
            .map_err(|error| format!("启动前模组更新受归档版本保护：{error}"))?;
        let mut progress =
            progress::Progress::open(&lease, storage, request.context.console_log_path)?;
        let protection = cache::prepare(
            operation,
            mutation.clone(),
            storage.settings.clone(),
            cache::Plan {
                root: root.clone(),
                app: consumer_app_id,
                ids: ids.clone(),
                fallback_names,
                manual_target,
            },
            cancellation.clone(),
            &mut progress,
        )
        .await;
        let (transaction, preserved, mut baselines) = match protection {
            Ok(cache::Protection::Transaction(transaction, preserved, baselines)) => {
                if let Err(error) = progress.finish_section(Ok(())) {
                    // Steam has not written to the cache yet.
                    cache::commit(operation, mutation.clone(), transaction, &mut progress).await?;
                    return Err(error);
                }
                (transaction, preserved, baselines)
            }
            Err(error) => return progress.finish_section(Err(error)),
            Ok(cache::Protection::SkipUpdate(verified, preserved, baselines)) => {
                progress.finish_section(Ok(()))?;
                if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                    return Err("启动前模组更新已取消，实例未启动。".into());
                }
                cache::deploy(
                    storage,
                    &deployment_target,
                    mutation.clone(),
                    verified.download_result().clone(),
                    cache::DeploymentIntegrity {
                        verified: Some(verified),
                        preserved,
                        baselines,
                    },
                    cancellation.clone(),
                    &mut progress,
                )
                .await
                .map_err(|error| error.message)?;
                check_palworld_deployment(storage, operation, request.instance, &settings)
                    .await
                    .map_err(|error| error.message)?;
                if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                    return Err("启动前模组更新已取消，实例未启动。".into());
                }
                let mut warning = cache_warning(
                    &ids,
                    app_core::RuntimeModUpdateReason::Install,
                    request.context.console_log_path,
                );
                warning.message = "没有足够空间保护旧模组包，已跳过本次更新；缓存已通过文件哈希校验，使用已有版本继续启动，尚未确认是否为最新版。".into();
                let install_guard = Arc::try_unwrap(mutation)
                    .map_err(|_| {
                        "Workshop cache verification has not released its lifecycle lease"
                            .to_owned()
                    })?
                    .into_locked_install()?;
                return Ok(WorkshopStartOutcome {
                    install_guard,
                    warnings: vec![warning],
                });
            }
        };
        if prefer_installed && let Some(verified) = transaction.verified_cache().cloned() {
            let local = cache::deploy(
                storage,
                &deployment_target,
                mutation.clone(),
                verified.download_result().clone(),
                cache::DeploymentIntegrity {
                    verified: Some(verified),
                    preserved,
                    baselines,
                },
                cancellation.clone(),
                &mut progress,
            )
            .await;
            cache::commit(operation, mutation.clone(), transaction, &mut progress).await?;
            local.map_err(|error| error.message)?;
            check_palworld_deployment(storage, operation, request.instance, &settings)
                .await
                .map_err(|error| error.message)?;
            if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                return Err("启动前模组检查已取消，实例未启动。".into());
            }
            return Ok(WorkshopStartOutcome {
                install_guard: Arc::try_unwrap(mutation)
                    .map_err(|_| "Workshop deployment still owns the installation lease")?
                    .into_locked_install()?,
                warnings: Vec::new(),
            });
        }
        let downloaded = async {
            let mut account_name = state
                .steam_workshop_account_sessions
                .workshop_download_account(
                    &account_target,
                    &storage.paths.steamcmd_root,
                    &storage.paths.app_data_root,
                )?;
            loop {
                let result =
                    app_steamcmd::download_workshop_items_with_login_and_cancellation_and_progress(
                        &storage.settings,
                        app_steamcmd::SteamWorkshopDownloadRequest {
                            consumer_app_id,
                            install_root: &root,
                            ids: &ids,
                            account_name: account_name.as_deref(),
                        },
                        mutation.install(),
                        mutation.steamcmd(),
                        cancellation,
                        &mut |update| progress.update(update),
                    )
                    .await;
                match result {
                    Ok(result) => break Ok(result),
                    Err(error)
                        if account_name.is_none()
                            && matches!(
                                error,
                                app_steamcmd::SteamCmdError::WorkshopAccountRequired { .. }
                            )
                            && !cancellation.is_cancelled()
                            && !request.reservation.is_cancelled() =>
                    {
                        account_name = match state
                            .steam_workshop_account_sessions
                            .workshop_download_account(
                                &account_target,
                                &storage.paths.steamcmd_root,
                                &storage.paths.app_data_root,
                            ) {
                            Ok(account) => account,
                            Err(error) => break Err(UpdateFailure::from(error)),
                        };
                        if account_name.is_none() {
                            break Err(download_failure(error));
                        }
                    }
                    Err(error) => break Err(download_failure(error)),
                }
            }
        }
        .await;
        let progress_error = progress.finish_section(Ok(())).err();
        if let Err(failure) = &downloaded
            && !failure.recovery_safe
        {
            // An unconfirmed native-process exit cannot race a rollback. The
            // complete recovery copies remain for explicit, safe recovery.
            return Err(progress_error.map_or_else(
                || failure.message.clone(),
                |error| format!("{}\n{error}", failure.message),
            ));
        }
        if let Some(error) = progress_error {
            cache::rollback(operation, mutation.clone(), transaction, &mut progress).await?;
            return Err(error);
        }
        if cancellation.is_cancelled() || request.reservation.is_cancelled() {
            cache::rollback(operation, mutation.clone(), transaction, &mut progress).await?;
            return Err("启动前模组更新已取消，实例未启动。".into());
        }
        let attempt: Result<CheckedSources, UpdateFailure> = async {
            let downloaded = downloaded?;
            let (mut checked, verified) = cache::record_validation(
                operation,
                mutation.clone(),
                storage.settings.clone(),
                startup.clone(),
                downloaded.clone(),
                cancellation.clone(),
                &mut progress,
            )
            .await
            .map_err(policy::deployment_failure)?;
            lease.update(|job| {
                begin_install_deployment(job);
                job.detail = Some("正在将已验证的模组部署到当前实例…".into());
            })?;
            baselines = cache::deploy(
                storage,
                &deployment_target,
                mutation.clone(),
                downloaded,
                cache::DeploymentIntegrity {
                    verified: Some(verified.clone()),
                    preserved: preserved.clone(),
                    baselines: baselines.clone(),
                },
                cancellation.clone(),
                &mut progress,
            )
            .await?;
            check_palworld_deployment(storage, operation, request.instance, &settings).await?;
            let cache = startup.clone();
            let cancel = cancellation.clone();
            let guard = mutation.clone();
            let accepted = baselines.clone();
            spawn_blocking_storage_context_task(operation, move || {
                let _guard = guard;
                cache
                    .after_deployment(&mut checked, &verified, &accepted, &cancel)
                    .map_err(|error| policy::deployment_failure(error.to_string()))?;
                Ok(checked)
            })
            .await
            .map_err(|error| format!("Workshop startup receipt worker failed: {error}"))?
        }
        .await;
        if cancellation.is_cancelled() || request.reservation.is_cancelled() {
            cache::rollback(operation, mutation.clone(), transaction, &mut progress).await?;
            return Err("启动前模组更新已取消，实例未启动。".into());
        }
        let warnings = match attempt {
            Ok(checked) => {
                cache::commit(operation, mutation.clone(), transaction, &mut progress).await?;
                if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                    return Err("启动前模组更新已取消，实例未启动。".into());
                }
                let differing = remote
                    .as_deref()
                    .map_or_else(Vec::new, |published| checked.differing_revisions(published));
                let cancel = cancellation.clone();
                let guard = mutation.clone();
                let written = spawn_blocking_storage_context_task(operation, move || {
                    let _guard = guard;
                    startup.publish(checked, &cancel)
                })
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()));
                if let Err(error) = written {
                    report(
                        storage,
                        request.instance,
                        &request.context,
                        "receipt_unavailable",
                        &format!(
                            "本次工坊模组已验证，启动缓存记录写入失败，下次将重新检查：{error}"
                        ),
                    );
                }
                if differing.is_empty() {
                    Vec::new()
                } else {
                    vec![app_core::RuntimeStartWarning {
                        message: format!(
                            "{} 个工坊模组的安装修订与 Steam 公布的修订不同。已验证本地文件，将使用已安装版本继续启动，最新版本尚未确认。",
                            differing.len()
                        ),
                        ..cache_warning(
                            &differing,
                            app_core::RuntimeModUpdateReason::Response,
                            request.context.console_log_path,
                        )
                    }]
                }
            }
            Err(failure) => {
                let verified =
                    cache::rollback(operation, mutation.clone(), transaction, &mut progress)
                        .await?;
                let Some(reason) = failure.fallback_reason else {
                    return Err(failure.message);
                };
                let Some(verified) = verified else {
                    return Err(format!(
                        "{}\n没有可通过文件哈希校验的完整旧模组缓存，请联网完成一次验证或重新下载后再启动。",
                        failure.message
                    ));
                };
                report(
                    storage,
                    request.instance,
                    &request.context,
                    "failed",
                    &failure.message,
                );
                cache::deploy(
                    storage,
                    &deployment_target,
                    mutation.clone(),
                    verified.download_result().clone(),
                    cache::DeploymentIntegrity {
                        verified: Some(verified),
                        preserved: preserved.clone(),
                        baselines: baselines.clone(),
                    },
                    cancellation.clone(),
                    &mut progress,
                )
                .await
                .map_err(|error| error.message)?;
                check_palworld_deployment(storage, operation, request.instance, &settings)
                    .await
                    .map_err(|error| error.message)?;
                if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                    return Err("启动前模组更新已取消，实例未启动。".into());
                }
                vec![cache_warning(
                    &ids,
                    reason,
                    request.context.console_log_path,
                )]
            }
        };
        let install_guard = std::sync::Arc::try_unwrap(mutation)
            .map_err(|_| "Workshop deployment has not released its lifecycle lease".to_owned())?
            .into_locked_install()?;
        Ok(WorkshopStartOutcome {
            install_guard,
            warnings,
        })
    };
    tokio::pin!(update);
    let result = tokio::select! {
        biased;
        _ = request.reservation.cancelled() => { cancellation.cancel(); update.await },
        result = &mut update => result,
    };
    match result {
        Ok(outcome) => {
            lease.update(|job| {
                if outcome.warnings.is_empty() {
                    complete_install_progress(job);
                    job.detail = Some("创意工坊模组已就绪，继续启动。".into());
                } else {
                    fail_install_progress(job, 1.0);
                    job.detail = Some(outcome.warnings[0].message.clone());
                }
                job.warnings = outcome.warnings.clone();
            })?;
            report(
                storage,
                request.instance,
                &request.context,
                if outcome.warnings.is_empty() {
                    "completed"
                } else {
                    "using_cache"
                },
                outcome
                    .warnings
                    .first()
                    .map(|warning| warning.message.as_str())
                    .unwrap_or("创意工坊模组已就绪，继续启动。"),
            );
            Ok(outcome)
        }
        Err(error) => {
            lease.update(|job| {
                fail_install_progress(job, 1.0);
                if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                    job.status = JobStatus::Cancelled;
                }
                job.detail = Some(error.clone());
            })?;
            report(
                storage,
                request.instance,
                &request.context,
                if cancellation.is_cancelled() || request.reservation.is_cancelled() {
                    "cancelled"
                } else {
                    "failed"
                },
                &error,
            );
            Err(error)
        }
    }
}

async fn check_palworld_deployment(
    storage: &StorageBootstrap,
    operation: &StorageContextOperationGuard,
    instance: &InstanceDetails,
    settings: &Value,
) -> Result<(), UpdateFailure> {
    if instance.summary.module_id != "palworld" {
        return Ok(());
    }
    let after =
        read_manual_mod_inventory_inner(storage, operation, instance.summary.id.clone()).await?;
    let enabled = super::workshop_start_plan::enabled_palworld_package_names(settings)?;
    let available = after
        .items
        .iter()
        .filter(|item| {
            item.file_count > 0 && item.management.as_ref().is_none_or(|state| state.enabled)
        })
        .filter_map(|item| item.inferred_id.as_deref())
        .map(|name| name.trim().to_lowercase())
        .collect::<HashSet<_>>();
    for name in enabled {
        if !available.contains(&name) {
            return Err(UpdateFailure {
                message: format!(
                    "模组部署后缺少启用的 PackageName `{name}`；请在 Mod 页面检查启用项后再启动。"
                ),
                fallback_reason: Some(app_core::RuntimeModUpdateReason::Install),
                recovery_safe: true,
            });
        }
    }
    Ok(())
}

#[cfg(all(test, windows))]
#[path = "commands_workshop_start_tests.rs"]
mod tests;
