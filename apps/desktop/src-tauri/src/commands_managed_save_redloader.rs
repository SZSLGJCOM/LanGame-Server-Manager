//! RedLoader installation and verified downloads for the native save loaders.
use super::{io, payload};
use reqwest::{Client, StatusCode, Url, header};
use std::{collections::BTreeMap, io::Read, path::Path};
use tokio::time::{Duration, Instant, timeout_at};

const OWNER: &str = ".langame-sons-save-loader.json";
const REDLOADER_URL: &str =
    "https://github.com/ToniMacaroni/RedLoader/releases/download/0.8.6/Redloader.zip";
const RANGE_BYTES: usize = 512 * 1024;
const UNITY_RANGE_BYTES: usize = 128 * 1024;
const MAX_IN_FLIGHT: usize = 4;
const MAX_RANGE_RESUMES: usize = 2;
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    version: String,
    archive_bytes: usize,
    archive_sha256: String,
    files: BTreeMap<String, String>,
}
fn release() -> Result<Release, String> {
    serde_json::from_str(include_str!(
        "../../../../modules/sonsoftheforest/control/redloader.json"
    ))
    .map_err(|_| "The fixed RedLoader release manifest is invalid.".into())
}
pub(super) fn files() -> Result<BTreeMap<String, String>, String> {
    Ok(release()?.files)
}

fn receipt(release: &Release) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&serde_json::json!({"protocol":1,"module_id":"sonsoftheforest","archive_sha256":release.archive_sha256})).map_err(|e|e.to_string())
}

fn has_receipt(root: &Path, release: &Release) -> Result<bool, String> {
    match io::read_optional(&root.join(OWNER), 4096)? {
        None => Ok(false),
        Some(existing) if existing == receipt(release)? => Ok(true),
        Some(_) => {
            Err("The Sons save loader ownership record is unknown; it was preserved.".into())
        }
    }
}

/// Missing reviewed files can resume an interrupted install. Any different
/// existing bytes, including proxy/configuration files, remain an error.
fn inspect_release(root: &Path, release: &Release) -> Result<bool, String> {
    let _root = io::pin_directories(root)?;
    has_receipt(root, release)?;
    let mut missing = false;
    for (relative, expected) in &release.files {
        let path = root.join(relative);
        let _pins = payload::inspect_ancestors(root, path.parent().ok_or("Invalid loader path")?)?;
        match io::read_optional(&path, 64 * 1024 * 1024)? {
            Some(current) if io::digest(&current) != *expected => {
                return Err("An existing RedLoader file, proxy or configuration differs from the fixed release; it was preserved. Resolve that loader conflict before starting.".into());
            }
            None => missing = true,
            _ => {}
        }
    }
    Ok(missing)
}

pub(super) fn requires_archive(root: &Path) -> Result<bool, String> {
    inspect_release(root, &release()?)
}

pub(super) fn adopt_complete_release(root: &Path) -> Result<(), String> {
    let release = release()?;
    adopt_release(root, &release)
}

fn adopt_release(root: &Path, release: &Release) -> Result<(), String> {
    let _root = io::pin_directories(root)?;
    // An existing receipt needs no adoption. The save payload verifies every
    // reviewed loader file before it authorizes the extension for this start.
    if has_receipt(root, release)? {
        return Ok(());
    }
    if inspect_release(root, release)? {
        return Err("The fixed RedLoader release is incomplete; its archive is required.".into());
    }
    io::replace_owned(&root.join(OWNER), None, &receipt(release)?)?;
    verify_release(root, release)
}

#[derive(Debug)]
pub(super) enum DownloadFailure {
    Local(String),
    Remote(String),
}

pub(super) async fn download() -> Result<Vec<u8>, DownloadFailure> {
    let release = release().map_err(DownloadFailure::Local)?;
    download_verified(
        REDLOADER_URL,
        release.archive_bytes,
        &release.archive_sha256,
    )
    .await
}

pub(super) fn finish_download(
    root: &Path,
    downloaded: Result<Vec<u8>, DownloadFailure>,
) -> Result<Option<Vec<u8>>, String> {
    finish_release_download(root, &release()?, downloaded)
}

