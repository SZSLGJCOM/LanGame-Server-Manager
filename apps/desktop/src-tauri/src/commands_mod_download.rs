use super::*;
use sha2::Digest;

const MOD_DOWNLOAD_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const MOD_DOWNLOAD_STARTUP_ALLOWANCE: Duration = Duration::from_secs(120);
const MOD_DOWNLOAD_MIN_BYTES_PER_SECOND: u64 = 64 * 1024;
const SLOW_MOD_DOWNLOAD_TOTAL_TIMEOUT: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Clone, Copy)]
enum TransferBudget {
    Standard,
    Slow { deadline: std::time::Instant },
}

impl TransferBudget {
    fn slow() -> Self {
        Self::Slow {
            deadline: std::time::Instant::now() + SLOW_MOD_DOWNLOAD_TOTAL_TIMEOUT,
        }
    }

    async fn expired(self) {
        match self {
            Self::Standard => std::future::pending().await,
            Self::Slow { deadline } => {
                tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await
            }
        }
    }

    fn read_budget(
        self,
        now: std::time::Instant,
        started: std::time::Instant,
        idle_since: std::time::Instant,
        received_bytes: u64,
    ) -> Result<Duration, ModDownloadFailure> {
        match self {
            Self::Standard => download_read_budget(now.duration_since(started), received_bytes)
                .map_err(ModDownloadFailure::Interrupted),
            Self::Slow { deadline } => {
                let remaining = deadline.saturating_duration_since(now);
                if remaining.is_zero() {
                    return Err(ModDownloadFailure::TimeLimit);
                }
                let idle = MOD_DOWNLOAD_IDLE_TIMEOUT.saturating_sub(now.duration_since(idle_since));
                if idle.is_zero() {
                    return Err(ModDownloadFailure::Interrupted(
                        "mod package download stopped making progress".into(),
                    ));
                }
                Ok(remaining.min(idle))
            }
        }
    }

    fn timeout_failure(self) -> ModDownloadFailure {
        if matches!(self, Self::Slow { deadline } if std::time::Instant::now() >= deadline) {
            ModDownloadFailure::TimeLimit
        } else {
            ModDownloadFailure::Interrupted("mod package download stopped making progress".into())
        }
    }
}

