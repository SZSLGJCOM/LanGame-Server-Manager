//! Opt-in player management through the connector's authenticated local API.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

use app_core::{
    InstanceDetails, ModulePlayerListSource, ProcessLaunchPlan, RuntimeLivePlayerEntry,
    RuntimeLivePlayerIdentifier, RuntimeLivePlayerSnapshot, RuntimeLivePlayerStatus,
    RuntimePlayerIdentityKind,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Context, Receipt, io, response, transport};
use crate::enshrouded_extension::takaro_package;
use crate::live_players::cache::CachedLivePlayerSnapshot;

#[path = "enshrouded_takaro_http.rs"]
mod http;

const SETTING: &str = "takaro_local_management";
const PORT: u16 = 18890;
pub(crate) const UNSUPPORTED_BUILD: &str =
    "The selected Takaro connector requires Enshrouded build 27235125.";

pub(crate) fn selected(details: &InstanceDetails) -> Result<bool, String> {
    let settings: Value = serde_json::from_str(&details.settings_json)
        .map_err(|_| "Invalid Enshrouded instance settings.")?;
    settings.get(SETTING).map_or(Ok(false), |value| {
        value
            .as_bool()
            .ok_or_else(|| "The local Takaro option must be a boolean.".into())
    })
}

fn verify_installed(root: &Path, exe: &str) -> Result<&'static str, String> {
    if exe != takaro_package::GAME_SHA256 {
        return Err(UNSUPPORTED_BUILD.into());
    }
    let dll = io::read_regular(&root.join("dbghelp.dll"), takaro_package::MAX_DLL_SIZE)
        .map_err(|_| "The local Takaro connector could not be read from this instance.")?;
    takaro_package::reviewed_version(&dll).ok_or_else(|| {
        "The installed Takaro DLL does not match a verified 1321983 preview. The existing file was preserved.".into()
    })
}

fn bearer(config: &Value) -> Result<&str, String> {
    config
        .get("token")
        .and_then(Value::as_str)
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 512
                && v.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/' | b'=')
                })
        })
        .ok_or_else(|| {
            "The local Takaro API requires a valid Bearer token in takaro/plugin.json.".into()
        })
}

pub(crate) fn prepare(root: &Path, exe: &str) -> Result<(), String> {
    verify_installed(root, exe)?;
    let dir = root.join("takaro");
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err("Cannot create the Takaro settings directory.".into()),
    }
    let _directory = io::pin_directory(&dir)?;
    let path = dir.join("plugin.json");
    let mut config: Value = match fs::symlink_metadata(&path) {
        Ok(_) => serde_json::from_slice(&io::read_regular(&path, 64 * 1024)?)
            .map_err(|_| "Invalid Takaro plugin.json. The file was preserved.")?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(_) => return Err("Cannot inspect Takaro plugin.json.".into()),
    };
    if !config.is_object() {
        return Err("Takaro plugin.json must be a JSON object.".into());
    }
    if config.get("token").is_none() || config["token"].as_str() == Some("") {
        config["token"] = json!(uuid::Uuid::new_v4().simple().to_string());
        io::publish(
            &path,
            &serde_json::to_vec_pretty(&config).map_err(|_| "Invalid Takaro settings.")?,
        )?;
    }
    bearer(&config).map(|_| ())
}

pub(crate) fn check_port() -> Result<(), String> {
    if !app_platform_win::WindowsPlatform::loopback_tcp_listener_owners(PORT)?.is_empty() {
        return Err(format!(
            "Another process already owns Takaro's fixed loopback port {PORT}."
        ));
    }
    Ok(())
}

