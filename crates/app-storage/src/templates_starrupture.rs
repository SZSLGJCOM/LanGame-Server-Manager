use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use serde_json::{Map, Value};

use super::{ModuleSupportMaterializationContext, TemplateRenderContext};
use crate::StorageError;
use crate::instance_file_patch::io::{guard_directories, is_link};
use crate::instance_settings_lock::InstanceSettingsLock;

fn invalid(field: &str, message: &str) -> StorageError {
    StorageError::InvalidModuleSetting {
        module_id: "starrupture".into(),
        field: field.into(),
        message: message.into(),
    }
}

fn save_settings<'a>(
    settings: &'a Map<String, Value>,
    defaults: Option<&'a Map<String, Value>>,
) -> Result<(&'a str, &'a str), StorageError> {
    let value = |key: &str| {
        settings
            .get(key)
            .or_else(|| defaults?.get(key))
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(key, "Expected a StarRupture save setting."))
    };
    let session = value("session_name")?;
    if !app_core::is_windows_save_name(session) || session.encode_utf16().count() > 20 {
        return Err(invalid(
            "session_name",
            "Invalid StarRupture session folder.",
        ));
    }
    Ok((session, value("save_game_name")?))
}

fn validate_filename(name: &str) -> Result<(), StorageError> {
    if !app_core::is_windows_save_name(name) || !name.to_ascii_lowercase().ends_with(".sav") {
        return Err(invalid("save_game_name", "Choose a single .sav filename."));
    }
    Ok(())
}

pub(super) fn render_settings(context: &TemplateRenderContext<'_>) -> Result<String, StorageError> {
    let (session, requested) = save_settings(context.settings, Some(context.schema_defaults))?;
    // An explicit filename can refer to a pending import. Always request a
    // load in that case, and require the actual pair before launching.
    let selected = if requested.is_empty() {
        select_save(&context.saves_dir.join(session), requested)?
    } else {
        validate_filename(requested)?;
        Some(requested.to_owned())
    };
    let load = selected.is_some();
    let filename = serde_json::to_string(selected.as_deref().unwrap_or("AutoSave0.sav"))?;
    Ok(format!(
        "\"StartNewGame\": \"{}\",\n  \"LoadSavedGame\": \"{load}\",\n  \"SaveGameName\": {filename}",
        !load
    ))
}

pub(super) async fn validate_before_start(
    context: &ModuleSupportMaterializationContext<'_>,
    settings_lock: &InstanceSettingsLock,
) -> Result<(), StorageError> {
    let (session, requested) = save_settings(context.settings, None)?;
    if requested.is_empty() {
        // Automatic selection was resolved against this session during rendering.
        return Ok(());
    }
    let directory = context.saves_dir.join(session);
    let name = requested.to_owned();
    settings_lock
        .spawn_blocking(move || select_save(&directory, &name).map(|_| ()))
        .await
        .map_err(|error| StorageError::BlockingTaskFailed {
            operation: "checking the selected StarRupture save",
            message: error.to_string(),
        })??;
    Ok(())
}

#[derive(Default)]
struct Checkpoint {
    save: Option<(String, SystemTime)>,
    metadata: bool,
}