fn finish_release_download(
    root: &Path,
    release: &Release,
    downloaded: Result<Vec<u8>, DownloadFailure>,
) -> Result<Option<Vec<u8>>, String> {
    let message = match downloaded {
        Ok(bytes) => return Ok(Some(bytes)),
        Err(DownloadFailure::Local(message)) => return Err(message),
        Err(DownloadFailure::Remote(message)) => message,
    };
    let cleanup = (|| {
        let _root = io::pin_directories(root)?;
        inspect_release(root, release)?;
        let proxy = root.join("version.dll");
        if let Some(bytes) = io::read_optional(&proxy, 64 * 1024 * 1024)? {
            let expected = release
                .files
                .get("version.dll")
                .ok_or("The reviewed RedLoader proxy identity is missing.")?;
            if io::digest(&bytes) != *expected {
                return Err("The RedLoader proxy changed; it was preserved.".to_owned());
            }
            if io::read_optional(&root.join(OWNER), 4096)?.as_deref()
                != Some(receipt(release)?.as_slice())
            {
                return Err(
                    "The incomplete RedLoader proxy is not owned; it was preserved.".to_owned(),
                );
            }
            io::remove_owned(&proxy, expected)?;
        }
        Ok::<_, String>(())
    })();
    cleanup.map_err(|cleanup| {
        format!("{message} RedLoader could not be safely disabled: {cleanup}")
    })?;
    Ok(None)
}

#[derive(Clone, Copy)]
struct Archive {
    name: &'static str,
    size: usize,
    range_bytes: usize,
}

impl Archive {
    fn for_source(url: &str, size: usize) -> Self {
        let (name, range_bytes) = if url == REDLOADER_URL {
            ("RedLoader", RANGE_BYTES)
        } else {
            ("Unity library", UNITY_RANGE_BYTES)
        };
        Self {
            name,
            size,
            range_bytes,
        }
    }

    fn after_first_range(mut self, elapsed: Duration) -> Self {
        // A 128 KiB probe lets the Unity workers start earlier on slow links.
        // At 64 KiB/s or better, finish either reviewed ZIP in four more requests.
        if elapsed <= Duration::from_secs(2) {
            self.range_bytes = RANGE_BYTES;
        }
        self
    }
}

/// Callers supply a fixed release URL and the reviewed size and digest.
pub(super) async fn download_verified(
    url: &'static str,
    size: usize,
    sha256: &str,
) -> Result<Vec<u8>, DownloadFailure> {
    use crate::commands::commands_mods::mod_download;
    let archive = Archive::for_source(url, size);
    let init_error = || {
        DownloadFailure::Local(format!(
            "Cannot initialize the official {} download.",
            archive.name
        ))
    };
    let url = Url::parse(url)
        .ok()
        .filter(|url| url.scheme() == "https")
        .ok_or_else(init_error)?;
    let client = mod_download::fixed_archive_client().map_err(|_| init_error())?;
    let deadline = Instant::now() + mod_download::transfer_allowance(size as u64);
    download_archive(&client, url, archive, sha256, deadline).await
}

async fn download_archive(
    client: &Client,
    url: Url,
    archive: Archive,
    sha256: &str,
    deadline: Instant,
) -> Result<Vec<u8>, DownloadFailure> {
    use DownloadFailure::{Local, Remote};
    let Archive { name, size, .. } = archive;
    if size == 0 {
        return Err(Local(format!(
            "The reviewed {name} archive size is invalid."
        )));
    }
    let bytes = timeout_at(deadline, async {
        // A server ignoring Range has already sent the entire archive. Otherwise
        // reuse GitHub's signed redirect target only for this transfer.
        let started = Instant::now();
        let (asset, mut bytes) = download_range(client, url, 0, archive, deadline).await?;
        let archive = archive.after_first_range(started.elapsed());
        let mut next = bytes.len();
        bytes.resize(size, 0);
        // Dropping the set on failure, cancellation or timeout aborts all pending reads.
        let mut pending = tokio::task::JoinSet::new();
        loop {
            while next < size && pending.len() < MAX_IN_FLIGHT {
                let (client, url, start) = (client.clone(), asset.clone(), next);
                pending.spawn(async move {
                    let (_, data) = download_range(&client, url, start, archive, deadline).await?;
                    Ok::<_, DownloadFailure>((start, data))
                });
                next += archive.range_bytes;
            }
            let Some(result) = pending.join_next().await else {
                return Ok::<_, DownloadFailure>(bytes);
            };
            let (start, data) =
                result.map_err(|_| Local(format!("{name} download worker failed.")))??;
            bytes[start..start + data.len()].copy_from_slice(&data);
        }
    })
    .await
    .map_err(|_| Remote(format!("Official {name} download timed out.")))??;
    if bytes.len() != size || io::digest(&bytes) != sha256 {
        return Err(Remote(format!(
            "The official {name} archive does not match the reviewed release."
        )));
    }
    Ok(bytes)
}

