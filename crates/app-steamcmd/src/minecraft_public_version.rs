use super::*;
use crate::startup_queries::StartupQueries;
use std::future::Future;
use std::sync::{Arc, OnceLock};

type Queries<K, T> = StartupQueries<K, Result<Arc<T>, Arc<SteamCmdError>>>;
type DetailIdentity = (String, String, String);

async fn fetch_shared<K, T, F, Fut>(
    queries: &Queries<K, T>,
    key: K,
    cancellation: &InstallCancellation,
    fetch: F,
) -> Result<Arc<T>, SteamCmdError>
where
    K: Clone + Ord + Send + 'static,
    T: Send + Sync + 'static,
    F: FnOnce(K) -> Fut + Send + 'static,
    Fut: Future<Output = Result<T, SteamCmdError>> + Send + 'static,
{
    let keys = std::slice::from_ref(&key);
    let query = queries.query(keys, move |mut keys, token| async move {
        let key = keys.pop().expect("one Minecraft metadata request");
        let result = token
            .scope(fetch(key.clone()))
            .await
            .map(Arc::new)
            .map_err(Arc::new);
        std::collections::BTreeMap::from([(key, result)])
    });
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => Err(SteamCmdError::InstallCancelled { operation: "checking the Minecraft server version".into() }),
        mut results = query => results.remove(&key)
            .ok_or_else(|| SteamCmdError::RuntimePreparation { detail: "Minecraft version metadata worker stopped".into() })?
            .map_err(SteamCmdError::SharedVersionQuery),
    }
}

#[derive(Clone, Debug)]
pub(super) struct MinecraftPublicVersion {
    pub(super) version: String,
    pub(super) server_sha1: String,
    pub(super) java_major: u16,
}

impl MinecraftPublicVersion {
    pub(super) fn manifest_url(spec: &MinecraftJavaInstallSpec) -> &str {
        spec.manifest_url
            .as_deref()
            .unwrap_or(MINECRAFT_VERSION_MANIFEST_URL)
    }

    pub(super) async fn fetch(
        spec: &MinecraftJavaInstallSpec,
        cancellation: &InstallCancellation,
    ) -> Result<Self, SteamCmdError> {
        static MANIFESTS: OnceLock<Queries<String, MinecraftVersionManifest>> = OnceLock::new();
        static DETAILS: OnceLock<Queries<DetailIdentity, MinecraftVersionDetails>> =
            OnceLock::new();
        let deadline = InstallDeadline::new(
            "checking the current server version",
            Duration::from_secs(60),
        );
        let manifest_url = Self::manifest_url(spec).to_owned();
        let manifest = fetch_shared(
            MANIFESTS.get_or_init(Default::default),
            manifest_url,
            cancellation,
            move |url| async move { fetch_json(&http_client()?, &url, deadline).await },
        )
        .await?;
        let selected = select_minecraft_version(&manifest, &spec.version)?;
        let identity = (
            selected.url.clone(),
            selected.id.clone(),
            selected.sha1.clone(),
        );
        let selected = selected.clone();
        let details = fetch_shared(
            DETAILS.get_or_init(Default::default),
            identity,
            cancellation,
            move |_| async move {
                fetch_minecraft_version_details(&http_client()?, &selected, deadline).await
            },
        )
        .await?;
        let server = details.downloads.server.as_ref().ok_or_else(|| {
            SteamCmdError::MinecraftServerJarUnavailable {
                version: details.id.clone(),
            }
        })?;
        Ok(Self {
            version: details.id.clone(),
            server_sha1: server.sha1.clone(),
            java_major: details.java_version.major_version,
        })
    }
}
