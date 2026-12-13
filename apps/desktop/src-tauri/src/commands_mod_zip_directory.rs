use super::*;

/// Bound ZIP metadata before ZipArchive allocates its directory, including callers
/// which only inspect entries before the normal extraction pass.
pub(in crate::commands) fn open_preflighted_mod_archive(
    archive_path: &Path,
) -> Result<fs::File, String> {
    let source_metadata = validate_manual_mod_source_filesystem_entry(archive_path)?;
    if !source_metadata.is_file() {
        return Err("manual mod archive is not a regular file".into());
    }
    let mut file = fs::File::open(archive_path).map_err(|error| {
        format!(
            "failed to open mod archive {}: {}",
            archive_path.display(),
            error
        )
    })?;
    let opened_size = file
        .metadata()
        .map_err(|error| {
            format!(
                "failed to inspect opened mod archive {}: {}",
                archive_path.display(),
                error
            )
        })?
        .len();
    if opened_size != source_metadata.len() {
        return Err(format!(
            "manual mod archive {} changed while it was being opened",
            archive_path.display()
        ));
    }
    preflight_manual_mod_archive_container(&mut file, archive_path, opened_size)?;
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("cannot rewind Mod archive: {error}"))?;
    Ok(file)
}

fn preflight_manual_mod_archive_container(
    file: &mut fs::File,
    archive_path: &Path,
    source_bytes: u64,
) -> Result<(), String> {
    const EOCD_SIGNATURE: &[u8; 4] = b"PK\x05\x06";
    const EOCD_FIXED_BYTES: usize = 22;
    const ZIP_MAX_COMMENT_BYTES: usize = u16::MAX as usize;
    const ZIP64_TRAILER_BYTES: usize = 20 + 56;

    let tail_bytes = source_bytes
        .min((EOCD_FIXED_BYTES + ZIP_MAX_COMMENT_BYTES + ZIP64_TRAILER_BYTES) as u64)
        as usize;
    if tail_bytes < EOCD_FIXED_BYTES {
        return Err(format!(
            "manual mod archive {} is too short to contain a ZIP directory",
            archive_path.display()
        ));
    }
    let tail_start = source_bytes - tail_bytes as u64;
    file.seek(SeekFrom::Start(tail_start)).map_err(|error| {
        format!(
            "failed to inspect ZIP directory for {}: {}",
            archive_path.display(),
            error
        )
    })?;
    let mut tail = vec![0u8; tail_bytes];
    file.read_exact(&mut tail).map_err(|error| {
        format!(
            "failed to read ZIP directory trailer for {}: {}",
            archive_path.display(),
            error
        )
    })?;

    let mut found_eocd = false;
    for offset in (0..=tail.len() - EOCD_FIXED_BYTES).rev() {
        if &tail[offset..offset + 4] != EOCD_SIGNATURE {
            continue;
        }
        let Some(comment_bytes) = read_manual_mod_zip_u16(&tail, offset + 20) else {
            continue;
        };
        let Some(record_end) = offset
            .checked_add(EOCD_FIXED_BYTES)
            .and_then(|value| value.checked_add(comment_bytes as usize))
        else {
            continue;
        };
        if record_end > tail.len() {
            continue;
        }
        let disk_number = read_manual_mod_zip_u16(&tail, offset + 4).unwrap_or(u16::MAX);
        let directory_disk = read_manual_mod_zip_u16(&tail, offset + 6).unwrap_or(u16::MAX);
        let disk_entries = read_manual_mod_zip_u16(&tail, offset + 8).unwrap_or(u16::MAX);
        let entry_count = read_manual_mod_zip_u16(&tail, offset + 10).unwrap_or(u16::MAX);
        let directory_bytes = read_manual_mod_zip_u32(&tail, offset + 12).unwrap_or(u32::MAX);
        let directory_offset = read_manual_mod_zip_u32(&tail, offset + 16).unwrap_or(u32::MAX);
        let uses_zip64 = disk_number == u16::MAX
            || directory_disk == u16::MAX
            || disk_entries == u16::MAX
            || entry_count == u16::MAX
            || directory_bytes == u32::MAX
            || directory_offset == u32::MAX;
        let (
            actual_entry_count,
            actual_directory_bytes,
            directory_record_end,
            relative_directory_offset,
        ) = if uses_zip64 {
            read_manual_mod_zip64_directory_metrics(&tail, tail_start, offset, archive_path)?
        } else {
            if disk_number != directory_disk || disk_entries != entry_count {
                return Err(format!(
                    "manual mod archive {} uses an unsupported multi-disk ZIP directory",
                    archive_path.display()
                ));
            }
            (
                u64::from(entry_count),
                u64::from(directory_bytes),
                tail_start + offset as u64,
                u64::from(directory_offset),
            )
        };
        if !manual_mod_zip_directory_layout_is_plausible(
            file,
            actual_entry_count,
            actual_directory_bytes,
            relative_directory_offset,
            directory_record_end,
        )? {
            continue;
        }
        found_eocd = true;
        validate_manual_mod_archive_directory_metrics(
            archive_path,
            actual_entry_count,
            actual_directory_bytes,
        )?;
    }

    if !found_eocd {
        return Err(format!(
            "manual mod archive {} has no valid ZIP directory trailer",
            archive_path.display()
        ));
    }
    Ok(())
}

