use super::*;
use crate::commands::commands_mods::workshop_start;
use app_core::{InstanceModUpdatePolicy, InstanceProgramUpdatePolicy, InstanceUpdatePolicies};
use std::future::Future;
use std::time::{Duration, Instant};

pub(super) struct StartupVersions {
    pub program: Option<app_steamcmd::StartupProgramQuery>,
    pub workshop: Option<workshop_start::WorkshopRevisions>,
}

/// Remote reads precede the game-wide installation lock so independent instances
/// can join the same upstream request. Each installation checks its own files under lock.
pub(super) async fn query(
    state: &DesktopState,
    storage: &StorageBootstrap,
    descriptor: &ModuleDescriptor,
    instance: &InstanceDetails,
    root: &Path,
    reservation: &RuntimeStartReservationLease,
) -> Result<StartupVersions, String> {
    let policies = InstanceUpdatePolicies::from_settings_json(&instance.settings_json)?;
    let started = Instant::now();
    let cancellation = app_steamcmd::InstallCancellation::new();
    let program = async {
        let module = map_module_details_with_install_state(
            &storage.settings,
            descriptor,
            Some(root.to_string_lossy().as_ref()),
        );
        if module.summary.install_state != InstallState::Installed {
            return None;
        }
        app_steamcmd::StartupProgramQuery::fetch(
            &storage.settings,
            &module,
            root,
            &state.install_locks,
            &cancellation,
        )
        .await
    };
    let workshop = workshop_start::query_revisions(storage, descriptor, instance, reservation);
    let ((program, program_time), (workshop, workshop_time)) = tokio::select! {
        biased;
        _ = reservation.cancelled() => {
            cancellation.cancel();
            return Err("启动已取消，实例未启动。".into());
        }
        versions = prefetch(policies, started, program, workshop) => versions,
    };
    if program.is_some() || workshop.is_some() {
        append_desktop_app_log(
            storage,
            "info",
            "instance.prestart_versions.checked",
            "已完成启动前版本查询。",
            json!({"instance_id":instance.summary.id, "module_id":instance.summary.module_id,
                "elapsed_ms":started.elapsed().as_millis(), "program_ms":program.as_ref().map(|_| program_time.as_millis()),
                "workshop_ms":workshop.as_ref().map(|_| workshop_time.as_millis())}),
        );
    }
    Ok(StartupVersions { program, workshop })
}

async fn prefetch<P, W>(
    policies: InstanceUpdatePolicies,
    started: Instant,
    program: impl Future<Output = Option<P>>,
    workshop: impl Future<Output = Option<W>>,
) -> ((Option<P>, Duration), (Option<W>, Duration)) {
    async fn measured<T>(
        enabled: bool,
        started: Instant,
        query: impl Future<Output = Option<T>>,
    ) -> (Option<T>, Duration) {
        let result = if enabled { query.await } else { None };
        (result, started.elapsed())
    }
    tokio::join!(
        measured(
            policies.program == InstanceProgramUpdatePolicy::Automatic,
            started,
            program
        ),
        measured(
            policies.mods == InstanceModUpdatePolicy::Automatic,
            started,
            workshop
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn startup_prefetch_contacts_only_the_sources_selected_for_this_instance() {
        for (program, mods, check_program, check_workshop) in [
            ("automatic", "fast", true, false),
            ("fast", "automatic", false, true),
            ("pinned", "automatic", false, true),
            ("automatic", "automatic", true, true),
            ("fast", "fast", false, false),
        ] {
            let policies = InstanceUpdatePolicies::from_settings_json(
                &json!({"program_update":{"policy":program},"mod_update":{"policy":mods}})
                    .to_string(),
            )
            .unwrap();
            let ((server_version, _), (workshop_revision, _)) = prefetch(
                policies,
                Instant::now(),
                async {
                    assert!(
                        check_program,
                        "unexpected server query for {program}/{mods}"
                    );
                    Some(10)
                },
                async {
                    assert!(
                        check_workshop,
                        "unexpected Workshop query for {program}/{mods}"
                    );
                    Some(20)
                },
            )
            .await;
            assert_eq!(server_version, check_program.then_some(10));
            assert_eq!(workshop_revision, check_workshop.then_some(20));
        }
    }
}
