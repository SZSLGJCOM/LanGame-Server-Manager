//! Install only our fingerprinted proxy in an exclusively owned private runtime.
use std::fs;
use std::path::Path;

use app_core::{InstanceDetails, RuntimePlayerExtensionStatus};
use app_storage::{InstanceProgramMode, ProgramInstallScope, StorageBootstrap};
use serde::{Deserialize, Serialize};

use super::commands_program_extensions::ManagedExtensionSync;
use crate::live_players::enshrouded_native::io;
use crate::live_players::enshrouded_native::takaro;

const DLL: &str = "dbghelp.dll";
const MAX_DLL: usize = crate::enshrouded_extension::takaro_package::MAX_DLL_SIZE;

#[derive(Clone, Copy)]
enum Preparation {
    Start { program_changed: bool },
    Maintenance,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ownership {
    schema: u32,
    module_id: String,
    plugin_sha256: Option<String>,
    pending_plugin_sha256: Option<String>,
}

pub(super) async fn prepare(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    log_path: Option<&str>,
    program_changed: bool,
) -> Result<bool, String> {
    if instance.summary.module_id != "enshrouded" {
        return Ok(true);
    }
    let preparation = Preparation::Start { program_changed };
    if takaro::selected(instance)? {
        prepare_files(storage, instance, log_path, preparation).await?;
        // Startup uses this flag for immediate saving.
        return Ok(false);
    }
    if program_changed {
        return Ok(synchronize(storage, instance, log_path)
            .await?
            .is_prepared());
    }
    let (executable, installed) = prepare_files(storage, instance, log_path, preparation).await?;
    let updater_storage = storage.clone();
    let instance_id = instance.summary.id.clone();
    crate::enshrouded_extension::start_refresh(
        storage.paths.app_data_root.clone(),
        executable.clone(),
        move |result| {
            use crate::enshrouded_extension::RefreshResult;
            let (level, action, version, issue) = match result {
                Ok(RefreshResult::Cached { version }) => (
                    "info",
                    "instance.enshrouded_extension.cached",
                    Some(version),
                    None,
                ),
                Ok(RefreshResult::Unsupported) => (
                    "info",
                    "instance.enshrouded_extension.update_finished",
                    None,
                    None,
                ),
                Err(error) => (
                    "warn",
                    "instance.enshrouded_extension.update_failed",
                    None,
                    Some(error),
                ),
            };
            super::commands_runtime_supervision::append_desktop_app_log(
                &updater_storage,
                level,
                action,
                "Background player-management extension check completed; the running server is unchanged",
                serde_json::json!({ "instance_id": instance_id, "executable_sha256": executable,
                "extension_version": version, "update_issue": issue, "applies_on_next_start": true }),
            );
        },
    );
    Ok(installed.is_prepared())
}

pub(super) async fn synchronize_after_update(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
) -> Result<ManagedExtensionSync, String> {
    synchronize(storage, instance, None).await
}

async fn synchronize(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    log_path: Option<&str>,
) -> Result<ManagedExtensionSync, String> {
    let (executable, installed) =
        prepare_files(storage, instance, log_path, Preparation::Maintenance).await?;
    if takaro::selected(instance)? {
        return Ok(installed);
    }
    let refresh = crate::enshrouded_extension::refresh_for_maintenance(
        storage.paths.app_data_root.clone(),
        executable,
    )
    .await;
    finish_synchronization(
        storage,
        instance,
        log_path,
        installed.is_prepared(),
        refresh,
    )
    .await
}

async fn finish_synchronization(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    log_path: Option<&str>,
    installed: bool,
    refresh: Result<crate::enshrouded_extension::RefreshResult, String>,
) -> Result<ManagedExtensionSync, String> {
    let installed = match refresh {
        Ok(crate::enshrouded_extension::RefreshResult::Cached { .. }) => {
            prepare_files(storage, instance, log_path, Preparation::Maintenance)
                .await?
                .1
                .is_prepared()
        }
        Ok(crate::enshrouded_extension::RefreshResult::Unsupported) => installed,
        Err(error) => {
            super::commands_runtime_supervision::append_desktop_app_log(
                storage,
                "warn",
                "instance.enshrouded_extension.update_failed",
                "Signed extension update check failed during stopped program maintenance",
                serde_json::json!({ "instance_id": instance.summary.id, "update_issue": error,
                    "using_verified_files": installed, "applies_on_next_start": false }),
            );
            return Ok(if installed {
                ManagedExtensionSync::UsingVerifiedFiles
            } else {
                ManagedExtensionSync::Unavailable
            });
        }
    };
    Ok(if installed {
        ManagedExtensionSync::Prepared
    } else {
        ManagedExtensionSync::Unavailable
    })
}

async fn prepare_files(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    log_path: Option<&str>,
    preparation: Preparation,
) -> Result<(String, ManagedExtensionSync), String> {
    let binding = app_storage::read_instance_program_install(&storage.paths, &instance.summary.id)
        .await
        .map_err(|error| error.to_string());
    let storage = storage.clone();
    let instance = instance.clone();
    let log_path = log_path.map(str::to_owned);
    tokio::task::spawn_blocking(move || {
        let result = prepare_local(
            &storage,
            &instance,
            binding,
            log_path.as_deref(),
            preparation,
        );
        if let Err(error) = &result {
            report_preparation_failure(&storage, &instance.summary.id, log_path.as_deref(), error);
        }
        result
    })
    .await
    .map_err(
        |_| "The Enshrouded extension worker failed; its inactive state could not be verified.",
    )?
}

fn report_preparation_failure(
    storage: &StorageBootstrap,
    instance_id: &str,
    log_path: Option<&str>,
    error: &str,
) {
    super::commands_runtime_supervision::append_desktop_app_log(
        storage,
        "warn",
        "instance.enshrouded_extension.preparation_failed",
        "Player-management extension preparation failed its local safety checks; game startup was blocked",
        serde_json::json!({ "instance_id": instance_id, "extension_issue": error }),
    );
    if let Some(path) = log_path {
        let _ = super::commands_runtime_supervision::append_startup_console_line(
            path,
            "Enshrouded extension could not be safely prepared or disabled; game startup was blocked.",
            error,
        );
    }
}

/// Only this stopped-instance worker may mutate an instance runtime. Network
/// refresh receives the application cache path, never this runtime directory.
fn prepare_local(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    binding: Result<Option<app_storage::InstanceProgramInstall>, String>,
    log_path: Option<&str>,
    preparation: Preparation,
) -> Result<(String, ManagedExtensionSync), String> {
    let instance_root = super::commands_program_storage::instance_root(instance)?;
    if app_storage::instance_program_mode(instance_root).map_err(|e| e.to_string())?
        != InstanceProgramMode::Independent
    {
        return Err("Enshrouded extension preparation requires this instance's exclusive program directory.".into());
    }
    let root =
        app_storage::resolve_instance_runtime_root(instance_root).map_err(|e| e.to_string())?;
    let binding = binding?.ok_or("Enshrouded program ownership is missing.")?;
    let exclusive =
        app_storage::instance_uses_exclusive_program(instance_root).map_err(|e| e.to_string())?;
    let owner_matches = match binding.install.scope {
        ProgramInstallScope::Instance => {
            binding.install.owner_instance_id.as_deref() == Some(instance.summary.id.as_str())
        }
        ProgramInstallScope::Library => binding.install.owner_instance_id.is_none() && exclusive,
    };
    if binding.runtime_mode != "independent"
        || binding.instance_id != instance.summary.id
        || binding.install.module_id != "enshrouded"
        || !owner_matches
        || fs::canonicalize(&binding.install.install_root).map_err(|e| e.to_string())?
            != fs::canonicalize(&root).map_err(|e| e.to_string())?
    {
        return Err("Enshrouded native control ownership does not match this instance.".into());
    }
    let _root_guard = io::pin_directory(&root)?;
    if takaro::selected(instance)? {
        let exe = io::executable_digest(&root.join("enshrouded_server.exe"))?;
        let status = prepare_takaro(
            storage,
            &instance.summary.id,
            &root,
            &exe,
            log_path,
            preparation,
        )?;
        return Ok((exe, status));
    }
    let executable = match io::executable_digest(&root.join("enshrouded_server.exe")) {
        Ok(digest) => digest,
        Err(error) => {
            return Err(match retire_owned_proxy(&root) {
                Ok(()) => error,
                Err(cleanup) => format!("{error} Extension cleanup also failed: {cleanup}"),
            });
        }
    };
    let resolution =
        crate::enshrouded_extension::resolve_local(&storage.paths.app_data_root, &executable);
    let installed = prepare_optional_install(&root, &executable, resolution.package.as_ref())?;
    let issue = resolution.update_issue;
    super::commands_runtime_supervision::append_desktop_app_log(
        storage,
        if issue.is_some() { "warn" } else { "info" },
        "instance.enshrouded_extension.prepared",
        "Selected locally verified Enshrouded player-management extension",
        serde_json::json!({ "instance_id": instance.summary.id, "executable_sha256": executable,
            "source": resolution.source, "extension_version": resolution.version, "extension_issue": issue }),
    );
    if let Some(path) = log_path {
        let _ = super::commands_runtime_supervision::append_startup_console_line(
            path,
            &format!(
                "Enshrouded player-management extension: {}.",
                resolution.source
            ),
            issue.as_deref().unwrap_or(""),
        );
    }
    Ok((
        executable,
        if installed {
            ManagedExtensionSync::Prepared
        } else {
            ManagedExtensionSync::Unavailable
        },
    ))
}

fn prepare_takaro(
    storage: &StorageBootstrap,
    instance_id: &str,
    root: &Path,
    exe: &str,
    log_path: Option<&str>,
    preparation: Preparation,
) -> Result<ManagedExtensionSync, String> {
    use crate::enshrouded_extension::takaro_package as package;
    let unavailable = |status, reason: &str| {
        retire_owned_proxy(root)?;
        io::publish_manager_state(root, exe, status)?;
        let message = "Takaro player management is unavailable for this instance.";
        super::commands_runtime_supervision::append_desktop_app_log(
            storage,
            "warn",
            "instance.enshrouded_extension.connector_unavailable",
            message,
            serde_json::json!({ "instance_id": instance_id, "extension_issue": reason }),
        );
        if let Some(path) = log_path {
            let _ = super::commands_runtime_supervision::append_startup_console_line(
                path, message, reason,
            );
        }
        Ok(ManagedExtensionSync::Unavailable)
    };
    if exe != package::GAME_SHA256 {
        return unavailable(
            RuntimePlayerExtensionStatus::UnsupportedGameBuild,
            takaro::UNSUPPORTED_BUILD,
        );
    }
    // Starts for this game hold the same installation lease until world readiness.
    // Stopped maintenance can prepare files while another instance owns the listener.
    if matches!(preparation, Preparation::Start { .. })
        && let Err(reason) = takaro::check_port()
    {
        return unavailable(RuntimePlayerExtensionStatus::NotInstalled, &reason);
    }
    let dll_path = root.join(DLL);
    let current = if path_exists(&dll_path)? {
        Some(io::read_regular(&dll_path, MAX_DLL)?)
    } else {
        None
    };
    let mut preferred_withdrawn = false;
    if !current.as_deref().is_some_and(package::approved_dll) {
        require_owned_destination(root, current.as_deref())?;
        let connector = match package::load(&storage.paths.app_data_root, false) {
            Ok(connector) => connector,
            Err(error) => return unavailable(RuntimePlayerExtensionStatus::NotInstalled, &error),
        };
        if io::executable_digest(&root.join("enshrouded_server.exe"))? != exe {
            return Err("The Enshrouded executable changed while preparing the connector.".into());
        }
        install_managed_payload(root, &connector.dll, ControlSource::Takaro)?;
        preferred_withdrawn = connector.preferred_withdrawn;
    }
    takaro::prepare(root, exe)?;
    let status = match preparation {
        Preparation::Start {
            program_changed: false,
        } => ManagedExtensionSync::Prepared,
        _ => refresh_owned_takaro(storage, instance_id, root, exe, preferred_withdrawn)?,
    };
    io::publish_manager_state(root, exe, RuntimePlayerExtensionStatus::Loading)?;
    if let Some(path) = log_path {
        let _ = super::commands_runtime_supervision::append_startup_console_line(
            path,
            "Using the selected local Takaro preview for player management.",
            "The connector provides no independent save action.",
        );
    }
    Ok(status)
}

fn refresh_owned_takaro(
    storage: &StorageBootstrap,
    instance_id: &str,
    root: &Path,
    executable: &str,
    preferred_withdrawn: bool,
) -> Result<ManagedExtensionSync, String> {
    use crate::enshrouded_extension::takaro_package as package;
    let installed = io::read_regular(&root.join(DLL), MAX_DLL)?;
    let hash = io::digest(&installed);
    if hash == package::preferred_hash() {
        return Ok(ManagedExtensionSync::Prepared);
    }
    if !package::approved_dll(&installed) {
        return Err("The installed connector changed during maintenance.".into());
    }
    let owner = require_owned_destination(root, None)?;
    let issue = if owner.plugin_sha256.as_deref() != Some(hash.as_str())
        && owner.pending_plugin_sha256.as_deref() != Some(hash.as_str())
    {
        "The compatible connector was installed outside LanGame.".into()
    } else if preferred_withdrawn {
        "The publisher removed the preferred Takaro package.".into()
    } else {
        match package::load(&storage.paths.app_data_root, true) {
            Ok(connector) => {
                if io::executable_digest(&root.join("enshrouded_server.exe"))? != executable {
                    return Err(
                        "The server executable changed during connector maintenance.".into(),
                    );
                }
                install_managed_payload(root, &connector.dll, ControlSource::Takaro)?;
                return Ok(ManagedExtensionSync::Prepared);
            }
            Err(error) => error,
        }
    };
    super::commands_runtime_supervision::append_desktop_app_log(
        storage,
        "warn",
        "instance.enshrouded_extension.using_verified_connector",
        "Retained the installed compatible connector during stopped maintenance",
        serde_json::json!({ "instance_id": instance_id, "installed_sha256": hash, "update_issue": issue }),
    );
    Ok(ManagedExtensionSync::UsingVerifiedFiles)
}

/// Compatibility misses are optional; local ownership, path and publication
/// failures must retain a hard boundary even if the old proxy can be retired.
fn prepare_optional_install(
    root: &Path,
    executable: &str,
    selected: Option<&crate::enshrouded_extension::SignedPackage>,
) -> Result<bool, String> {
    let error = match install_selected(root, executable, selected) {
        Ok(installed) => return Ok(installed),
        Err(error) => error,
    };
    let cleanup = (|| {
        let _root_guard = io::pin_directory(root)?;
        retire_owned_proxy(root)
    })();
    Err(match cleanup {
        Ok(()) => error,
        Err(cleanup) => format!("{error} Extension cleanup also failed: {cleanup}"),
    })
}

fn install_selected(
    root: &Path,
    executable: &str,
    selected: Option<&crate::enshrouded_extension::SignedPackage>,
) -> Result<bool, String> {
    let _root_guard = io::pin_directory(root)?;
    if io::executable_digest(&root.join("enshrouded_server.exe"))? != executable {
        return Err("The Enshrouded executable changed during extension preparation.".into());
    }
    let payload = selected.map(|package| package.payload()).or_else(|| {
        io::BUNDLED_EXE_SHA256
            .contains(&executable)
            .then(io::bundled_payload)
    });
    if let Some(payload) = payload.filter(|bytes| !bytes.is_empty()) {
        let installed = install_payload(root, payload, selected)?;
        io::publish_manager_state(
            root,
            executable,
            if installed {
                RuntimePlayerExtensionStatus::Loading
            } else {
                RuntimePlayerExtensionStatus::NotInstalled
            },
        )?;
        Ok(installed)
    } else {
        retire_owned_proxy(root)?;
        io::publish_manager_state(
            root,
            executable,
            RuntimePlayerExtensionStatus::UnsupportedGameBuild,
        )?;
        Ok(false)
    }
}

#[cfg(test)]
fn install(root: &Path, payload: &[u8]) -> Result<(), String> {
    let _root_guard = io::pin_directory(root)?;
    let executable = io::executable_digest(&root.join("enshrouded_server.exe"))?;
    if !io::BUNDLED_EXE_SHA256.contains(&executable.as_str()) || payload.is_empty() {
        // An updated executable may import additional dbghelp exports before
        // our fingerprint check can run. Retire only a verified owned proxy.
        retire_owned_proxy(root)?;
        return Ok(());
    }
    install_verified(root, payload)
}

fn retire_owned_proxy(root: &Path) -> Result<(), String> {
    let owner_path = root.join(io::OWNER);
    let path = root.join(DLL);
    if !path_exists(&owner_path)? {
        if path_exists(&path)? {
            return Err("An unowned Enshrouded dbghelp.dll would still be injected; it was preserved and startup was blocked.".into());
        }
        return Ok(());
    }
    let owner: Ownership = serde_json::from_slice(&io::read_regular(&owner_path, 4096)?)
        .map_err(|_| "Cannot verify the installed native control ownership.")?;
    if owner.schema != 1 || owner.module_id != "enshrouded" {
        return Err("Native control ownership is incompatible with this instance.".into());
    }
    if path_exists(&path)? {
        let hash = io::digest(&io::read_regular(&path, MAX_DLL)?);
        if owner.plugin_sha256.as_deref() != Some(hash.as_str())
            && owner.pending_plugin_sha256.as_deref() != Some(hash.as_str())
        {
            return Err("The Enshrouded native proxy was changed; it was preserved and cannot be safely disabled.".into());
        }
        super::commands_managed_save_control::retire_owned_file(&path, &hash)?;
    }
    Ok(())
}

fn path_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Cannot inspect Enshrouded extension path: {error}")),
    }
}

