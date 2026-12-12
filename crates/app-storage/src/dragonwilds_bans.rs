//! Read the native KnownPlayerList and edit a selected ban in a stopped private world.

use std::collections::HashSet;
#[cfg(test)]
use std::fs::{self, OpenOptions};
use std::ops::Range;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use app_core::{DragonwildsBanEntry, DragonwildsBanRoster};

use crate::StorageError;
use crate::native_bans_io::{decode as decode_native, read_optional_native_file};

const FILE: &str = "RSDragonwilds/Saved/Config/WindowsServer/DedicatedServer.ini";
const SECTION: &str = "[/Script/Dominion.DedicatedServerSettings]";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 4096;

/// The caller resolves and authorizes the instance's actual runtime root. This
/// works before or after a restart and never loads or modifies the game runtime.
pub fn read_dragonwilds_ban_roster(
    runtime_root: &Path,
    instance_id: &str,
) -> Result<DragonwildsBanRoster, StorageError> {
    let path = runtime_root.join(FILE);
    if instance_id.trim().is_empty() {
        return Err(invalid(&path, "An instance identity is required."));
    }
    let content = read_optional_native_file(&path, "runescapedragonwilds", MAX_BYTES)?
        .ok_or_else(|| invalid(&path, "The native configuration is missing."))?;
    let entries = parse(
        &decode_native(&content, "runescapedragonwilds", &path)?,
        &path,
    )?;
    let observed_at_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid(&path, "The observation clock is unavailable."))?
        .as_millis()
        .try_into()
        .map_err(|_| {
            invalid(
                &path,
                "The observation timestamp is outside its supported range.",
            )
        })?;
    Ok(DragonwildsBanRoster {
        instance_id: instance_id.to_owned(),
        observed_at_unix_ms,
        entries,
    })
}

fn invalid(path: &Path, message: impl Into<String>) -> StorageError {
    StorageError::ModuleSupportMaterialization {
        module_id: "runescapedragonwilds".into(),
        path: path.to_path_buf(),
        message: message.into(),
    }
}

fn parse(content: &str, path: &Path) -> Result<Vec<DragonwildsBanEntry>, StorageError> {
    let mut entries: Vec<_> = records(content, path)?
        .into_iter()
        .filter(|row| row.banned)
        .map(|row| DragonwildsBanEntry {
            account_id: row.account.to_owned(),
            display_name: display_name(row.middle),
        })
        .collect();
    entries.sort_unstable_by(|left, right| left.account_id.cmp(&right.account_id));
    Ok(entries)
}

struct Record<'a> {
    account: &'a str,
    middle: &'a str,
    banned: bool,
    flag: Range<usize>,
}

fn records<'a>(content: &'a str, path: &Path) -> Result<Vec<Record<'a>>, StorageError> {
    let mut sections = 0;
    let mut in_section = false;
    let mut accounts = HashSet::new();
    let mut entries = Vec::new();
    let mut offset = 0;
    for raw in content.split_inclusive('\n') {
        let end = offset + raw.trim_end().len();
        offset += raw.len();
        let line = raw.trim();
        if line.starts_with('[') {
            in_section = line == SECTION;
            sections += usize::from(in_section);
            continue;
        }
        if !in_section || line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        let key = key.trim();
        if !matches!(
            key,
            "KnownPlayerList" | "+KnownPlayerList" | "-KnownPlayerList" | "!KnownPlayerList"
        ) {
            continue;
        }
        if key != "KnownPlayerList" || accounts.len() >= MAX_ROWS {
            return Err(invalid(
                path,
                "The native KnownPlayerList has unsupported array syntax or exceeds 4096 records.",
            ));
        }
        let (account, body) = value
            .trim()
            .strip_prefix("(UserId=")
            .and_then(|value| value.split_once(','))
            .ok_or_else(|| invalid(path, "A native KnownPlayerList record is malformed."))?;
        if account.len() != 32
            || !account
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || !accounts.insert(account)
        {
            return Err(invalid(
                path,
                "Native KnownPlayerList accounts must be unique 32-digit lowercase hexadecimal identities.",
            ));
        }
        let (middle, banned) = if let Some(middle) = body.strip_suffix(",bIsBanned=True)") {
            (middle, true)
        } else if let Some(middle) = body.strip_suffix(",bIsBanned=False)") {
            (middle, false)
        } else {
            return Err(invalid(
                path,
                "A native KnownPlayerList record lacks its final boolean ban flag.",
            ));
        };
        let flag_end = end - 1; // The checked native flag ends immediately before ')'.
        let flag_length = if banned { "True".len() } else { "False".len() };
        entries.push(Record {
            account,
            middle,
            banned,
            flag: flag_end - flag_length..flag_end,
        });
    }
    if sections != 1 {
        return Err(invalid(
            path,
            "Exactly one native DedicatedServerSettings section is required.",
        ));
    }
    Ok(entries)
}

