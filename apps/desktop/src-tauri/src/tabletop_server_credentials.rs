//! Read-only Windows host credentials. Preview, settings and launch history
//! never need either token. No global environment or machine-wide fallback.
use super::start_extensions::PreparedLaunch;
use super::*;
use app_runtime::TabletopLaunch;
use keyring::{Entry, Error as CredentialError};

const SERVICE: &str = "LanGame.ServerManager.TabletopSimulator";
const DEDICATED_MARKER: &str = "DEDICATED-SERVER-QUICK-START.txt";
const STORE_ERROR: &str = "Tabletop Simulator could not read the Windows credentials for this instance. Check the account running the host and its Credential Manager.";
const PROGRAM_ERROR: &str = "Tabletop Simulator requires a verified dedicated server installation. Validate the server files before starting.";

/// Check only the presence and identity of the entries before updating the
/// program. No password is retained through installation or admission delays.
pub(super) async fn check_presence(
    instance_id: &str,
    reservation: &RuntimeStartReservationLease,
) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("Tabletop Simulator requires a Windows host.".into());
    }
    let id = instance_id.to_owned();
    spawn_blocking_storage_context_task(reservation, move || entries(&id, lookup).map(|_| ()))
        .await
        .map_err(|_| STORE_ERROR)?
}

pub(super) async fn prepare(
    start: &RuntimeStart<'_>,
    launch: &PreparedLaunch,
) -> Result<TabletopLaunch, String> {
    let [process] = launch.plans.as_slice() else {
        return Err(PROGRAM_ERROR.into());
    };
    if launch.instance.summary.id != start.instance_id
        || launch.module.summary.id != TabletopLaunch::MODULE_ID
    {
        return Err(PROGRAM_ERROR.into());
    }
    let plan = process.launch_plan.clone();
    let instance = launch.instance.clone();
    let storage = start.storage.clone();
    spawn_blocking_storage_context_task(start.reservation, move || {
        let root = PathBuf::from(private_runtime_install_root(&instance)?);
        let descriptor = launch_descriptor(&storage, TabletopLaunch::MODULE_ID)?;
        TabletopLaunch::prepare(plan, &instance, &root, || {
            verify_install(&root, descriptor)?;
            // Recheck the exact addresses after any updates or scheduled wait.
            let [login, auth] = entries(&instance.summary.id, lookup)?;
            Ok([
                login.get_password().map_err(|_| STORE_ERROR)?,
                auth.get_password().map_err(|_| STORE_ERROR)?,
            ])
        })
    })
    .await
    .map_err(|_| STORE_ERROR)?
}

fn verify_install(root: &Path, mut descriptor: ModuleDescriptor) -> Result<(), String> {
    let install = descriptor.install.as_mut().ok_or(PROGRAM_ERROR)?;
    if descriptor.summary.id != TabletopLaunch::MODULE_ID
        || descriptor.summary.steam_app_id != Some(5868310)
        || install.source.is_some()
        || install.download_url_windows.is_some()
        || install.verification_path.as_deref() != Some(TabletopLaunch::EXECUTABLE)
        || descriptor
            .process
            .as_ref()
            .is_none_or(|process| process.executable != TabletopLaunch::EXECUTABLE)
        || [TabletopLaunch::EXECUTABLE, DEDICATED_MARKER]
            .iter()
            .any(|name| {
                !fs::symlink_metadata(root.join(name))
                    .is_ok_and(|file| file.is_file() && file.len() > 0)
            })
    {
        return Err(PROGRAM_ERROR.into());
    }
    // The ordinary client has the same image name. Narrow this *local* check
    // to the dedicated package's marker plus the declared process executable.
    install.verification_path = Some(DEDICATED_MARKER.into());
    if app_storage::program_launch_files_match_baseline(root, &descriptor, None)
        .map_err(|error| error.to_string())?
        != Some(true)
    {
        return Err(PROGRAM_ERROR.into());
    }
    Ok(())
}

fn entries<T>(
    instance_id: &str,
    mut find: impl FnMut(&str, &str, &str) -> Result<Option<T>, String>,
) -> Result<[T; 2], String> {
    if instance_id.is_empty()
        || !instance_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err("Invalid Tabletop Simulator credential identity.".into());
    }
    let service = format!("{SERVICE}.{instance_id}");
    // keyring 4.2 uses windows-native-keyring-store's default user.service
    // target. Also check the stored username before accepting a manually
    // provisioned Windows generic credential.
    let login = TabletopLaunch::LOGIN;
    let auth = TabletopLaunch::AUTH;
    let login_target = format!("{login}.{service}");
    let auth_target = format!("{auth}.{service}");
    let first = find(&service, login, &login_target)?;
    let second = find(&service, auth, &auth_target)?;
    match (first, second) {
        (Some(first), Some(second)) => Ok([first, second]),
        (first, second) => {
            let mut message = String::from(
                "Tabletop Simulator needs the following Windows credentials. Under the host account, open Credential Manager > Windows Credentials > Add a generic credential. Use the address and username shown and enter the corresponding token as the password.",
            );
            if first.is_none() {
                message.push_str(&format!(
                    "\n{login_target} — {login} (Steam GSLT for App 286160)"
                ));
            }
            if second.is_none() {
                message.push_str(&format!("\n{auth_target} — {auth} (server token from the regular game, tts.exe server token)"));
            }
            Err(serde_json::json!({
                "code": "tabletop_host_credentials_required",
                "message": message,
                "login_target": first.is_none().then_some(login_target),
                "auth_target": second.is_none().then_some(auth_target),
            })
            .to_string())
        }
    }
}

fn lookup(service: &str, username: &str, target: &str) -> Result<Option<Entry>, String> {
    let entry = Entry::new(service, username).map_err(|_| STORE_ERROR)?;
    let attributes = match entry.inner.get_attributes() {
        Ok(attributes) => attributes,
        Err(CredentialError::NoEntry) => return Ok(None),
        Err(_) => return Err(STORE_ERROR.into()),
    };
    if attributes
        .get("target_name")
        .is_none_or(|value| value != target)
        || attributes
            .get("username")
            .is_none_or(|value| value != username)
    {
        return Ok(None);
    }
    Ok(Some(entry))
}

#[cfg(test)]
#[path = "tabletop_server_credentials_tests.rs"]
mod tests;
