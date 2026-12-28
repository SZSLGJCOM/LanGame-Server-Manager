//! Opportunistic cache-only refresh. A live instance is never an update target.
use std::{
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::Duration,
};

use super::*;

const RELEASES: &str = "https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/";
const REPOSITORY_API: &str = "https://api.github.com/repos/SZSLGJCOM/LanGame-Server-Manager";
const FEED_TAG: &str = "enshrouded-control";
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
    let Some((bytes, proof)) =
        published_manifest(&client, minimum_revision, REPOSITORY_API, RELEASES).await?
    else {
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
        "{RELEASES}{FEED_TAG}-v{}/{}",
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

async fn published_manifest(
    client: &ReleaseClient,
    minimum_revision: u64,
    repository_api: &str,
    releases: &str,
) -> Result<Option<(Vec<u8>, Vec<u8>)>, String> {
    // A signed revision establishes that the feed exists. Discovery must
    // never hide its disappearance, even if the cached DLL was removed.
    if minimum_revision == 0 {
        #[derive(Deserialize)]
        struct Tag {
            #[serde(rename = "ref")]
            name: String,
        }
        let url = format!("{repository_api}/git/matching-refs/tags/{FEED_TAG}");
        let response = client
            .response(client.http.get(&url), 256 * 1024)
            .await
            .map_err(|error| format!("GitHub extension tag lookup failed: {error}"))?;
        if response.status != reqwest::StatusCode::OK || response.url.as_str() != url {
            return Err("Unexpected GitHub extension tag response.".into());
        }
        let tags: Vec<Tag> = serde_json::from_slice(&response.bytes)
            .map_err(|_| "GitHub returned invalid extension tags.")?;
        let pointer = format!("refs/tags/{FEED_TAG}");
        if tags.iter().any(|tag| !tag.name.starts_with(&pointer)) {
            return Err("GitHub returned unrelated extension tags.".into());
        }
        if !tags.iter().any(|tag| tag.name == pointer) {
            return Ok(None);
        }
    }
    let feed = format!("{releases}{FEED_TAG}/manifest.json");
    let proof_url = format!("{feed}.minisig");
    let (bytes, proof) = tokio::try_join!(
        download_if_published(client, &feed, MAX_MANIFEST),
        download_if_published(client, &proof_url, MAX_SIGNATURE)
    )?;
    match (bytes, proof) {
        (Some(bytes), Some(proof)) => Ok(Some((bytes, proof))),
        (None, None) if minimum_revision > 0 => {
            Err("The previously verified extension feed is no longer available.".into())
        }
        _ => Err("The extension release is missing its manifest or signature.".into()),
    }
}

pub(super) struct ReleaseClient {
    http: reqwest::Client,
    request_timeout: Duration,
}

pub(super) fn github_client(request_timeout: Duration) -> Result<ReleaseClient, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(request_timeout.min(Duration::from_secs(12)))
        .read_timeout(Duration::from_secs(15))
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
        .map_err(|_| "Cannot create the extension updater client.".to_owned())?;
    Ok(ReleaseClient {
        http: client,
        request_timeout,
    })
}

impl ReleaseClient {
    async fn response(
        &self,
        request: reqwest::RequestBuilder,
        limit: usize,
    ) -> Result<app_network::PublicBytes, app_network::NetworkError> {
        let request = request
            .build()
            .map_err(|_| app_network::NetworkError::InvalidSource("GitHub release".into()))?;
        app_network::read_public_bytes_from_source(&self.http, request, self.request_timeout, limit)
            .await
    }

