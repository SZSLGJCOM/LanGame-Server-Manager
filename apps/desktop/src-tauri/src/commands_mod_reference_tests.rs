#![cfg(test)]

use super::*;

#[test]
fn modrinth_reference_parser_rejects_unicode_invalid_references_without_panicking() {
    for reference in [
        "https://中.example/mod/test",
        "mr:😀😀",
        "https://😀.example/mod/test",
    ] {
        assert!(extract_modrinth_project_reference(reference).is_none());
    }
}

#[test]
fn minecraft_modrinth_does_not_guess_the_instance_loader_or_version() {
    let manifest = include_str!("../../../../modules/minecraft/module.toml");
    let source = module_mods_spec_from_manifest(manifest)
        .unwrap()
        .source
        .unwrap();
    assert!(source.loaders.is_empty());
    assert!(source.game_versions.is_empty());
}

#[test]
fn curseforge_reference_parser_reads_project_id_and_slug() {
    assert_eq!(
        extract_curseforge_project_id_from_reference("https://www.curseforge.com/projects/1346144")
            .as_deref(),
        Some("1346144")
    );
    assert_eq!(
        extract_curseforge_project_id_from_reference(
            "https://www.curseforge.com/ark-survival-ascended/mods/example?projectId=1346144"
        )
        .as_deref(),
        Some("1346144")
    );
    assert_eq!(
        extract_curseforge_mod_slug(
            "https://www.curseforge.com/ark-survival-ascended/mods/devkitlivemodtesting/files/6614383"
        )
        .as_deref(),
        Some("devkitlivemodtesting")
    );
    let enablement = module_mods_spec_from_manifest(include_str!(
        "../../../../modules/arksurvivalascended/module.toml"
    ))
    .unwrap()
    .enablement
    .unwrap();
    let resolve = |reference: &str| {
        crate::commands::commands_mods::resolve_one_manual_mod_reference(&enablement, reference)
    };
    let aliases =
        normalize_manual_mod_references(vec!["cf:1346144 CurseForge:1346144".into()]).unwrap();
    assert_eq!(aliases.len(), 2);
    for alias in aliases {
        assert_eq!(resolve(&alias).unwrap(), "1346144");
    }
    for invalid in [
        "0",
        "4294967296",
        "https://www.curseforge.com/minecraft/mc-mods/example?projectId=1346144",
    ] {
        assert!(resolve(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn thunderstore_reference_parser_reads_package_urls() {
    let community_url = "https://thunderstore.io/c/valheim/p/ValheimModding/Jotunn/";
    let legacy_url = "https://thunderstore.io/package/denikson/BepInExPack_Valheim/";

    let community =
        extract_thunderstore_package_reference(community_url).expect("community package url");
    assert_eq!(community.namespace, "ValheimModding");
    assert_eq!(community.package, "Jotunn");
    assert_eq!(community.version, None);

    let legacy = extract_thunderstore_package_reference(legacy_url).expect("legacy package url");
    assert_eq!(legacy.namespace, "denikson");
    assert_eq!(legacy.package, "BepInExPack_Valheim");
    let pinned = extract_thunderstore_package_reference(
        "https://thunderstore.io/c/valheim/p/ValheimModding/Jotunn/2.30.1/",
    )
    .unwrap();
    assert_eq!(pinned.version.as_deref(), Some("2.30.1"));
    assert!(
        extract_thunderstore_package_reference("https://evilthunderstore.io/p/Author/Plugin/")
            .is_none()
    );
    assert!(
        extract_thunderstore_package_reference(
            "https://thunderstore.io/p/Author/Plugin/not-a-version/"
        )
        .is_none()
    );

    assert!(
        extract_thunderstore_package_reference("https://www.nexusmods.com/7daystodie/mods/123")
            .is_none()
    );
}

#[test]
fn thunderstore_mod_manager_references_keep_the_pinned_identity_and_trusted_repository() {
    let raw = "ror2mm://v1/install/thunderstore.io/BepInEx/BepInExPack_V_Rising/1.733.2/";
    let canonical = "https://thunderstore.io/package/BepInEx/BepInExPack_V_Rising/1.733.2/";
    assert_eq!(
        normalize_manual_mod_references(vec![raw.into(), canonical.into()]).unwrap(),
        [canonical]
    );
    let parsed = extract_thunderstore_package_reference(raw).unwrap();
    assert_eq!(parsed.namespace, "BepInEx");
    assert_eq!(parsed.package, "BepInExPack_V_Rising");
    assert_eq!(parsed.version.as_deref(), Some("1.733.2"));
    for invalid in [
        "ror2mm://v1/install/evil.example/Author/Plugin/1.0.0/",
        "ror2mm://v1/install/thunderstore.io/Author/Plugin/1.0.0/?url=https://evil.example",
        "ror2mm://v1/install/thunderstore.io/Author/Plugin/not-a-version/",
        "ror2mm://v1/install/thunderstore.io/Author/Plugin/4294967296.0.0/",
        "ror2mm://user@v1/install/thunderstore.io/Author/Plugin/1.0.0/",
        "ror2mm://v2/install/thunderstore.io/Author/Plugin/1.0.0/",
        "ror2mm://v1/install//thunderstore.io/Author/Plugin/1.0.0/",
    ] {
        assert!(
            extract_thunderstore_package_reference(invalid).is_none(),
            "{invalid}"
        );
        assert!(
            normalize_manual_mod_references(vec![invalid.into()]).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn modrinth_reference_parser_reads_project_urls_and_filters() {
    let url = "https://modrinth.com/mod/fabric-api/version/0.128.2?loader=fabric&version=1.21.1";
    let parsed = extract_modrinth_project_reference(url).expect("modrinth project url");
    assert_eq!(parsed.project, "fabric-api");
    assert_eq!(parsed.loaders, vec![String::from("fabric")]);
    assert_eq!(parsed.game_versions, vec![String::from("1.21.1")]);

    let api =
        extract_modrinth_project_reference("https://api.modrinth.com/v2/project/P7dR8mSH/version")
            .expect("modrinth api project url");
    assert_eq!(api.project, "P7dR8mSH");

    let prefixed =
        extract_modrinth_project_reference("modrinth:fabric-api").expect("prefixed slug");
    assert_eq!(prefixed.project, "fabric-api");
    assert!(extract_modrinth_project_reference("https://thunderstore.io/c/valheim/").is_none());
}

#[test]
fn modrinth_download_selection_prefers_release_primary_file() {
    let versions = vec![
        ModrinthProjectVersion {
            dependencies: Vec::new(),
            project_id: String::from("P7dR8mSH"),
            name: String::from("Beta"),
            version_number: String::from("2.0.0-beta"),
            version_type: Some(String::from("beta")),
            status: Some(String::from("listed")),
            files: vec![ModrinthVersionFile {
                url: String::from("https://cdn.modrinth.com/beta.jar"),
                filename: String::from("beta.jar"),
                size: 0,
                hashes: HashMap::from([(
                    String::from("sha1"),
                    String::from("da39a3ee5e6b4b0d3255bfef95601890afd80709"),
                )]),
                primary: true,
                file_type: None,
            }],
        },
        ModrinthProjectVersion {
            dependencies: Vec::new(),
            project_id: String::from("P7dR8mSH"),
            name: String::from("Release"),
            version_number: String::from("1.0.0"),
            version_type: Some(String::from("release")),
            status: Some(String::from("listed")),
            files: vec![
                ModrinthVersionFile {
                    url: String::from("https://cdn.modrinth.com/release-sources.jar"),
                    filename: String::from("release-sources.jar"),
                    size: 0,
                    hashes: HashMap::from([(
                        String::from("sha1"),
                        String::from("da39a3ee5e6b4b0d3255bfef95601890afd80709"),
                    )]),
                    primary: true,
                    file_type: Some(String::from("sources-jar")),
                },
                ModrinthVersionFile {
                    url: String::from("https://cdn.modrinth.com/release.jar"),
                    filename: String::from("release.jar"),
                    size: 0,
                    hashes: HashMap::from([(
                        String::from("sha1"),
                        String::from("da39a3ee5e6b4b0d3255bfef95601890afd80709"),
                    )]),
                    primary: false,
                    file_type: None,
                },
            ],
        },
    ];

    let (version, file) = select_modrinth_download_file(&versions).expect("selected file");
    assert_eq!(version.version_number, "1.0.0");
    assert_eq!(file.filename, "release.jar");
}
