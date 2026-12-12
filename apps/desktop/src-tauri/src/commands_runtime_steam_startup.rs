use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use app_core::{StartupFileChange, StartupFileStamp};
use app_modules::ModuleDescriptor;
use app_steamcmd::{SteamStartupVersion, steam_depot};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

/// Program files verified against mounted depots or observed after a successful Steam update.
/// Copy, archive and offline recovery require their own official package evidence.
#[derive(Deserialize, Serialize)]
struct Observation {
    revision: u64,
    version: SteamStartupVersion,
    files: BTreeMap<String, ObservedFile>,
}

#[derive(Deserialize, Serialize)]
struct ObservedFile {
    stamp: StartupFileStamp,
    sha1: String,
}

fn cancelled(signal: &AtomicBool) -> io::Result<()> {
    if signal.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Steam program check cancelled",
        ));
    }
    Ok(())
}

fn receipt_bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match steam_depot::bounded(path, 64 * 1024 * 1024) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn publish(path: &Path, original: Option<&[u8]>, observation: &Observation) -> io::Result<()> {
    let bytes = serde_json::to_vec(observation)?;
    match original {
        None => app_storage::create_file_atomically(path, &bytes),
        Some(old) if app_storage::compare_and_swap_file_atomically(path, old, &bytes)? => Ok(()),
        Some(_) => Err(io::Error::other(
            "Steam startup observation changed while recording",
        )),
    }
}

fn observe(path: &Path, signal: &AtomicBool) -> io::Result<ObservedFile> {
    let mut file = steam_depot::open_read(path)?;
    let stamp = StartupFileStamp::from_metadata(&file.metadata()?)?;
    let mut sha1 = Sha1::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut size = 0;
    loop {
        cancelled(signal)?;
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size += count as u64;
        sha1.update(&buffer[..count]);
    }
    if size != stamp.size
        || StartupFileStamp::from_metadata(&file.metadata()?)? != stamp
        || StartupFileStamp::from_metadata(&steam_depot::plain_entry_metadata(path, false)?)?
            != stamp
    {
        return Err(io::Error::other(
            "Steam program file changed during verification",
        ));
    }
    Ok(ObservedFile {
        stamp,
        sha1: sha1
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    })
}

fn payload_path(path: &str, include: &impl Fn(&str) -> bool) -> bool {
    let first = path.split('/').next().unwrap_or("");
    !first.eq_ignore_ascii_case("steamapps")
        && !first.eq_ignore_ascii_case(".langame")
        && include(path)
}

// When Steam no longer has the depot manifests, a successful native update
// still supplies a generation for the installed program. Prune module-owned
// user directories before reading their contents. Logs are runtime output.
fn installed_paths(
    root: &Path,
    include: &impl Fn(&str) -> bool,
    signal: &AtomicBool,
) -> io::Result<BTreeSet<String>> {
    let mut files = BTreeSet::new();
    let mut pending = vec![PathBuf::new()];
    let mut count = 0usize;
    while let Some(directory) = pending.pop() {
        cancelled(signal)?;
        steam_depot::plain_entry_metadata(&root.join(&directory), true)?;
        for entry in fs::read_dir(root.join(&directory))? {
            cancelled(signal)?;
            let entry = entry?;
            let path = directory.join(entry.file_name());
            let name = path
                .to_str()
                .ok_or_else(|| steam_depot::invalid("non-UTF8 Steam program path"))?
                .replace('\\', "/");
            if !payload_path(&name, include)
                || name
                    .split('/')
                    .any(|part| part.eq_ignore_ascii_case("logs"))
                || name.to_ascii_lowercase().ends_with(".log")
            {
                continue;
            }
            let name = steam_depot::relative(&name)?;
            count += 1;
            if count > steam_depot::MAX_FILES {
                return Err(steam_depot::invalid(
                    "too many installed Steam program entries",
                ));
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                files.insert(name);
            } else {
                return Err(steam_depot::invalid(
                    "unexpected installed Steam program entry",
                ));
            }
        }
    }
    Ok(files)
}

fn required_files(descriptor: &ModuleDescriptor) -> impl Iterator<Item = String> + '_ {
    descriptor
        .install
        .iter()
        .filter_map(|install| install.verification_path.as_deref())
        .chain(
            descriptor
                .process
                .iter()
                .map(|process| process.executable.as_str()),
        )
        .filter(|name| !name.contains("{{"))
        .map(|name| name.replace('\\', "/"))
}