fn package_client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(concat!("LanGameServerManager/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
}

pub(in crate::commands) fn mod_package_client() -> Result<reqwest::Client, String> {
    package_client_builder()
        .build()
        .map_err(|error| format!("failed to build mod package downloader: {error}"))
}

pub(in crate::commands) fn fixed_archive_client() -> Result<reqwest::Client, String> {
    package_client_builder()
        .https_only(true)
        .referer(false)
        .read_timeout(MOD_DOWNLOAD_IDLE_TIMEOUT)
        .build()
        .map_err(|error| format!("failed to build archive downloader: {error}"))
}

pub(in crate::commands) fn transfer_allowance(bytes: u64) -> Duration {
    MOD_DOWNLOAD_STARTUP_ALLOWANCE.saturating_add(Duration::from_secs(
        bytes / MOD_DOWNLOAD_MIN_BYTES_PER_SECOND,
    ))
}

fn download_read_budget(elapsed: Duration, received_bytes: u64) -> Result<Duration, String> {
    let allowance = transfer_allowance(received_bytes);
    let remaining = allowance.saturating_sub(elapsed);
    if remaining.is_zero() {
        return Err("mod package transfer is too slow to continue (64 KiB/s minimum after the startup allowance)".into());
    }
    Ok(remaining.min(MOD_DOWNLOAD_IDLE_TIMEOUT))
}

pub(super) async fn fetch_modrinth_project_names(
    client: &reqwest::Client,
    project_id: &str,
    reference: &str,
) -> Result<Vec<String>, String> {
    if !is_modrinth_project_token(project_id) {
        return Err("Modrinth metadata has an invalid canonical project ID".into());
    }
    let request = client
        .get(format!("https://api.modrinth.com/v2/project/{project_id}"))
        .build()
        .map_err(|error| error.to_string())?;
    let response = app_network::read_public_bytes(
        client,
        request,
        Duration::from_secs(12),
        512 * 1024,
        app_network::SourcePreference::InternationalFirst,
    )
    .await
    .map_err(|error| format!("failed to identify Modrinth project: {error}"))?;
    #[derive(serde::Deserialize)]
    struct Project {
        id: String,
        slug: String,
    }
    let project: Project = serde_json::from_slice(&response.bytes)
        .map_err(|error| format!("invalid Modrinth project metadata: {error}"))?;
    if project.id != project_id || !is_modrinth_project_token(&project.slug) {
        return Err("Modrinth project metadata does not match the selected version".into());
    }
    Ok(vec![project.id, project.slug, reference.to_string()])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModDownloadDigest {
    Sha512([u8; 64]),
    Sha1([u8; 20]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::commands) struct ModDownloadIntegrity {
    size: u64,
    digest: ModDownloadDigest,
}

impl ModDownloadIntegrity {
    pub(super) fn from_modrinth_file(file: &ModrinthVersionFile) -> Result<Self, String> {
        let digest = if let Some(value) = file.hashes.get("sha512") {
            ModDownloadDigest::Sha512(parse_mod_download_digest(value, "SHA-512")?)
        } else if let Some(value) = file.hashes.get("sha1") {
            ModDownloadDigest::Sha1(parse_mod_download_digest(value, "SHA-1")?)
        } else {
            return Err(String::from(
                "Modrinth file metadata has no supported checksum",
            ));
        };
        Ok(Self {
            size: file.size,
            digest,
        })
    }
}

fn parse_mod_download_digest<const N: usize>(
    value: &str,
    algorithm: &str,
) -> Result<[u8; N], String> {
    if value.len() != N * 2 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "Modrinth file metadata has an invalid {algorithm} checksum"
        ));
    }
    let mut digest = [0; N];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)
            .map_err(|_| format!("Modrinth file metadata has an invalid {algorithm} checksum"))?;
    }
    Ok(digest)
}

enum ModDownloadHasher {
    Sha512(sha2::Sha512),
    Sha1(sha1::Sha1),
}

impl ModDownloadHasher {
    fn new(integrity: ModDownloadIntegrity) -> Self {
        match integrity.digest {
            ModDownloadDigest::Sha512(_) => Self::Sha512(sha2::Sha512::new()),
            ModDownloadDigest::Sha1(_) => Self::Sha1(sha1::Sha1::new()),
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Sha512(hasher) => hasher.update(bytes),
            Self::Sha1(hasher) => hasher.update(bytes),
        }
    }

    fn verify(self, integrity: ModDownloadIntegrity, received_bytes: u64) -> Result<(), String> {
        if received_bytes != integrity.size {
            return Err(mod_download_metadata_size_error(
                received_bytes,
                integrity.size,
            ));
        }
        let (matches, algorithm) = match (self, integrity.digest) {
            (Self::Sha512(hasher), ModDownloadDigest::Sha512(expected)) => {
                (hasher.finalize()[..] == expected, "SHA-512")
            }
            (Self::Sha1(hasher), ModDownloadDigest::Sha1(expected)) => {
                (hasher.finalize()[..] == expected, "SHA-1")
            }
            _ => {
                return Err(String::from(
                    "mod package checksum algorithm changed during download",
                ));
            }
        };
        if !matches {
            return Err(format!("mod package {algorithm} checksum mismatch"));
        }
        Ok(())
    }
}

enum ModDownloadWriteMessage {
    Chunk(Vec<u8>),
    Finish {
        prepared: tokio::sync::oneshot::Sender<Result<(), String>>,
        commit: std::sync::mpsc::Receiver<()>,
    },
}

struct DownloadedFileCleanup {
    path: PathBuf,
    armed: bool,
}

impl DownloadedFileCleanup {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn keep(mut self) -> PathBuf {
        self.armed = false;
        self.path.clone()
    }
}

