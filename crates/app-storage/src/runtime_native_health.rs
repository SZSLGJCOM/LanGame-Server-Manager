//! Continue a successful, process-bound native startup without treating the
//! managed console (which can omit the final world transition) as its source.
use super::*;
use crate::startup_sessions::{StartupSessionStatus, read_latest};
use app_core::startup_readiness::{
    ModuleStartupReadinessSpec, StartupLogSource, StartupReadinessProbe,
};
use app_core::{ProcessIdentity, RuntimeHealth};
use std::io;
use std::path::Component;

pub(super) struct NativeRun {
    instance_id: String,
    root: PathBuf,
    install_root: Option<PathBuf>,
}

impl NativeRun {
    pub(super) fn for_instance(
        paths: &StoragePaths,
        record: &StoredInstanceRecord,
    ) -> Result<Option<Self>, StorageError> {
        if !matches!(
            record.summary.status,
            InstanceStatus::Running | InstanceStatus::Starting
        ) || !matches!(
            record.summary.module_id.as_str(),
            "armareforger" | "bellwright" | "icarus" | "starrupture" | "theisle"
        ) {
            return Ok(None);
        }
        // Validate ownership on the resolved directory. The startup cursor uses
        // the registered spelling, which may include a Windows short name.
        crate::instance_reconciliation::checked_instance_root(paths, &record.config_dir)?;
        let root = record
            .config_dir
            .parent()
            .expect("checked instance configuration has a parent");
        Ok(Some(Self {
            instance_id: record.summary.id.clone(),
            root: root.to_owned(),
            install_root: record.program_install_root.clone(),
        }))
    }

