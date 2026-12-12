use super::*;

#[test]
fn prefetched_query_rechecks_added_or_removed_shared_owners() {
    let installed = |ids: &[u32]| SteamStartupVersion {
        app: 42,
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
    let installed = SteamStartupVersion { app: 42, apps };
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
    assert!(installed_apps(&root, 42).is_some());
    fs::write(downloading.join("pending.bin"), b"data").unwrap();
    assert!(installed_apps(&root, 42).is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn prefetched_staged_and_wrong_branch_installs_cannot_claim_upstream_identity() {
    let text = r#""AppState" { "appid" "42" "StateFlags" "4" "buildid" "17" "targetbuildid" "17" "UserConfig" { "BetaKey" "public" } "InstalledDepots" { "51" { "manifest" "99" } } }"#;
    assert!(completed_public_acf(text.as_bytes(), 42).is_some());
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
        assert!(completed_public_acf(changed.as_bytes(), 42).is_none());
    }
}
