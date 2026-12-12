use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use app_core::{StartupFileChange, StartupFileStamp};
use app_modules::ModuleDescriptor;

use super::verification::{CachedVerification, PackageVerifier, open_package_file};
use super::{CLEAN_PACKAGE, CleanPackage, invalid, read_manifest, required_launch_files};
use crate::StorageError;
use crate::backups::is_link_or_reparse;
use crate::instance_creation_io::check_creation_cancelled;
use crate::instance_isolation::paths::normalize_resource_path;
use crate::private_runtime_refresh::hash_open_file_with_progress;

/// Reuse previously verified program bytes during startup when the package version is current.
pub fn program_startup_files_match(
    root: &Path,
    descriptor: &ModuleDescriptor,
    checked_steam_apps: &[u32],
    cancellation: Option<&AtomicBool>,
) -> Result<Option<bool>, StorageError> {
    check_creation_cancelled(cancellation)?;
    let Some(manifest) = read_manifest(root)? else {
        return Ok(None);
    };
    if manifest.module_id != descriptor.summary.id {
        return Err(invalid(root, "program inventory belongs to another module"));
    }
    verify_startup_inventory(root, descriptor, manifest, checked_steam_apps, cancellation).map(Some)
}

pub(super) fn verify_startup_inventory(
    root: &Path,
    descriptor: &ModuleDescriptor,
    mut manifest: CleanPackage,
    checked_steam_apps: &[u32],
    cancellation: Option<&AtomicBool>,
) -> Result<bool, StorageError> {
    if required_launch_files(root, descriptor, &manifest)
        .iter()
        .any(|key| !manifest.files.contains_key(key))
    {
        return Ok(false);
    }
    // read_manifest checked the root and every relative path. Inspect each parent before
    // its children so a warm launch needs only one metadata lookup per directory and file.
    let mut directories: BTreeSet<&str> = manifest.directories.iter().map(String::as_str).collect();
    for key in manifest.files.keys().chain(&manifest.directories) {
        directories.extend(key.match_indices('/').map(|(index, _)| &key[..index]));
    }
    for directory in directories {
        check_creation_cancelled(cancellation)?;
        if !plain_metadata(&root.join(directory))?.is_some_and(|metadata| metadata.is_dir()) {
            return Ok(false);
        }
    }

    // Steam rewrites fields such as LastPlayed even at the same build. The caller
    // already checked these exact app manifests for completion, build and depots.
    let checked_records: BTreeSet<_> = checked_steam_apps
        .iter()
        .map(|app_id| format!("steamapps/appmanifest_{app_id}.acf"))
        .collect();
    let mut changed = false;
    for (key, expected) in &manifest.files {
        check_creation_cancelled(cancellation)?;
        if checked_records.contains(key) {
            continue;
        }
        let path = root.join(key);
        let Some(metadata) = plain_metadata(&path)?.filter(fs::Metadata::is_file) else {
            return Ok(false);
        };
        let read_error = |source| StorageError::ReadPath {
            path: path.clone(),
            source,
        };
        let current = StartupFileStamp::from_metadata(&metadata).map_err(read_error)?;
        match manifest
            .verified_files
            .get(key)
            .and_then(|cached| cached.startup_change(expected, current))
        {
            Some(StartupFileChange::Unchanged) => continue,
            Some(StartupFileChange::SizeChanged) => return Ok(false),
            Some(StartupFileChange::TimestampChanged) | None => {}
        }
        normalize_resource_path(&path)?;
        let mut file = open_package_file(&path)?;
        let handle_stamp = |file: &fs::File| {
            file.metadata()
                .and_then(|m| StartupFileStamp::from_metadata(&m))
                .map_err(read_error)
        };
        let before = handle_stamp(&file)?;
        let digest = hash_open_file_with_progress(&mut file, &path, cancellation, &mut |_| {})?;
        if digest != *expected || before != handle_stamp(&file)? {
            return Ok(false);
        }
        let cached = CachedVerification::after_startup_hash(digest, &file, &path, before)?;
        manifest.verified_files.insert(key.clone(), cached);
        changed = true;
    }
    check_creation_cancelled(cancellation)?;
    if changed {
        PackageVerifier::new(root, true, cancellation)
            .persist_verification(&manifest, CLEAN_PACKAGE)?;
    }
    Ok(true)
}

fn plain_metadata(path: &Path) -> Result<Option<fs::Metadata>, StorageError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if is_link_or_reparse(&metadata) => {
            Err(invalid(path, "linked program entries cannot be verified"))
        }
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StorageError::ReadPath {
            path: path.to_owned(),
            source,
        }),
    }
}
