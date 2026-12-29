use super::minecraft_install::{minecraft_java_spec, select_minecraft_version};
use super::minecraft_metadata::fetch_minecraft_version_details;
use super::*;
use std::collections::BTreeSet;

#[path = "steam_program_version.rs"]
mod steam;
use steam::SteamPublicVersions;
pub use steam::SteamStartupVersion;
#[path = "minecraft_public_version.rs"]
mod mojang;
use mojang::MinecraftPublicVersion;

pub struct StartupProgramQuery(ProviderQuery);

enum ProviderQuery {
    Steam {
        requested: BTreeSet<u32>,
        branch: Option<app_core::SteamBranch>,
        public: Result<SteamPublicVersions, SteamCmdError>,
    },
    Mojang {
        origin: String,
        requested: String,
        public: Result<MinecraftPublicVersion, SteamCmdError>,
    },
}

impl StartupProgramQuery {
    pub async fn fetch(
        settings: &AppSettings,
        module: &ModuleDetails,
        root: &Path,
        locks: &InstallLockContext,
        cancel: &InstallCancellation,
    ) -> Option<Self> {
        let query = match program_update_provider(module)? {
            ProgramUpdateProvider::Steam(_) => {
                if !module
                    .summary
                    .supported_platforms
                    .iter()
                    .any(|platform| platform.eq_ignore_ascii_case("windows"))
                {
                    return None;
                }
                let installed = SteamStartupVersion::installed(module, root)?;
                // The public query may run before acquiring the instance's game
                // lease. Keep the same SteamCMD/program separation at this entry.
                let game = install_resources::canonical_resource_path(root).ok()?;
                for runtime in steamcmd_resource_roots(settings) {
                    install_resources::ensure_disjoint_from_games(
                        std::slice::from_ref(&game),
                        &runtime,
                    )
                    .ok()?;
                }
                ProviderQuery::Steam {
                    requested: installed.app_ids().into_iter().collect(),
                    branch: module.install.as_ref()?.steam_branch(),
                    public: installed.query_public(settings, locks, cancel).await,
                }
            }
            ProgramUpdateProvider::MinecraftJava => {
                let spec = minecraft_java_spec(module.install.as_ref()?);
                ProviderQuery::Mojang {
                    origin: MinecraftPublicVersion::manifest_url(&spec).into(),
                    requested: spec.version.clone(),
                    public: MinecraftPublicVersion::fetch(&spec, cancel).await,
                }
            }
            ProgramUpdateProvider::VerifiedArchive => return None,
        };
        Some(Self(query))
    }
}

