use super::*;
use crate::startup_queries::StartupQueries;
use crate::steam_depot::manifest::{
    Object, collect_depots, decimal, depot_gid, object, parse_acf, parse_keyvalues, text,
};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

type PublicApp = Result<Option<Arc<Object>>, Arc<SteamCmdError>>;
#[derive(Clone, Debug, Default)]
pub(super) struct SteamPublicVersions(BTreeMap<u32, Arc<Object>>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct InstalledApp {
    build: u64,
    depots: BTreeMap<u64, u64>,
}

fn section<'a>(value: &'a Object, name: &str) -> Option<&'a Object> {
    object(value.get(name)?).ok()
}

fn number(value: &Object, name: &str) -> Option<u64> {
    decimal(text(value.get(name)?).ok()?).ok()
}

fn installed_acf(root: &Path, id: u32) -> Option<(Object, u64)> {
    let path = root.join(format!("steamapps/appmanifest_{id}.acf"));
    let bytes = steam_depot::bounded(&path, steam_depot::MAX_ACF).ok()?;
    let (app, build) = completed_public_acf(&bytes, id)?;
    if (number(&app, "bytestodownload").unwrap_or(0) > 0
        || number(&app, "bytestostage").unwrap_or(0) > 0)
        && downloading_path_has_pending_payload(
            &root.join("steamapps/downloading").join(id.to_string()),
        )
    {
        return None;
    }
    Some((app, build))
}

fn completed_public_acf(bytes: &[u8], id: u32) -> Option<(Object, u64)> {
    let app = parse_acf(bytes, id).ok()?;
    let build = number(&app, "buildid").filter(|id| *id != 0)?;
    if app.contains_key("targetbuildid")
        && !matches!(number(&app, "targetbuildid"), Some(v) if v == 0 || v == build)
        || app.contains_key("updateresult") && number(&app, "updateresult") != Some(0)
        || app.contains_key("stageddepots") && !section(&app, "stageddepots")?.is_empty()
    {
        return None;
    }
    // The managed installer uses the public branch. A local beta selection
    // must go through SteamCMD's normal update and branch resolution.
    for key in ["userconfig", "mountedconfig"] {
        if let Some(config) = app.get(key)
            && let Some(branch) = object(config).ok()?.get("betakey")
        {
            let branch = text(branch).ok()?;
            if !branch.is_empty() && !branch.eq_ignore_ascii_case("public") {
                return None;
            }
        }
    }
    Some((app, build))
}

fn installed_apps(root: &Path, main: u32) -> Option<BTreeMap<u32, InstalledApp>> {
    let (app, build) = installed_acf(root, main)?;
    let mut depots = BTreeMap::new();
    collect_depots(&app, &mut depots).ok()?;
    if depots.len() > 128 {
        return None;
    }
    let mut apps = BTreeMap::from([(main, InstalledApp { build, depots })]);
    if let Some(shared) = app.get("shareddepots") {
        let mut owners: BTreeMap<u32, Vec<(&str, u64)>> = BTreeMap::new();
        let shared = object(shared).ok()?;
        if shared.len() > 128 {
            return None;
        }
        for (id, value) in shared {
            let owner = u32::try_from(decimal(text(value).ok()?).ok()?).ok()?;
            if owner == 0 || owner == main {
                return None;
            }
            owners
                .entry(owner)
                .or_default()
                .push((id, decimal(id).ok()?));
        }
        for (owner, mounted) in owners {
            let (dependency, build) = installed_acf(root, owner)?;
            let records = section(&dependency, "installeddepots")?;
            let mut depots = BTreeMap::new();
            for (key, id) in mounted {
                let gid = depot_gid(records.get(key)?).ok()?;
                steam_depot::manifest::insert_depot(&mut depots, id, gid).ok()?;
            }
            apps.insert(owner, InstalledApp { build, depots });
        }
    }
    apps.values()
        .any(|app| !app.depots.is_empty())
        .then_some(apps)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamStartupVersion {
    app: u32,
    apps: BTreeMap<u32, InstalledApp>,
}

impl SteamStartupVersion {
    pub fn installed(module: &ModuleDetails, root: &Path) -> Option<Self> {
        let app = super::program_update_provider(module)?.steam_app()?;
        Some(Self {
            app,
            apps: installed_apps(root, app)?,
        })
    }

    pub fn app_ids(&self) -> Vec<u32> {
        self.apps.keys().copied().collect()
    }

    pub fn build(&self) -> u64 {
        self.apps[&self.app].build
    }

    pub fn is_installed_at(&self, root: &Path) -> bool {
        installed_apps(root, self.app).as_ref() == Some(&self.apps)
    }

    fn matches_public(&self, public: &SteamPublicVersions) -> bool {
        matches_public_depots(public, &self.apps, self.app)
    }

    fn prefetched_public(
        &self,
        query: Option<StartupProgramQuery>,
    ) -> Option<Result<SteamPublicVersions, SteamCmdError>> {
        let StartupProgramQuery(ProviderQuery::Steam { requested, public }) = query? else {
            return None;
        };
        self.apps.keys().eq(requested.iter()).then_some(public)
    }

    pub(super) async fn query_public(
        &self,
        settings: &AppSettings,
        context: &InstallLockContext,
        cancellation: &InstallCancellation,
    ) -> Result<SteamPublicVersions, SteamCmdError> {
        static QUERIES: OnceLock<StartupQueries<u32, PublicApp>> = OnceLock::new();
        let settings = settings.clone();
        let context = context.clone();
        let ids = self.app_ids();
        let query = QUERIES.get_or_init(StartupQueries::default).query(
            &ids,
            move |ids, token| async move {
                let result = token
                    .scope(fetch_public_apps(&settings, &context, &ids))
                    .await;
                match result {
                    Ok(mut published) => ids
                        .into_iter()
                        .map(|id| (id, Ok(published.remove(&id))))
                        .collect(),
                    Err(error) => {
                        let error = Arc::new(error);
                        ids.into_iter().map(|id| (id, Err(error.clone()))).collect()
                    }
                }
            },
        );
        let results = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(SteamCmdError::InstallCancelled { operation: "checking the current Steam server build".into() }),
            result = query => result,
        };
        let mut public = BTreeMap::new();
        for (id, result) in results {
            if let Some(depots) = result.map_err(SteamCmdError::SharedVersionQuery)? {
                public.insert(id, depots);
            }
        }
        Ok(SteamPublicVersions(public))
    }

    pub fn inventory(
        &self,
        root: &Path,
        steamcmd: &Path,
        cancellation: &std::sync::atomic::AtomicBool,
    ) -> std::io::Result<steam_depot::Inventory> {
        steam_depot::read_inventory(root, steamcmd, self.app, true, true, Some(cancellation))
    }
}

