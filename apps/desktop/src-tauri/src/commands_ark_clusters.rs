use super::*;
use app_storage::{ArkClusterIdentity, ArkClusterReport};

#[derive(Debug, Deserialize)]
pub struct ReadArkClusterInput {
    pub instance_id: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArkClusterAction {
    Start,
    Stop,
}

#[derive(Debug, Deserialize)]
pub struct OperateArkClusterInput {
    pub instance_id: String,
    pub expected_identity: ArkClusterIdentity,
    pub action: ArkClusterAction,
}

#[derive(Debug, Serialize)]
pub struct ArkClusterMemberOperation {
    pub instance_id: String,
    pub instance_name: String,
    pub outcome: String,
    pub message: String,
    pub auto_backup_error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ArkClusterOperationResult {
    pub action: ArkClusterAction,
    pub members: Vec<ArkClusterMemberOperation>,
}

#[tauri::command]
pub async fn read_ark_cluster(
    state: tauri::State<'_, DesktopState>,
    input: ReadArkClusterInput,
) -> Result<ArkClusterReport, String> {
    let _operation = state.begin_storage_context_operation("ARK cluster inspection")?;
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;
    reconcile_runtime_state(&state).await?;
    let mut report = app_storage::read_ark_cluster_report(&storage.paths, &input.instance_id)
        .await
        .map_err(|error| error.to_string())?;
    commands_storage::project_pending_runtime_start_summaries(
        &state,
        report
            .members
            .iter_mut()
            .chain(&mut report.related_instances)
            .map(|member| &mut member.summary),
    )?;
    Ok(report)
}

#[tauri::command]
pub async fn operate_ark_cluster(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    input: OperateArkClusterInput,
) -> Result<ArkClusterOperationResult, String> {
    let operation = state.begin_storage_context_operation("ARK cluster operation")?;
    let storage = state.bootstrap_storage()?;
    initialize_database(&storage.paths)
        .await
        .map_err(|error| error.to_string())?;
    reconcile_runtime_state(&state).await?;
    let report = app_storage::read_ark_cluster_report(&storage.paths, &input.instance_id)
        .await
        .map_err(|error| error.to_string())?;
    validate_membership(&report, &input.expected_identity, input.action)?;
    register_cluster_action(&state, &input.expected_identity, input.action, &operation)?;
    let mut outcomes = Vec::with_capacity(report.members.len());
    for member in report.members {
        let mut auto_backup_error = None;
        // The visible member list is a precondition, not authority to operate a
        // newly regrouped server. Recheck before each normal lifecycle command.
        let result: Result<(&str, String), String> = async {
            ensure_storage_context_snapshot_current(&state, &storage, "ARK cluster operation")?;
            // Read before regrouping, then let the normal start worker compare
            // this snapshot under its mutation lock. A later settings change
            // must not launch this member into a different cluster.
            let expected_instance = if matches!(input.action, ArkClusterAction::Start) {
                Some(
                    read_instance_details(&storage.paths, &member.summary.id)
                        .await
                        .map_err(|error| error.to_string())?,
                )
            } else {
                None
            };
            let current = app_storage::read_ark_cluster_report(&storage.paths, &input.instance_id)
                .await
                .map_err(|error| error.to_string())?;
            validate_membership(&current, &input.expected_identity, input.action)?;
            let current_member = current
                .members
                .iter()
                .find(|entry| entry.summary.id == member.summary.id)
                .ok_or_else(|| {
                    String::from(
                        "ARK cluster membership changed. Refresh the cluster before retrying.",
                    )
                })?;
            match input.action {
                ArkClusterAction::Start
                    if matches!(current_member.summary.status, InstanceStatus::Running) =>
                {
                    Ok(("skipped", "Already running".to_owned()))
                }
                ArkClusterAction::Start => {
                    let reservation =
                        reserve_cluster_member(&state, &storage, &member.summary.id, &operation)?;
                    commands_runtime_lifecycle::start_instance_process_with_reserved_evidence(
                        Some(&app_handle),
                        &state,
                        &storage,
                        member.summary.id.clone(),
                        "manual",
                        commands_runtime_lifecycle::RuntimeStartPreconditions {
                            instance: expected_instance,
                            ..Default::default()
                        },
                        reservation,
                    )
                    .await
                    .map_err(|failure| failure.message)?;
                    Ok((
                        "succeeded",
                        "Started through the managed instance lifecycle".to_owned(),
                    ))
                }
                ArkClusterAction::Stop => {
                    let Some(stopped) = commands_instance_stop::stop_if_running(
                        state.clone(),
                        &member.summary.id,
                        None,
                        None,
                    )
                    .await?
                    else {
                        return Ok(("skipped", "Already stopped".to_owned()));
                    };
                    auto_backup_error = stopped.auto_backup_error;
                    Ok((
                        "succeeded",
                        "Stopped through the managed instance lifecycle".to_owned(),
                    ))
                }
            }
        }
        .await;
        let (outcome, message) = match result {
            Ok(value) => value,
            Err(error) => ("failed", error),
        };
        outcomes.push(ArkClusterMemberOperation {
            instance_id: member.summary.id,
            instance_name: member.summary.name,
            outcome: outcome.to_owned(),
            message,
            auto_backup_error,
        });
    }
    Ok(ArkClusterOperationResult {
        action: input.action,
        members: outcomes,
    })
}

// A second client can stop the cluster while its first client is still
// starting an earlier member. Only validated operations for this exact set
// of maps can cancel one another. The storage lease owns the token.
pub(super) fn register_cluster_action(
    state: &DesktopState,
    identity: &ArkClusterIdentity,
    action: ArkClusterAction,
    operation: &StorageContextOperationGuard,
) -> Result<(), String> {
    let mut starts = state
        .ark_cluster_starts
        .lock()
        .map_err(|_| "ARK cluster start lock poisoned")?;
    starts.retain(|(cluster, weak)| {
        let Some(token) = weak.upgrade() else {
            return false;
        };
        if cluster == identity && matches!(action, ArkClusterAction::Stop) {
            token.store(true, Ordering::SeqCst);
            return false;
        }
        true
    });
    if matches!(action, ArkClusterAction::Start) {
        starts.push((
            identity.clone(),
            Arc::downgrade(&operation.cancellation_token()),
        ));
    }
    Ok(())
}

pub(super) fn reserve_cluster_member(
    state: &tauri::State<'_, DesktopState>,
    storage: &StorageBootstrap,
    id: &str,
    operation: &StorageContextOperationGuard,
) -> Result<RuntimeStartReservationLease, String> {
    // Check after reservation so Stop observes either the queued batch or
    // the cancellable member. No unprotected handoff between the two.
    let reservation =
        commands_runtime_lifecycle::reserve_runtime_instance_start(state, storage, id, "manual")?;
    if operation.cancellation_token().load(Ordering::SeqCst) {
        return Err("ARK cluster startup was cancelled before starting this member.".into());
    }
    Ok(reservation)
}

fn validate_membership(
    report: &ArkClusterReport,
    expected: &ArkClusterIdentity,
    action: ArkClusterAction,
) -> Result<(), String> {
    if report.identity.as_ref() != Some(expected) || expected.member_ids.is_empty() {
        return Err(String::from(
            "ARK cluster membership changed. Refresh the cluster before retrying.",
        ));
    }
    if matches!(action, ArkClusterAction::Start) && report.start_blocked {
        return Err(String::from(
            "Resolve the reported ARK cluster configuration conflicts before starting the cluster.",
        ));
    }
    Ok(())
}