async fn download_range(
    client: &Client,
    mut url: Url,
    start: usize,
    archive: Archive,
    deadline: Instant,
) -> Result<(Url, Vec<u8>), DownloadFailure> {
    use DownloadFailure::{Local, Remote};
    use app_network::NetworkError;
    let name = archive.name;
    let end = (start + archive.range_bytes).min(archive.size) - 1;
    let mut data = Vec::new();
    let mut resumes = 0;
    loop {
        let received = data.len();
        let offset = start + received;
        let request = client
            .get(url)
            .header(header::RANGE, format!("bytes={offset}-{end}"))
            .header(header::ACCEPT_ENCODING, "identity")
            .build()
            .map_err(|_| Local(format!("Cannot initialize the official {name} request.")))?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        let mut response = app_network::send_with_retry(client, request, remaining)
            .await
            .map_err(|error| match error {
                NetworkError::Status { status, .. }
                | NetworkError::RetryDeferred { status, .. } => {
                    Remote(format!("Official {name} download failed (HTTP {status})."))
                }
                NetworkError::Deadline { .. } => {
                    Remote(format!("Official {name} download timed out."))
                }
                _ => Remote(format!("Official {name} download failed.")),
            })?;
        let length = range_length(&response, offset, end, archive)?;
        data.reserve_exact(length);
        let expected = received + length;
        url = response.url().clone();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) if chunk.len() <= expected - data.len() => {
                    data.extend_from_slice(&chunk);
                }
                Ok(None) if data.len() == expected => return Ok((url, data)),
                Ok(_) => return Err(wrong_range_length(name)),
                // Resume only an interrupted 206 that advanced this worker's offset.
                Err(_)
                    if response.status() == StatusCode::PARTIAL_CONTENT
                        && data.len() > received
                        && data.len() < expected
                        && resumes < MAX_RANGE_RESUMES =>
                {
                    resumes += 1;
                    break;
                }
                Err(_) => {
                    return Err(Remote(format!(
                        "The {name} response stream was interrupted."
                    )));
                }
            }
        }
    }
}

fn wrong_range_length(name: &str) -> DownloadFailure {
    DownloadFailure::Remote(format!(
        "The {name} response length does not match the requested bytes."
    ))
}

fn range_length(
    response: &reqwest::Response,
    start: usize,
    end: usize,
    archive: Archive,
) -> Result<usize, DownloadFailure> {
    use DownloadFailure::Remote;
    let Archive { name, size, .. } = archive;
    if response
        .headers()
        .get_all(header::CONTENT_ENCODING)
        .iter()
        .any(|value| !value.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err(Remote(format!(
            "The {name} server returned an unexpected content encoding."
        )));
    }
    let mut ranges = response.headers().get_all(header::CONTENT_RANGE).iter();
    let requested = format!("bytes {start}-{end}/{size}");
    let expected = match (response.status(), ranges.next(), ranges.next()) {
        (StatusCode::OK, None, None) if start == 0 => size,
        (StatusCode::PARTIAL_CONTENT, Some(value), None) if value == requested.as_str() => {
            end + 1 - start
        }
        _ => {
            return Err(Remote(format!(
                "The {name} server returned an unexpected byte range."
            )));
        }
    };
    if response
        .content_length()
        .is_some_and(|n| n != expected as u64)
    {
        return Err(wrong_range_length(name));
    }
    Ok(expected)
}