// SteamCMD prints log messages around the quoted KeyValues records. Only the
// top-level depots section of the requested AppID is relevant (common data
// may include localized text and duplicate unrelated keys).
fn printed_depots(output: &str, app_id: u32) -> Option<Object> {
    let key = format!("\"{app_id}\"");
    let mut lines = output.lines().skip_while(|line| line.trim() != key);
    lines.next()?;
    if lines.next()?.trim() != "{" {
        return None;
    }
    let mut depth = 1u32;
    let mut capture = false;
    let mut data = String::new();
    for line in lines {
        let line = line.trim();
        if depth == 1 && line == "\"depots\"" {
            capture = true;
        }
        if capture {
            data.push_str(line);
            data.push('\n');
        }
        if line == "{" {
            depth = depth.checked_add(1)?;
        }
        if line == "}" {
            depth = depth.checked_sub(1)?;
            if capture && depth == 1 {
                return match parse_keyvalues(data.as_bytes()).ok()?.remove("depots")? {
                    steam_depot::manifest::Value::Object(depots) => Some(depots),
                    _ => None,
                };
            }
            if depth == 0 {
                break;
            }
        }
    }
    None
}

fn matches_public_depots(
    public: &SteamPublicVersions,
    apps: &BTreeMap<u32, InstalledApp>,
    main: u32,
) -> bool {
    apps.iter().all(|(app_id, installed)| {
        let Some(depots) = public.0.get(app_id).map(Arc::as_ref) else {
            return false;
        };
        let build = section(depots, "branches")
            .and_then(|branches| section(branches, "public"))
            .and_then(|public| number(public, "buildid"));
        if build != Some(installed.build) {
            return false;
        }
        if !installed.depots.iter().all(|(depot, gid)| {
            let published = section(depots, &depot.to_string())
                .and_then(|info| section(info, "manifests"))
                .and_then(|m| section(m, "public"))
                .and_then(|m| number(m, "gid"));
            published == Some(*gid)
        }) {
            return false;
        }
        if *app_id != main {
            return true;
        }
        // An ACF may lose a mount without losing its build ID. Ignore only
        // depots explicitly excluded by the Windows x64 install selection.
        // Ambiguous language, DLC or branch eligibility is left to SteamCMD.
        for (key, entry) in depots {
            let Ok(id) = decimal(key) else {
                continue;
            };
            if apps.values().any(|app| app.depots.contains_key(&id)) {
                continue;
            }
            let Ok(info) = object(entry) else {
                return false;
            };
            let Some(config) = section(info, "config") else {
                return false;
            };
            let os_excluded = config
                .get("oslist")
                .and_then(|s| text(s).ok())
                .is_some_and(|os| {
                    os.split(',').all(|name| {
                        let name = name.trim();
                        name.eq_ignore_ascii_case("linux") || name.eq_ignore_ascii_case("macos")
                    })
                });
            let arch_excluded = config.get("osarch").and_then(|s| text(s).ok()) == Some("32");
            if !os_excluded && !arch_excluded {
                return false;
            }
        }
        // A shared mount must still map to this owner in the main application's
        // release. Ignore the owner's other depots, which are not mounted here.
        apps.iter()
            .filter(|(id, _)| **id != main)
            .all(|(owner, dependency)| {
                dependency.depots.keys().all(|id| {
                    section(depots, &id.to_string()).and_then(|info| number(info, "depotfromapp"))
                        == Some(u64::from(*owner))
                })
            })
    })
}