#[cfg(test)]
fn install_verified(root: &Path, payload: &[u8]) -> Result<(), String> {
    install_payload(root, payload, None).map(|_| ())
}

fn install_payload(
    root: &Path,
    payload: &[u8],
    signed: Option<&crate::enshrouded_extension::SignedPackage>,
) -> Result<bool, String> {
    install_managed_payload(root, payload, ControlSource::LanGame(signed))
}

enum ControlSource<'a> {
    LanGame(Option<&'a crate::enshrouded_extension::SignedPackage>),
    Takaro,
}

fn require_owned_destination(root: &Path, current: Option<&[u8]>) -> Result<Ownership, String> {
    let owner_path = root.join(io::OWNER);
    let owner = if path_exists(&owner_path)? {
        let owner: Ownership = serde_json::from_slice(&io::read_regular(&owner_path, 4096)?)
            .map_err(|_| "Invalid Enshrouded native control ownership record.")?;
        if owner.schema != 1 || owner.module_id != "enshrouded" {
            return Err("Enshrouded native control ownership is incompatible.".into());
        }
        owner
    } else {
        Ownership {
            schema: 1,
            module_id: "enshrouded".into(),
            plugin_sha256: None,
            pending_plugin_sha256: None,
        }
    };
    if let Some(bytes) = current {
        let current = io::digest(bytes);
        if owner.plugin_sha256.as_deref() != Some(current.as_str())
            && owner.pending_plugin_sha256.as_deref() != Some(current.as_str())
        {
            return Err("An unknown or modified Enshrouded dbghelp.dll was preserved; it cannot be safely replaced or disabled.".into());
        }
    }
    Ok(owner)
}

