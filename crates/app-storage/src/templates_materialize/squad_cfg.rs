//! Squad reads flat key=value files. A managed assignment must coexist with
//! package comments, host-specific keys and settings added by new game builds.
use super::{
    ManagedConfigMergePlan, ManagedConfigMutation, StorageError,
    managed_config_merge::{
        materialization_error, read_optional_bytes, read_required_rendered_file,
    },
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(super) fn merge(
    source: &Path,
    destination: &Path,
    files: &mut ManagedConfigMutation,
) -> Result<(), StorageError> {
    let rendered = read_required_rendered_file(source, "squad")?;
    let original = read_optional_bytes(destination)?;
    let replacement = match original.as_deref() {
        Some(bytes) => merge_encoded(bytes, &rendered)
            .map_err(|detail| materialization_error("squad", destination, detail.into()))?,
        None => rendered.into_bytes(),
    };
    files.apply(vec![ManagedConfigMergePlan {
        destination_path: destination.to_owned(),
        original,
        replacement,
    }])
}

fn merge_encoded(existing: &[u8], rendered: &str) -> Result<Vec<u8>, &'static str> {
    let little_endian = if existing.starts_with(&[0xff, 0xfe]) {
        Some(true)
    } else if existing.starts_with(&[0xfe, 0xff]) {
        Some(false)
    } else {
        None
    };
    if let Some(little_endian) = little_endian {
        let (words, remainder) = existing[2..].as_chunks::<2>();
        if !remainder.is_empty() {
            return Err("refusing to overwrite incomplete UTF-16 Squad configuration");
        }
        let decode = if little_endian {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let units = words.iter().copied().map(decode).collect::<Vec<_>>();
        let text = String::from_utf16(&units).map_err(|_| "invalid UTF-16 Squad configuration")?;
        let encode = if little_endian {
            u16::to_le_bytes
        } else {
            u16::to_be_bytes
        };
        return Ok(std::iter::once(0xfeff)
            .chain(merge_assignments(&text, rendered)?.encode_utf16())
            .flat_map(encode)
            .collect());
    }
    let text = std::str::from_utf8(existing).map_err(|_| "invalid UTF-8 Squad configuration")?;
    Ok(merge_assignments(text, rendered)?.into_bytes())
}

fn key(line: &str) -> Option<String> {
    let (key, _) = line.split_once('=')?;
    let key = key.trim();
    key.bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        .then(|| key.to_ascii_lowercase())
        .filter(|key| !key.is_empty())
}

fn merge_assignments(existing: &str, rendered: &str) -> Result<String, &'static str> {
    if existing.contains('\0') {
        return Err("refusing to overwrite Squad configuration containing NUL characters");
    }
    let assignments: Vec<_> = rendered
        .lines()
        .filter_map(|row| Some((key(row)?, row)))
        .collect();
    let replacements: HashMap<_, _> = assignments
        .iter()
        .map(|(k, row)| (k.as_str(), *row))
        .collect();
    let body = existing.strip_prefix('\u{feff}').unwrap_or(existing);
    let mut output = existing[..existing.len() - body.len()].to_owned();
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let mut updated = HashSet::new();
    for raw in body.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        if let Some(name) = key(line)
            && let Some(replacement) = replacements.get(name.as_str())
        {
            output.push_str(replacement);
            output.push_str(&raw[line.len()..]);
            updated.insert(name);
        } else {
            output.push_str(raw);
        }
    }
    for (name, line) in assignments {
        if updated.insert(name) {
            if !output.is_empty() && !output.ends_with(['\n', '\u{feff}']) {
                output.push_str(newline);
            }
            output.push_str(line);
            output.push_str(newline);
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squad_cfg_updates_and_clears_only_configured_native_keys() {
        let source = "\u{feff}// ModLoadOrder=sample\r\nFutureOption=keep\r\nmodloadorder=123,456";
        assert_eq!(merge_assignments(source, "").unwrap(), source);
        let changed = merge_assignments(source, "ModLoadOrder=456,789\n").unwrap();
        assert_eq!(
            changed,
            "\u{feff}// ModLoadOrder=sample\r\nFutureOption=keep\r\nModLoadOrder=456,789"
        );
        assert_eq!(
            merge_assignments(&changed, "ModLoadOrder=\n").unwrap(),
            "\u{feff}// ModLoadOrder=sample\r\nFutureOption=keep\r\nModLoadOrder="
        );
    }

    #[test]
    fn squad_cfg_adds_new_keys_to_native_utf16_without_changing_other_lines() {
        let source = "// 原生配置\r\nUnknown=内容";
        for encode in [u16::to_le_bytes as fn(u16) -> [u8; 2], u16::to_be_bytes] {
            let bytes = |text: &str| {
                std::iter::once(0xfeff)
                    .chain(text.encode_utf16())
                    .flat_map(encode)
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                merge_encoded(&bytes(source), "IP=127.0.0.1\n").unwrap(),
                bytes("// 原生配置\r\nUnknown=内容\r\nIP=127.0.0.1\r\n")
            );
        }
    }
}
