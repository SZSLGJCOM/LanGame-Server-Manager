//! Opportunistic cache-only refresh. A live instance is never an update target.
use std::{
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::Duration,
};

use super::*;

const RELEASES: &str = "https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/";
const FEED: &str = "https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/enshrouded-control/manifest.json";
static UPDATE_LOCK: LazyLock<Arc<tokio::sync::Mutex<()>>> =
    LazyLock::new(|| Arc::new(tokio::sync::Mutex::new(())));
type UpdateLease = Arc<tokio::sync::OwnedMutexGuard<()>>;

pub(crate) enum RefreshResult {
    Cached { version: String },
    Unsupported,
}

/// Explicit maintenance includes the wait for another cache publisher in its budget.
pub(crate) async fn refresh_for_maintenance(
    cache_root: PathBuf,
    executable: String,
) -> Result<RefreshResult, String> {
    tokio::time::timeout(Duration::from_secs(20), async {
        let lease = Arc::new(UPDATE_LOCK.clone().lock_owned().await);
        refresh(cache_root, executable, &lease).await
    })
    .await
    .map_err(|_| "The signed Enshrouded extension check timed out.".to_owned())?
}

/// Does not await, queue behind other updates, or receive a runtime directory.
/// Later normal instance starts may check again after this attempt finishes.
pub(crate) fn start_refresh(
    cache_root: PathBuf,
    executable: String,
    finished: impl FnOnce(Result<RefreshResult, String>) + Send + 'static,
) -> bool {
    let Ok(guard) = UPDATE_LOCK.clone().try_lock_owned() else {
        return false;
    };
    tokio::spawn(async move {
        let lease = Arc::new(guard);
        let result = tokio::time::timeout(
            Duration::from_secs(20),
            refresh(cache_root, executable, &lease),
        )
        .await
        .unwrap_or_else(|_| {
            Err("Background extension update timed out; the running server is unchanged.".into())
        });
        // Logging and all signature/cache I/O stay off the async executor.
        let _ = tokio::task::spawn_blocking(move || finished(result)).await;
    });
    true
}

async fn blocking<T: Send + 'static>(
    lease: &UpdateLease,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let lease = lease.clone();
    // A timed-out async caller cannot cancel blocking I/O. Retain its update
    // lease in the worker, so another refresh cannot race a late cache write.
    tokio::task::spawn_blocking(move || {
        let _lease = lease;
        work()
    })
    .await
    .map_err(|_| "The background extension cache worker failed.".to_owned())?
}

async fn refresh(
    cache_root: PathBuf,
    executable: String,
    lease: &UpdateLease,
) -> Result<RefreshResult, String> {
    let directory = cache_root.join("cache/enshrouded-control");
    let (existing, minimum_revision) = {
        let directory = directory.clone();
        let executable = executable.clone();
        blocking(lease, move || cached(&directory, &executable, &key()?)).await?
    };
    let client = github_client(Duration::from_secs(8))?;
    let proof_url = format!("{FEED}.minisig");
    let (bytes, proof) = tokio::try_join!(
        download_if_published(&client, FEED, MAX_MANIFEST),
        download_if_published(&client, &proof_url, MAX_SIGNATURE)
    )?;
    let Some((bytes, proof)) = published_manifest(bytes, proof, minimum_revision)? else {
        return Ok(RefreshResult::Unsupported);
    };
    let (bytes, proof, manifest) = {
        let directory = directory.clone();
        blocking(lease, move || {
            let manifest = admit_manifest(&bytes, &proof, &key()?, minimum_revision)?;
            remember_manifest(&directory, &bytes, &proof)?;
            Ok((bytes, proof, manifest))
        })
        .await?
    };
    if !manifest
        .profiles
        .iter()
        .any(|p| p.executable_sha256 == executable)
    {
        return Ok(RefreshResult::Unsupported);
    }
    if existing
        .as_ref()
        .is_some_and(|package| package.manifest_bytes == bytes)
    {
        return Ok(RefreshResult::Cached {
            version: manifest.version,
        });
    }
    let url = format!(
        "{RELEASES}enshrouded-control-v{}/{}",
        manifest.version, manifest.dll.asset_name
    );
    let proof_url = format!("{url}.minisig");
    let (dll, dll_proof) = tokio::try_join!(
        download(&client, &url, manifest.dll.size),
        download(&client, &proof_url, MAX_SIGNATURE)
    )?;
    blocking(lease, move || {
        let package = verify_package(bytes, proof, dll, dll_proof, &executable, &key()?)?;
        cache(&directory, &package)?;
        Ok(RefreshResult::Cached {
            version: package.manifest.version,
        })
    })
    .await
}

// A revision is recorded only after signature verification. Once observed,
// disappearance of the feed must remain visible to the operator.
fn published_manifest<T>(
    bytes: Option<T>,
    proof: Option<T>,
    minimum_revision: u64,
) -> Result<Option<(T, T)>, String> {
    match (bytes, proof) {
        (Some(bytes), Some(proof)) => Ok(Some((bytes, proof))),
        (None, None) if minimum_revision == 0 => Ok(None),
        (None, None) => {
            Err("The previously verified extension feed is no longer available.".into())
        }
        _ => Err("The extension release is missing its manifest or signature.".into()),
    }
}

pub(super) fn github_client(request_timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(request_timeout)
        .user_agent("LanGame-Enshrouded-Control/1")
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() < 4
                && url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && matches!(
                    url.host_str(),
                    Some("github.com" | "release-assets.githubusercontent.com")
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| "Cannot create the extension updater client.".to_owned())
}