fn install_managed_payload(
    root: &Path,
    payload: &[u8],
    source: ControlSource<'_>,
) -> Result<bool, String> {
    let dll_path = root.join(DLL);
    let current = if path_exists(&dll_path)? {
        Some(io::read_regular(&dll_path, MAX_DLL)?)
    } else {
        None
    };
    let mut owner = require_owned_destination(root, current.as_deref())?;
    let owner_path = root.join(io::OWNER);
    let directory = root.join(io::DIRECTORY);
    if matches!(source, ControlSource::LanGame(_))
        && path_exists(&directory)?
        && owner.plugin_sha256.is_none()
        && owner.pending_plugin_sha256.is_none()
    {
        return Err("An unowned Enshrouded control directory already exists.".into());
    }
    // Record the pending payload before creating any extension-owned path, so
    // interrupted preparation remains distinguishable from an unrelated folder.
    let payload_hash = io::digest(payload);
    owner.pending_plugin_sha256 = Some(payload_hash.clone());
    io::publish(
        &owner_path,
        &serde_json::to_vec(&owner).map_err(|_| "Cannot encode native control ownership.")?,
    )?;
    let directory_guard = match source {
        ControlSource::LanGame(signed) => {
            Some(prepare_langame_control_directory(&directory, signed)?)
        }
        ControlSource::Takaro => None,
    };
    io::publish(&dll_path, payload)?;
    owner.plugin_sha256 = Some(payload_hash);
    owner.pending_plugin_sha256 = None;
    io::publish(
        &owner_path,
        &serde_json::to_vec(&owner).map_err(|_| "Cannot encode native control ownership.")?,
    )?;
    if directory_guard.is_some() {
        io::publish(&directory.join("enable"), io::ENABLE)?;
    }
    Ok(true)
}