    async fn read(
        &self,
        request: reqwest::RequestBuilder,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, app_network::NetworkError> {
        use app_network::NetworkError;
        match self.response(request, limit).await {
            Ok(response) => Ok(Some(response.bytes)),
            Err(NetworkError::Status { status, .. }) if matches!(status.as_u16(), 404 | 410) => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

pub(super) async fn download(
    client: &ReleaseClient,
    url: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    download_if_published(client, url, limit)
        .await?
        .ok_or_else(|| "The extension update file was removed from its release.".to_owned())
}

pub(super) async fn download_if_published(
    client: &ReleaseClient,
    url: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>, String> {
    match client.read(client.http.get(url), limit).await {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.permits_source_fallback() => {
            download_release_asset(client, url, limit).await
        }
        Err(error) => Err(error.to_string()),
    }
}

// A connection to github.com can fail while GitHub's release API is available.
// Never follow URLs from release metadata or retry a failed integrity check.
async fn download_release_asset(
    client: &ReleaseClient,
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
    let metadata = client.http.get(format!("{releases}/tags/{tag}"));
    let Some(bytes) = client
        .read(metadata, 256 * 1024)
        .await
        .map_err(|error| format!("GitHub release metadata: {error}"))?
    else {
        return Ok(None);
    };
    let Some(id) = release_asset_id(&bytes, name)? else {
        return Ok(None);
    };
    let request = client
        .http
        .get(format!("{releases}/assets/{id}"))
        .header(reqwest::header::ACCEPT, "application/octet-stream");
    client
        .read(request, limit)
        .await
        .map_err(|error| format!("GitHub release asset: {error}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    async fn release_server(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (ReleaseClient, String, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let mut paths = Vec::new();
            for (status, body) in responses {
                let (mut stream, _) =
                    tokio::time::timeout(Duration::from_secs(5), listener.accept())
                        .await
                        .unwrap()
                        .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(stream.read_u8().await.unwrap());
                }
                let request = std::str::from_utf8(&request).unwrap();
                paths.push(request.split_whitespace().nth(1).unwrap().to_owned());
                let response = format!(
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
            paths
        });
        let client = ReleaseClient {
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            request_timeout: Duration::from_secs(4),
        };
        (client, url, server)
    }

    #[tokio::test]
    async fn release_download_retries_transient_errors_but_respects_missing_and_oversized_assets() {
        let (client, root, server) = release_server(vec![
            ("503 Unavailable", "ok"),
            ("200 OK", "ok"),
            ("404 Not Found", "ok"),
            ("429 Too Many Requests", "ok"),
            ("200 OK", "ok"),
        ])
        .await;
        let url = format!("{root}/asset");
        assert_eq!(download(&client, &url, 2).await.unwrap(), b"ok");
        assert_eq!(download_if_published(&client, &url, 2).await.unwrap(), None);
        assert!(
            download(&client, &url, 2)
                .await
                .unwrap_err()
                .contains("429")
        );
        assert!(matches!(
            client.read(client.http.get(&url), 1).await,
            Err(app_network::NetworkError::BodyTooLarge { max_bytes: 1, .. })
        ));
        assert_eq!(server.await.unwrap(), ["/asset"; 5]);
    }

    #[test]
    fn a_replaced_release_must_contain_the_exact_reviewed_filename() {
        let release = br#"{"assets":[{"id":7,"name":"new.zip"},{"id":9,"name":"old.zip.sig"}]}"#;
        assert_eq!(release_asset_id(release, "new.zip").unwrap(), Some(7));
        assert_eq!(release_asset_id(release, "old.zip").unwrap(), None);
        assert!(release_asset_id(br#"{"message":"rate limited"}"#, "new.zip").is_err());
    }

    #[tokio::test]
    async fn an_unpublished_pointer_skips_assets_only_after_a_valid_lookup() {
        for (status, body, unpublished) in [
            ("200 OK", "[]", true),
            (
                "200 OK",
                r#"[{"ref":"refs/tags/enshrouded-control-v1.0.0"}]"#,
                true,
            ),
            (
                "200 OK",
                r#"[{"ref":"refs/heads/enshrouded-control"}]"#,
                false,
            ),
            ("200 OK", "[{}]", false),
            ("206 Partial Content", "[]", false),
            ("404 Not Found", "[]", false),
        ] {
            let (client, root, server) = release_server(vec![(status, body)]).await;
            let result = published_manifest(&client, 0, &root, &root).await;
            if unpublished {
                assert_eq!(result, Ok(None));
            } else {
                assert!(result.is_err());
            }
            assert_eq!(
                server.await.unwrap(),
                ["/git/matching-refs/tags/enshrouded-control"]
            );
        }
    }

    #[tokio::test]
    async fn discovered_and_previously_verified_feeds_require_both_assets() {
        let missing = ("404 Not Found", "");
        let found = ("200 OK", "data");
        for revision in [0, 1] {
            for assets in [
                [missing, missing],
                [found, missing],
                [missing, found],
                [found, found],
            ] {
                let mut replies = Vec::new();
                if revision == 0 {
                    replies.push(("200 OK", r#"[{"ref":"refs/tags/enshrouded-control"}]"#));
                }
                replies.extend(assets);
                let (client, root, server) = release_server(replies).await;
                let result =
                    published_manifest(&client, revision, &root, &format!("{root}/")).await;
                let mut paths = server.await.unwrap();
                if revision == 0 {
                    assert_eq!(
                        paths.remove(0),
                        "/git/matching-refs/tags/enshrouded-control"
                    );
                }
                paths.sort();
                assert_eq!(
                    paths,
                    [
                        "/enshrouded-control/manifest.json",
                        "/enshrouded-control/manifest.json.minisig"
                    ]
                );
                if assets == [found, found] {
                    assert_eq!(result, Ok(Some((b"data".to_vec(), b"data".to_vec()))));
                } else {
                    assert!(result.is_err());
                }
            }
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