pub(super) fn verify(root: &Path) -> Result<(), String> {
    let release = release()?;
    verify_release(root, &release)
}

fn verify_release(root: &Path, release: &Release) -> Result<(), String> {
    // Loader-owned generated interop/cache files are outside this immutable
    // release list. Never delete or overwrite them during extension refresh.
    for (relative, expected) in &release.files {
        let path = root.join(relative);
        let _pins = io::pin_directories(path.parent().ok_or("Invalid loader path")?)?;
        if io::digest(&io::read_regular(&path, 64 * 1024 * 1024)?) != *expected {
            return Err("The prepared RedLoader release was changed. Preserve custom loader files and prepare again while stopped.".into());
        }
    }
    Ok(())
}

pub(super) fn install(root: &Path, bytes: &[u8]) -> Result<(), String> {
    let release = release()?;
    if release.version != "0.8.6"
        || bytes.len() != release.archive_bytes
        || io::digest(bytes) != release.archive_sha256
    {
        return Err("The RedLoader archive identity is invalid.".into());
    }
    let _root = io::pin_directories(root)?;
    // The pinned archive hash bounds the central directory before ZIP parsing.
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| "Cannot read the fixed RedLoader archive.")?;
    if archive.len() > 1024 {
        return Err("The RedLoader archive has too many entries.".into());
    }
    let mut contents: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| "Cannot inspect the RedLoader archive.")?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|_| "The RedLoader archive entry name is invalid.")?
            .into_owned();
        if name.contains('\\')
            || entry.enclosed_name().is_none()
            || entry.size() > 64 * 1024 * 1024
            || contents.contains_key(&name)
        {
            return Err("Unsafe RedLoader archive entry.".into());
        }
        let expected = release
            .files
            .get(&name)
            .ok_or("Unexpected RedLoader archive file.")?;
        let mut data = Vec::new();
        entry
            .take(64 * 1024 * 1024 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "Cannot read the RedLoader archive.")?;
        if io::digest(&data) != *expected {
            return Err("The RedLoader archive file identity changed.".into());
        }
        contents.insert(name, data);
    }
    if contents.len() != release.files.len() {
        return Err("The RedLoader release is incomplete.".into());
    }
    // Inspect every destination before the first loader write, including a
    // recovered partial installation from a previous cancelled start.
    inspect_release(root, &release)?;
    let receipt = receipt(&release)?;
    let previous = io::read_optional(&root.join(OWNER), 4096)?;
    io::replace_owned(&root.join(OWNER), previous.as_deref(), &receipt)?;
    for (relative, data) in contents {
        let path = root.join(relative);
        let _pins = payload::create_directories(root, path.parent().ok_or("Invalid loader path")?)?;
        if io::read_optional(&path, 64 * 1024 * 1024)?.is_none() {
            io::replace_owned(&path, None, &data)?;
        }
    }
    verify(root)
}

