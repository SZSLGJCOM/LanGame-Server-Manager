use std::collections::BTreeMap;
use std::io;
use std::path::Path;

pub(super) struct SpawnCommand<'a> {
    pub(super) executable: &'a str,
    pub(super) args: &'a [String],
    pub(super) working_directory: &'a Path,
    pub(super) environment: &'a BTreeMap<String, String>,
}

#[cfg(windows)]
pub(super) fn validate_windows_command(command: &SpawnCommand<'_>) -> io::Result<()> {
    if command.executable.contains('\0')
        || command.args.iter().any(|argument| argument.contains('\0'))
        || command.working_directory.to_string_lossy().contains('\0')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The executable, arguments and working directory must not contain NUL characters.",
        ));
    }
    Ok(())
}

pub(super) fn validate_environment(
    environment: &BTreeMap<String, String>,
    requires_admin: bool,
) -> io::Result<()> {
    let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
    if requires_admin && !environment.is_empty() {
        return Err(invalid(
            "Elevated launches cannot apply a process environment.",
        ));
    }
    if environment.len() > 64
        || environment
            .iter()
            .map(|(key, value)| key.len() + value.len())
            .sum::<usize>()
            > 32768
    {
        return Err(invalid("The process environment exceeds its size limit."));
    }
    let mut names = std::collections::HashSet::new();
    for (key, value) in environment {
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            || !names.insert(key.to_ascii_uppercase())
            || value.contains('\0')
            // This value is bound directly to the original setting when the
            // plan is built. Braces in a password are literal input.
            || (key != app_core::BELLWRIGHT_PASSWORD_ENV
                && (value.contains("{{") || value.contains("}}")))
        {
            return Err(invalid(
                "The process environment contains an invalid or unresolved entry.",
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_password_binding(
    module_id: &str,
    environment: &BTreeMap<String, String>,
    settings: &serde_json::Value,
) -> io::Result<()> {
    if let Some(password) = environment.get(app_core::BELLWRIGHT_PASSWORD_ENV)
        && (module_id != "bellwright"
            || settings
                .get("server_password")
                .and_then(serde_json::Value::as_str)
                != Some(password.as_str()))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The Bellwright join password could not be resolved from the instance settings.",
        ));
    }
    Ok(())
}

#[cfg(windows)]
impl SpawnCommand<'_> {
    pub(super) fn windows_environment(&self) -> Option<Vec<u16>> {
        let exclusions = self.inherited_exclusions();
        if self.environment.is_empty() && exclusions.is_empty() {
            return None;
        }
        Some(windows_environment_block(
            std::env::vars_os(),
            self.environment,
            exclusions,
        ))
    }

    fn inherited_exclusions(&self) -> &'static [&'static str] {
        use crate::TabletopLaunch;
        let Some(name) = Path::new(self.executable)
            .file_name()
            .and_then(|s| s.to_str())
        else {
            return &[];
        };
        // SRCDS build 26770943 also crashes on quit if it receives the
        // Steam client's app identity through the parent environment.
        if name.eq_ignore_ascii_case("srcds.exe")
            && self
                .args
                .windows(2)
                .any(|pair| pair == ["-game", "left4dead2"])
        {
            return &["SteamAppId", "SteamGameId"];
        }
        // This CLI switch can request data deletion instead of hosting.
        if name.eq_ignore_ascii_case(TabletopLaunch::EXECUTABLE)
            && self.environment.contains_key(TabletopLaunch::LOGIN)
            && self.environment.contains_key(TabletopLaunch::AUTH)
        {
            return &["TTS_SERVER_ANALYTICS"];
        }
        &[]
    }
}

