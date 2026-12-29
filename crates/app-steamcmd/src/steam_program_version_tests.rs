use super::*;

#[test]
fn prefetched_query_rechecks_added_or_removed_shared_owners() {
    let installed = |ids: &[u32]| SteamStartupVersion {
        app: 42,
        branch: None,
        apps: ids
            .iter()
            .map(|&id| {
                (
                    id,
                    InstalledApp {
                        build: 17,
                        depots: BTreeMap::from([(51, 89)]),
                    },
                )
            })
            .collect(),
    };
    let failed = || {
        Some(StartupProgramQuery(ProviderQuery::Steam {
            requested: BTreeSet::from([42, 1007]),
            branch: None,
            public: Err(SteamCmdError::SteamCmdCommandFailed {
                output_excerpt: "shared owner 1007 unavailable".into(),
            }),
        }))
    };

    assert!(matches!(
        installed(&[42, 1007]).prefetched_public(failed()),
        Some(Err(SteamCmdError::SteamCmdCommandFailed { .. }))
    ));
    assert!(installed(&[42]).prefetched_public(failed()).is_none());
    assert!(
        installed(&[42, 1007, 1008])
            .prefetched_public(failed())
            .is_none()
    );
}

#[test]
fn upstream_public_build_and_each_mounted_depot_must_match() {
    let main = InstalledApp {
        build: 17,
        depots: BTreeMap::from([(51, 89)]),
    };
    let owner = InstalledApp {
        build: 21,
        depots: BTreeMap::from([(99, 90)]),
    };
    let apps = BTreeMap::from([(42, main), (1007, owner)]);
    let public = |output: &str| {
        SteamPublicVersions(
            [42, 1007]
                .into_iter()
                .filter_map(|id| printed_depots(output, id).map(|depots| (id, Arc::new(depots))))
                .collect(),
        )
    };
    let output = r#"Connecting anonymously to Steam Public...OK
AppID : 42, change number : 123/0
"42"
{
    "common"
    {
        "name" "server"
    }
    "depots"
    {
        "51" { "manifests" { "public" { "gid" "89" } } }
        "52" { "config" { "oslist" "linux" } "manifests" { "public" { "gid" "92" } } }
        "99" { "depotfromapp" "1007" }
        "branches" { "public" { "buildid" "17" } }
    }
}
AppID : 1007, change number : 124/0
"1007"
{
    "depots"
    {
        "99" { "manifests" { "public" { "gid" "90" } } }
        "branches" { "public" { "buildid" "21" } }
    }
}
quit
"#;
    let installed = SteamStartupVersion {
        app: 42,
        branch: None,
        apps,
    };
    let published = public(output);
    assert!(installed.matches_public(&published));
    assert!(!installed.matches_public(&public("")));
    let mut other = installed.clone();
    other.apps.get_mut(&42).unwrap().build = 16;
    assert!(!other.matches_public(&published));
    for changed in [
        output.replace("\"17\"", "\"18\""),
        output.replace("\"89\"", "\"91\""),
        output.replace("\"90\"", "\"91\""),
        output.replace("\"depotfromapp\" \"1007\"", "\"depotfromapp\" \"1008\""),
        output.replace("\"public\"", "\"testing\""),
        output.replace("\"linux\"", "\"windows\""),
        output.replace("\"linux\"", "\"linux,future-platform\""),
        output.replace("\"1007\"\n{", "\"42\"\n{"),
    ] {
        assert!(!installed.matches_public(&public(&changed)));
    }
}

