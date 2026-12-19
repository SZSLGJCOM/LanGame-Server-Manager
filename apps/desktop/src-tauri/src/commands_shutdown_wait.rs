use std::time::Duration;

use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum TreeState {
    Exited,
    Running,
    Unknown,
}

pub(super) async fn wait_for_instance_exit(
    state: &DesktopState,
    instance_id: &str,
    timeout: Duration,
) -> Result<bool, String> {
    Ok(observe_instance(state, instance_id, timeout).await? == TreeState::Exited)
}

async fn observe_instance(
    state: &DesktopState,
    instance_id: &str,
    timeout: Duration,
) -> Result<TreeState, String> {
    wait_until_exited(timeout, || {
        let runtime = Arc::clone(&state.runtime_supervisor);
        let instance_id = instance_id.to_owned();
        async move {
            tokio::task::spawn_blocking(move || {
                runtime
                    .lock()
                    .map_err(|_| String::from("runtime supervisor lock poisoned"))?
                    .instance_process_tree_is_running(&instance_id)
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| format!("shutdown process inspection task failed: {error}"))?
        }
    })
    .await
}

/// A map can finish shutdown while other maps still await their own command.
/// Callers hold the instance mutation lock, retaining the original launch owner.
pub(super) async fn wait_for_command_exit(
    state: &DesktopState,
    details: &InstanceDetails,
    process_key: Option<&str>,
    timeout: Duration,
) -> Result<TreeState, String> {
    if !app_core::ark_maps::is_ark(&details.summary.module_id) {
        return observe_instance(state, &details.summary.id, timeout).await;
    }
    let key = process_key.unwrap_or("main");
    let run = details
        .active_run
        .as_ref()
        .ok_or_else(|| String::from("ARK shutdown target has no active run"))?;
    let (run_id, pid) = if run.processes.is_empty() && key == "main" {
        (run.run_id, run.pid)
    } else {
        let process = run
            .processes
            .iter()
            .find(|process| process.process_key == key && process.status == "running")
            .ok_or_else(|| format!("ARK shutdown target `{key}` has no active process"))?;
        (process.run_id, process.pid)
    };
    let pid = pid.ok_or_else(|| format!("ARK shutdown target `{key}` has no recorded PID"))?;
    wait_until_exited(timeout, || {
        let runtime = Arc::clone(&state.runtime_supervisor);
        let instance_id = details.summary.id.clone();
        let key = key.to_owned();
        async move {
            tokio::task::spawn_blocking(move || {
                runtime
                    .lock()
                    .map_err(|_| String::from("runtime supervisor lock poisoned"))?
                    .owned_process_tree_is_running(&instance_id, run_id, &key, pid)
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| format!("shutdown process inspection task failed: {error}"))?
        }
    })
    .await
}

async fn wait_until_exited<F>(
    timeout: Duration,
    mut inspect: impl FnMut() -> F,
) -> Result<TreeState, String>
where
    F: std::future::Future<Output = Result<Option<bool>, String>>,
{
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        // Only complete process-tree evidence permits an early return. Unknown
        // ownership keeps the module's full existing save/stop allowance.
        let observed = match inspect().await? {
            Some(false) => return Ok(TreeState::Exited),
            Some(true) => TreeState::Running,
            None => TreeState::Unknown,
        };
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Ok(observed);
        }
        tokio::time::sleep_until((now + Duration::from_millis(100)).min(deadline)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shutdown_wait_completes_immediately_after_the_entire_tree_exits() {
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            wait_until_exited(Duration::from_secs(30), || {
                std::future::ready(Ok(Some(false)))
            }),
        )
        .await
        .expect("an exited server must not incur the fixed shutdown delay");
        assert_eq!(result, Ok(TreeState::Exited));
    }

    #[tokio::test]
    async fn shutdown_wait_observes_exit_after_a_running_probe() {
        let mut probes = 0;
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            wait_until_exited(Duration::from_secs(30), || {
                probes += 1;
                std::future::ready(Ok(Some(probes == 1)))
            }),
        )
        .await
        .expect("a newly exited server must release its remaining allowance");
        assert_eq!(result, Ok(TreeState::Exited));
        assert_eq!(probes, 2);
    }

    #[tokio::test]
    async fn shutdown_wait_does_not_invent_exit_for_unknown_or_live_processes() {
        for (observed, expected) in [(None, TreeState::Unknown), (Some(true), TreeState::Running)] {
            assert_eq!(
                wait_until_exited(Duration::ZERO, || std::future::ready(Ok(observed))).await,
                Ok(expected)
            );
        }
    }

    #[tokio::test]
    async fn shutdown_wait_preserves_process_inspection_failures() {
        assert_eq!(
            wait_until_exited(Duration::from_secs(30), || std::future::ready(Err(
                "inspection failed".into()
            )))
            .await,
            Err("inspection failed".into())
        );
    }
}