fn read_manual_mod_zip64_directory_metrics(
    tail: &[u8],
    tail_start: u64,
    eocd_offset: usize,
    archive_path: &Path,
) -> Result<(u64, u64, u64, u64), String> {
    const LOCATOR_SIGNATURE: &[u8; 4] = b"PK\x06\x07";
    const ZIP64_SIGNATURE: &[u8; 4] = b"PK\x06\x06";
    const LOCATOR_BYTES: usize = 20;
    const ZIP64_FIXED_BYTES: usize = 56;

    let locator_offset = eocd_offset.checked_sub(LOCATOR_BYTES).ok_or_else(|| {
        format!(
            "manual mod archive {} has an incomplete ZIP64 directory locator",
            archive_path.display()
        )
    })?;
    if &tail[locator_offset..locator_offset + 4] != LOCATOR_SIGNATURE {
        return Err(format!(
            "manual mod archive {} has no valid ZIP64 directory locator",
            archive_path.display()
        ));
    }
    let disk_count = read_manual_mod_zip_u32(tail, locator_offset + 16).unwrap_or(u32::MAX);
    if disk_count != 1 {
        return Err(format!(
            "manual mod archive {} uses an unsupported multi-disk ZIP64 directory",
            archive_path.display()
        ));
    }

    let locator_absolute = tail_start + locator_offset as u64;
    let mut zip64_offset = None;
    for candidate in (0..locator_offset).rev() {
        if candidate + ZIP64_FIXED_BYTES > tail.len()
            || &tail[candidate..candidate + 4] != ZIP64_SIGNATURE
        {
            continue;
        }
        let Some(record_bytes) = read_manual_mod_zip_u64(tail, candidate + 4) else {
            continue;
        };
        let Some(record_end) = (tail_start + candidate as u64)
            .checked_add(12)
            .and_then(|value| value.checked_add(record_bytes))
        else {
            continue;
        };
        if record_bytes >= 44 && record_end == locator_absolute {
            zip64_offset = Some(candidate);
            break;
        }
    }
    let zip64_offset = zip64_offset.ok_or_else(|| {
        format!(
            "manual mod archive {} has no bounded ZIP64 directory record",
            archive_path.display()
        )
    })?;
    let disk_number = read_manual_mod_zip_u32(tail, zip64_offset + 16).unwrap_or(u32::MAX);
    let directory_disk = read_manual_mod_zip_u32(tail, zip64_offset + 20).unwrap_or(u32::MAX);
    let disk_entries = read_manual_mod_zip_u64(tail, zip64_offset + 24).unwrap_or(u64::MAX);
    let entry_count = read_manual_mod_zip_u64(tail, zip64_offset + 32).unwrap_or(u64::MAX);
    let directory_bytes = read_manual_mod_zip_u64(tail, zip64_offset + 40).unwrap_or(u64::MAX);
    let directory_offset = read_manual_mod_zip_u64(tail, zip64_offset + 48).unwrap_or(u64::MAX);
    if disk_number != directory_disk || disk_entries != entry_count {
        return Err(format!(
            "manual mod archive {} uses an unsupported multi-disk ZIP64 directory",
            archive_path.display()
        ));
    }
    Ok((
        entry_count,
        directory_bytes,
        tail_start + zip64_offset as u64,
        directory_offset,
    ))
}

