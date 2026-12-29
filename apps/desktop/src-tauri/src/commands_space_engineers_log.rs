//! Space Engineers can allocate its own console on a GUI host. Its per-run
//! profile log still records the final session transition in both console modes.
use app_core::InstanceDetails;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::commands_managed_save_control::io::reparse;

pub(super) fn profile(instance: &InstanceDetails) -> Result<PathBuf, String> {
    if instance.summary.module_id != "spaceengineers" {
        return Err("The dedicated profile log requires a Space Engineers instance.".into());
    }
    Ok(super::commands_program_storage::instance_root(instance)?.join("data"))
}

#[derive(Clone)]
pub(super) struct Baseline {
    directory: PathBuf,
    previous: BTreeSet<PathBuf>,
}

impl Baseline {
    pub(super) fn capture(directory: &Path) -> Result<Self, String> {
        Ok(Self {
            directory: directory.to_owned(),
            previous: names(directory)?,
        })
    }

    pub(super) fn created_log(&self) -> Result<Option<PathBuf>, String> {
        let current = names(&self.directory)?;
        let mut fresh = current.difference(&self.previous);
        let Some(path) = fresh.next() else {
            return Ok(None);
        };
        if fresh.next().is_some() {
            return Err("More than one Space Engineers log appeared during startup.".into());
        }
        // Windows directory enumeration can report zero bytes throughout a
        // live session. The startup cursor reads the length from the open file.
        let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !meta.is_file() || reparse(&meta) {
            return Err("Space Engineers startup requires an ordinary log file.".into());
        }
        Ok(Some(path.clone()))
    }
}

fn names(directory: &Path) -> Result<BTreeSet<PathBuf>, String> {
    if !directory.is_absolute()
        || !fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir() && !reparse(&m))
    {
        return Err("The Space Engineers instance profile is missing or redirected.".into());
    }
    let mut names = BTreeSet::new();
    for (index, entry) in fs::read_dir(directory)
        .map_err(|e| e.to_string())?
        .enumerate()
    {
        if index >= 8192 {
            return Err(
                "Space Engineers profile has too many entries to identify a new log.".into(),
            );
        }
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_str().is_some_and(is_log) {
            names.insert(entry.path());
        }
    }
    Ok(names)
}

fn is_log(name: &str) -> bool {
    name.strip_prefix("SpaceEngineersDedicated_")
        .and_then(|name| name.strip_suffix(".log"))
        .and_then(|stamp| stamp.split_once('_'))
        .is_some_and(|(date, time)| {
            // The server writes HHmmss followed by unpadded milliseconds.
            date.len() == 8
                && (7..=9).contains(&time.len())
                && date.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_new_native_log_can_supply_the_current_start() {
        let root = crate::commands::tests::temp_test_dir("se-log");
        let stale = root.join("SpaceEngineersDedicated_20261229_10501326.log");
        fs::write(&stale, "Game ready...").unwrap();
        let baseline = Baseline::capture(&root).unwrap();
        fs::write(stale, "Game ready...\nGame ready...").unwrap();
        fs::write(
            root.join("SpaceEngineersDedicated_20261229_123456x.log"),
            "foreign",
        )
        .unwrap();
        assert_eq!(baseline.created_log().unwrap(), None);
        let first = root.join("SpaceEngineersDedicated_20261229_1050135.log");
        fs::write(&first, "").unwrap();
        assert_eq!(baseline.created_log().unwrap(), Some(first));
        fs::write(
            root.join("SpaceEngineersDedicated_20261229_105014100.log"),
            "",
        )
        .unwrap();
        assert!(baseline.created_log().is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
