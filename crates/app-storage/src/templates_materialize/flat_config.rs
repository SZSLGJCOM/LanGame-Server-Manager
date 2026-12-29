//! Keep native comments and unmanaged assignments in sectionless key=value files.
use super::{
    ManagedConfigMergePlan, ManagedConfigMutation, StorageError,
    managed_config_merge::{
        materialization_error, read_optional_bytes, read_required_rendered_file,
    },
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum Format<'a> {
    Squad,
    Bedrock,
    ProjectZomboid { retired: &'a HashSet<String> },
}

pub(super) fn merge(
    format: Format<'_>,
    source: &Path,
    destination: &Path,
    files: &mut ManagedConfigMutation,
) -> Result<(), StorageError> {
    let module_id = match format {
        Format::Squad => "squad",
        Format::Bedrock => "minecraftbedrock",
        Format::ProjectZomboid { .. } => "projectzomboid",
    };
    let rendered = read_required_rendered_file(source, module_id)?;
    let original = read_optional_bytes(destination)?;
    let replacement = match original.as_deref() {
        Some(bytes) => merge_encoded(format, bytes, &rendered)
            .map_err(|detail| materialization_error(module_id, destination, detail.into()))?,
        None => rendered.into_bytes(),
    };
    files.apply(vec![ManagedConfigMergePlan {
        destination_path: destination.to_owned(),
        original,
        replacement,
    }])
}

fn merge_encoded(
    format: Format<'_>,
    existing: &[u8],
    rendered: &str,
) -> Result<Vec<u8>, &'static str> {
    let little_endian = if existing.starts_with(&[0xff, 0xfe]) {
        Some(true)
    } else if existing.starts_with(&[0xfe, 0xff]) {
        Some(false)
    } else {
        None
    };
    if let Some(little_endian) = little_endian {
        if matches!(format, Format::Bedrock) {
            return Err("Bedrock server.properties must be UTF-8");
        }
        if matches!(format, Format::ProjectZomboid { .. }) {
            return Err("Project Zomboid server INI must be UTF-8");
        }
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
            .chain(merge_assignments(format, &text, rendered)?.encode_utf16())
            .flat_map(encode)
            .collect());
    }
    let text = std::str::from_utf8(existing).map_err(|_| "invalid UTF-8 configuration")?;
    Ok(merge_assignments(format, text, rendered)?.into_bytes())
}

fn key(format: Format<'_>, line: &str) -> Option<String> {
    let (key, _) = line.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    match format {
        Format::Squad => key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            .then(|| key.to_ascii_lowercase()),
        Format::ProjectZomboid { .. } => key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            .then(|| key.to_owned()),
        // 1.26.71.1 ignores upper-case spellings of managed properties.
        Format::Bedrock => key
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            .then(|| key.to_owned()),
    }
}

fn merge_assignments(
    format: Format<'_>,
    existing: &str,
    rendered: &str,
) -> Result<String, &'static str> {
    if existing.contains('\0') {
        return Err("refusing to overwrite configuration containing NUL characters");
    }
    if matches!(format, Format::Bedrock) && existing.lines().any(|line| line.contains('\r')) {
        return Err("refusing to overwrite Bedrock properties containing a bare carriage return");
    }
    let assignments: Vec<_> = rendered
        .lines()
        .filter_map(|row| Some((key(format, row)?, row)))
        .collect();
    let replacements: HashMap<_, _> = assignments
        .iter()
        .map(|(k, row)| (k.as_str(), *row))
        .collect();
    let body = existing.strip_prefix('\u{feff}').unwrap_or(existing);
    let mut output = existing[..existing.len() - body.len()].to_owned();
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    // Bedrock 1.26.71.1 treats a UTF-8 BOM as part of the first key. Isolate it
    // before managed assignments without activating an ignored native option.
    if matches!(format, Format::Bedrock)
        && !output.is_empty()
        && (body.is_empty()
            || body
                .lines()
                .next()
                .and_then(|line| key(format, line))
                .is_some_and(|name| replacements.contains_key(name.as_str())))
    {
        output.push_str(newline);
    }
    let mut updated = HashSet::new();
    for raw in body.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        let Some(name) = key(format, line) else {
            output.push_str(raw);
            continue;
        };
        if let Format::ProjectZomboid { retired } = format
            && retired.contains(&name)
        {
            continue;
        }
        if let Some(replacement) = replacements.get(name.as_str()) {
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
        assert_eq!(
            merge_assignments(Format::Squad, source, "").unwrap(),
            source
        );
        let changed = merge_assignments(Format::Squad, source, "ModLoadOrder=456,789\n").unwrap();
        assert_eq!(
            changed,
            "\u{feff}// ModLoadOrder=sample\r\nFutureOption=keep\r\nModLoadOrder=456,789"
        );
        assert_eq!(
            merge_assignments(Format::Squad, &changed, "ModLoadOrder=\n").unwrap(),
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
                merge_encoded(Format::Squad, &bytes(source), "IP=127.0.0.1\n").unwrap(),
                bytes("// 原生配置\r\nUnknown=内容\r\nIP=127.0.0.1\r\n")
            );
        }
    }

    #[test]
    fn bedrock_updates_all_managed_assignments_without_losing_unknowns() {
        let source =
            "# server-port=1\r\nserver-port=2\r\nMAX-PLAYERS=3\r\nfuture-key=保留\r\nserver-port=4";
        let rendered = "max-players=5\nserver-port=6\nlevel-seed=seed=7\n";
        let merged = merge_assignments(Format::Bedrock, source, rendered).unwrap();
        assert_eq!(
            merged,
            "# server-port=1\r\nserver-port=6\r\nMAX-PLAYERS=3\r\nfuture-key=保留\r\nserver-port=6\r\nmax-players=5\r\nlevel-seed=seed=7\r\n"
        );
        assert_eq!(
            merge_assignments(Format::Bedrock, &merged, rendered).unwrap(),
            merged
        );
    }

    #[test]
    fn bedrock_separates_a_bom_only_before_managed_keys() {
        let merge = |source| merge_assignments(Format::Bedrock, source, "max-players=4\n").unwrap();
        let merged = merge("\u{feff}max-players=9\r\n");
        assert_eq!(merged, "\u{feff}\r\nmax-players=4\r\n");
        assert_eq!(merge(&merged), merged);
        assert_eq!(merge("\u{feff}"), "\u{feff}\nmax-players=4\n");
        assert_eq!(
            merge("\u{feff}future-option=true"),
            "\u{feff}future-option=true\nmax-players=4\n"
        );
    }

    #[test]
    fn bedrock_rejects_ambiguous_or_non_utf8_properties() {
        for bytes in [
            b"key=old\rnext=keep".as_slice(),
            b"a=\0",
            b"\xff\xfeX\0",
            b"\xff",
        ] {
            assert!(merge_encoded(Format::Bedrock, bytes, "key=new\n").is_err());
        }
    }
}