fn manual_mod_zip_directory_layout_is_plausible(
    file: &mut fs::File,
    entry_count: u64,
    directory_bytes: u64,
    relative_directory_offset: u64,
    directory_record_end: u64,
) -> Result<bool, String> {
    if entry_count == 0 {
        return Ok(true);
    }
    let Some(minimum_directory_bytes) = entry_count.checked_mul(46) else {
        return Ok(false);
    };
    if directory_bytes < minimum_directory_bytes {
        return Ok(false);
    }
    let Some(directory_start) = directory_record_end.checked_sub(directory_bytes) else {
        return Ok(false);
    };
    if directory_start < relative_directory_offset {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(directory_start))
        .map_err(|error| format!("failed to seek to ZIP central directory: {error}"))?;
    let mut signature = [0u8; 4];
    match file.read_exact(&mut signature) {
        Ok(()) => Ok(signature == *b"PK\x01\x02"),
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(format!("failed to read ZIP central directory: {error}")),
    }
}

fn validate_manual_mod_archive_directory_metrics(
    archive_path: &Path,
    entry_count: u64,
    directory_bytes: u64,
) -> Result<(), String> {
    if entry_count > MANUAL_MOD_ARCHIVE_MAX_ENTRY_COUNT as u64 {
        return Err(format!(
            "manual mod archive {} contains too many directory entries: {} exceeds {}",
            archive_path.display(),
            entry_count,
            MANUAL_MOD_ARCHIVE_MAX_ENTRY_COUNT
        ));
    }
    if directory_bytes > MANUAL_MOD_ARCHIVE_MAX_CENTRAL_DIRECTORY_BYTES {
        return Err(format!(
            "manual mod archive {} has an oversized central directory: {} bytes exceeds {} bytes",
            archive_path.display(),
            directory_bytes,
            MANUAL_MOD_ARCHIVE_MAX_CENTRAL_DIRECTORY_BYTES
        ));
    }
    let minimum_directory_bytes = entry_count.saturating_mul(46);
    if directory_bytes < minimum_directory_bytes {
        return Err(format!(
            "manual mod archive {} has inconsistent ZIP directory metrics",
            archive_path.display()
        ));
    }
    Ok(())
}

fn read_manual_mod_zip_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_manual_mod_zip_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_manual_mod_zip_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        bytes.get(offset..offset + 8)?.try_into().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_mod_archive_directory_limits_are_checked_before_parser() {
        let archive_path = Path::new("oversized.zip");
        let entry_error = validate_manual_mod_archive_directory_metrics(
            archive_path,
            MANUAL_MOD_ARCHIVE_MAX_ENTRY_COUNT as u64 + 1,
            (MANUAL_MOD_ARCHIVE_MAX_ENTRY_COUNT as u64 + 1) * 46,
        )
        .unwrap_err();
        let directory_error = validate_manual_mod_archive_directory_metrics(
            archive_path,
            1,
            MANUAL_MOD_ARCHIVE_MAX_CENTRAL_DIRECTORY_BYTES + 1,
        )
        .unwrap_err();

        assert!(entry_error.contains("too many directory entries"));
        assert!(directory_error.contains("oversized central directory"));
    }
}
