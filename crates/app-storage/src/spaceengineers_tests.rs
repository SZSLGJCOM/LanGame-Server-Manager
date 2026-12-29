#![cfg(test)]

use super::*;

#[test]
fn keeps_native_lists_and_unknown_session_fields_without_accumulating_keys() {
    let native = concat!(
        "\u{feff}<?xml version=\"1.0\"?>\r\n<MyConfigDedicated xmlns:xsi=\"urn:test\">",
        "<!-- keep --><Administrators><unsignedLong>100</unsignedLong></Administrators>",
        "<SessionSettings><GameMode>Creative</GameMode><Extra>1</Extra></SessionSettings>",
        "<ServerName>Old</ServerName><Plugins><string>custom</string></Plugins>",
        "<AutodetectDependencies>false</AutodetectDependencies>",
        "<Mods/><ServerPasswordHash>preserve</ServerPasswordHash>",
        "</MyConfigDedicated>"
    );
    let rendered = concat!(
        "<MyConfigDedicated><ServerName>北 &amp; 南</ServerName>",
        "<SessionSettings><GameMode>Survival</GameMode><MaxPlayers>8</MaxPlayers></SessionSettings>",
        "<ServerPort>30000</ServerPort></MyConfigDedicated>"
    );
    let merged = merge(native, rendered, ROOT).unwrap();
    assert!(merged.starts_with(native.split_once("<SessionSettings>").unwrap().0));
    for expected in [
        "<GameMode>Survival</GameMode>",
        "<Extra>1</Extra>",
        "<MaxPlayers>8</MaxPlayers>",
        "<ServerName>北 &amp; 南</ServerName>",
        "<ServerPort>30000</ServerPort>",
        "<Plugins><string>custom</string></Plugins>",
        "<AutodetectDependencies>false</AutodetectDependencies>",
        "<Mods/><ServerPasswordHash>preserve</ServerPasswordHash>",
    ] {
        assert!(merged.contains(expected), "{expected}");
    }
    assert!(!merged.contains("Creative"));
    assert_eq!(merge(&merged, rendered, ROOT).unwrap(), merged);
}

#[test]
fn rejects_malformed_or_ambiguous_native_configuration() {
    let rendered = "<MyConfigDedicated><ServerName>new</ServerName></MyConfigDedicated>";
    for invalid in [
        "<invalid/>",
        "<MyConfigDedicated><ServerName></MyConfigDedicated>",
        "<MyConfigDedicated/><MyConfigDedicated/>",
        "<MyConfigDedicated><ServerName/><ServerName/></MyConfigDedicated>",
        "<!DOCTYPE unexpected><MyConfigDedicated/>",
    ] {
        assert!(merge(invalid, rendered, ROOT).is_err(), "{invalid}");
    }
}

#[test]
fn resolves_only_the_selected_checkpoint_and_never_replaces_an_incomplete_world() {
    let root = std::env::temp_dir().join(format!("lgsm-se-{}", uuid::Uuid::new_v4()));
    let saves = root.join("Saves");
    fs::create_dir_all(&saves).unwrap();
    let name = "北 & 南";
    let world = saves.join(name);
    let template = concat!(
        "<MyConfigDedicated><LoadWorld />",
        "<PremadeCheckpointPath>Star System</PremadeCheckpointPath></MyConfigDedicated>"
    );
    fs::write(saves.join("LastSession.sbl"), b"another world").unwrap();
    for unsafe_name in [
        "",
        "..",
        "Other/World",
        "NUL",
        " World",
        "World.",
        "lastsession.sbl",
        "ViewedContent.SBL",
    ] {
        assert!(select_world(&saves, unsafe_name).is_err());
    }
    assert_eq!(select_world(&saves, name).unwrap(), None);
    let install = root.join("Space & Engineers");
    let created = resolve_paths(template, &install, None).unwrap();
    assert!(created.contains("<LoadWorld />"));
    assert!(created.contains("Space &amp; Engineers"));
    assert!(created.contains("Star System</PremadeCheckpointPath>"));
    fs::create_dir(&world).unwrap();
    assert!(select_world(&saves, name).is_err());
    fs::write(world.join("Sandbox.sbc"), b"checkpoint").unwrap();
    assert!(select_world(&saves, name).is_err());
    fs::write(world.join("SANDBOX_0_0_0_.sbsB5"), b"cache").unwrap();
    assert!(select_world(&saves, name).is_err());
    fs::write(world.join("SANDBOX_0_0_0_.sbs"), b"sector").unwrap();
    assert_eq!(select_world(&saves, name).unwrap().as_ref(), Some(&world));
    let config = world.join("Sandbox_config.sbc");
    fs::write(&config, b"").unwrap();
    assert!(select_world(&saves, name).is_err());
    let rules =
        b"<MyObjectBuilder_WorldConfiguration><Mods /></MyObjectBuilder_WorldConfiguration>";
    fs::write(&config, rules).unwrap();
    let selected = select_world(&saves, name).unwrap();
    assert_eq!(selected.as_deref(), Some(world.as_path()));
    let loaded = resolve_paths(template, &install, selected.as_deref()).unwrap();
    assert!(loaded.contains("北 &amp; 南</LoadWorld>"));
    assert!(!loaded.contains("another world"));
    assert_eq!(fs::read(world.join("Sandbox.sbc")).unwrap(), b"checkpoint");
    assert_eq!(fs::read(config).unwrap(), rules);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(root).unwrap();
}
