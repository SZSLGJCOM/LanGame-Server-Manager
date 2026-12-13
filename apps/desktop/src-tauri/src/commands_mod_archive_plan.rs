use super::*;

pub(super) fn inspect_manual_mod_archive(
    archive: &mut zip::ZipArchive<fs::File>,
    archive_path: &Path,
    registry: &mut ManualModStagingRegistry,
    archive_layout: ManualModArchiveLayout,
) -> Result<ManualModArchivePlan, String> {
    if archive.len() > MANUAL_MOD_ARCHIVE_MAX_ENTRY_COUNT {
        return Err(format!(
            "manual mod archive {} contains too many entries: {} exceeds {}",
            archive_path.display(),
            archive.len(),
            MANUAL_MOD_ARCHIVE_MAX_ENTRY_COUNT
        ));
    }

    let mut compression_budget = ManualModArchiveCompressionBudget::default();
    let mut archive_entries = Vec::with_capacity(archive.len());
    let mut archive_paths = HashSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| {
            format!(
                "failed to inspect entry {} from {}: {}",
                index,
                archive_path.display(),
                error
            )
        })?;
        let entry_name = crate::archive_entry::name(&entry)
            .map_err(|error| {
                format!(
                    "invalid entry name at index {} from {}: {}",
                    index,
                    archive_path.display(),
                    error
                )
            })?
            .into_owned();
        let Some(enclosed_name) = entry.enclosed_name() else {
            return Err(format!(
                "refusing to extract unsafe archive entry `{}`",
                entry_name
            ));
        };
        let relative_path = normalize_manual_mod_relative_path(&enclosed_name)?;
        if relative_path.as_os_str().is_empty() {
            continue;
        }
        let path_key = manual_mod_relative_path_key(&relative_path)?;
        if !archive_paths.insert(path_key) {
            return Err(format!(
                "manual mod archive contains a duplicate or Windows-aliased path: {}",
                relative_path.display()
            ));
        }
        if entry.is_symlink() {
            return Err(format!(
                "manual mod archive contains a symbolic link entry: {}",
                relative_path.display()
            ));
        }

        let kind = if entry.is_dir() {
            ManualModArchiveEntryKind::Directory
        } else {
            validate_manual_mod_archive_regular_file_mode(entry.unix_mode(), &relative_path)?;
            ManualModArchiveEntryKind::File
        };
        archive_entries.push(ManualModArchiveEntryPlan {
            index,
            relative_path,
            kind,
            compressed_bytes: entry.compressed_size(),
            uncompressed_bytes: entry.size(),
        });
        if kind == ManualModArchiveEntryKind::Directory {
            continue;
        }

        compression_budget
            .include(1, entry.compressed_size(), entry.size())
            .map_err(|error| format!("unsafe archive entry `{}`: {}", entry_name, error))?;
    }

    plan_manual_mod_archive_entries(archive_entries, registry, archive_layout)
}

// Format-specific readers validate the full directory and compression blocks
// before applying these shared layout and transaction ownership rules.
pub(super) fn plan_manual_mod_archive_entries(
    mut archive_entries: Vec<ManualModArchiveEntryPlan>,
    registry: &mut ManualModStagingRegistry,
    archive_layout: ManualModArchiveLayout,
) -> Result<ManualModArchivePlan, String> {
    let payload_prefix = match archive_layout {
        ManualModArchiveLayout::Preserve => None,
        ManualModArchiveLayout::SevenDaysToDie {
            root_name,
            require_manifest,
        } => {
            archive_entries = nexus_layout::route_seven_days_entries(
                archive_entries,
                &root_name,
                require_manifest,
            )?;
            None
        }
        ManualModArchiveLayout::ThunderstorePayload => {
            let files = archive_entries
                .iter()
                .filter(|entry| entry.kind == ManualModArchiveEntryKind::File)
                .map(|entry| entry.relative_path.clone())
                .collect::<Vec<_>>();
            thunderstore_layout::thunderstore_payload_routes(&files)?;
            None
        }
        ManualModArchiveLayout::CoreKeeperNative => {
            let manifests = archive_entries
                .iter()
                .filter(|entry| {
                    entry.kind == ManualModArchiveEntryKind::File
                        && entry
                            .relative_path
                            .file_name()
                            .and_then(std::ffi::OsStr::to_str)
                            .is_some_and(|name| name.eq_ignore_ascii_case("ModManifest.json"))
                })
                .map(|entry| {
                    entry
                        .relative_path
                        .parent()
                        .unwrap_or(Path::new(""))
                        .to_path_buf()
                })
                .collect::<Vec<_>>();
            if manifests.len() != 1 {
                return Err("Core Keeper requires one native ModManifest.json per package. This Thunderstore community contains old BepInEx packages; use a compatible native package from mod.io or Workshop.".into());
            }
            manifests
                .into_iter()
                .next()
                .filter(|path| !path.as_os_str().is_empty())
        }
    };
    let mut metrics = ManualModArchiveMetrics::default();
    let mut entries = Vec::with_capacity(archive_entries.len());
    for mut entry in archive_entries {
        if let Some(prefix) = payload_prefix.as_deref() {
            let Ok(relative_path) = entry.relative_path.strip_prefix(prefix) else {
                continue;
            };
            if relative_path.as_os_str().is_empty() {
                continue;
            }
            entry.relative_path = relative_path.to_path_buf();
        }
        match entry.kind {
            ManualModArchiveEntryKind::Directory => {
                registry.register_directory(&entry.relative_path)?;
            }
            ManualModArchiveEntryKind::File => {
                registry.register_file(&entry.relative_path)?;
                metrics.file_count = metrics
                    .file_count
                    .checked_add(1)
                    .ok_or_else(|| String::from("manual mod archive file count overflowed"))?;
                metrics.compressed_bytes = metrics
                    .compressed_bytes
                    .checked_add(entry.compressed_bytes)
                    .ok_or_else(|| String::from("manual mod archive compressed size overflowed"))?;
                metrics.uncompressed_bytes = metrics
                    .uncompressed_bytes
                    .checked_add(entry.uncompressed_bytes)
                    .ok_or_else(|| {
                        String::from("manual mod archive uncompressed size overflowed")
                    })?;
            }
        }
        entries.push(entry);
    }
    Ok(ManualModArchivePlan { entries, metrics })
}