impl Drop for DownloadedFileCleanup {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::commands) struct ModDownloadRequest<'a> {
    pub(in crate::commands) download_url: &'a str,
    pub(in crate::commands) package_name: &'a str,
    pub(in crate::commands) version: &'a str,
    pub(in crate::commands) preferred_filename: Option<&'a str>,
    pub(in crate::commands) fallback_extension: &'a str,
    pub(in crate::commands) integrity: Option<ModDownloadIntegrity>,
    pub(in crate::commands) max_bytes: Option<u64>,
    pub(in crate::commands) download_root: &'a Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::commands) struct ModDownloadProgress {
    pub(in crate::commands) attempt: u32,
    pub(in crate::commands) received_bytes: u64,
    pub(in crate::commands) total_bytes: Option<u64>,
}

// Observation is synchronous and best effort. Callers must keep it nonblocking;
// publishing an event must not turn a disconnected UI into a download failure.
pub(in crate::commands) type ModDownloadObserver = Arc<dyn Fn(ModDownloadProgress) + Send + Sync>;

struct DownloadProgressReporter<'a> {
    observer: Option<&'a ModDownloadObserver>,
    attempt: u32,
    last_report: Option<std::time::Instant>,
}

impl DownloadProgressReporter<'_> {
    fn report(&mut self, received_bytes: u64, total_bytes: Option<u64>, force: bool) {
        let Some(observer) = self.observer else {
            return;
        };
        let now = std::time::Instant::now();
        if !force
            && self
                .last_report
                .is_some_and(|last| now.duration_since(last) < Duration::from_secs(1))
        {
            return;
        }
        self.last_report = Some(now);
        observer(ModDownloadProgress {
            attempt: self.attempt,
            received_bytes,
            total_bytes,
        });
    }
}

#[derive(Debug)]
pub(in crate::commands) enum ModDownloadFailure {
    Network(String),
    Interrupted(String),
    Http(String),
    Terminal(String),
    SizeLimit { received_bytes: u64, max_bytes: u64 },
    TimeLimit,
    Cancelled,
}

impl ModDownloadFailure {
    fn message(self) -> String {
        match self {
            Self::Network(value)
            | Self::Interrupted(value)
            | Self::Http(value)
            | Self::Terminal(value) => value,
            Self::SizeLimit {
                received_bytes,
                max_bytes,
            } => mod_download_size_limit_error(received_bytes, max_bytes),
            Self::TimeLimit => "Mod package transfer exceeded its four hour download limit".into(),
            Self::Cancelled => "Mod package preparation was cancelled".into(),
        }
    }
}

impl From<String> for ModDownloadFailure {
    fn from(value: String) -> Self {
        Self::Terminal(value)
    }
}

pub(in crate::commands) async fn download_mod_site_file_with_limit(
    client: &reqwest::Client,
    request: ModDownloadRequest<'_>,
) -> Result<PathBuf, String> {
    download_mod_site_file_with_limit_inner(client, request, None, TransferBudget::Standard, None)
        .await
        .map_err(ModDownloadFailure::message)
}

pub(in crate::commands) async fn download_mod_site_file_with_limit_and_cancellation(
    client: &reqwest::Client,
    request: ModDownloadRequest<'_>,
    cancellation: &app_steamcmd::InstallCancellation,
) -> Result<PathBuf, ModDownloadFailure> {
    download_mod_site_file_with_limit_inner(
        client,
        request,
        Some(cancellation),
        TransferBudget::Standard,
        None,
    )
    .await
}

/// Nexus's free CDN can make steady progress below the normal package rate.
/// Keep the same size, idle, disk and cancellation checks; bound all retries
/// together instead of rejecting a valid slow stream for its average speed.
pub(in crate::commands) async fn download_mod_site_file_with_slow_transfer_budget(
    client: &reqwest::Client,
    request: ModDownloadRequest<'_>,
    cancellation: &app_steamcmd::InstallCancellation,
    observer: Option<ModDownloadObserver>,
) -> Result<PathBuf, ModDownloadFailure> {
    download_mod_site_file_with_limit_inner(
        client,
        request,
        Some(cancellation),
        TransferBudget::slow(),
        observer,
    )
    .await
}