pub struct CurrentProgramRelease {
    pub version: String,
    pub steam: Option<SteamStartupVersion>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramUpdateProvider {
    Steam(u32),
    VerifiedArchive,
    MinecraftJava,
}

impl ProgramUpdateProvider {
    pub fn steam_app(self) -> Option<u32> {
        match self {
            Self::Steam(id) => Some(id),
            _ => None,
        }
    }
}

pub fn program_update_provider(module: &ModuleDetails) -> Option<ProgramUpdateProvider> {
    let install = module.install.as_ref()?;
    if install.download_url_windows.is_some() {
        return install
            .download_integrity_windows
            .as_ref()
            .map(|_| ProgramUpdateProvider::VerifiedArchive);
    }
    if is_minecraft_java_install(install) {
        return Some(ProgramUpdateProvider::MinecraftJava);
    }
    module
        .summary
        .steam_app_id
        .filter(|id| install.is_steam_install_for(*id))
        .map(ProgramUpdateProvider::Steam)
}

fn committed(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
) -> Result<bool, SteamCmdError> {
    match read_program_install_revision(Path::new(&settings.servers_root), &module.summary.id, root)
    {
        Ok(_) => Ok(true),
        Err(SteamCmdError::PackageRevisionPending { .. }) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Fast startup uses the installed entry points, including older manually imported
/// copies. A pending installer or a staged native download still needs recovery.
pub fn local_program_install_is_complete(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
    guard: &GameInstallLifecycleGuard,
) -> Result<bool, SteamCmdError> {
    Ok(complete_local_install(settings, module, root, guard)?.is_some())
}

/// A manual archive update still checks the publication markers under the
/// lifecycle lease. The caller must verify the pinned inventory before reuse.
pub fn probe_archive_for_update(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
    guard: &GameInstallLifecycleGuard,
) -> Result<Option<ModuleInstallProbe>, SteamCmdError> {
    if program_update_provider(module) != Some(ProgramUpdateProvider::VerifiedArchive) {
        return Ok(None);
    }
    let Some(probe) = complete_local_install(settings, module, root, guard)? else {
        return Ok(None);
    };
    if has_retained_install_data(root) {
        return Ok(None);
    }
    install_publication_metadata::InstallPublicationMetadata::read(
        root,
        &module.summary.id,
        false,
    )?;
    Ok(Some(probe))
}

fn complete_local_install(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
    guard: &GameInstallLifecycleGuard,
) -> Result<Option<ModuleInstallProbe>, SteamCmdError> {
    guard.ensure_scope(&module.summary.id, root)?;
    if !committed(settings, module, root)? {
        return Ok(None);
    }
    let path = root.to_string_lossy();
    let probe = probe_module_install_state_with_override(
        settings,
        &module.summary.id,
        module.summary.steam_app_id,
        module.install.as_ref(),
        module.process.as_ref(),
        Some(&path),
    );
    let complete = probe.install_state == app_core::InstallState::Installed
        && Path::new(&probe.executable_path).is_file()
        && program_update_provider(module)
            .and_then(ProgramUpdateProvider::steam_app)
            .is_none_or(|id| {
                probe.steam_manifest.is_some()
                    || !downloading_path_has_pending_payload(
                        &root.join("steamapps/downloading").join(id.to_string()),
                    )
            });
    Ok(complete.then_some(probe))
}

/// Compare the remote release with its installed provider record. Startup must also
/// verify the local file inventory before allowing an automatic launch.
pub async fn current_program_release_with_query(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
    guard: &GameInstallLifecycleGuard,
    cancellation: &InstallCancellation,
    query: Option<StartupProgramQuery>,
) -> Result<Option<CurrentProgramRelease>, SteamCmdError> {
    if let Some(ProgramUpdateProvider::Steam(_)) = program_update_provider(module) {
        guard.ensure_scope(&module.summary.id, root)?;
        if !committed(settings, module, root)? {
            return Ok(None);
        }
        // The managed installation script explicitly selects the Windows x64 depots.
        if !module
            .summary
            .supported_platforms
            .iter()
            .any(|platform| platform.eq_ignore_ascii_case("windows"))
        {
            return Ok(None);
        }
        return Ok(
            steam::current(settings, root, module, guard, cancellation, query)
                .await?
                .map(|steam| CurrentProgramRelease {
                    version: steam.build().to_string(),
                    steam: Some(steam),
                }),
        );
    }
    let version =
        minecraft_version(
            settings,
            module,
            root,
            guard,
            cancellation,
            MinecraftCheck::Startup(query),
            |path, deadline| async move {
                super::minecraft_java::java_major_version(&path, deadline).await
            },
        )
        .await?;
    Ok(version.map(|version| CurrentProgramRelease {
        version,
        steam: None,
    }))
}

/// Strong provider check for callers without an independently verified file inventory.
pub async fn current_program_version(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
    guard: &GameInstallLifecycleGuard,
    cancellation: &InstallCancellation,
) -> Result<Option<String>, SteamCmdError> {
    current_program_version_with_java_probe(settings, module, root, guard, cancellation,
        |path, deadline| async move { super::minecraft_java::java_major_version(&path, deadline).await }).await
}

pub(crate) async fn current_program_version_with_java_probe<F, Fut>(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
    guard: &GameInstallLifecycleGuard,
    cancellation: &InstallCancellation,
    java_probe: F,
) -> Result<Option<String>, SteamCmdError>
where
    F: FnOnce(PathBuf, InstallDeadline) -> Fut,
    Fut: std::future::Future<Output = Result<Option<u16>, SteamCmdError>>,
{
    minecraft_version(
        settings,
        module,
        root,
        guard,
        cancellation,
        MinecraftCheck::Full,
        java_probe,
    )
    .await
}

enum MinecraftCheck {
    Full,
    Startup(Option<StartupProgramQuery>),
}

async fn minecraft_version<F, Fut>(
    settings: &AppSettings,
    module: &ModuleDetails,
    root: &Path,
    guard: &GameInstallLifecycleGuard,
    cancellation: &InstallCancellation,
    check: MinecraftCheck,
    java_probe: F,
) -> Result<Option<String>, SteamCmdError>
where
    F: FnOnce(PathBuf, InstallDeadline) -> Fut,
    Fut: std::future::Future<Output = Result<Option<u16>, SteamCmdError>>,
{
    guard.ensure_scope(&module.summary.id, root)?;
    let Some(install) = module
        .install
        .as_ref()
        .filter(|install| is_minecraft_java_install(install))
    else {
        return Ok(None);
    };
    if !committed(settings, module, root)? {
        return Ok(None);
    }
    cancellation
        .scope(async {
            let deadline = InstallDeadline::new(
                "checking the current server version",
                Duration::from_secs(60),
            );
            deadline.check_cancelled()?;
            let spec = minecraft_java_spec(install);
            let verify_jar = matches!(check, MinecraftCheck::Full);
            let public = match check {
                MinecraftCheck::Startup(Some(StartupProgramQuery(ProviderQuery::Mojang {
                    origin,
                    requested,
                    public,
                }))) if origin == MinecraftPublicVersion::manifest_url(&spec)
                    && requested == spec.version =>
                {
                    public?
                }
                _ => MinecraftPublicVersion::fetch(&spec, cancellation).await?,
            };
            let Ok(metadata) = read_minecraft_install_metadata(root) else {
                return Ok(None);
            };
            if metadata.version_id != public.version
                || !metadata
                    .server_sha1
                    .eq_ignore_ascii_case(&public.server_sha1)
                || metadata.required_java_major != public.java_major
                || !root.join("jre/bin/java.exe").is_file()
            {
                return Ok(None);
            }
            if java_probe(root.join("jre/bin/java.exe"), deadline).await? != Some(public.java_major)
            {
                return Ok(None);
            }
            let jar = resolve_install_relative_path(&module.summary.id, root, &spec.server_jar)?;
            if !verify_jar {
                return Ok(jar.is_file().then_some(public.version));
            }
            let token = Some(cancellation.clone());
            let error_path = jar.clone();
            let digest = tokio::task::spawn_blocking(move || sha1_file_hex(&jar, deadline, token))
                .await
                .map_err(|error| SteamCmdError::WriteMinecraftServerFile {
                    path: error_path,
                    source: std::io::Error::other(format!(
                        "artifact verification worker failed: {error}"
                    )),
                })??;
            deadline.check_cancelled()?;
            Ok(digest
                .eq_ignore_ascii_case(&public.server_sha1)
                .then_some(public.version))
        })
        .await
}
