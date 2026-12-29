#![cfg(test)]

use super::*;

#[test]
fn save_import_spaceengineers_preserves_other_worlds_and_all_native_files() {
    let mut fixture = fixture("spaceengineers", json!({"world_name":"Station & Ship"}));
    put(
        &fixture.source,
        "Sandbox.sbc",
        b"<?xml version=\"1.0\"?><MyObjectBuilder_Checkpoint />",
    );
    put(&fixture.source, "SANDBOX_0_0_0_.sbsB5", b"binary sector");
    put(&fixture.source, "Backup/previous/Sandbox.sbc", b"previous");
    put(&fixture.source, "Planet.vx2", b"voxels");
    let target = &fixture.context.target;
    put(target, "LastSession.sbl", b"target selector");
    put(target, "Other/Sandbox.sbc", b"other world");
    assert!(preview(&fixture.context, &fixture.source).is_err());
    put(
        &fixture.source,
        "SANDBOX_0_0_0_.sbs",
        b"<MyObjectBuilder_Checkpoint />",
    );
    assert!(preview(&fixture.context, &fixture.source).is_err());
    put(
        &fixture.source,
        "SANDBOX_0_0_0_.sbs",
        b"<MyObjectBuilder_Sector />",
    );
    assert!(preview(&fixture.context, &fixture.source).is_ok());
    put(target, "Unrelated.txt", b"unrelated");
    for invalid in ["lastsession.sbl", "ViewedContent.sbl", "Unrelated.txt"] {
        fixture
            .context
            .settings
            .insert("world_name".into(), json!(invalid));
        assert!(preview(&fixture.context, &fixture.source).is_err());
    }
    fixture
        .context
        .settings
        .insert("world_name".into(), json!("Station & Ship"));
    for invalid in ["", "<ServerSettings />"] {
        put(&fixture.source, "Sandbox_config.sbc", invalid);
        assert!(preview(&fixture.context, &fixture.source).is_err());
    }
    put(
        &fixture.source,
        "Sandbox_config.sbc",
        concat!(
            "<MyObjectBuilder_WorldConfiguration><Mods>",
            "<ModItem><PublishedFileId>42</PublishedFileId><PublishedServiceName>Steam</PublishedServiceName></ModItem>",
            "<ModItem><PublishedFileId>17</PublishedFileId><PublishedServiceName>mod.io</PublishedServiceName></ModItem>",
            "</Mods></MyObjectBuilder_WorldConfiguration>"
        ),
    );
    let previous =
        b"<MyObjectBuilder_WorldConfiguration><Mods /></MyObjectBuilder_WorldConfiguration>";
    put(target, "Station & Ship/Sandbox_config.sbc", previous);
    let original = io::inventory(&fixture.source, None).unwrap();
    let checked = fixture.preview();
    let result = fixture.import(&checked.fingerprint).unwrap();
    let backup = Path::new(&result.safeguard_backup_path).join("saves/Station & Ship");
    assert_eq!(
        fs::read(backup.join("Sandbox_config.sbc")).unwrap(),
        previous
    );
    assert_eq!(
        io::inventory(&target.join("Station & Ship"), None).unwrap(),
        original
    );
    assert_eq!(
        fs::read(target.join("LastSession.sbl")).unwrap(),
        b"target selector"
    );
    assert_eq!(
        fs::read(target.join("Other/Sandbox.sbc")).unwrap(),
        b"other world"
    );
    put(
        &fixture.source,
        "SpaceEngineers-Dedicated.cfg",
        b"private server settings",
    );
    assert!(preview(&fixture.context, &fixture.source).is_err());
}

