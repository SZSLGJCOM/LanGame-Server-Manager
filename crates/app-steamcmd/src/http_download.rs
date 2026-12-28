use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::{StatusCode, header};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use super::{InstallDeadline, SteamCmdError, create_minecraft_staging_file, operation_timeout};

#[path = "http_archive_ranges.rs"]
mod ranges;

const METADATA_LIMIT: usize = 4 * 1024 * 1024;
const ARCHIVE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const READ_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_BUDGET: Duration = Duration::from_secs(45);
const MAX_BODY_RETRIES: usize = 16;
const RESUME_PROGRESS_WINDOW: u64 = 256 * 1024;

#[derive(Clone, Copy, Default)]
pub(super) struct DownloadIntegrity<'a> {
    pub sha1: Option<&'a str>,
    pub sha256: Option<&'a str>,
    pub sha512: Option<&'a str>,
    pub size: Option<u64>,
    pub resume_across_mirrors: bool,
}

impl DownloadIntegrity<'_> {
    fn has_digest(self) -> bool {
        self.sha1.is_some() || self.sha256.is_some() || self.sha512.is_some()
    }

    fn resumable_size(self) -> Option<u64> {
        self.size
            .filter(|size| self.sha256.is_some() && (1..=ARCHIVE_LIMIT).contains(size))
    }
}

pub(super) struct DownloadedFile {
    path: PathBuf,
    source: String,
    persisted: bool,
}

impl DownloadedFile {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    // Callers without an upstream digest record health only after extraction
    // and executable verification.
    pub(super) fn record_success(&self) {
        app_network::record_success(&self.source);
    }

    pub(super) fn persist(mut self, destination: &Path) -> Result<(), SteamCmdError> {
        super::publish_minecraft_staging_file(destination, &self.path)?;
        self.persisted = true;
        Ok(())
    }
}