pub(super) async fn current(
    settings: &AppSettings,
    root: &Path,
    app_id: u32,
    guard: &GameInstallLifecycleGuard,
    cancellation: &InstallCancellation,
    query: Option<StartupProgramQuery>,
) -> Result<Option<SteamStartupVersion>, SteamCmdError> {
    let Some(apps) = installed_apps(root, app_id) else {
        return Ok(None);
    };
    let installed = SteamStartupVersion { app: app_id, apps };
    for runtime in steamcmd_resource_roots(settings) {
        guard.0.ensure_disjoint(&runtime)?;
    }
    if cancellation.is_cancelled() {
        return Err(SteamCmdError::InstallCancelled {
            operation: "checking the current Steam server build".into(),
        });
    }
    let public = match installed.prefetched_public(query) {
        Some(public) => public?,
        None => {
            installed
                .query_public(settings, guard.0.context(), cancellation)
                .await?
        }
    };
    if cancellation.is_cancelled() {
        return Err(SteamCmdError::InstallCancelled {
            operation: "checking the current Steam server build".into(),
        });
    }
    Ok((installed.matches_public(&public) && installed.is_installed_at(root)).then_some(installed))
}

async fn fetch_public_apps(
    settings: &AppSettings,
    context: &InstallLockContext,
    ids: &[u32],
) -> Result<BTreeMap<u32, Arc<Object>>, SteamCmdError> {
    // Steam's connection directory alone can take over a minute before an
    // anonymous login succeeds. Keep the shorter wait for a busy local client.
    let deadline = InstallDeadline::new(
        "checking the current Steam server build",
        Duration::from_secs(180),
    );
    let steam_guard = acquire_steamcmd_operation(
        context,
        settings,
        deadline.limited_to(Duration::from_secs(60)),
    )
    .await?;
    let steam = steam_guard
        .require_ready_with_progress(settings, deadline, |_| {})
        .await?;
    let mut script = vec![
        "@ShutdownOnFailedCommand 1".to_owned(),
        "@NoPromptForPassword 1".to_owned(),
        "login anonymous".to_owned(),
        "app_info_update 1".to_owned(),
    ];
    script.extend(ids.iter().map(|id| format!("app_info_print {id}")));
    script.push("quit".into());
    let dir = steamcmd_script_root();
    fs::create_dir_all(&dir).map_err(|source| SteamCmdError::CreatePath {
        path: dir.clone(),
        source,
    })?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let file = dir.join(format!(
        "version-{}-{}-{stamp}.txt",
        ids[0],
        std::process::id()
    ));
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .map_err(|source| SteamCmdError::WriteScript {
            path: file.clone(),
            source,
        })?;
    if let Err(source) = writer.write_all(script.join("\r\n").as_bytes()) {
        drop(writer);
        let _ = fs::remove_file(&file);
        return Err(SteamCmdError::WriteScript { path: file, source });
    }
    drop(writer);
    let mut bytes = Vec::new();
    let mut overflow = false;
    let result = run_steamcmd_script_with_progress(
        &steam.executable_path,
        &file,
        &steam.root,
        deadline,
        |update| {
            if let Some(InstallConsoleOutput::Raw {
                source: InstallOutputSource::Stdout,
                bytes: chunk,
                ..
            }) = update.console_output
            {
                if bytes.len() + chunk.len() > steam_depot::MAX_ACF {
                    overflow = true;
                }
                if !overflow {
                    bytes.extend_from_slice(&chunk);
                }
            }
        },
    )
    .await;
    let _ = fs::remove_file(&file);
    let result = result?;
    if !result.success || overflow {
        return Ok(BTreeMap::new());
    }
    let output = String::from_utf8_lossy(&bytes);
    let mut login = steamcmd_account::AccountLoginEvidence::default();
    for line in output.lines() {
        login.observe_line(line);
    }
    if !login.completed() {
        return Ok(BTreeMap::new());
    }
    Ok(ids
        .iter()
        .filter_map(|id| printed_depots(&output, *id).map(|depots| (*id, Arc::new(depots))))
        .collect())
}

#[cfg(test)]
#[path = "steam_program_version_tests.rs"]
mod tests;