#[test]
fn save_import_garrysmod_replaces_one_persistence_page_without_addon_data() {
    let fixture = fixture(
        "garrysmod",
        json!({
            "game_mode":"sandbox", "map":"gm_construct", "sbox_persist":"city_one"
        }),
    );
    let page = "gm_construct_city_one.txt";
    let original = br#"{"Constraints":[],"Entities":{"12":{"Class":"prop_physics"}}}"#;
    put(&fixture.source, page, original);
    put(&fixture.source, "gm_construct_city_two.txt", b"unselected");
    put(&fixture.source, "sv.db", b"external database");
    let data = &fixture.context.target;
    put(data, "persist/gm_construct_city_one.txt", b"old page");
    put(data, "persist/gm_construct_city_two.txt", b"second page");
    put(data, "addon/state.json", b"private");
    let preview = fixture.preview();
    assert_eq!(preview.file_count, 1);
    assert_eq!(
        Path::new(&preview.changes[0].path),
        data.join("persist").join(page)
    );
    let result = fixture.import(&preview.fingerprint).unwrap();
    assert_eq!(fs::read(data.join("persist").join(page)).unwrap(), original);
    assert_eq!(
        fs::read(data.join("persist/gm_construct_city_two.txt")).unwrap(),
        b"second page"
    );
    assert_eq!(fs::read(data.join("addon/state.json")).unwrap(), b"private");
    assert!(!data.join("sv.db").exists());
    assert_eq!(
        fs::read(
            Path::new(&result.safeguard_backup_path)
                .join("saves/persist")
                .join(page)
        )
        .unwrap(),
        b"old page"
    );
}

#[test]
fn save_import_garrysmod_requires_a_matching_page_and_native_tables() {
    let mut fixture = fixture(
        "garrysmod",
        json!({
            "game_mode":"sandbox", "map":"gm_construct", "sbox_persist":"city"
        }),
    );
    let page = "gm_construct_city.txt";
    for payload in [
        r#"{"Entities":[]}"#,
        r#"{"Constraints":false,"Entities":[]}"#,
        r#"{"Constraints":[],"Entities":{"3":{"Class":""}}}"#,
        r#"{"Constraints":[{}],"Entities":[]}"#,
        "not a page",
    ] {
        put(&fixture.source, page, payload);
        assert!(preview(&fixture.context, &fixture.source).is_err());
    }
    let oversized = format!(
        r#"{{"Constraints":[],"Entities":[],"comment":"{}"}}"#,
        "a".repeat(1024 * 1024)
    );
    put(&fixture.source, page, oversized);
    assert!(preview(&fixture.context, &fixture.source).is_err());
    put(
        &fixture.source,
        page,
        br#"{"Constraints":[],"Entities":[]}"#,
    );
    let checked = fixture.preview();
    for (key, value) in [
        ("sbox_persist", ""),
        ("sbox_persist", "../city"),
        ("map", "gm_flatgrass"),
        ("game_mode", "terrortown"),
    ] {
        let old = fixture
            .context
            .settings
            .insert(key.into(), json!(value))
            .unwrap();
        assert!(preview(&fixture.context, &fixture.source).is_err());
        assert!(fixture.import(&checked.fingerprint).is_err());
        fixture.context.settings.insert(key.into(), old);
    }
}

fn bedrock_world(root: &Path) {
    // Bedrock's little-endian storage version and payload size, followed by
    // an unnamed NBT compound. The database bytes are opaque to the importer.
    put(root, "level.dat", b"\x0a\0\0\0\x04\0\0\0\x0a\0\0\0");
    put(root, "db/CURRENT", b"MANIFEST-000002\n");
    put(root, "db/MANIFEST-000002", b"manifest");
    put(root, "db/000003.log", b"new world");
}