async fn cancelled(cancellation: Option<&app_steamcmd::InstallCancellation>) {
    match cancellation {
        Some(cancellation) => cancellation.cancelled().await,
        None => std::future::pending().await,
    }
}

async fn download_mod_site_file_with_limit_inner(
    client: &reqwest::Client,
    request: ModDownloadRequest<'_>,
    cancellation: Option<&app_steamcmd::InstallCancellation>,
    budget: TransferBudget,
    observer: Option<ModDownloadObserver>,
) -> Result<PathBuf, ModDownloadFailure> {
    if let Some(integrity) = request.integrity
        && let Some(max_bytes) = request.max_bytes
        && integrity.size > max_bytes
    {
        return Err(ModDownloadFailure::SizeLimit {
            received_bytes: integrity.size,
            max_bytes,
        });
    }
    let candidates = app_network::official_url_candidates(
        request.download_url,
        app_network::SourcePreference::InternationalFirst,
    );
    let mut failures = Vec::new();
    let mut attempt_number = 0;
    for candidate in &candidates {
        // Header retries already belong to app-network. Only an interrupted body
        // may restart once at a single source, without replaying terminal headers.
        for retry in 0..if candidates.len() == 1 { 2 } else { 1 } {
            let attempt = ModDownloadRequest {
                download_url: candidate,
                ..request
            };
            if cancellation.is_some_and(|cancellation| cancellation.is_cancelled()) {
                return Err(ModDownloadFailure::Cancelled);
            }
            attempt_number += 1;
            match download_mod_file_from_source(
                client,
                attempt,
                cancellation,
                budget,
                observer.as_ref(),
                attempt_number,
            )
            .await
            {
                Ok(path) => {
                    app_network::record_success(candidate);
                    return Ok(path);
                }
                Err(
                    error @ (ModDownloadFailure::Terminal(_)
                    | ModDownloadFailure::SizeLimit { .. }
                    | ModDownloadFailure::TimeLimit
                    | ModDownloadFailure::Http(_)
                    | ModDownloadFailure::Cancelled),
                ) => {
                    return Err(error);
                }
                Err(ModDownloadFailure::Network(error)) => {
                    app_network::record_failure(candidate);
                    failures.push(error);
                    break;
                }
                Err(ModDownloadFailure::Interrupted(error)) => {
                    app_network::record_failure(candidate);
                    failures.push(error);
                    if retry > 0 {
                        break;
                    }
                }
            }
        }
    }
    Err(ModDownloadFailure::Network(format!(
        "mod package could not be downloaded: {}",
        failures.join("; ")
    )))
}