#[cfg(windows)]
fn windows_environment_block(
    inherited: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    overrides: &BTreeMap<String, String>,
    exclusions: &[&str],
) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;

    let mut entries = inherited
        .into_iter()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            !exclusions.iter().any(|key| name.eq_ignore_ascii_case(key))
                && !overrides.keys().any(|key| name.eq_ignore_ascii_case(key))
        })
        .chain(
            overrides
                .iter()
                .map(|(key, value)| (key.into(), value.into())),
        )
        .collect::<Vec<_>>();
    entries.sort_by_cached_key(|(key, _)| key.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (key, value) in entries {
        block.extend(key.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn native_launch_rejects_nul_instead_of_truncating_the_command() {
        let root = crate::test_support::unique_test_root();
        std::fs::create_dir(&root).unwrap();
        let arguments = [String::from("--unreachable\0tail")];
        let cases = [
            ("missing.exe\0ignored", &[][..], root.as_path()),
            ("missing.exe", &arguments[..], root.as_path()),
            ("missing.exe", &[][..], Path::new("invalid\0directory")),
        ];
        for (executable, args, directory) in cases {
            let command = SpawnCommand {
                executable,
                args,
                working_directory: directory,
                environment: &BTreeMap::new(),
            };
            let file = std::fs::File::create(root.join("console.log")).unwrap();
            let stderr = file.try_clone().unwrap();
            let error = crate::spawn_standard_process(&command, file, stderr, true, false, None)
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            let file = std::fs::File::create(root.join("console.log")).unwrap();
            let error = crate::pseudo_console::spawn(&command, file, false, None).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn environment_rejects_injection_unresolved_names_and_elevation() {
        for entries in [
            vec![("INVALID=NAME", "value")],
            vec![("PATH", "bad\0tail")],
            vec![("PROFILE", "{{paths.missing}}")],
            vec![("Path", "one"), ("PATH", "two")],
        ] {
            let environment = entries
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect();
            assert!(validate_environment(&environment, false).is_err());
        }
        let environment = BTreeMap::from([("USERPROFILE".into(), "D:/实例/profile".into())]);
        assert!(validate_environment(&environment, false).is_ok());
        assert!(validate_environment(&environment, true).is_err());
        assert!(validate_environment(&BTreeMap::new(), true).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn windows_environment_preserves_inheritance_and_replaces_names() {
        let inherited = [
            ("Path", "original"),
            ("TEMP", "D:/scratch"),
            ("=D:", "D:/working"),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()));
        let overrides = BTreeMap::from([("PATH".into(), "D:/工具/bin".into())]);
        let block = windows_environment_block(inherited, &overrides, &[]);
        assert!(block.ends_with(&[0, 0]));
        let text = String::from_utf16(&block).expect("UTF-16 environment");
        let entries = text
            .split('\0')
            .filter(|entry| !entry.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(
            entries,
            ["=D:=D:/working", "PATH=D:/工具/bin", "TEMP=D:/scratch"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn l4d2_does_not_inherit_a_client_app_id_even_without_module_overrides() {
        let args = ["-console", "-game", "left4dead2"].map(str::to_owned);
        let mut cmd = SpawnCommand {
            executable: "bin/SRCDS.exe",
            args: &args,
            working_directory: Path::new("bin"),
            environment: &BTreeMap::new(),
        };
        assert!(cmd.windows_environment().is_some());
        let inherited = [
            ("steamAPPID", "550"),
            ("SteamGameID", "550"),
            ("Path", "bin"),
        ]
        .map(|(key, value)| (key.into(), value.into()));
        let block =
            windows_environment_block(inherited, cmd.environment, cmd.inherited_exclusions());
        assert_eq!(String::from_utf16(&block).unwrap(), "Path=bin\0\0");
        cmd.executable = "other.exe";
        assert!(cmd.windows_environment().is_none());
        cmd.executable = "srcds.exe";
        cmd.args = &args[..1];
        assert!(cmd.windows_environment().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn tabletop_filters_inherited_cli_actions_and_replaces_both_tokens_only_for_its_server() {
        use crate::TabletopLaunch;
        let overrides = BTreeMap::from([
            (TabletopLaunch::LOGIN.into(), "instance-login".into()),
            (TabletopLaunch::AUTH.into(), "instance-auth".into()),
        ]);
        let render = |executable| {
            let inherited = [
                ("tts_server_ANALYTICS", "delete"),
                ("TTS_SERVER_login_TOKEN", "other-login"),
                ("tts_server_auth_token", "other-auth"),
                ("Path", "bin"),
            ]
            .map(|(name, value)| (name.into(), value.into()));
            let cmd = SpawnCommand {
                executable,
                args: &[],
                working_directory: Path::new("."),
                environment: &overrides,
            };
            String::from_utf16(&windows_environment_block(
                inherited,
                &overrides,
                cmd.inherited_exclusions(),
            ))
            .unwrap()
        };
        let block = render("Tabletop Simulator.exe");
        let entries = block
            .strip_suffix("\0\0")
            .unwrap()
            .split('\0')
            .map(|entry| entry.split_once('=').unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            entries,
            [
                ("Path", "bin"),
                (TabletopLaunch::AUTH, "instance-auth"),
                (TabletopLaunch::LOGIN, "instance-login"),
            ]
        );
        assert!(render("other.exe").contains("tts_server_ANALYTICS=delete\0"));
    }

    #[cfg(windows)]
    #[test]
    fn native_and_standard_processes_receive_only_their_own_environment() {
        let root = crate::test_support::unique_test_root();
        std::fs::create_dir_all(&root).unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        let executable = Path::new(&system).join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let script = root.join("environment-probe.ps1");
        std::fs::write(&script, "$ErrorActionPreference = 'Stop'\nif ($env:LGSM_PROCESS_ENV_TEST -cne 'child-only' -or -not $env:SystemRoot) { exit 9 }\n[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'environment-value.txt'), $env:LGSM_PROCESS_ENV_TEST)\nexit 0\n").unwrap();
        let parent_value = std::env::var_os("LGSM_PROCESS_ENV_TEST");
        for hidden in [false, true] {
            let log_path = root.join(format!("environment-{hidden}.log"));
            let log = std::fs::File::create(&log_path).unwrap();
            let stderr = log.try_clone().unwrap();
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                script.to_str().unwrap(),
            ]
            .map(str::to_owned);
            let environment =
                BTreeMap::from([("LGSM_PROCESS_ENV_TEST".into(), "child-only".into())]);
            let command = SpawnCommand {
                executable: executable.to_str().unwrap(),
                args: &args,
                working_directory: &root,
                environment: &environment,
            };
            let (mut child, desktop) = if hidden {
                crate::spawn_hidden_desktop_process(
                    &command,
                    log,
                    stderr,
                    crate::CREATE_NEW_CONSOLE,
                    None,
                )
            } else {
                crate::spawn_standard_process(&command, log, stderr, true, true, None)
            }
            .expect("spawn environment probe");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let exit_code = loop {
                match child.try_wait_code().unwrap() {
                    Some(code) => break Some(code),
                    None if std::time::Instant::now() >= deadline => {
                        child.terminate_owned().unwrap();
                        child.wait_code().unwrap();
                        break None;
                    }
                    None => std::thread::sleep(std::time::Duration::from_millis(20)),
                }
            };
            drop(child);
            drop(desktop);
            assert_eq!(
                exit_code,
                Some(Some(0)),
                "hidden={hidden}; log={}",
                std::fs::read_to_string(&log_path).unwrap()
            );
            let result = root.join("environment-value.txt");
            assert_eq!(
                std::fs::read_to_string(&result).unwrap_or_else(|error| panic!(
                    "hidden={hidden}; {}: {error}",
                    result.display()
                )),
                "child-only"
            );
            std::fs::remove_file(result).unwrap();
            assert_eq!(std::env::var_os("LGSM_PROCESS_ENV_TEST"), parent_value);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