/// The caller owns the instance lifecycle and verifies the actual program is stopped.
pub fn remove_dragonwilds_saved_ban(
    paths: &crate::StoragePaths,
    instance_id: &str,
    instance_root: &Path,
    account_id: &str,
) -> Result<std::path::PathBuf, StorageError> {
    set_dragonwilds_saved_ban(paths, instance_id, instance_root, account_id, false)
}

/// Change only the existing game's record for this EOS account. New records
/// would invent player metadata and privileges that belong to the game.
pub fn set_dragonwilds_saved_ban(
    paths: &crate::StoragePaths,
    instance_id: &str,
    instance_root: &Path,
    account_id: &str,
    banned: bool,
) -> Result<std::path::PathBuf, StorageError> {
    let _lease =
        crate::instance_settings_lock::acquire_instance_settings_mutation_lock(paths, instance_id)?;
    if instance_root.parent() != Some(paths.instances_root.as_path()) {
        return Err(invalid(
            instance_root,
            "The selected instance is outside managed storage.",
        ));
    }
    let (mode, runtime) = crate::program_runtime::resolve_instance_program(instance_root)?;
    if mode != crate::InstanceProgramMode::Independent {
        return Err(invalid(
            instance_root,
            "Editing Dragonwilds saved bans requires a private instance program.",
        ));
    }
    let path = runtime.join(FILE);
    let _guards = crate::instance_file_patch::io::guard_directories(path.parent().unwrap())?;
    let read = || {
        read_optional_native_file(&path, "runescapedragonwilds", MAX_BYTES)?
            .ok_or_else(|| invalid(&path, "The native configuration is missing."))
    };
    let original = read()?;
    let mut content = decode_native(&original, "runescapedragonwilds", &path)?;
    let target = records(&content, &path)?
        .into_iter()
        .find(|row| row.account == account_id)
        .ok_or_else(|| {
            invalid(
                &path,
                "The game has no saved player record for this EOS account.",
            )
        })?;
    if target.banned == banned {
        return Err(invalid(
            &path,
            if banned {
                "The selected account is already banned. Refresh the native roster."
            } else {
                "The selected account is no longer banned. Refresh the native roster."
            },
        ));
    }
    content.replace_range(target.flag, if banned { "True" } else { "False" });
    let replacement = if original.starts_with(&[0xff, 0xfe]) {
        [0xff, 0xfe]
            .into_iter()
            .chain(content.encode_utf16().flat_map(u16::to_le_bytes))
            .collect()
    } else {
        let mut bytes = Vec::new();
        if original.starts_with(&[0xef, 0xbb, 0xbf]) {
            bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
        }
        bytes.extend_from_slice(content.as_bytes());
        bytes
    };
    let backup = crate::native_bans_io::retain_original(
        instance_root,
        "runescapedragonwilds",
        "ini",
        &original,
    )?;
    let changed = crate::compare_and_swap_file_atomically(&path, &original, &replacement).map_err(
        |error| {
            invalid(
                &path,
                format!(
                    "Cannot update the saved ban: {error}. Original retained at {}.",
                    backup.display()
                ),
            )
        },
    )?;
    if !changed {
        return Err(invalid(
            &path,
            "The native configuration changed while editing the ban. Refresh before retrying.",
        ));
    }
    if read()? != replacement {
        return Err(invalid(
            &path,
            format!(
                "Saved ban readback differs. Original retained at {}.",
                backup.display()
            ),
        ));
    }
    Ok(backup)
}

fn display_name(middle: &str) -> Option<String> {
    // Only the observed native shape is eligible for a name. Future fields,
    // assignments embedded in names, and credentials must never become labels.
    let (name, privileges) = middle
        .strip_prefix("UserName=")?
        .rsplit_once(",Privileges=(PrivilegeMask=")?;
    let mask = privileges.strip_suffix(')')?;
    if mask.is_empty() || !mask.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let name = if name.starts_with('"') {
        name.strip_prefix('"')?.strip_suffix('"')?
    } else {
        name
    };
    let lowercase = middle.to_ascii_lowercase();
    if name.trim().is_empty()
        || name.chars().count() > 256
        || name.contains(['=', '"', '\\'])
        || name.chars().any(char::is_control)
        || ["password", "credential", "secret", "token"]
            .iter()
            .any(|field| lowercase.contains(field))
    {
        return None;
    }
    Some(name.to_owned())
}

#[cfg(test)]
#[path = "dragonwilds_bans_tests.rs"]
mod tests;
