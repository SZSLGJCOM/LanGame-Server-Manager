//! Expected games for repository-wide integration tests.
use app_modules::ModuleDescriptor;

pub(crate) fn ids() -> Vec<&'static str> {
    serde_json::from_str(include_str!("../scripts/game-module-ids.json"))
        .expect("read the supported game catalog")
}

#[track_caller]
pub(crate) fn assert_complete(descriptors: &[ModuleDescriptor]) {
    let mut actual: Vec<_> = descriptors
        .iter()
        .map(|game| game.summary.id.as_str())
        .collect();
    actual.sort_unstable();
    assert_eq!(actual, ids(), "the fixture must cover every supported game");
}
