//! Credentials are resolved only for the exact managed executable and arguments.
//! Neither the host environment nor the public launch plan ever receives them.
use super::*;

const INVALID_PLAN: &str =
    "Tabletop Simulator requires the official dedicated server and managed startup arguments.";

/// Single-use binding. Never derive Debug, Clone or Serialize for this value.
pub struct TabletopLaunch {
    plan: LaunchPlan,
    _image: File,
    environment: BTreeMap<String, String>,
}

impl TabletopLaunch {
    pub const MODULE_ID: &str = "tabletopsimulator";
    pub const EXECUTABLE: &str = "Tabletop Simulator.exe";
    pub const LOGIN: &str = "TTS_SERVER_LOGIN_TOKEN";
    pub const AUTH: &str = "TTS_SERVER_AUTH_TOKEN";

    /// The caller verifies the installer baseline and reads this instance's
    /// credentials while the executable is pinned against replacement.
    pub fn prepare(
        plan: LaunchPlan,
        instance: &InstanceDetails,
        install_root: &Path,
        verify_and_read: impl FnOnce() -> Result<[String; 2], String>,
    ) -> Result<Self, String> {
        if !cfg!(windows) {
            return Err("Tabletop Simulator requires a Windows host.".into());
        }
        validate_plan(&plan, instance, install_root)?;
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            };
            options
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let image = options
            .open(&plan.executable_path)
            .map_err(|_| INVALID_PLAN)?;
        let [login, auth] = verify_and_read()?;
        if login == auth {
            return Err(
                "Tabletop Simulator needs distinct Steam GSLT and game server tokens.".into(),
            );
        }
        let environment = BTreeMap::from([(Self::LOGIN.into(), login), (Self::AUTH.into(), auth)]);
        for (name, value) in &environment {
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_graphic()) {
                return Err(format!(
                    "Tabletop Simulator: {name} is empty or contains invalid characters."
                ));
            }
        }
        validate_environment(&environment, false).map_err(|error| error.to_string())?;
        Ok(Self {
            plan,
            _image: image,
            environment,
        })
    }

    pub fn spawn(
        self,
        log_path: impl AsRef<Path>,
        writer: Option<Box<dyn std::io::Write + Send>>,
        group: &RuntimeResourceGroup,
    ) -> Result<SpawnedProcess, RuntimeProcessError> {
        spawn(
            &self.plan,
            log_path.as_ref(),
            writer,
            Some(group),
            Some(&self.environment),
        )
    }
}

fn validate_plan(
    plan: &LaunchPlan,
    instance: &InstanceDetails,
    install_root: &Path,
) -> Result<(), String> {
    let executable = install_root.join(TabletopLaunch::EXECUTABLE);
    #[cfg(windows)]
    let executable = compatible_native_path(executable);
    let working = install_root.to_owned();
    #[cfg(windows)]
    let working = compatible_native_path(working);
    if instance.summary.module_id != TabletopLaunch::MODULE_ID
        || plan.module_id != instance.summary.module_id
        || plan.instance_id != instance.summary.id
        || !matches!(plan.install_state, app_core::InstallState::Installed)
        || !plan.ready_to_launch
        || !plan.executable_exists
        || plan.requires_admin
        || plan.uses_script_entrypoint
        || !matches!(plan.window_policy, ProcessWindowPolicy::Background)
        || !matches!(plan.host_surface, ProcessHostSurface::ManagedTerminal)
        || !plan.environment.is_empty()
        || !install_root.is_absolute()
        || Path::new(&plan.install_root) != install_root
        || Path::new(&plan.working_directory) != working
        || Path::new(&plan.executable_path) != executable
        || !fs::symlink_metadata(&executable).is_ok_and(|metadata| metadata.is_file())
    {
        return Err(INVALID_PLAN.into());
    }
    let config_dir = Path::new(&instance.config_file_path)
        .parent()
        .ok_or(INVALID_PLAN)?;
    let root = config_dir.parent().ok_or(INVALID_PLAN)?;
    let context = TemplateContext {
        instance,
        settings: &serde_json::from_str(&instance.settings_json).map_err(|_| INVALID_PLAN)?,
        install_root,
        config_dir,
        data_dir: &root.join("data"),
        logs_dir: &root.join("logs"),
        saves_dir: Path::new(&instance.saves_path),
    };
    // Use the same setting expansion and native path spelling as the planner.
    // Even a modified module descriptor cannot add a wrapper or arbitrary flags.
    let expected = [
        "-batchmode",
        "-nographics",
        "{{tabletopsimulator.launch_args}}",
        "-ttsApiConfig",
        "{{paths.data_dir}}/tts-api.json",
        "-logFile",
        "{{paths.logs_dir}}/TabletopSimulator.log",
    ]
    .into_iter()
    .flat_map(|segment| expand_resolved_argument_segments(segment, &context));
    if !expected.eq(plan.args.iter().cloned())
        || plan.command_line != build_command_line(&executable, &plan.args)
    {
        return Err(INVALID_PLAN.into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "tabletop_credentials_tests.rs"]
mod tests;