#[cfg(test)]
#[path = "commands_managed_save_redloader_download_tests.rs"]
mod download_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::commands_managed_save_control::tests::Fixture;

    #[test]
    fn optional_redloader_remote_failure_disables_only_owned_incomplete_injection() {
        let mut release = fixed_release();
        release.files.remove("winhttp.dll");
        release
            .files
            .insert("version.dll".into(), io::digest(b"fixed proxy"));
        let remote = || Err(DownloadFailure::Remote("fixture remote failure".into()));
        for ownership in ["absent", "owned", "unowned", "modified", "blocked"] {
            let root = Fixture::new();
            if matches!(ownership, "owned" | "modified" | "blocked") {
                std::fs::write(root.0.join(OWNER), receipt(&release).unwrap()).unwrap();
            }
            match ownership {
                "owned" | "unowned" => {
                    std::fs::write(root.0.join("version.dll"), b"fixed proxy").unwrap()
                }
                "modified" => {
                    std::fs::write(root.0.join("version.dll"), b"operator proxy").unwrap()
                }
                "blocked" => std::fs::create_dir(root.0.join("version.dll")).unwrap(),
                _ => {}
            }
            let result = finish_release_download(&root.0, &release, remote());
            if matches!(ownership, "absent" | "owned") {
                assert_eq!(result.unwrap(), None, "{ownership}");
                assert!(!root.0.join("version.dll").exists());
                if ownership == "owned" {
                    assert_eq!(
                        std::fs::read(root.0.join(OWNER)).unwrap(),
                        receipt(&release).unwrap()
                    );
                }
            } else {
                assert!(result.is_err(), "{ownership}");
                assert!(root.0.join("version.dll").exists());
            }
        }
    }

    #[test]
    fn optional_redloader_local_failure_does_not_retire_any_file() {
        let root = Fixture::new();
        std::fs::write(root.0.join("version.dll"), b"operator proxy").unwrap();
        assert_eq!(
            finish_release_download(
                &root.0,
                &fixed_release(),
                Err(DownloadFailure::Local("local failure".into()))
            )
            .unwrap_err(),
            "local failure"
        );
        assert_eq!(
            std::fs::read(root.0.join("version.dll")).unwrap(),
            b"operator proxy"
        );
    }

    fn fixed_release() -> Release {
        Release {
            version: "0.8.6".into(),
            archive_bytes: 8,
            archive_sha256: io::digest(b"test archive"),
            files: BTreeMap::from([
                ("winhttp.dll".into(), io::digest(b"fixed proxy")),
                ("_Redloader/loader.dll".into(), io::digest(b"fixed loader")),
            ]),
        }
    }

    #[test]
    fn startup_detects_first_partial_and_complete_loader_without_downloading() {
        let root = Fixture::new();
        let release = fixed_release();
        assert!(inspect_release(&root.0, &release).unwrap());
        assert!(adopt_release(&root.0, &release).is_err());
        assert!(!root.0.join(OWNER).exists());
        std::fs::write(root.0.join("winhttp.dll"), b"fixed proxy").unwrap();
        assert!(inspect_release(&root.0, &release).unwrap());
        std::fs::create_dir(root.0.join("_Redloader")).unwrap();
        std::fs::write(root.0.join("_Redloader/loader.dll"), b"fixed loader").unwrap();
        assert!(!inspect_release(&root.0, &release).unwrap());
        adopt_release(&root.0, &release).unwrap();
        let original = std::fs::read(root.0.join(OWNER)).unwrap();
        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(root.0.join("winhttp.dll"))
                .unwrap()
        };
        adopt_release(&root.0, &release).unwrap();
        #[cfg(windows)]
        drop(lock);
        assert_eq!(std::fs::read(root.0.join(OWNER)).unwrap(), original);
        std::fs::write(root.0.join("winhttp.dll"), b"wrong proxy").unwrap();
        assert!(verify_release(&root.0, &release).is_err());
        std::fs::write(root.0.join("winhttp.dll"), b"fixed proxy").unwrap();
        std::fs::remove_file(root.0.join("_Redloader/loader.dll")).unwrap();
        assert!(inspect_release(&root.0, &release).unwrap());
        assert_eq!(std::fs::read(root.0.join(OWNER)).unwrap(), original);
    }

    #[test]
    fn startup_preserves_operator_loader_and_unknown_receipt_before_any_write() {
        for conflict in ["winhttp.dll", "_Redloader/loader.dll", OWNER] {
            let root = Fixture::new();
            let release = fixed_release();
            std::fs::create_dir(root.0.join("_Redloader")).unwrap();
            std::fs::write(root.0.join("winhttp.dll"), b"fixed proxy").unwrap();
            std::fs::write(root.0.join("_Redloader/loader.dll"), b"fixed loader").unwrap();
            std::fs::write(root.0.join(conflict), b"operator content").unwrap();
            assert!(inspect_release(&root.0, &release).is_err(), "{conflict}");
            assert!(adopt_release(&root.0, &release).is_err(), "{conflict}");
            assert_eq!(
                std::fs::read(root.0.join(conflict)).unwrap(),
                b"operator content"
            );
            if conflict != OWNER {
                assert!(!root.0.join(OWNER).exists());
            }
        }
    }
}
