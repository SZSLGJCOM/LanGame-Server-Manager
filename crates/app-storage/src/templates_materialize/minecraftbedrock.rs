use std::{fs, io, path::Path};

use super::{
    MINECRAFT_SERVER_PROPERTIES_FILE, ManagedConfigMergePlan, ManagedConfigMutation, StorageError,
    flat_config, managed_config_merge::materialization_error,
};

const MODULE: &str = "minecraftbedrock";

pub(super) fn materialize(
    config: &Path,
    install: &Path,
    files: &mut ManagedConfigMutation,
) -> Result<(), StorageError> {
    let properties = install.join(MINECRAFT_SERVER_PROPERTIES_FILE);
    check_native_file(&properties)?;
    flat_config::merge(
        flat_config::Format::Bedrock,
        &config.join(MINECRAFT_SERVER_PROPERTIES_FILE),
        &properties,
        files,
    )?;
    // Copies exclude every previous instance's identities. Recreate only absent
    // empty defaults. The server owns both files, including its native null
    // representation after removal of the last allowlisted gamertag.
    for name in ["allowlist.json", "permissions.json"] {
        let destination_path = install.join(name);
        if !check_native_file(&destination_path)? {
            files.apply(vec![ManagedConfigMergePlan {
                destination_path,
                replacement: b"[]\r\n".to_vec(),
                original: None,
            }])?;
        }
    }
    Ok(())
}

fn check_native_file(path: &Path) -> Result<bool, StorageError> {
    match fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.is_file()
                && !crate::private_runtime::metadata_is_reparse_point(&metadata) =>
        {
            Ok(true)
        }
        Ok(_) => Err(materialization_error(
            MODULE,
            path,
            "Bedrock configuration must be a regular file in the instance installation".into(),
        )),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(StorageError::ReadConfig {
            path: path.to_owned(),
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_seeds_only_missing_rosters_and_rolls_back_a_partial_setup() {
        let root = std::env::temp_dir().join(format!("bedrock-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let config = root.join("config");
        fs::create_dir(&config).unwrap();
        fs::write(config.join("server.properties"), "server-port=19132\n").unwrap();
        let allowlist = root.join("allowlist.json");
        let permissions = root.join("permissions.json");
        let properties = root.join("server.properties");
        fs::create_dir(&permissions).unwrap();
        let mut pending = ManagedConfigMutation::new(MODULE);
        assert!(materialize(&config, &root, &mut pending).is_err());
        pending.rollback().unwrap();
        assert!(!properties.exists() && !allowlist.exists());
        fs::remove_dir(&permissions).unwrap();

        let mut pending = ManagedConfigMutation::new(MODULE);
        materialize(&config, &root, &mut pending).unwrap();
        pending.commit();
        assert_eq!(fs::read(&allowlist).unwrap(), b"[]\r\n");
        assert_eq!(fs::read(&permissions).unwrap(), b"[]\r\n");

        let native = br#"[{"permission":"visitor","xuid":"42"}]"#;
        fs::write(&permissions, native).unwrap();
        for saved in ["null", r#"[{"name":"test fixture"}]"#] {
            fs::write(&allowlist, saved).unwrap();
            let mut pending = ManagedConfigMutation::new(MODULE);
            materialize(&config, &root, &mut pending).unwrap();
            pending.commit();
            assert_eq!(fs::read_to_string(&allowlist).unwrap(), saved);
            assert_eq!(fs::read(&permissions).unwrap(), native);
        }
        fs::remove_dir_all(root).unwrap();
    }
}