#[test]
fn save_import_bedrock_replaces_only_the_configured_world_and_preserves_the_source() {
    let fixture = fixture("minecraftbedrock", json!({"level_name":"Bedrock level"}));
    bedrock_world(&fixture.source);
    put(&fixture.source, "levelname.txt", b"External world");
    for (kind, id) in [
        ("resource_packs", "900e17a7-f76e-412b-ae72-78721a760c70"),
        ("behavior_packs", "af8995b0-524f-4bb7-98e7-69490e14c12e"),
    ] {
        let manifest = format!("{kind}/local/manifest.json");
        put(
            &fixture.source,
            &manifest,
            json!({"header":{"uuid":id,"version":[1,0,0]}}).to_string(),
        );
        put(
            &fixture.source,
            format!("world_{kind}.json"),
            json!([{"pack_id":id,"version":[1,0,0]}]).to_string(),
        );
        put(&fixture.context.install, &manifest, b"server-wide pack");
    }
    put(
        &fixture.source,
        "behavior_packs/local/scripts/main.js",
        b"export {};",
    );
    let worlds = &fixture.context.target;
    put(worlds, "Bedrock level/db/000009.ldb", b"old world");
    put(
        worlds,
        "Bedrock level/behavior_packs/old/manifest.json",
        b"old pack",
    );
    let previous = io::inventory(&worlds.join("Bedrock level"), None).unwrap();
    put(worlds, "Keep/db/000003.log", b"another world");
    put(
        &fixture.context.install,
        "permissions.json",
        b"target permissions",
    );
    let server = io::inventory(&fixture.context.install, None).unwrap();
    let before = io::inventory(&fixture.source, None).unwrap();
    let preview = fixture.preview();
    assert_eq!(preview.changes.len(), 1);
    assert_eq!(
        Path::new(&preview.changes[0].path),
        worlds.join("Bedrock level")
    );
    let result = fixture.import(&preview.fingerprint).unwrap();
    assert_eq!(result.copied_file_count, before.files);
    assert_eq!(
        io::inventory(&worlds.join("Bedrock level"), None).unwrap(),
        before
    );
    assert_eq!(io::inventory(&fixture.source, None).unwrap(), before);
    assert_eq!(
        fs::read(worlds.join("Keep/db/000003.log")).unwrap(),
        b"another world"
    );
    assert_eq!(
        io::inventory(&fixture.context.install, None).unwrap(),
        server
    );
    let backup = Path::new(&result.safeguard_backup_path).join("saves/Bedrock level");
    assert_eq!(io::inventory(&backup, None).unwrap(), previous);
}

#[test]
fn save_import_bedrock_rejects_mixed_editions_incomplete_databases_and_unsafe_targets() {
    let mut fixture = fixture("minecraftbedrock", json!({"level_name":"Test"}));
    bedrock_world(&fixture.source);
    let world = &fixture.source;
    let rejected = |context: &Context| assert!(preview(context, world).is_err());
    let checked = fixture.preview();
    for name in ["../outside", "NUL", "Other"] {
        fixture
            .context
            .settings
            .insert("level_name".into(), json!(name));
        assert!(fixture.import(&checked.fingerprint).is_err());
        if name != "Other" {
            rejected(&fixture.context);
        }
    }
    put(world, "region/r.0.0.mca", b"java region");
    rejected(&fixture.context);
    fixture.context.record.summary.module_id = "minecraft".into();
    rejected(&fixture.context);
    fs::remove_file(world.join("db/CURRENT")).unwrap();
    rejected(&fixture.context);
    put(world, "db/CURRENT", b"MANIFEST-000002\n");
    fixture.context.record.summary.module_id = "minecraftbedrock".into();
    fs::remove_file(world.join("region/r.0.0.mca")).unwrap();
    fs::remove_dir(world.join("region")).unwrap();
    put(world, "level.dat", b"\x1f\x8b\x08java world");
    rejected(&fixture.context);
    bedrock_world(world);
    for pointer in ["../level.dat\n", "MANIFEST-000123\n", "MANIFEST-000002"] {
        put(world, "db/CURRENT", pointer);
        rejected(&fixture.context);
    }
    put(world, "db/CURRENT", b"MANIFEST-000002\n");
    fs::remove_file(world.join("db/000003.log")).unwrap();
    rejected(&fixture.context);
    put(world, "db/000004.ldb", b"sorted table");
    assert!(preview(&fixture.context, world).is_ok());
    for name in [
        "allowlist.json",
        "permissions.json",
        "keys/server_identity",
        "packetlimitconfig.json",
    ] {
        put(world, name, b"server data");
        rejected(&fixture.context);
        fs::remove_file(world.join(name)).unwrap();
        if name.starts_with("keys/") {
            fs::remove_dir(world.join("keys")).unwrap();
        }
    }
    fixture
        .context
        .settings
        .insert("level_name".into(), json!(" Leading Space"));
    let checked = fixture.preview();
    assert_eq!(
        Path::new(&checked.changes[0].path),
        fixture.context.target.join(" Leading Space")
    );
}