async fn download_mod_file_from_source(
    client: &reqwest::Client,
    request: ModDownloadRequest<'_>,
    cancellation: Option<&app_steamcmd::InstallCancellation>,
    budget: TransferBudget,
    observer: Option<&ModDownloadObserver>,
    attempt: u32,
) -> Result<PathBuf, ModDownloadFailure> {
    if matches!(budget, TransferBudget::Slow { deadline } if std::time::Instant::now() >= deadline)
    {
        return Err(ModDownloadFailure::TimeLimit);
    }
    let mut progress = DownloadProgressReporter {
        observer,
        attempt,
        last_report: None,
    };
    progress.report(0, None, true);
    let ModDownloadRequest {
        download_url,
        package_name,
        version,
        preferred_filename,
        fallback_extension,
        integrity,
        max_bytes,
        download_root,
    } = request;
    let http_request = client
        .get(download_url)
        .build()
        .map_err(|error| format!("failed to prepare mod package download: {error}"))?;
    let response = tokio::select! {
        biased;
        _=cancelled(cancellation)=>return Err(ModDownloadFailure::Cancelled),
        _=budget.expired()=>return Err(ModDownloadFailure::TimeLimit),
        result=app_network::send_with_retry(client,http_request,Duration::from_secs(20))=>result,
    };
    let mut response = response.map_err(|error| {
        if error.permits_source_fallback() {
            ModDownloadFailure::Network(format!("failed to download mod package: {error}"))
        } else if matches!(
            error,
            app_network::NetworkError::Status { .. }
                | app_network::NetworkError::RetryDeferred { .. }
        ) {
            ModDownloadFailure::Http(format!("failed to download mod package: {error}"))
        } else {
            ModDownloadFailure::Terminal(format!("failed to download mod package: {error}"))
        }
    })?;
    if let Some(length) = response.content_length()
        && let Some(max_bytes) = max_bytes
        && length > max_bytes
    {
        return Err(ModDownloadFailure::SizeLimit {
            received_bytes: length,
            max_bytes,
        });
    }

    let source_filename = preferred_filename
        .map(sanitize_mod_site_filename)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            format!(
                "{}.{}",
                sanitize_mod_site_filename(package_name),
                sanitize_mod_site_filename(fallback_extension)
            )
        });
    let file_name = format!(
        "langame-mod-{}-{}-{}-{}",
        sanitize_mod_site_filename(package_name),
        sanitize_mod_site_filename(version),
        uuid::Uuid::new_v4().simple(),
        source_filename
    );
    let path = download_root.join(file_name);
    let writer_path = path.clone();
    let expected_bytes = response.content_length();
    progress.report(0, expected_bytes, true);
    let (message_sender, message_receiver) = tokio::sync::mpsc::channel(2);
    let (ready_sender, ready_receiver) = tokio::sync::oneshot::channel();
    let writer = tokio::task::spawn_blocking(move || {
        write_downloaded_mod_file(
            writer_path,
            message_receiver,
            ready_sender,
            integrity,
            expected_bytes,
        )
    });
    let ready = ready_receiver
        .await
        .map_err(|_| String::from("mod package download writer stopped unexpectedly"))
        .and_then(|result| result);
    if let Err(error) = ready {
        drop(message_sender);
        return Err(settle_aborted_mod_download(writer, error.into()).await);
    }
    let cleanup = DownloadedFileCleanup::new(path);

    let mut received_bytes = 0u64;
    let started = std::time::Instant::now();
    let mut idle_since = started;
    loop {
        let wait_budget = match budget.read_budget(
            std::time::Instant::now(),
            started,
            idle_since,
            received_bytes,
        ) {
            Ok(budget) => budget,
            Err(error) => {
                drop(message_sender);
                return Err(settle_aborted_mod_download(writer, error).await);
            }
        };
        let received = tokio::select! {
            biased;
            _=cancelled(cancellation)=> {
                drop(message_sender);
                return Err(settle_aborted_mod_download(writer, ModDownloadFailure::Cancelled).await);
            },
            result=tokio::time::timeout(wait_budget,response.chunk())=>result,
        };
        let chunk = match received {
            Ok(Ok(Some(chunk))) => chunk,
            Ok(Ok(None)) => break,
            Ok(Err(error)) => {
                drop(message_sender);
                return Err(settle_aborted_mod_download(
                    writer,
                    ModDownloadFailure::Interrupted(format!(
                        "failed to read mod package download: {}",
                        error.without_url()
                    )),
                )
                .await);
            }
            Err(_) => {
                drop(message_sender);
                return Err(settle_aborted_mod_download(writer, budget.timeout_failure()).await);
            }
        };
        if chunk.is_empty() {
            // An empty decoder chunk is not download progress.
            continue;
        }
        let Some(total) = received_bytes.checked_add(chunk.len() as u64) else {
            drop(message_sender);
            return Err(settle_aborted_mod_download(
                writer,
                String::from("mod package download size overflowed").into(),
            )
            .await);
        };
        received_bytes = total;
        if let Some(max_bytes) = max_bytes
            && received_bytes > max_bytes
        {
            drop(message_sender);
            return Err(settle_aborted_mod_download(
                writer,
                ModDownloadFailure::SizeLimit {
                    received_bytes,
                    max_bytes,
                },
            )
            .await);
        }
        if let Some(expected) = integrity
            && received_bytes > expected.size
        {
            drop(message_sender);
            return Err(settle_aborted_mod_download(
                writer,
                mod_download_metadata_size_error(received_bytes, expected.size).into(),
            )
            .await);
        }
        let queued = tokio::select! {
            biased;
            _=cancelled(cancellation)=>Err(ModDownloadFailure::Cancelled),
            _=budget.expired()=>Err(ModDownloadFailure::TimeLimit),
            result=message_sender.send(ModDownloadWriteMessage::Chunk(chunk.to_vec()))=>
                result.map_err(|_| ModDownloadFailure::Terminal(
                    "mod package download writer stopped unexpectedly".into(),
                )),
        };
        if let Err(error) = queued {
            drop(message_sender);
            return Err(settle_aborted_mod_download(writer, error).await);
        }
        // Writer backpressure is not a network stall. Only positive chunks
        // begin another idle read window; the overall deadline never resets.
        idle_since = std::time::Instant::now();
        progress.report(received_bytes, expected_bytes, false);
    }

    // These are received and queued bytes, not a successful installation. The
    // writer still verifies and flushes before ownership can be committed.
    progress.report(received_bytes, expected_bytes, true);

    let (prepared_sender, prepared_receiver) = tokio::sync::oneshot::channel();
    let (commit_sender, commit_receiver) = std::sync::mpsc::channel();
    if message_sender
        .send(ModDownloadWriteMessage::Finish {
            prepared: prepared_sender,
            commit: commit_receiver,
        })
        .await
        .is_err()
    {
        drop(commit_sender);
        drop(message_sender);
        return Err(settle_aborted_mod_download(
            writer,
            String::from("mod package download writer stopped unexpectedly").into(),
        )
        .await);
    }
    let prepared = prepared_receiver
        .await
        .map_err(|_| String::from("mod package download writer stopped unexpectedly"))
        .and_then(|result| result);
    if let Err(error) = prepared {
        drop(commit_sender);
        drop(message_sender);
        return Err(settle_aborted_mod_download(writer, error.into()).await);
    }
    if cancellation.is_some_and(|cancellation| cancellation.is_cancelled()) {
        drop(commit_sender);
        drop(message_sender);
        return Err(settle_aborted_mod_download(writer, ModDownloadFailure::Cancelled).await);
    }
    if commit_sender.send(()).is_err() {
        drop(message_sender);
        return Err(settle_aborted_mod_download(
            writer,
            String::from("mod package download writer stopped unexpectedly").into(),
        )
        .await);
    }
    match wait_for_mod_download_writer(writer).await? {
        DownloadWriteCompletion::Committed => Ok(cleanup.keep()),
        DownloadWriteCompletion::Cancelled => Err(ModDownloadFailure::Cancelled),
    }
}

