use std::{collections::HashSet, fmt::Write, path::Path};

use serde_json::{Map, Value};

use super::managed_config_merge::{
    ManagedConfigMergePlan, ManagedConfigMutation, materialization_error, read_optional_bytes,
};
use crate::{StorageError, instance_file_patch::sha256};

const MODULE: &str = "garrysmod";
const HEADER: &str = "// LanGame Server Manager | SHA-256 ";

// A hand-written file may contain additional KeyValues fields. Only replace
// lists we generated and whose contents the operator has not since edited.
fn managed_list(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.strip_prefix(HEADER))
        .and_then(|text| text.split_once('\n'))
        .is_some_and(|(digest, body)| digest == sha256(body.as_bytes()))
}

pub(super) fn materialize_garrysmod_workshop(
    cfg: &Path,
    settings: &Map<String, Value>,
    files: &mut ManagedConfigMutation,
) -> Result<(), StorageError> {
    let Some(value) = settings.get("workshop_item_ids") else {
        return Ok(());
    };
    let path = cfg.join("srcds_workshop_ids.txt");
    let invalid =
        || materialization_error(MODULE, &path, "Enter one Workshop item ID per line.".into());
    let list = value.as_str().ok_or_else(invalid)?;
    let original = read_optional_bytes(&path)?;
    if !original.as_deref().is_some_and(managed_list) {
        if list.is_empty() {
            return Ok(());
        }
        if original.is_some() {
            return Err(materialization_error(
                MODULE,
                &path,
                "Back up and move the existing srcds_workshop_ids.txt before configuring individual Workshop items in LanGame.".into(),
            ));
        }
    }

    let mut body = String::from("\"my_workshop_addons\"\n{\n");
    let mut seen = HashSet::new();
    for id in list.lines() {
        if !app_core::workshop_ids::is_canonical_id(id) {
            return Err(invalid());
        }
        if seen.insert(id) {
            writeln!(body, "\t\"{}\" {{ \"wsid\" \"{id}\" }}", seen.len()).unwrap();
        }
    }
    body.push_str("}\n");
    let replacement = format!("{HEADER}{}\n{body}", sha256(body.as_bytes())).into_bytes();
    if original.as_ref() == Some(&replacement) {
        return Ok(());
    }
    files.apply(vec![ManagedConfigMergePlan {
        destination_path: path,
        original,
        replacement,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn garrysmod_workshop_only_replaces_unchanged_managed_lists() {
        let cfg = std::env::temp_dir().join(format!("gmod-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&cfg).unwrap();
        let path = cfg.join("srcds_workshop_ids.txt");
        let write = |list: &str| {
            let mut files = ManagedConfigMutation::new(MODULE);
            let settings = Map::from_iter([("workshop_item_ids".into(), Value::from(list))]);
            materialize_garrysmod_workshop(&cfg, &settings, &mut files)?;
            Ok::<_, StorageError>(files)
        };
        write("").unwrap().commit();
        assert!(!path.exists());
        write("123277559\r\n111412589\n123277559\n")
            .unwrap()
            .commit();
        let original = fs::read_to_string(&path).unwrap();
        assert_eq!(original.matches("\"wsid\"").count(), 2);
        assert!(original.contains("\"2\" { \"wsid\" \"111412589\" }"));
        assert!(write("123277559\n18446744073709551616").is_err());
        write("111412589").unwrap().rollback().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        write("").unwrap().commit();
        assert!(!fs::read_to_string(&path).unwrap().contains("wsid"));

        for custom in [original + "// custom\n", "\"custom\" {}\n".to_owned()] {
            fs::write(&path, &custom).unwrap();
            write("").unwrap().commit();
            assert!(write("123277559").is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), custom);
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(cfg).unwrap();
    }
}