pub(crate) fn configure_launch(
    details: &InstanceDetails,
    plans: &mut [ProcessLaunchPlan],
) -> Result<(), String> {
    if !selected(details)? {
        return Ok(());
    }
    let [plan] = plans else {
        return Err("Local Takaro management requires one dedicated server process.".into());
    };
    // A native launch after an optional connector failure needs no overrides.
    let file = Path::new(&plan.launch_plan.executable_path)
        .parent()
        .ok_or("Cannot locate the Enshrouded server directory.")?
        .join("dbghelp.dll");
    if !file
        .try_exists()
        .map_err(|_| "Cannot inspect the Enshrouded connector.")?
    {
        return Ok(());
    }
    let env = &mut plan.launch_plan.environment;
    // Windows environment names are case-insensitive. A pre-existing global token must not
    // replace the one in this instance's configuration.
    for (key, value) in [
        ("TAKARO_NATIVE_DISABLE", "1"),
        ("TAKARO_LEGACY_HTTP", "1"),
        ("TAKARO_PLUGIN_TOKEN", ""),
    ] {
        env.retain(|name, _| !name.eq_ignore_ascii_case(key));
        env.insert(key.to_string(), value.to_string());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Player {
    game_id: String,
    steam_id: String,
    online: bool,
    name: String,
    connected_at: String,
    peer_id: String,
    group: String,
    permissions: Vec<String>,
}

fn steam_id(text: &str) -> Result<u64, String> {
    response::decimal(text).and_then(|id| {
        (76_561_197_960_265_729..=76_561_202_255_233_023)
            .contains(&id)
            .then_some(id)
            .ok_or_else(|| "Invalid Steam player identity.".into())
    })
}

impl Player {
    fn session(&self) -> String {
        io::digest(format!("{}|{}|{}", self.steam_id, self.peer_id, self.connected_at).as_bytes())
    }
    fn protected(&self) -> bool {
        self.group.is_empty()
            || self.group.eq_ignore_ascii_case("unknown")
            || self
                .permissions
                .iter()
                .any(|p| p.eq_ignore_ascii_case("CanKickBan"))
    }
}

fn players(value: Value) -> Result<Vec<Player>, String> {
    let rows: Vec<Player> =
        serde_json::from_value(value).map_err(|_| "Invalid Takaro player list.")?;
    let mut ids = HashSet::new();
    if rows.len() > 16
        || rows.iter().any(|p| {
            !p.online
                || p.steam_id != p.game_id
                || steam_id(&p.steam_id).is_err()
                || !ids.insert(&p.steam_id)
                || p.name.is_empty()
                || p.name.len() > 256
                || p.name.chars().any(char::is_control)
                || p.peer_id.is_empty()
                || p.connected_at.is_empty()
        })
    {
        return Err(
            "The local connector returned an incomplete or ambiguous player identity.".into(),
        );
    }
    Ok(rows)
}

fn capable(health: &Value, key: &str) -> bool {
    health["capabilities"][key].as_str() == Some("ok")
}

pub(super) async fn collect(
    context: &Context,
    instance: &str,
    request: &str,
    observed: u64,
) -> Result<CachedLivePlayerSnapshot, String> {
    let api = http::LocalApi::open(context).await?;
    let health = api.health(context).await?;
    let rows = players(api.call(context, "/players", None).await?)?;
    let tick = transport::tick()?;
    let mut bindings = HashMap::new();
    let mut entries = Vec::new();
    for row in rows {
        let key = format!("takaro:{}", row.steam_id);
        let target = format!(
            "tk:{}:{}:{tick}:{}:{}",
            context.pid,
            context.identity.creation_time,
            row.steam_id,
            row.session()
        );
        let mut actions = Vec::new();
        if !row.protected() {
            for (id, capability) in [("kick_player", "kick"), ("ban_player", "ban")] {
                if capable(&health, capability)
                    && (capability == "kick" || capable(&health, "listBans"))
                {
                    actions.push(id.to_string());
                    bindings.insert((key.clone(), id.to_string()), target.clone());
                }
            }
        }
        entries.push(RuntimeLivePlayerEntry {
            player_key: key,
            display_name: row.name,
            identifiers: vec![RuntimeLivePlayerIdentifier {
                kind: RuntimePlayerIdentityKind::SteamId,
                value: row.steam_id,
                stable: true,
            }],
            available_action_ids: actions,
            ping_ms: None,
            session_started_at_unix_ms: None,
            role: Some(row.group),
            attributes: Vec::new(),
        });
    }
    Ok(CachedLivePlayerSnapshot {
        public_snapshot: RuntimeLivePlayerSnapshot {
            snapshot_id: request.into(),
            instance_id: instance.into(),
            status: RuntimeLivePlayerStatus::Ready,
            source: Some(ModulePlayerListSource::HttpApi),
            observed_at_unix_ms: Some(observed),
            expires_at_unix_ms: Some(observed.saturating_add(15_000)),
            complete: true,
            truncated: false,
            stale: false,
            current_players: Some(entries.len()),
            max_players: None,
            entries,
            issue: None,
        },
        private_action_bindings: bindings,
        collected_at: observed,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ban {
    account_id: String,
    steam_id: String,
    game_id: String,
}

fn bans(value: Value) -> Result<Vec<Ban>, String> {
    let rows: Vec<Ban> = serde_json::from_value(value).map_err(|_| "Invalid Takaro ban list.")?;
    let mut known = HashSet::new();
    if rows.iter().any(|r| {
        r.game_id != r.steam_id
            || response::decimal(&r.account_id).is_err()
            || r.account_id == "0"
            || !known.insert(&r.account_id)
    }) {
        return Err("The connector returned an ambiguous ban roster.".into());
    }
    Ok(rows)
}

fn selected_session<'a>(
    context: &Context,
    binding: &'a str,
    rows: &[Player],
    now: u64,
) -> Result<&'a str, String> {
    let fields: Vec<_> = binding.split(':').collect();
    let ["tk", pid, creation, observed, id, session] = fields.as_slice() else {
        return Err("Use a current Takaro player selection.".into());
    };
    let tick = response::decimal(observed)?;
    if response::decimal(pid)? != u64::from(context.pid)
        || response::decimal(creation)? != context.identity.creation_time
        || tick > now
        || now - tick > 15_000
        || !rows
            .iter()
            .any(|p| p.steam_id == *id && !p.protected() && p.session() == *session)
    {
        return Err("The selected player is offline, protected or changed. Refresh players before moderation.".into());
    }
    Ok(*id)
}

pub(super) async fn execute(
    context: &Context,
    action: &str,
    binding: &str,
) -> Result<Receipt, String> {
    let api = http::LocalApi::open(context).await?;
    dispatch(&api, context, action, binding).await
}

async fn dispatch(
    api: &http::LocalApi,
    context: &Context,
    action: &str,
    binding: &str,
) -> Result<Receipt, String> {
    let path = match action {
        "kick" => "/kick",
        "ban" => "/ban",
        "unban" => "/unban",
        _ => return Err("Unsupported local moderation action.".into()),
    };
    let health = api.health(context).await?;
    if !capable(&health, action) || (action != "kick" && !capable(&health, "listBans")) {
        return Err("The connector has not enabled this moderation capability.".into());
    }
    let (id, original_account) = if action == "unban" {
        let account = response::decimal(binding)?;
        let rows = bans(api.call(context, "/bans", None).await?)?;
        let ban = rows
            .iter()
            .find(|row| row.account_id == binding)
            .ok_or("The selected native account is absent from the current ban roster.")?;
        if ban.steam_id == ban.account_id || steam_id(&ban.steam_id).is_err() {
            return Err(
                "The connector has no verified Steam identity for this native account.".into(),
            );
        }
        (ban.steam_id.clone(), account)
    } else {
        let rows = players(api.call(context, "/players", None).await?)?;
        (
            selected_session(context, binding, &rows, transport::tick()?)?.to_owned(),
            0,
        )
    };
    let body = api.call(context, path, Some(json!({"gameId": id}))).await?;
    if body["success"] != true || body["adminProtectionBypassed"] == true {
        return Err("The connector did not confirm a normal moderation action. Inspect the live roster before retrying.".into());
    }
    // One mutation only. A missing confirmation never triggers another POST.
    for attempt in 0..8 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        if action == "unban" {
            let roster = bans(api.call(context, "/bans", None).await?)?;
            if !roster.iter().any(|row| row.account_id == binding)
                && !transport::native_banned(&context.root, original_account)?
            {
                return Ok(Receipt {
                    account_id: original_account,
                    banned: Some(false),
                });
            }
        } else if !players(api.call(context, "/players", None).await?)?
            .iter()
            .any(|p| p.steam_id == id)
        {
            if action == "kick" {
                return Ok(Receipt {
                    account_id: 0,
                    banned: None,
                });
            }
            let roster = bans(api.call(context, "/bans", None).await?)?;
            let matching: Vec<_> = roster
                .iter()
                .filter(|r| r.steam_id == id && r.account_id != id)
                .collect();
            if let [ban] = matching.as_slice() {
                let account = response::decimal(&ban.account_id)?;
                if transport::native_banned(&context.root, account)? {
                    return Ok(Receipt {
                        account_id: account,
                        banned: Some(true),
                    });
                }
            }
        }
    }
    Err("The connector accepted the request. Its outcome is unknown because the required effects could not be confirmed. Refresh the roster before retrying.".into())
}

#[cfg(test)]
#[path = "enshrouded_takaro_tests.rs"]
mod tests;

#[cfg(all(test, windows))]
#[path = "enshrouded_takaro_protocol_tests.rs"]
mod protocol_tests;
