//! The shipping server can remove its generated Engine.ini on a clean quit.
//! Keep the operator's file outside Saved and publish only the two host keys.
use super::managed_config_merge::{
    ManagedConfigMergePlan, materialization_error, merge_ini_documents, parse_ini_document,
    write_managed_config_plan,
};
use crate::StorageError;
use crate::instance_archive_files::native::open_verified_file;
use std::io::{self, Read};
use std::path::Path;

const HOST_SECTION: &str = "[EpicOnlineServices]";
const HOST_KEYS: [&str; 2] = ["DedicatedServerClientId", "DedicatedServerClientSecret"];

pub(in super::super) fn prepare(data: &Path) -> Result<(), StorageError> {
    let source = data.join("Engine.ini");
    let destination = data.join("Saved/Config/WindowsServer/Engine.ini");
    let source_bytes =
        read_ini(&source, 64 * 1024).map_err(|_| StorageError::TheIsleHostConfigurationRequired)?;
    let host = std::str::from_utf8(&source_bytes)
        .ok()
        .and_then(host_section)
        .ok_or(StorageError::TheIsleHostConfigurationRequired)?;
    let invalid_destination = || {
        materialization_error(
            "theisle",
            &destination,
            "Cannot safely update The Isle's runtime Engine.ini. Check its file type, encoding and INI structure.".into(),
        )
    };
    let original = match read_ini(&destination, 1024 * 1024) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) => return Err(invalid_destination()),
    };
    let replacement = match &original {
        None => host,
        Some(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|_| invalid_destination())?;
            let existing = parse_ini_document(text).map_err(|_| invalid_destination())?;
            let rendered = parse_ini_document(&host)
                .map_err(|_| StorageError::TheIsleHostConfigurationRequired)?;
            merge_ini_documents(existing, rendered, &[])
        }
    };
    if original.as_deref() == Some(replacement.as_bytes()) {
        return Ok(());
    }
    write_managed_config_plan(
        &ManagedConfigMergePlan {
            destination_path: destination,
            replacement: replacement.into_bytes(),
            original,
        },
        "theisle",
    )
}

fn read_ini(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut file = open_verified_file(path, false)?;
    let mut bytes = Vec::new();
    file.reader().take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized INI"));
    }
    Ok(bytes)
}

fn host_section(text: &str) -> Option<String> {
    let mut in_section = false;
    let mut values = [None; 2];
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line.eq_ignore_ascii_case(HOST_SECTION);
            continue;
        }
        if !in_section || line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        let (key, value) = line.split_once('=')?;
        let Some(index) = HOST_KEYS
            .iter()
            .position(|k| k.eq_ignore_ascii_case(key.trim()))
        else {
            continue;
        };
        let value = value.trim();
        if value.is_empty()
            || value == "\"\""
            || value.contains(char::is_control)
            || values[index].replace(value).is_some()
        {
            return None;
        }
    }
    Some(format!(
        "{HOST_SECTION}\n{}={}\n{}={}\n",
        HOST_KEYS[0], values[0]?, HOST_KEYS[1], values[1]?
    ))
}