pub(super) async fn download(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    download_if_published(client, url, limit)
        .await?
        .ok_or_else(|| "The extension update file was removed from its release.".to_owned())
}

pub(super) async fn download_if_published(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>, String> {
    match client.get(url).send().await {
        Ok(response) if !response.status().is_server_error() => {
            read_download(response, limit).await
        }
        _ => download_release_asset(client, url, limit).await,
    }
}

// A connection to github.com can fail while GitHub's release API is available.
// Never follow URLs from release metadata or retry a failed integrity check.
async fn download_release_asset(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>, String> {
    const UNAVAILABLE: &str = "Extension update source is unavailable.";
    let (repository, asset) = url
        .strip_prefix("https://github.com/")
        .and_then(|path| path.split_once("/releases/download/"))
        .filter(|(repo, _)| {
            matches!(
                *repo,
                "gettakaro/connectors" | "SZSLGJCOM/LanGame-Server-Manager"
            )
        })
        .ok_or(UNAVAILABLE)?;
    let (tag, name) = asset.split_once('/').ok_or(UNAVAILABLE)?;
    let releases = format!("https://api.github.com/repos/{repository}/releases");
    let metadata = client
        .get(format!("{releases}/tags/{tag}"))
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    let Some(bytes) = read_download(metadata, 256 * 1024).await? else {
        return Ok(None);
    };
    let Some(id) = release_asset_id(&bytes, name)? else {
        return Ok(None);
    };
    let response = client
        .get(format!("{releases}/assets/{id}"))
        .header(reqwest::header::ACCEPT, "application/octet-stream")
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    read_download(response, limit).await
}

fn release_asset_id(bytes: &[u8], name: &str) -> Result<Option<u64>, String> {
    #[derive(serde::Deserialize)]
    struct Release {
        assets: Vec<Asset>,
    }
    #[derive(serde::Deserialize)]
    struct Asset {
        name: String,
        id: u64,
    }
    let release: Release =
        serde_json::from_slice(bytes).map_err(|_| "GitHub returned invalid release metadata.")?;
    Ok(release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .map(|a| a.id))
}

async fn read_download(
    response: reqwest::Response,
    limit: usize,
) -> Result<Option<Vec<u8>>, String> {
    let status = response.status();
    if matches!(status.as_u16(), 404 | 410) {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!(
            "Extension update source returned HTTP {}.",
            status.as_u16()
        ));
    }
    let mut response = response;
    if response
        .content_length()
        .is_some_and(|size| size > limit as u64)
    {
        return Err("Extension update download exceeds its size limit.".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        if error.is_timeout() {
            "Extension update download timed out."
        } else {
            "Extension update download was interrupted."
        }
    })? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err("Extension update download exceeds its size limit.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_release_must_contain_the_exact_reviewed_filename() {
        let release = br#"{"assets":[{"id":7,"name":"new.zip"},{"id":9,"name":"old.zip.sig"}]}"#;
        assert_eq!(release_asset_id(release, "new.zip").unwrap(), Some(7));
        assert_eq!(release_asset_id(release, "old.zip").unwrap(), None);
        assert!(release_asset_id(br#"{"message":"rate limited"}"#, "new.zip").is_err());
    }

    #[test]
    fn only_an_unpublished_first_release_is_optional() {
        assert_eq!(published_manifest::<u8>(None, None, 0), Ok(None));
        assert!(published_manifest::<u8>(None, None, 1).is_err());
        for revision in [0, 1] {
            assert!(published_manifest(Some(1), None, revision).is_err());
            assert!(published_manifest(None, Some(2), revision).is_err());
            assert_eq!(
                published_manifest(Some(1), Some(2), revision),
                Ok(Some((1, 2)))
            );
        }
    }

    #[tokio::test]
    async fn concurrent_start_skips_an_active_check_without_queueing_another() {
        let guard = UPDATE_LOCK.clone().lock_owned().await;
        assert!(!start_refresh(
            PathBuf::from("unused"),
            "f".repeat(64),
            |_| panic!("a skipped check must not run or invoke its callback"),
        ));
        let mut maintenance = Box::pin(refresh_for_maintenance(
            PathBuf::from("unused"),
            "f".repeat(64),
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut maintenance)
                .await
                .is_err()
        );
        drop(maintenance);
        drop(guard);
        // The gate does not remember attempts permanently. A later normal
        // start may check for a newly published compatible package.
        assert!(UPDATE_LOCK.clone().try_lock_owned().is_ok());
    }

    #[tokio::test]
    async fn cancelling_a_background_wait_cannot_release_a_cache_write_lease_early() {
        let gate = Arc::new(tokio::sync::Mutex::new(()));
        let lease = Arc::new(gate.clone().lock_owned().await);
        let (entered, observed) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::sync_channel(1);
        let waiting = tokio::spawn(async move {
            blocking(&lease, move || {
                let _ = entered.send(());
                blocked.recv().map_err(|error| error.to_string())?;
                Ok(())
            })
            .await
        });
        observed.await.unwrap();
        waiting.abort();
        let _ = waiting.await;
        assert!(gate.try_lock().is_err());
        release.send(()).unwrap();
        let _guard = tokio::time::timeout(Duration::from_secs(5), gate.lock())
            .await
            .expect("the cache lease should end when its worker finishes");
    }
}