impl Drop for DownloadedFile {
    fn drop(&mut self) {
        if !self.persisted {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(super) fn http_client() -> Result<reqwest::Client, SteamCmdError> {
    http_client_builder()
        .build()
        .map_err(|error| download_error("HTTP client", error))
}

pub(super) fn http_client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(READ_IDLE_TIMEOUT)
        .user_agent(concat!("LanGameServerManager/", env!("CARGO_PKG_VERSION")))
}

fn download_error(url: &str, error: impl std::fmt::Display) -> SteamCmdError {
    let safe_url = reqwest::Url::parse(url)
        .map(|mut parsed| {
            parsed.set_query(None);
            parsed.set_fragment(None);
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            parsed.to_string()
        })
        .unwrap_or_else(|_| String::from("download source"));
    SteamCmdError::HttpDownload {
        url: safe_url,
        detail: redact_diagnostic_urls(&error.to_string()),
        permits_source_fallback: true,
        source_unavailable: false,
        permits_ip_family_retry: false,
    }
}

fn redact_diagnostic_urls(text: &str) -> String {
    // Inner TLS/proxy errors can carry a redirected URL even after reqwest's
    // outer URL was removed. Keep only its origin, never credentials or tokens.
    let lower = text.to_ascii_lowercase();
    let mut sanitized = String::new();
    let mut position = 0;
    loop {
        let next = ["http://", "https://"]
            .into_iter()
            .filter_map(|scheme| lower[position..].find(scheme))
            .min();
        let Some(next) = next else {
            sanitized.push_str(&text[position..]);
            break;
        };
        let start = position + next;
        sanitized.push_str(&text[position..start]);
        let remainder = &text[start..];
        let length = remainder
            .find(char::is_whitespace)
            .unwrap_or(remainder.len());
        let token = &remainder[..length];
        let url = token.trim_end_matches([')', ']', '}', ',', ';', '.', '\'', '"']);
        let origin = reqwest::Url::parse(url)
            .map(|url| url.origin().ascii_serialization())
            .unwrap_or_else(|_| "[redacted URL]".to_owned());
        sanitized.push_str(&origin);
        sanitized.push_str(&token[url.len()..]);
        position = start + length;
    }
    sanitized
}

fn network_error_detail(error: &(dyn std::error::Error + 'static)) -> String {
    let mut chain = Some(error);
    let mut messages = Vec::new();
    // Error sources are external implementations; bound both depth and text.
    for _ in 0..8 {
        let Some(error) = chain else { break };
        let message = redact_diagnostic_urls(&error.to_string())
            .chars()
            .take(1024)
            .collect::<String>();
        if messages.last() != Some(&message) {
            messages.push(message);
        }
        chain = error.source();
    }
    messages.join(": ")
}

async fn response(
    client: &reqwest::Client,
    url: &str,
    deadline: InstallDeadline,
) -> Result<reqwest::Response, SteamCmdError> {
    response_with_budget(client, url, deadline, REQUEST_BUDGET, None).await
}

struct ArchiveRange {
    start: u64,
    end: u64,
    total: u64,
}

async fn response_with_budget(
    client: &reqwest::Client,
    url: &str,
    deadline: InstallDeadline,
    header_budget: Duration,
    remaining: Option<ArchiveRange>,
) -> Result<reqwest::Response, SteamCmdError> {
    let mut request = client.get(url);
    if let Some(bytes) = &remaining {
        request = request.header(header::ACCEPT_ENCODING, "identity");
        if bytes.start > 0 {
            let range = if bytes.end == bytes.total {
                format!("bytes={}-", bytes.start)
            } else {
                format!("bytes={}-{}", bytes.start, bytes.end - 1)
            };
            request = request.header(header::RANGE, range);
        }
    }
    let request = request
        .build()
        .map_err(|error| download_error(url, error.without_url()))?;
    let budget = deadline
        .expires_at()
        .saturating_duration_since(tokio::time::Instant::now())
        .min(header_budget)
        .min(REQUEST_BUDGET);
    if budget.is_zero() {
        return Err(operation_timeout(deadline));
    }
    let response = deadline
        .run(app_network::send_with_retry(client, request, budget))
        .await
        .map_err(|_| operation_timeout(deadline))?
        .map_err(|error| {
            let permits = error.permits_source_fallback();
            let permits_ip_family = matches!(
                &error,
                app_network::NetworkError::Transport { .. }
                    | app_network::NetworkError::Deadline { .. }
            );
            let unavailable = matches!(
                &error,
                app_network::NetworkError::Transport { .. }
                    | app_network::NetworkError::Deadline { .. }
                    | app_network::NetworkError::Status { .. }
                    | app_network::NetworkError::RetryDeferred { .. }
            );
            let mut failure = download_error(url, network_error_detail(&error));
            if let SteamCmdError::HttpDownload {
                permits_source_fallback,
                source_unavailable,
                permits_ip_family_retry,
                ..
            } = &mut failure
            {
                *permits_source_fallback = permits;
                *source_unavailable = unavailable;
                *permits_ip_family_retry = permits_ip_family;
            }
            failure
        })?;
    if let Some(bytes) = remaining {
        let headers = response.headers();
        if headers
            .get_all(header::CONTENT_ENCODING)
            .iter()
            .any(|value| !value.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err(download_error(url, "unexpected archive content encoding"));
        }
        let mut ranges = headers.get_all(header::CONTENT_RANGE).iter();
        if bytes.start > 0 && response.status() == StatusCode::PARTIAL_CONTENT {
            let expected = format!("bytes {}-{}/{}", bytes.start, bytes.end - 1, bytes.total);
            if ranges
                .next()
                .is_some_and(|value| value == expected.as_str())
                && ranges.next().is_none()
                && response
                    .content_length()
                    .is_none_or(|n| n == bytes.end - bytes.start)
            {
                return Ok(response);
            }
            return Err(download_error(url, "invalid archive resume range"));
        }
        if ranges.next().is_some() {
            return Err(download_error(url, "unexpected archive content range"));
        }
    }
    if response.status() != StatusCode::OK {
        return Err(download_error(
            url,
            format!("HTTP {}", response.status().as_u16()),
        ));
    }
    Ok(response)
}

fn attempts(url: &str) -> Vec<String> {
    let mut urls = app_network::official_url_candidates(
        url,
        app_network::SourcePreference::InternationalFirst,
    );
    if urls.is_empty() {
        urls.push(url.to_owned());
    }
    urls
}

fn candidate_deadline(deadline: InstallDeadline, remaining_sources: usize) -> InstallDeadline {
    let remaining = deadline
        .expires_at()
        .saturating_duration_since(tokio::time::Instant::now());
    deadline.limited_to(remaining / u32::try_from(remaining_sources.max(1)).unwrap_or(u32::MAX))
}

#[derive(Clone, Copy)]
struct FileBudget {
    initial: InstallDeadline,
    after_half: Option<(u64, InstallDeadline)>,
    single_source: bool,
}

impl FileBudget {
    fn new(
        owner: InstallDeadline,
        sources: usize,
        index: usize,
        integrity: DownloadIntegrity<'_>,
    ) -> Self {
        let remaining = sources - index;
        let initial = candidate_deadline(owner, remaining);
        // Past halfway a verified-size download can borrow one more share,
        // keeping half the reserve for fallback.
        let after_half = integrity
            .size
            .filter(|_| remaining > 1 && integrity.has_digest())
            .map(|size| {
                let share = initial.timeout();
                let reserve = owner
                    .expires_at()
                    .saturating_duration_since(initial.expires_at());
                (size / 2, owner.limited_to(share + share.min(reserve / 2)))
            });
        Self {
            initial,
            after_half,
            single_source: sources == 1,
        }
    }
}

fn finish_candidate<T>(
    result: Result<T, SteamCmdError>,
    candidate: &str,
    deadline: InstallDeadline,
) -> Result<T, SteamCmdError> {
    // Cancellation and the owner's deadline terminate the logical operation.
    // Only an individual source's timeout may advance to its verified alternate.
    deadline.check_cancelled()?;
    match result {
        Err(SteamCmdError::OperationTimedOut { .. }) => {
            Err(SteamCmdError::HttpDownloadInterrupted {
                detail: format!(
                    "Source attempt to {} exhausted its download budget",
                    source_origin(candidate)
                ),
            })
        }
        other => other,
    }
}

#[path = "http_metadata.rs"]
mod metadata;
pub(super) use metadata::{fetch_json, fetch_text_from_candidates, fetch_text_validated};

// Only an interrupted stream may restart at the same source. A bad hash,
// oversized body or invalid JSON may try another official source and validate
// the complete response again; disk failures terminate the operation.
fn is_interrupted(error: &SteamCmdError) -> bool {
    matches!(error, SteamCmdError::HttpDownloadInterrupted { .. })
}

pub(super) fn permits_source_fallback(error: &SteamCmdError) -> bool {
    matches!(
        error,
        SteamCmdError::HttpDownload {
            permits_source_fallback: true,
            ..
        } | SteamCmdError::HttpDownloadInterrupted { .. }
    )
}

pub(super) fn source_unavailable(error: &SteamCmdError) -> bool {
    matches!(
        error,
        SteamCmdError::HttpDownload {
            source_unavailable: true,
            ..
        } | SteamCmdError::HttpDownloadInterrupted { .. }
    )
}

fn prefer_source_failure(previous: Option<SteamCmdError>, current: SteamCmdError) -> SteamCmdError {
    // Another healthy official source may recover a bad payload. If all fail,
    // a later outage must not hide an earlier validation/storage failure and
    // incorrectly enable offline runtime reuse.
    match previous {
        Some(previous) if !source_unavailable(&previous) && source_unavailable(&current) => {
            previous
        }
        _ => current,
    }
}

async fn next_chunk(
    response: &mut reqwest::Response,
    url: &str,
    deadline: InstallDeadline,
) -> Result<Option<impl std::ops::Deref<Target = [u8]>>, SteamCmdError> {
    let result = deadline
        .run(tokio::time::timeout(READ_IDLE_TIMEOUT, response.chunk()))
        .await
        .map_err(|_| operation_timeout(deadline))?;
    match result {
        Ok(Ok(chunk)) => Ok(chunk),
        Ok(Err(error)) => Err(SteamCmdError::HttpDownloadInterrupted {
            detail: format!(
                "Response stream from {} failed: {}",
                source_origin(url),
                error.without_url()
            ),
        }),
        Err(_) => Err(SteamCmdError::HttpDownloadInterrupted {
            detail: format!(
                "Response stream from {} was idle for 30 seconds",
                source_origin(url)
            ),
        }),
    }
}

fn source_origin(url: &str) -> String {
    reqwest::Url::parse(url)
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_default()
}

#[cfg(test)]
pub(super) async fn download_file(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
    integrity: DownloadIntegrity<'_>,
    deadline: InstallDeadline,
) -> Result<DownloadedFile, SteamCmdError> {
    download_file_with_progress(client, url, destination, integrity, deadline, |_, _| {}).await
}

pub(super) async fn download_file_with_progress<F>(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
    integrity: DownloadIntegrity<'_>,
    deadline: InstallDeadline,
    on_progress: F,
) -> Result<DownloadedFile, SteamCmdError>
where
    F: FnMut(u64, Option<u64>),
{
    download_file_with_header_budget(
        client,
        url,
        destination,
        integrity,
        deadline,
        REQUEST_BUDGET,
        on_progress,
    )
    .await
}

#[derive(Clone, Copy)]
struct DownloadRequest<'a> {
    client: &'a reqwest::Client,
    header_budget: Duration,
    slow_window: Duration,
}

#[derive(Clone, PartialEq)]
struct ArchiveVersion {
    etag: Option<header::HeaderValue>,
    last_modified: Option<header::HeaderValue>,
}

impl ArchiveVersion {
    fn from_mirror(mirrors: &[String], response: &reqwest::Response) -> Option<Self> {
        // A release CDN redirect may still deliver a full, verified file.
        // Only listed final URLs may contribute to a shared prefix.
        mirrors
            .iter()
            .any(|url| url == response.url().as_str())
            .then(|| Self {
                etag: response.headers().get(header::ETAG).cloned(),
                last_modified: response.headers().get(header::LAST_MODIFIED).cloned(),
            })
    }
}

// A prefix lives only as long as its staging file. Only exact, digest-pinned
// archive mirrors may carry it across a failed source's time budget.
#[derive(Default)]
struct FileTransfer<'a> {
    integrity: DownloadIntegrity<'a>,
    mirrors: &'a [String],
    size: u64,
    sha1: Option<(&'a str, Sha1)>,
    sha256: Option<(&'a str, Sha256)>,
    sha512: Option<(&'a str, Sha512)>,
    version: Option<ArchiveVersion>,
    inherited: bool,
    accepts_ranges: bool,
    tried_ranges: bool,
}

impl FileTransfer<'_> {
    async fn append(
        &mut self,
        file: &mut tokio::fs::File,
        path: &Path,
        bytes: &[u8],
        budget: FileBudget,
        deadline: &mut InstallDeadline,
    ) -> Result<(), SteamCmdError> {
        deadline.check_cancelled()?;
        file.write_all(bytes)
            .await
            .map_err(|source| SteamCmdError::WriteMinecraftServerFile {
                path: path.to_owned(),
                source,
            })?;
        self.size += bytes.len() as u64;
        if let Some((_, hasher)) = &mut self.sha1 {
            hasher.update(bytes);
        }
        if let Some((_, hasher)) = &mut self.sha256 {
            hasher.update(bytes);
        }
        if let Some((_, hasher)) = &mut self.sha512 {
            hasher.update(bytes);
        }
        deadline.check_cancelled()?;
        if let Some((half, extended)) = budget.after_half
            && self.size > half
        {
            *deadline = extended;
        }
        Ok(())
    }

    fn prepare_alternate(&mut self, error: &SteamCmdError) {
        self.inherited = self.version.is_some()
            && source_unavailable(error)
            && self.size > 0
            && self.integrity.size.is_some_and(|total| self.size < total);
        if !self.inherited {
            self.size = 0;
        }
    }
}

async fn download_file_with_header_budget<F>(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
    integrity: DownloadIntegrity<'_>,
    deadline: InstallDeadline,
    header_budget: Duration,
    mut on_progress: F,
) -> Result<DownloadedFile, SteamCmdError>
where
    F: FnMut(u64, Option<u64>),
{
    let candidates = attempts(url);
    // Only cancellable network boundaries race the token. The owner must stay
    // alive until queued file writes finish and the staging handle is closed.
    download_file_from_candidates_with_request(
        DownloadRequest {
            client,
            header_budget,
            slow_window: ranges::SLOW_WINDOW,
        },
        &candidates,
        destination,
        integrity,
        deadline,
        &mut on_progress,
    )
    .await
}

#[cfg(test)]
async fn download_file_from_candidates(
    client: &reqwest::Client,
    candidates: &[String],
    destination: &Path,
    integrity: DownloadIntegrity<'_>,
    deadline: InstallDeadline,
) -> Result<DownloadedFile, SteamCmdError> {
    download_file_from_candidates_with_progress(
        client,
        candidates,
        destination,
        integrity,
        deadline,
        &mut |_, _| {},
    )
    .await
}

pub(super) async fn download_file_from_candidates_with_progress<F>(
    client: &reqwest::Client,
    candidates: &[String],
    destination: &Path,
    integrity: DownloadIntegrity<'_>,
    deadline: InstallDeadline,
    on_progress: &mut F,
) -> Result<DownloadedFile, SteamCmdError>
where
    F: FnMut(u64, Option<u64>),
{
    download_file_from_candidates_with_request(
        DownloadRequest {
            client,
            header_budget: REQUEST_BUDGET,
            slow_window: ranges::SLOW_WINDOW,
        },
        candidates,
        destination,
        integrity,
        deadline,
        on_progress,
    )
    .await
}

async fn download_file_from_candidates_with_request<F>(
    request: DownloadRequest<'_>,
    candidates: &[String],
    destination: &Path,
    integrity: DownloadIntegrity<'_>,
    deadline: InstallDeadline,
    on_progress: &mut F,
) -> Result<DownloadedFile, SteamCmdError>
where
    F: FnMut(u64, Option<u64>),
{
    deadline.check_cancelled()?;
    if let Some(parent) = destination.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|source| SteamCmdError::CreatePath {
                path: parent.to_owned(),
                source,
            })?;
    }
    deadline.check_cancelled()?;
    let (path, file) = create_minecraft_staging_file(destination)?;
    let mut downloaded = DownloadedFile {
        path,
        source: String::new(),
        persisted: false,
    };
    let mut file = tokio::fs::File::from_std(file);
    let result = async {
        let mut last_error = None;
        let mut transfer = FileTransfer {
            integrity,
            mirrors: if integrity.resume_across_mirrors
                && integrity.resumable_size().is_some()
                && candidates.len() > 1
            {
                candidates
            } else {
                &[]
            },
            ..Default::default()
        };
        for (index, candidate) in candidates.iter().enumerate() {
            deadline.check_cancelled()?;
            let budget = FileBudget::new(deadline, candidates.len(), index, integrity);
            let result = loop {
                let result = stream_file(
                    request,
                    candidate,
                    &mut file,
                    &downloaded.path,
                    &mut transfer,
                    budget,
                    on_progress,
                )
                .await;
                match result {
                    // The previous mirror may have supplied a corrupt prefix.
                    // Give this mirror its own full attempt within the same budget.
                    Err(error)
                        if transfer.inherited
                            && permits_source_fallback(&error)
                            && !source_unavailable(&error) =>
                    {
                        last_error = Some(prefer_source_failure(last_error.take(), error));
                        transfer.size = 0;
                        transfer.inherited = false;
                    }
                    other => break other,
                }
            };
            match finish_candidate(result, candidate, deadline) {
                Ok(()) => {
                    file.flush()
                        .await
                        .map_err(|error| download_error(candidate, error))?;
                    file.sync_all()
                        .await
                        .map_err(|error| download_error(candidate, error))?;
                    deadline.check_cancelled()?;
                    downloaded.source = candidate.clone();
                    if integrity.has_digest() {
                        downloaded.record_success();
                    }
                    return Ok(());
                }
                Err(error) => {
                    if !permits_source_fallback(&error) {
                        return Err(prefer_source_failure(last_error.take(), error));
                    }
                    app_network::record_failure(candidate);
                    transfer.prepare_alternate(&error);
                    last_error = Some(prefer_source_failure(last_error.take(), error));
                }
            }
        }
        Err(last_error
            .unwrap_or_else(|| download_error("download source", "no source was available")))
    }
    .await;
    // Tokio file writes run on its blocking pool. Dropping the async wrapper
    // alone can leave that worker holding the Windows file handle, preventing
    // the staging guard from deleting a cancelled download. into_std waits for
    // every in-flight operation before returning the final owned handle.
    drop(file.into_std().await);
    result?;
    deadline.check_cancelled()?;
    Ok(downloaded)
}

async fn stream_file<F>(
    request: DownloadRequest<'_>,
    url: &str,
    file: &mut tokio::fs::File,
    file_path: &Path,
    transfer: &mut FileTransfer<'_>,
    budget: FileBudget,
    on_progress: &mut F,
) -> Result<(), SteamCmdError>
where
    F: FnMut(u64, Option<u64>),
{
    let mut deadline = budget.initial;
    let integrity = transfer.integrity;
    let resumable = integrity.resumable_size();
    let limit = integrity.size.unwrap_or(ARCHIVE_LIMIT).min(ARCHIVE_LIMIT);
    let too_large = || download_error(url, "download exceeds the expected size or 2 GiB limit");
    let write_error = |source| SteamCmdError::WriteMinecraftServerFile {
        path: file_path.to_owned(),
        source,
    };
    let mut advertised_size = resumable;
    let mut checkpoint = transfer.size;
    let mut retries = 0;
    'download: loop {
        // Drain Tokio's pending write before reusing the offset or truncating the file.
        file.flush().await.map_err(write_error)?;
        deadline.check_cancelled()?;
        let start = transfer.size;
        let mut response = response_with_budget(
            request.client,
            url,
            deadline,
            request.header_budget,
            resumable.map(|total| ArchiveRange {
                start,
                end: total,
                total,
            }),
        )
        .await?;
        // The server may ignore Range and send a fresh representation.
        if response.status() == StatusCode::OK {
            advertised_size = response.content_length().or(resumable);
            if advertised_size.is_some_and(|size| size > limit) {
                return Err(too_large());
            }
            if !transfer.mirrors.is_empty() && advertised_size != resumable {
                return Err(download_error(url, "archive content length mismatch"));
            }
            deadline.check_cancelled()?;
            file.set_len(0).await.map_err(write_error)?;
            file.rewind().await.map_err(write_error)?;
            transfer.inherited = false;
            transfer.size = 0;
            transfer.version = ArchiveVersion::from_mirror(transfer.mirrors, &response);
            // A resumed 206 need not repeat the initial 200's Accept-Ranges.
            transfer.accepts_ranges = response
                .headers()
                .get(header::ACCEPT_RANGES)
                .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"bytes"));
            transfer.sha1 = integrity.sha1.map(|expected| (expected, Sha1::new()));
            transfer.sha256 = integrity.sha256.map(|expected| (expected, Sha256::new()));
            transfer.sha512 = integrity.sha512.map(|expected| (expected, Sha512::new()));
        } else if !transfer.mirrors.is_empty()
            && (transfer.version.is_none()
                || ArchiveVersion::from_mirror(transfer.mirrors, &response) != transfer.version)
        {
            return Err(download_error(
                url,
                "archive source or version changed during resume",
            ));
        }
        on_progress(transfer.size, advertised_size);
        let started = tokio::time::Instant::now();
        let initial_size = transfer.size;
        let mut last_progress = started;
        let error = loop {
            let chunk = match next_chunk(&mut response, url, deadline).await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break 'download,
                Err(error) => break error,
            };
            let size = transfer.size.saturating_add(chunk.len() as u64);
            if size > limit {
                return Err(too_large());
            }
            transfer
                .append(file, file_path, &chunk, budget, &mut deadline)
                .await?;
            drop(chunk);
            if let Some(plan) = ranges::Plan::for_slow_stream(
                request,
                url,
                transfer,
                started.elapsed(),
                size - initial_size,
                budget,
            ) {
                drop(response);
                transfer.tried_ranges = true;
                plan.download(
                    transfer,
                    file,
                    file_path,
                    budget,
                    &mut deadline,
                    on_progress,
                )
                .await?;
                if transfer.size == limit {
                    break 'download;
                }
                // The origin stopped serving ranges. Keep only committed bytes.
                continue 'download;
            }
            if last_progress.elapsed() >= Duration::from_millis(200) {
                on_progress(size, advertised_size);
                last_progress = tokio::time::Instant::now();
            }
        };
        let size = transfer.size;
        // Bound repeated disconnects per window of new bytes. Replaying a
        // prefix after an ignored Range cannot replenish the retry budget.
        if transfer.version.is_some() && size >= checkpoint + RESUME_PROGRESS_WINDOW {
            retries = 0;
            checkpoint = size;
        }
        if !is_interrupted(&error)
            || retries == MAX_BODY_RETRIES
            || (!transfer.mirrors.is_empty() && transfer.version.is_none())
        {
            return Err(error);
        }
        // Keep the original one-shot restart for a lone source, but never
        // restart an exhausted range transfer or retry a stalled offset.
        if budget.single_source && retries == 0 && (resumable.is_none() || size == 0) {
            app_network::record_failure(url);
            transfer.size = 0;
        } else if size <= start || resumable.is_none_or(|total| size >= total) {
            return Err(error);
        }
        retries += 1;
    }
    let size = transfer.size;
    if size == 0
        || integrity
            .size
            .or(advertised_size)
            .is_some_and(|expected| size != expected)
    {
        return Err(download_error(
            url,
            format!(
                "download size mismatch: received {size} bytes, expected {:?}",
                integrity.size.or(advertised_size)
            ),
        ));
    }
    verify_digest(url, "SHA-1", transfer.sha1.take())?;
    if let Err(error) = verify_digest(url, "SHA-256", transfer.sha256.take()) {
        // A subsequent mirror must not import ranges from a known bad source.
        transfer.tried_ranges = true;
        return Err(error);
    }
    verify_digest(url, "SHA-512", transfer.sha512.take())?;
    on_progress(size, advertised_size);
    Ok(())
}

fn verify_digest<D: Digest>(
    url: &str,
    algorithm: &str,
    digest: Option<(&str, D)>,
) -> Result<(), SteamCmdError> {
    let Some((expected, hasher)) = digest else {
        return Ok(());
    };
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !expected.eq_ignore_ascii_case(&actual) {
        return Err(download_error(
            url,
            format!("{algorithm} checksum mismatch: expected {expected}, got {actual}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "http_download_tests.rs"]
mod tests;

#[cfg(windows)]
#[path = "http_native_download.rs"]
mod native;
#[cfg(windows)]
pub(super) use native::{NativeDownloadEvent, download_native_package_with_progress};
