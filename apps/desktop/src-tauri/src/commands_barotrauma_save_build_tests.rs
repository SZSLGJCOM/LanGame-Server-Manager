#![cfg(test)]

use super::{matches_native_file, native_files};

#[test]
fn barotrauma_save_admits_complete_packages_and_rejects_mixed_assemblies() {
    let game = super::super::profile("barotrauma").unwrap();
    let evidence = [
        include_str!("../../../../modules/barotrauma/runtime-fixtures/2026-10-28-security-patch-native-save.json"),
        include_str!("../../../../modules/barotrauma/runtime-fixtures/2026-11-27-companion-update-native-save.json"),
        include_str!("../../../../modules/barotrauma/runtime-fixtures/2026-12-03-companion-hotfix-native-save.json"),
        include_str!("../../../../modules/barotrauma/runtime-fixtures/2026-12-11-companion-patch-native-save.json"),
        include_str!("../../../../modules/barotrauma/runtime-fixtures/2026-12-26-companion-hotfix-native-save.json"),
    ]
    .map(|json| serde_json::from_str::<serde_json::Value>(json).unwrap());
    let packages: std::collections::BTreeSet<_> = evidence
        .iter()
        .flat_map(|fixture| fixture["packages"].as_array().unwrap())
        .map(|build| {
            let hashes = &build["sha256"];
            (
                hashes["DedicatedServer.dll"].as_str().unwrap(),
                hashes["BarotraumaCore.dll"].as_str().unwrap(),
            )
        })
        .collect();
    for &pair in &packages {
        let mut files = native_files(game).unwrap();
        assert!(matches_native_file(game, 0, pair.0, &mut files));
        assert!(matches_native_file(game, 1, pair.1, &mut files));
        for &other in &packages {
            if pair != other {
                assert!(!matches_native_file(game, 1, other.1, &mut files));
            }
        }
        assert!(!matches_native_file(
            game,
            0,
            "unreviewed-server",
            &mut files
        ));
        assert!(!matches_native_file(game, 1, "unreviewed-core", &mut files));
    }
}
