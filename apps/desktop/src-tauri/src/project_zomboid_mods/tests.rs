#![cfg(test)]

use super::*;

#[test]
fn resolves_items_across_game_and_independent_steamcmd_caches() {
    let root = make_temp_root("multiple-caches");
    let install_root = root.join("server-files").join("projectzomboid");
    let steamcmd_root = root.join("separate-tools").join("steamcmd");
    for (cache_root, item_id, mod_id) in [
        (&install_root, "3000000001", "GameCacheMod"),
        (&steamcmd_root, "3000000002", "SteamCmdCacheMod"),
    ] {
        let mod_root = cache_root
            .join("steamapps/workshop/content/108600")
            .join(item_id)
            .join("Contents/mods")
            .join(mod_id);
        fs::create_dir_all(mod_root.join("media/maps").join(mod_id))
            .expect("create local cache mod");
        fs::write(mod_root.join("mod.info"), format!("id={mod_id}\n"))
            .expect("write local mod metadata");
    }

    let snapshot = read_project_zomboid_workshop_mods_snapshot(
        &install_root,
        &root.join("config/instance.json"),
        &steamcmd_root,
        108600,
        &[
            String::from("3000000001"),
            String::from("3000000002"),
            String::from("3000000003"),
        ],
    );
    assert!(snapshot.workshop_root_exists);
    assert_eq!(snapshot.items[0].status, "installed");
    assert_eq!(snapshot.items[1].status, "installed");
    assert_eq!(
        snapshot.items[1].mods[0].mod_id.as_deref(),
        Some("SteamCmdCacheMod")
    );
    assert_eq!(snapshot.items[1].mods[0].map_ids, ["SteamCmdCacheMod"]);
    assert!(Path::new(&snapshot.items[1].item_path).starts_with(&steamcmd_root));
    assert_eq!(snapshot.items[2].status, "missing_item");
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn resolves_fallback_when_game_cache_is_absent() {
    let root = make_temp_root("fallback-only");
    let install_root = root.join("server-files").join("projectzomboid");
    let steamcmd_root = root.join("tools").join("steamcmd");
    let workshop_root = steamcmd_root.join("steamapps/workshop/content/108600");
    fs::create_dir_all(workshop_root.join("3000000001/Contents/mods/Example"))
        .expect("create fallback mod");
    fs::write(
        workshop_root.join("3000000001/Contents/mods/Example/mod.info"),
        "id=Example\n",
    )
    .expect("write fallback metadata");

    let snapshot = read_project_zomboid_workshop_mods_snapshot(
        &install_root,
        &root.join("config/instance.json"),
        &steamcmd_root,
        108600,
        &[String::from("3000000001")],
    );
    assert_eq!(Path::new(&snapshot.workshop_root), workshop_root);
    assert_eq!(snapshot.items[0].status, "installed");
    fs::remove_dir_all(root).expect("remove fixture");
}

fn make_temp_root(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "langame-pz-mods-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&path).expect("create temp root");
    path
}

#[test]
fn reads_local_workshop_mod_ids_and_map_ids() {
    let root = make_temp_root("basic");
    let install_root = root.join("projectzomboid");
    let item_root = install_root
        .join("steamapps")
        .join("workshop")
        .join("content")
        .join("108600")
        .join("2945221351");
    let tile_pack_root = item_root.join("Contents").join("mods").join("TilePack");
    let weapons_root = item_root
        .join("Contents")
        .join("mods")
        .join("SimpleWeapons");
    fs::create_dir_all(tile_pack_root.join("media").join("maps").join("RavenCreek"))
        .expect("create tile pack map");
    fs::create_dir_all(weapons_root.join("42")).expect("create versioned mod");
    fs::write(
        tile_pack_root.join("mod.info"),
        "name=Raven Creek Tiles\nid=RavenCreekTilePack\n",
    )
    .expect("write tile pack mod info");
    fs::write(
        weapons_root.join("42").join("mod.info"),
        "name=Simple Weapons\nid=SimpleWeapons\n",
    )
    .expect("write weapons mod info");

    let snapshot = read_project_zomboid_workshop_mods_snapshot(
        &install_root,
        &root.join("config/instance.json"),
        &root.join("steamcmd"),
        108600,
        &[String::from("2945221351")],
    );

    assert!(snapshot.workshop_root_exists);
    assert_eq!(snapshot.items.len(), 1);
    assert_eq!(snapshot.items[0].status, "installed");
    assert_eq!(snapshot.items[0].mods.len(), 2);
    let raven_creek_mod = snapshot.items[0]
        .mods
        .iter()
        .find(|item| item.mod_id.as_deref() == Some("RavenCreekTilePack"))
        .expect("raven creek mod");
    let simple_weapons_mod = snapshot.items[0]
        .mods
        .iter()
        .find(|item| item.mod_id.as_deref() == Some("SimpleWeapons"))
        .expect("simple weapons mod");
    assert_eq!(raven_creek_mod.map_ids, vec![String::from("RavenCreek")]);
    assert_eq!(
        raven_creek_mod.mod_id.as_deref(),
        Some("RavenCreekTilePack")
    );
    assert_eq!(simple_weapons_mod.mod_id.as_deref(), Some("SimpleWeapons"));

    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn decodes_gbk_mod_info_names() {
    let root = make_temp_root("gbk");
    let install_root = root.join("projectzomboid");
    let mod_root = install_root
        .join("steamapps")
        .join("workshop")
        .join("content")
        .join("108600")
        .join("2945221351")
        .join("Contents")
        .join("mods")
        .join("ChineseMap");
    fs::create_dir_all(mod_root.join("media").join("maps").join("CNMap")).expect("create mod map");
    fs::write(
        mod_root.join("mod.info"),
        [
            0x6E, 0x61, 0x6D, 0x65, 0x3D, 0xD6, 0xD0, 0xCE, 0xC4, 0xB5, 0xD8, 0xCD, 0xBC, 0x0A,
            0x69, 0x64, 0x3D, 0x43, 0x68, 0x69, 0x6E, 0x65, 0x73, 0x65, 0x4D, 0x61, 0x70, 0x0A,
        ],
    )
    .expect("write gbk mod info");

    let snapshot = read_project_zomboid_workshop_mods_snapshot(
        &install_root,
        &root.join("config/instance.json"),
        &root.join("steamcmd"),
        108600,
        &[String::from("2945221351")],
    );

    assert_eq!(
        snapshot.items[0].mods[0].mod_name.as_deref(),
        Some("\u{4e2d}\u{6587}\u{5730}\u{56fe}")
    );

    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn prefers_versioned_mod_info_when_present() {
    let root = make_temp_root("versioned");
    let install_root = root.join("projectzomboid");
    let mod_root = install_root
        .join("steamapps")
        .join("workshop")
        .join("content")
        .join("108600")
        .join("3000000000")
        .join("Contents")
        .join("mods")
        .join("VersionedMod");
    fs::create_dir_all(
        mod_root
            .join("42")
            .join("media")
            .join("maps")
            .join("Dir42Map"),
    )
    .expect("create versioned map");
    fs::write(mod_root.join("mod.info"), "name=Legacy\nid=LegacyId\n")
        .expect("write root mod info");
    fs::write(
        mod_root.join("42").join("mod.info"),
        "name=Build 42\nid=Build42Id\n",
    )
    .expect("write build 42 mod info");

    let snapshot = read_project_zomboid_workshop_mods_snapshot(
        &install_root,
        &root.join("config/instance.json"),
        &root.join("steamcmd"),
        108600,
        &[String::from("3000000000")],
    );

    assert_eq!(snapshot.items[0].mods.len(), 1);
    assert_eq!(
        snapshot.items[0].mods[0].mod_id.as_deref(),
        Some("Build42Id")
    );
    assert_eq!(
        snapshot.items[0].mods[0].map_ids,
        vec![String::from("Dir42Map")]
    );

    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn workshop_metadata_and_maps_follow_the_same_installed_build() {
    use std::io::Write;

    let root = make_temp_root("version-selection");
    let install = root.join("server");
    let mod_dir = install.join("steamapps/workshop/content/108600/3000000000/mods/Example");
    let config = root.join("instance/config/instance.json");
    let log = config
        .parent()
        .unwrap()
        .join("runtime-home/Zomboid/server-console.txt");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::create_dir_all(install.join("java")).unwrap();
    let jar = fs::File::create(install.join("java/projectzomboid.jar")).unwrap();
    let mut zip = zip::ZipWriter::new(jar);
    zip.start_file(
        "zombie/GitVersion.class",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(b"\x00\x0a123456abcd").unwrap();
    zip.finish().unwrap();

    for (folder, id) in [
        ("", "Legacy"),
        ("42", "Base"),
        ("42.9", "Older"),
        ("42.21", "Current"),
        ("42.24", "Newer"),
        ("43", "Future"),
        ("backup", "Unrelated"),
    ] {
        let path = mod_dir.join(folder);
        fs::create_dir_all(path.join("media/maps").join(id)).unwrap();
        fs::write(path.join("mod.info"), format!("id={id}\n")).unwrap();
    }
    fs::create_dir_all(mod_dir.join("common/media/maps/Shared")).unwrap();
    fs::create_dir_all(mod_dir.join("common/media/maps/current")).unwrap();

    let scan = || {
        read_project_zomboid_workshop_mods_snapshot(
            &install,
            &config,
            &root.join("steamcmd"),
            108600,
            &["3000000000".into()],
        )
        .items
        .remove(0)
        .mods
        .remove(0)
    };
    fs::write(
        &log,
        "LOG : General f:0> version=42.23.0 123456abcd integrity=pending demo=false\n",
    )
    .unwrap();
    let current = scan();
    assert_eq!(current.mod_id.as_deref(), Some("Current"));
    assert_eq!(current.map_ids, ["Current", "Shared"]);
    assert!(Path::new(&current.mod_path).ends_with("42.21"));

    fs::write(&log, "LOG : General f:0> version=42.23.0 ffffffaabb\n").unwrap();
    let stale = scan();
    assert_eq!(stale.status, "unresolved_version");
    assert!(stale.mod_id.is_none() && stale.map_ids.is_empty());

    fs::remove_file(log).unwrap();
    assert_eq!(scan().status, "unresolved_version");
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn legacy_builds_do_not_load_common_or_future_version_maps() {
    let root = make_temp_root("legacy-layout");
    for (folder, id) in [("", "Legacy"), ("common", "Shared"), ("42.21", "Current")] {
        let path = root.join(folder);
        fs::create_dir_all(path.join("media/maps").join(id)).unwrap();
        fs::write(path.join("mod.info"), format!("id={id}\n")).unwrap();
    }
    let legacy = read_local_mod_spec(&root, Build::parse("41.78"));
    assert_eq!(legacy.mod_id.as_deref(), Some("Legacy"));
    assert_eq!(legacy.map_ids, ["Legacy"]);
    fs::remove_file(root.join("common/mod.info")).unwrap();
    let future_only = read_local_mod_spec(&root, Build::parse("42.20"));
    assert!(future_only.mod_id.is_none() && future_only.map_ids.is_empty());
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn reports_missing_workshop_root_and_missing_item() {
    let root = make_temp_root("missing");
    let install_root = root.join("projectzomboid");
    fs::create_dir_all(&install_root).expect("create install root");

    let missing_root_snapshot = read_project_zomboid_workshop_mods_snapshot(
        &install_root,
        &root.join("config/instance.json"),
        &root.join("steamcmd"),
        108600,
        &[String::from("3012345678")],
    );
    assert!(!missing_root_snapshot.workshop_root_exists);
    assert_eq!(
        missing_root_snapshot.items[0].status,
        "missing_workshop_root"
    );

    let workshop_root = install_root
        .join("steamapps")
        .join("workshop")
        .join("content")
        .join("108600");
    fs::create_dir_all(&workshop_root).expect("create workshop root");
    let missing_item_snapshot = read_project_zomboid_workshop_mods_snapshot(
        &install_root,
        &root.join("config/instance.json"),
        &root.join("steamcmd"),
        108600,
        &[String::from("3012345678")],
    );
    assert!(missing_item_snapshot.workshop_root_exists);
    assert_eq!(missing_item_snapshot.items[0].status, "missing_item");

    fs::remove_dir_all(root).expect("remove fixture");
}
