//! Ordinary status probes distinguish an installed build from a future update.
//! Acquisition certification continues to use the strict ACF completion reader.
use crate::steam_depot::manifest::{Object, acf_is_complete, decimal, depot_gid, object, text};
use app_core::SteamBranch;

/// Receipt verification and pinned installs require a finished build. An
/// ordinary probe for a default-branch install may also accept a prefetch.
pub(super) fn completed_build(app: &Object, id: u32, branch: Option<SteamBranch>) -> Option<u64> {
    if !acf_is_complete(app).ok()? || !matches_branch(app, id, branch) {
        return None;
    }
    let number = |key: &str| decimal(text(app.get(key)?).ok()?).ok();
    let build = number("buildid").filter(|id| *id != 0)?;
    if app.contains_key("targetbuildid")
        && !matches!(number("targetbuildid"), Some(v) if v == 0 || v == build)
        || app.contains_key("updateresult") && number("updateresult") != Some(0)
        || app.contains_key("stageddepots") && !object(app.get("stageddepots")?).ok()?.is_empty()
    {
        return None;
    }
    Some(build)
}

/// The requested beta can change before Steam has replaced the mounted files.
/// A pinned branch must be confirmed by the mounted configuration as well.
fn matches_branch(app: &Object, id: u32, expected: Option<SteamBranch>) -> bool {
    let config_matches = |key: &str| {
        let Some(value) = app.get(key) else {
            return expected.is_none();
        };
        let Ok(config) = object(value) else {
            return false;
        };
        let Some(value) = config.get("betakey") else {
            return expected.is_none();
        };
        text(value).is_ok_and(|beta| match expected {
            Some(branch) => beta.eq_ignore_ascii_case(branch.as_str()),
            None => beta.is_empty() || beta.eq_ignore_ascii_case("public"),
        })
    };
    config_matches("userconfig")
        && config_matches("mountedconfig")
        && expected.is_none_or(|branch| {
            branch.app_id() == id
                && app
                    .get("installeddepots")
                    .and_then(|depots| object(depots).ok())
                    .and_then(|depots| depots.get(branch.windows_depot()))
                    .is_some_and(|depot| depot_gid(depot).is_ok_and(|gid| gid > 0))
        })
}

pub(super) fn has_prefetched_update(app: &Object) -> bool {
    let number = |key| {
        app.get(key)
            .and_then(|value| text(value).ok())
            .and_then(|value| decimal(value).ok())
    };
    // SteamCMD can prefetch main-app update metadata during a Workshop-only
    // session. Exactly FullyInstalled | UpdateRequired, with no payload work,
    // describes the existing build plus an available update, not a partial install.
    if number("stateflags") != Some(6)
        || !number("buildid").is_some_and(|build| build > 0)
        || !number("targetbuildid")
            .is_some_and(|target| target > 0 && Some(target) != number("buildid"))
        || !number("bytestodownload").is_some_and(|bytes| bytes > 0)
        || number("bytesdownloaded") != Some(0)
        || number("bytestostage") != Some(0)
        || number("bytesstaged") != Some(0)
        || app.contains_key("updateresult") && number("updateresult") != Some(0)
    {
        return false;
    }
    if let Some(staged) = app.get("stageddepots")
        && !object(staged).is_ok_and(|depots| depots.is_empty())
    {
        return false;
    }
    app.get("installeddepots")
        .and_then(|value| object(value).ok())
        .is_some_and(|depots| {
            !depots.is_empty()
                && depots.iter().all(|(id, details)| {
                    decimal(id).is_ok_and(|id| id > 0)
                        && depot_gid(details).is_ok_and(|gid| gid > 0)
                })
        })
}

#[cfg(test)]
#[path = "steam_install_probe_tests.rs"]
mod tests;