fn mod_download_size_limit_error(received_bytes: u64, max_bytes: u64) -> String {
    format!(
        "mod package is too large to install automatically ({} MiB > {} MiB)",
        received_bytes / 1024 / 1024,
        max_bytes / 1024 / 1024
    )
}

fn mod_download_metadata_size_error(received_bytes: u64, expected_bytes: u64) -> String {
    format!(
        "mod package size does not match metadata ({received_bytes} bytes received, {expected_bytes} expected)"
    )
}

#[derive(Debug, PartialEq, Eq)]
enum DownloadWriteCompletion {
    Committed,
    Cancelled,
}

fn write_downloaded_mod_file(
    path: PathBuf,
    mut messages: tokio::sync::mpsc::Receiver<ModDownloadWriteMessage>,
    ready: tokio::sync::oneshot::Sender<Result<(), String>>,
    integrity: Option<ModDownloadIntegrity>,
    expected_bytes: Option<u64>,
) -> Result<DownloadWriteCompletion, String> {
    use crate::commands::commands_mod_capacity::{ModSpaceBudget, require_mod_capacity};
    let capacity = (|| {
        require_mod_capacity(&path, expected_bytes.unwrap_or(0))?;
        ModSpaceBudget::new(&path)
    })();
    let mut capacity = match capacity {
        Ok(capacity) => capacity,
        Err(error) => {
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    let file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(error) => {
            let message = format!(
                "failed to create downloaded mod package {}: {}",
                path.display(),
                error
            );
            let _ = ready.send(Err(message.clone()));
            return Err(message);
        }
    };
    if ready.send(Ok(())).is_err() {
        drop(file);
        remove_cancelled_download(&path)?;
        return Ok(DownloadWriteCompletion::Cancelled);
    }

    let mut file = Some(file);
    let mut committed = false;
    let mut hasher = integrity.map(ModDownloadHasher::new);
    let mut received_bytes = 0u64;
    let result = loop {
        match messages.blocking_recv() {
            Some(ModDownloadWriteMessage::Chunk(chunk)) => {
                if let Err(error) = capacity.before_write(chunk.len()) {
                    break Err(error);
                }
                let Some(output) = file.as_mut() else {
                    break Err(String::from(
                        "mod package download writer was already finalized",
                    ));
                };
                if let Err(error) = output.write_all(&chunk) {
                    break Err(format!("failed to write downloaded mod package: {error}"));
                }
                let Some(total) = received_bytes.checked_add(chunk.len() as u64) else {
                    break Err(String::from("mod package download size overflowed"));
                };
                received_bytes = total;
                if let Some(hasher) = &mut hasher {
                    hasher.update(&chunk);
                }
            }
            Some(ModDownloadWriteMessage::Finish { prepared, commit }) => {
                if let Some((hasher, expected)) = hasher.take().zip(integrity)
                    && let Err(error) = hasher.verify(expected, received_bytes)
                {
                    let _ = prepared.send(Err(error.clone()));
                    break Err(error);
                }
                let Some(output) = file.take() else {
                    break Err(String::from(
                        "mod package download writer was already finalized",
                    ));
                };
                let sync_result = output
                    .sync_all()
                    .map_err(|error| format!("failed to flush downloaded mod package: {error}"));
                drop(output);
                let acknowledged = prepared.send(sync_result.clone()).is_ok();
                if let Err(error) = sync_result {
                    break Err(error);
                }
                if !acknowledged {
                    break Ok(DownloadWriteCompletion::Cancelled);
                }
                committed = commit.recv().is_ok();
                break if committed {
                    Ok(DownloadWriteCompletion::Committed)
                } else {
                    Ok(DownloadWriteCompletion::Cancelled)
                };
            }
            None => break Ok(DownloadWriteCompletion::Cancelled),
        }
    };
    drop(file);
    if !committed && let Err(cleanup) = remove_cancelled_download(&path) {
        return Err(match result {
            Err(error) => format!("{error}; {cleanup}"),
            Ok(_) => cleanup,
        });
    }
    result
}

async fn wait_for_mod_download_writer(
    writer: tokio::task::JoinHandle<Result<DownloadWriteCompletion, String>>,
) -> Result<DownloadWriteCompletion, String> {
    writer
        .await
        .map_err(|error| format!("mod package download writer failed: {error}"))?
}

fn remove_cancelled_download(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|error| {
        format!(
            "failed to remove cancelled mod package {}: {error}",
            path.display()
        )
    })
}

/// A request/body failure never hides a concurrent disk or cleanup failure.
/// Cancellation is acknowledged only after the writer has closed and removed
/// its unpublished file. Startup policy can then distinguish its own deadline.
async fn settle_aborted_mod_download(
    writer: tokio::task::JoinHandle<Result<DownloadWriteCompletion, String>>,
    failure: ModDownloadFailure,
) -> ModDownloadFailure {
    match wait_for_mod_download_writer(writer).await {
        Ok(DownloadWriteCompletion::Cancelled) => failure,
        Ok(DownloadWriteCompletion::Committed) => ModDownloadFailure::Terminal(
            "mod package writer committed after its request was aborted".into(),
        ),
        Err(error) => ModDownloadFailure::Terminal(format!("{}; {error}", failure.message())),
    }
}

#[cfg(test)]
#[path = "commands_mod_download_tests.rs"]
mod tests;