fn prepare_langame_control_directory(
    directory: &Path,
    signed: Option<&crate::enshrouded_extension::SignedPackage>,
) -> Result<fs::File, String> {
    match fs::create_dir(directory) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            // The ownership intent above makes this a recoverable preparation.
        }
        Err(_) => return Err("Cannot create the Enshrouded control directory.".into()),
    }
    let directory_guard = io::pin_directory(directory)?;
    for name in ["players.json.tmp", "response.json.tmp", "status.json.tmp"] {
        let path = directory.join(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata)
                if metadata.is_file()
                    && !io::reparse(&metadata)
                    && metadata.len() <= io::MAX_BYTES as u64 =>
            {
                fs::remove_file(&path)
                    .map_err(|_| "Cannot recover an interrupted native control publication.")?;
            }
            Ok(_) => {
                return Err(
                    "An interrupted native control file is not an ordinary bounded file.".into(),
                );
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err("Cannot inspect an interrupted native control publication.".into());
            }
        }
    }
    if let Some(signed) = signed {
        signed.publish_proof(directory)?;
    }
    io::publish(
        &directory.join("LICENSE.txt"),
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../modules/enshrouded/control/vendor/minhook/LICENSE.txt"
        )),
    )?;
    Ok(directory_guard)
}

#[cfg(test)]
#[path = "commands_enshrouded_control_tests.rs"]
mod tests;