pub(super) fn matches(
    servers: &Path,
    root: &Path,
    descriptor: &ModuleDescriptor,
    version: &SteamStartupVersion,
    signal: &AtomicBool,
) -> Result<bool, String> {
    let (revision, path) =
        app_steamcmd::program_startup_receipt_location(servers, &descriptor.summary.id, root)
            .map_err(|e| e.to_string())?;
    let Some(original) = receipt_bytes(&path).map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let Ok(mut observation) = serde_json::from_slice::<Observation>(&original) else {
        return Ok(false);
    };
    if observation.revision != revision
        || &observation.version != version
        || observation.files.is_empty()
        || observation.files.len() > steam_depot::MAX_FILES
        || required_files(descriptor).any(|s| !observation.files.contains_key(&s))
    {
        return Ok(false);
    }
    let include =
        app_storage::program_package_path_filter(descriptor).map_err(|e| e.to_string())?;
    let result = (|| -> io::Result<bool> {
        steam_depot::check_plain(root, true)?;
        let mut parents = BTreeSet::new();
        let mut changed = false;
        for (name, observed) in &mut observation.files {
            cancelled(signal)?;
            if steam_depot::relative(name)? != *name || !payload_path(name, &include) {
                return Ok(false);
            }
            let file = root.join(name);
            let parent = file.parent().unwrap_or(root);
            if parents.insert(parent.to_owned()) {
                steam_depot::check_plain(parent, true)?;
            }
            let stamp =
                StartupFileStamp::from_metadata(&steam_depot::plain_entry_metadata(&file, false)?)?;
            match observed.stamp.compare(stamp) {
                StartupFileChange::Unchanged => continue,
                StartupFileChange::SizeChanged => return Ok(false),
                StartupFileChange::TimestampChanged => {}
            }
            let actual = observe(&file, signal)?;
            if actual.sha1 != observed.sha1 {
                return Ok(false);
            }
            observed.stamp = actual.stamp;
            changed = true;
        }
        if !version.is_installed_at(root) {
            return Ok(false);
        }
        if changed {
            cancelled(signal)?;
            publish(&path, Some(&original), &observation)?;
        }
        Ok(true)
    })();
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        result => result.map_err(|e| e.to_string()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum VerificationSource {
    InstalledDepots,
    CompletedUpdate,
}

pub(super) fn record(
    servers: &Path,
    root: &Path,
    steamcmd: &Path,
    descriptor: &ModuleDescriptor,
    version: SteamStartupVersion,
    signal: &AtomicBool,
    source: VerificationSource,
) -> Result<bool, String> {
    let (revision, path) =
        app_steamcmd::program_startup_receipt_location(servers, &descriptor.summary.id, root)
            .map_err(|e| e.to_string())?;
    let original = receipt_bytes(&path).map_err(|e| e.to_string())?;
    if source == VerificationSource::InstalledDepots
        && original
            .as_deref()
            .and_then(|bytes| serde_json::from_slice::<Observation>(bytes).ok())
            .is_some_and(|observation| {
                observation.revision == revision && observation.version == version
            })
    {
        return Ok(false);
    }
    let include =
        app_storage::program_package_path_filter(descriptor).map_err(|e| e.to_string())?;
    let required: BTreeSet<_> = required_files(descriptor).collect();
    let result = (|| -> io::Result<bool> {
        steam_depot::check_plain(root, true)?;
        let inventory = match version.inventory(root, steamcmd, signal) {
            Ok(inventory) => Some(inventory),
            Err(error) if steam_depot::steam_metadata_is_missing(&error) => None,
            Err(error)
                if source == VerificationSource::InstalledDepots
                    && error.kind() == io::ErrorKind::InvalidData =>
            {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        let names = match &inventory {
            Some(inventory) => inventory
                .files
                .keys()
                .filter(|name| payload_path(name, &include))
                .cloned()
                .collect(),
            None if source == VerificationSource::InstalledDepots => return Ok(false),
            None => installed_paths(root, &include, signal)?,
        };
        if required.is_empty() || !required.is_subset(&names) {
            return Ok(false);
        }
        let mut files = BTreeMap::new();
        for name in names {
            let actual = match observe(&root.join(&name), signal) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                Err(error) => return Err(error),
            };
            if let Some(inventory) = &inventory
                && (source == VerificationSource::InstalledDepots || required.contains(&name))
            {
                let matches = |entry: &steam_depot::Entry| {
                    actual.stamp.size == entry.size && actual.sha1 == entry.sha1
                };
                if !matches(&inventory.files[&name])
                    && !inventory.overlapping_files.get(&name).is_some_and(|other| {
                        other.iter().any(|candidate| matches(&candidate.entry))
                    })
                {
                    return Ok(false);
                }
            }
            files.insert(name, actual);
        }
        cancelled(signal)?;
        if !version.is_installed_at(root) {
            return Ok(false);
        }
        app_steamcmd::prepare_program_startup_receipt(servers, &descriptor.summary.id, root)
            .map_err(io::Error::other)?;
        publish(
            &path,
            original.as_deref(),
            &Observation {
                revision,
                version,
                files,
            },
        )?;
        Ok(true)
    })();
    result.map_err(|e| format!("无法记录 Steam 程序启动校验信息：{e}"))
}