    fn source(
        &self,
        module: &str,
        spec: Option<&ModuleStartupReadinessSpec>,
    ) -> io::Result<PathBuf> {
        use StartupLogSource::{Install, Instance};
        use StartupReadinessProbe::{A2s, RuntimeLog};
        // Resolve from the installed descriptor, never a path supplied by a
        // receipt. In particular, losing the query contract cannot enable a
        // log-only fallback on a module that requires A2S.
        let (base, relative) = match (module, spec.map(|spec| &spec.probe)) {
            (
                "armareforger" | "icarus",
                Some(A2s {
                    ready_log: Some(Instance { relative_path }),
                    ..
                }),
            )
            | (
                "bellwright" | "theisle",
                Some(RuntimeLog {
                    source: Instance { relative_path },
                    fallback: None,
                }),
            ) => (&self.root, relative_path),
            (
                "starrupture",
                Some(RuntimeLog {
                    source: Install { relative_path },
                    fallback: None,
                }),
            ) => (
                self.install_root
                    .as_ref()
                    .ok_or_else(|| io::Error::other("Missing registered game installation"))?,
                relative_path,
            ),
            _ => return Err(io::Error::other("Missing native startup log contract")),
        };
        if relative.is_empty()
            || !Path::new(relative)
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(io::Error::other("Native startup log escapes its root"));
        }
        Ok(base.join(relative))
    }

    pub(super) fn health(
        &self,
        module: &str,
        spec: Option<&ModuleStartupReadinessSpec>,
        run: Option<&ActiveInstanceRun>,
        console: &LogTailSnapshot,
    ) -> RuntimeHealth {
        match self.observe(module, spec, run, console, process_is_current) {
            Ok(Some(health)) => health,
            Ok(None) => RuntimeHealth {
                status: "starting".into(),
                summary: "Waiting for the current run's native startup evidence.".into(),
                reason: runtime_health_reason("starting_waiting_logs", &[]),
                matched_line: None,
            },
            Err(error) => RuntimeHealth {
                status: "warning".into(),
                summary: format!("Native startup evidence could not be verified: {error}"),
                reason: runtime_health_reason("native_readiness_unconfirmed", &[]),
                matched_line: None,
            },
        }
    }

    fn observe(
        &self,
        module: &str,
        spec: Option<&ModuleStartupReadinessSpec>,
        run: Option<&ActiveInstanceRun>,
        console: &LogTailSnapshot,
        mut current: impl FnMut(u32, &ProcessIdentity) -> io::Result<bool>,
    ) -> io::Result<Option<RuntimeHealth>> {
        let Some(run) = run.filter(|run| {
            run.run_id > 0
                && run.process_count == 1
                && run.processes.len() == 1
                && run.session_id.as_deref().is_some_and(|id| !id.is_empty())
                && run.log_path.is_some()
                && run.log_path == console.source_path
        }) else {
            return Ok(None);
        };
        let Some(primary) = health_evidence::dragonwilds_primary(run).filter(|primary| {
            primary.process_key == "main"
                && primary.log_path == run.log_path
                && !primary.crash_flag
                && primary.exit_code.is_none()
        }) else {
            return Ok(None);
        };
        let (Some(pid), Some(identity)) = (primary.pid, primary.process_identity.as_ref()) else {
            return Ok(None);
        };
        // Runs are registered before the final receipt commits. A live process,
        // including a failed-start survivor, cannot stand in for that receipt.
        let Some(receipt) = read_latest(&self.root, &self.instance_id)?.filter(|receipt| {
            receipt.status == StartupSessionStatus::Succeeded
                && receipt.finished_at_unix_ms.is_some()
                && receipt.run_ids == [run.run_id]
        }) else {
            return Ok(None);
        };
        let [source] = receipt.native_sources.as_slice() else {
            return Ok(None);
        };
        if source.process_key != primary.process_key
            || source.process_creation_time != identity.creation_time
            || !current(pid, identity)?
        {
            return Ok(None);
        }
        // The pre-spawn cursor already established the native phase. Arma's
        // clock-only timestamps cannot establish a calendar day on replay.
        // Validate file generation and anchors, then scan only the bounded
        // post-startup window. Keep the public console and its errors intact.
        let path = self.source(module, spec)?;
        let (mut native, offset) = game_log::read_native_window(
            path.to_string_lossy().into_owned(),
            primary,
            Some(source),
            RUNTIME_HEALTH_SCAN_LINE_LIMIT,
        );
        if let Some(error) = native.read_error.take() {
            return Err(io::Error::other(error));
        }
        let Some(offset) = offset else {
            return Ok(None);
        };
        if !current(pid, identity)?
            || !read_latest(&self.root, &self.instance_id)?.is_some_and(|latest| {
                latest.attempt_id == receipt.attempt_id
                    && latest.status == StartupSessionStatus::Succeeded
                    && latest.run_ids == receipt.run_ids
            })
        {
            return Ok(None);
        }
        // At a zero preview boundary older bytes can precede the new launch.
        // Only dated current-process records can establish a new fault there.
        if native.lines.len() > RUNTIME_HEALTH_SCAN_LINE_LIMIT {
            native
                .lines
                .drain(..native.lines.len() - RUNTIME_HEALTH_SCAN_LINE_LIMIT);
        }
        native.lines.retain(|line| {
            if offset == 0 {
                ark_readiness::native_line_is_current(primary, line)
            } else {
                startup_log_line_is_current(identity, line)
            }
        });
        let health =
            analyze_runtime_health(module, &InstanceStatus::Running, &native, Some(run), &[]);
        Ok(Some(if health.status == "starting" {
            RuntimeHealth {
                status: "ready".into(),
                summary: "The current server completed its native startup phase.".into(),
                reason: runtime_health_reason("ready_signal", &[]),
                matched_line: None,
            }
        } else {
            health
        }))
    }
}

#[cfg(windows)]
fn process_is_current(pid: u32, identity: &ProcessIdentity) -> io::Result<bool> {
    app_runtime::process_matches_identity(pid, identity).map_err(io::Error::other)
}

#[cfg(not(windows))]
fn process_is_current(_: u32, _: &ProcessIdentity) -> io::Result<bool> {
    Err(io::Error::other(
        "Native process verification requires Windows",
    ))
}

#[cfg(all(test, windows))]
#[path = "runtime_native_health_tests.rs"]
mod tests;