#[test]
fn completed_acf_with_staged_payload_still_needs_a_native_update() {
    let root = crate::tests::unique_test_root();
    let downloading = root.join("steamapps/downloading/42");
    fs::create_dir_all(&downloading).unwrap();
    let acf = r#""AppState" { "appid" "42" "StateFlags" "4" "buildid" "17" "BytesToStage" "4" "BytesStaged" "4" "InstalledDepots" { "51" { "manifest" "99" } } }"#;
    fs::write(root.join("steamapps/appmanifest_42.acf"), acf).unwrap();
    assert!(installed_apps(&root, 42, None).is_some());
    fs::write(downloading.join("pending.bin"), b"data").unwrap();
    assert!(installed_apps(&root, 42, None).is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn prefetched_staged_and_wrong_branch_installs_cannot_claim_upstream_identity() {
    let text = r#""AppState" { "appid" "42" "StateFlags" "4" "buildid" "17" "targetbuildid" "17" "UserConfig" { "BetaKey" "public" } "InstalledDepots" { "51" { "manifest" "99" } } }"#;
    assert!(completed_acf(text.as_bytes(), 42, None).is_some());
    for changed in [
        text.replace("\"4\"", "\"6\""),
        text.replace("\"public\"", "\"preview\""),
        text.replace("\"targetbuildid\" \"17\"", "\"targetbuildid\" \"18\""),
        text.replace(
            "\"InstalledDepots\"",
            "\"StagedDepots\" { \"new\" \"9\" } \"InstalledDepots\"",
        ),
        text.replace("\"buildid\" \"17\"", "\"buildid\" \"0\""),
    ] {
        assert!(completed_acf(changed.as_bytes(), 42, None).is_none());
    }
}

#[test]
fn pinned_release_requires_its_own_build_and_each_manifest_but_public_shared_owners() {
    let installed = SteamStartupVersion {
        app: 412680,
        branch: Some(SteamBranch::Evrima),
        apps: BTreeMap::from([
            (
                412680,
                InstalledApp {
                    build: 17,
                    depots: BTreeMap::from([(412681, 89)]),
                },
            ),
            (
                1007,
                InstalledApp {
                    build: 21,
                    depots: BTreeMap::from([(99, 90)]),
                },
            ),
        ]),
    };
    let published = |output: &str| {
        SteamPublicVersions(
            [412680, 1007]
                .into_iter()
                .filter_map(|id| printed_depots(output, id).map(|depots| (id, Arc::new(depots))))
                .collect(),
        )
    };
    let output = r#""412680"
{
    "depots"
    {
        "412681" { "manifests" { "public" { "gid" "74" } "evrima" { "gid" "89" } } }
        "99" { "depotfromapp" "1007" }
        "branches" { "public" { "buildid" "12" } "evrima" { "buildid" "17" } }
    }
}
"1007"
{
    "depots"
    {
        "99" { "manifests" { "public" { "gid" "90" } } }
        "branches" { "public" { "buildid" "21" } }
    }
}"#;
    assert!(installed.matches_public(&published(output)));
    // Even when public happens to match the installed bits, incomplete or
    // out-of-date metadata for the pinned branch must fall back to SteamCMD.
    let same_public = output
        .replace("\"12\"", "\"17\"")
        .replace("\"74\"", "\"89\"");
    assert!(installed.matches_public(&published(&same_public)));
    for stale in [
        same_public.replace("\"evrima\"", "\"preview\""),
        same_public.replace("\"evrima\" { \"buildid\" \"17\" }", ""),
        same_public.replace("\"evrima\" { \"gid\" \"89\" }", ""),
        same_public.replace(
            "\"evrima\" { \"gid\" \"89\" }",
            "\"evrima\" { \"gid\" \"91\" }",
        ),
        same_public.replace(
            "\"evrima\" { \"buildid\" \"17\" }",
            "\"evrima\" { \"buildid\" \"18\" }",
        ),
        same_public.replace("\"90\"", "\"91\""),
    ] {
        assert!(!installed.matches_public(&published(&stale)), "{stale}");
    }
}

#[test]
fn public_receipts_and_prefetched_queries_do_not_match_a_pinned_branch() {
    let old = serde_json::json!({
        "app": 412680,
        "apps": {"412680": {"build": 17, "depots": {"412681": 89}}}
    });
    let public: SteamStartupVersion = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(&public).unwrap(), old);
    let mut pinned = public.clone();
    pinned.branch = Some(SteamBranch::Evrima);
    assert_ne!(pinned, public);
    let wire = serde_json::to_value(&pinned).unwrap();
    assert_eq!(wire["branch"], "evrima");
    assert_eq!(
        serde_json::from_value::<SteamStartupVersion>(wire).unwrap(),
        pinned
    );
    let query = || {
        Some(StartupProgramQuery(ProviderQuery::Steam {
            requested: BTreeSet::from([412680]),
            branch: None,
            public: Ok(SteamPublicVersions::default()),
        }))
    };
    assert!(public.prefetched_public(query()).is_some());
    assert!(pinned.prefetched_public(query()).is_none());
}