/// None permits creation in an empty session. Never fall back to a new world
/// when the operator asked for an existing save or any session data is present.
pub(crate) fn select_save(
    session_dir: &Path,
    requested_name: &str,
) -> Result<Option<String>, StorageError> {
    let problem = |message| invalid("save_game_name", message);
    let requested = !requested_name.is_empty();
    if requested {
        validate_filename(requested_name)?;
    }
    let missing = || problem("The selected session has no matching nonempty .sav and .met pair.");
    let read_error = |source| StorageError::ReadDirectory {
        path: session_dir.to_owned(),
        source,
    };
    // New instances can be materialized before the game or its Saved tree
    // exists. Reject dangling links instead of interpreting them as absence.
    let mut ancestor = session_dir;
    loop {
        match fs::symlink_metadata(ancestor) {
            Ok(_) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                ancestor = ancestor.parent().ok_or_else(|| read_error(error))?;
            }
            Err(error) => return Err(read_error(error)),
        }
    }
    let _guards = guard_directories(ancestor)?;
    if ancestor != session_dir {
        return if requested { Err(missing()) } else { Ok(None) };
    }
    let mut checkpoints = BTreeMap::<String, Checkpoint>::new();
    let mut empty = true;
    for (index, entry) in fs::read_dir(session_dir).map_err(read_error)?.enumerate() {
        if index >= 4096 {
            return Err(problem("The session contains more than 4096 entries."));
        }
        empty = false;
        let path = entry.map_err(read_error)?.path();
        let metadata = fs::symlink_metadata(&path).map_err(read_error)?;
        if is_link(&metadata) {
            return Err(problem(
                "StarRupture sessions cannot contain links or reparse points.",
            ));
        }
        if !metadata.is_file() || metadata.len() == 0 {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some((stem, extension)) = name.rsplit_once('.') else {
            continue;
        };
        if !app_core::is_windows_save_name(stem) {
            continue;
        }
        if extension.eq_ignore_ascii_case("met") {
            checkpoints
                .entry(stem.to_ascii_lowercase())
                .or_default()
                .metadata = true;
        } else if extension.eq_ignore_ascii_case("sav") {
            let checkpoint = checkpoints.entry(stem.to_ascii_lowercase()).or_default();
            if checkpoint.save.is_some() {
                return Err(problem("Multiple saves have the same Windows filename."));
            }
            checkpoint.save = Some((name.into(), metadata.modified().map_err(read_error)?));
        }
    }
    if empty && !requested {
        return Ok(None);
    }
    let mut candidates = checkpoints
        .into_values()
        .filter(|pair| pair.metadata)
        .filter_map(|pair| pair.save)
        .filter(|(name, _)| !requested || name.eq_ignore_ascii_case(requested_name))
        .collect::<Vec<_>>();
    candidates.sort_unstable_by_key(|(_, modified)| *modified);
    let (name, modified) = candidates.pop().ok_or_else(missing)?;
    if candidates
        .last()
        .is_some_and(|(_, other)| *other == modified)
    {
        return Err(problem(
            "The newest saves have identical modification times. Select a .sav filename.",
        ));
    }
    Ok(Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    struct Session(PathBuf);

    impl Session {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("lgsm-sr-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }

        fn write_pair(&self, name: &str, seconds: u64) {
            fs::write(self.0.join(format!("{name}.met")), b"metadata").unwrap();
            let path = self.0.join(format!("{name}.sav"));
            fs::write(&path, b"checkpoint").unwrap();
            fs::OpenOptions::new()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn only_unpinned_empty_or_missing_sessions_can_start_a_new_world() {
        let session = Session::new();
        let nested = session.0.join("Saved/SaveGames/MyWorld");
        for location in [&nested, &session.0] {
            assert_eq!(select_save(location, "").unwrap(), None);
            assert!(select_save(location, "Missing.sav").is_err());
        }
        assert!(!nested.exists());
        fs::write(session.0.join("unexpected.txt"), b"preserve").unwrap();
        assert!(select_save(&session.0, "").is_err());
        fs::write(session.0.join("AutoSave0.sav"), b"partial").unwrap();
        assert!(select_save(&session.0, "").is_err());
        fs::write(session.0.join("AutoSave0.met"), b"").unwrap();
        assert!(select_save(&session.0, "AutoSave0.sav").is_err());
    }

    #[test]
    fn selecting_a_complete_checkpoint_rejects_ties_and_missing_pins() {
        let session = Session::new();
        session.write_pair("旧存档", 1_700_000_000);
        session.write_pair("AutoSave1", 1_700_000_100);
        fs::write(session.0.join("Orphan.sav"), b"incomplete").unwrap();
        let chosen = |name| select_save(&session.0, name).unwrap().unwrap();
        assert_eq!(chosen(""), "AutoSave1.sav");
        assert_eq!(chosen("旧存档.sav"), "旧存档.sav");
        for invalid in [
            "Missing.sav",
            "Orphan.sav",
            "../AutoSave1.sav",
            "CON.sav",
            "AutoSave1.met",
        ] {
            assert!(select_save(&session.0, invalid).is_err(), "{invalid}");
        }
        session.write_pair("Manual", 1_700_000_100);
        assert!(select_save(&session.0, "").is_err());
        assert_eq!(chosen("manual.sav"), "Manual.sav");
    }

    #[test]
    fn rejects_linked_sessions_and_linked_ancestors_of_new_worlds() {
        let session = Session::new();
        let target = Session::new();
        target.write_pair("Outside", 1_700_000_000);
        let link = session.0.join("redirected");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target.0, &link).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let fixture = std::process::Command::new("cmd")
                .creation_flags(0x08000000)
                .args(["/d", "/c", "mklink", "/J"])
                .arg(link.to_string_lossy().replace('/', "\\"))
                .arg(target.0.to_string_lossy().replace('/', "\\"))
                .output()
                .unwrap();
            assert!(fixture.status.success(), "{fixture:?}");
        }
        for path in [&session.0, &link, &link.join("New")] {
            assert!(select_save(path, "").is_err());
        }
        #[cfg(windows)]
        fs::remove_dir(link).unwrap();
        #[cfg(unix)]
        fs::remove_file(link).unwrap();
    }
}