#[cfg(test)]
pub(super) async fn verify_selected_local_connector(
    state: &tauri::State<'_, crate::state::DesktopState>,
    running: &InstanceDetails,
) -> Result<(), String> {
    use app_core::{
        ExecuteInstancePlayerActionInput, ModulePlayerListSource, RuntimeLivePlayerStatus,
    };
    if running.summary.module_id != "enshrouded" || !takaro::selected(running)? {
        return Ok(());
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(40);
    let snapshot = loop {
        let snapshot =
            super::refresh_instance_live_players(state.clone(), running.summary.id.clone()).await?;
        if snapshot.source == Some(ModulePlayerListSource::HttpApi)
            && snapshot.status == RuntimeLivePlayerStatus::Ready
        {
            break snapshot;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "The desktop did not collect the selected connector's live roster: {:?}",
                snapshot.issue
            ));
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    };
    if !snapshot.complete
        || snapshot.stale
        || snapshot.current_players != Some(0)
        || !snapshot.entries.is_empty()
    {
        return Err(
            "The private Takaro test instance did not return a complete empty roster.".into(),
        );
    }
    for action in ["kick_player", "ban_player"] {
        let input = ExecuteInstancePlayerActionInput {
            instance_id: running.summary.id.clone(),
            snapshot_id: snapshot.snapshot_id.clone(),
            player_key: "absent-synthetic-target".into(),
            action_id: action.into(),
        };
        if super::execute_instance_player_action(state.clone(), input)
            .await
            .is_ok()
        {
            return Err(
                "The desktop accepted an absent player from the empty connector roster.".into(),
            );
        }
    }
    println!(
        "NATIVE_ENSHROUDED_TAKARO source=http_api complete=true current_players=0 absent_kick=rejected absent_ban=rejected"
    );
    Ok(())
}
