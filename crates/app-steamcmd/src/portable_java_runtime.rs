use super::*;
use crate::http_download::download_file_with_progress;
use crate::minecraft_java::{java_major_version, parse_major};

pub(super) struct JavaBundle {
    pub(super) root: PathBuf,
    pub(super) major: u16,
    pub(super) archive_sha256: Option<String>,
}

pub(super) async fn prepare(
    context: &InstallLockContext,
    tools: &Path,
    bundle: JavaBundle,
    prefer_installed: bool,
    deadline: InstallDeadline,
    progress: &mut impl FnMut(InstallProgressUpdate),
) -> Result<PortableRuntime, SteamCmdError> {
    let major = bundle.major;
    let bundled = &bundle.root;
    let root = tools.join("runtimes/java").join(major.to_string());
    let _guard =
        acquire_runtime_root(context, &root, &format!("portable-java-{major}"), deadline).await?;
    if prefer_installed
        && let Some(candidate) = compatible_runtime(
            java_candidates(&root, bundled),
            deadline,
            |path, deadline| async move { valid_java(&path, major, deadline).await },
        )
        .await?
    {
        return Ok(runtime(candidate));
    }
    progress(InstallProgressUpdate::stage(
        InstallPhase::Preparing,
        format!("Checking Temurin Java {major} runtime updates..."),
    ));
    let client = http_client()?;
    let package = crate::minecraft_java::latest_runtime_package(&client, major, deadline).await;
    let (url, checksum, size) = match package {
        Ok(package) => package,
        Err(error) => {
            return reuse_existing_runtime(error, &root, bundled, major, deadline, progress).await;
        }
    };
    let cached = cache_roots(&root, "java")
        .into_iter()
        .filter(|path| matches_identity(path, "java", &checksum));
    let current_bundle = bundle
        .archive_sha256
        .as_deref()
        .filter(|digest| digest.eq_ignore_ascii_case(&checksum))
        .map(|_| bundled.to_owned());
    for candidate in cached.chain(current_bundle) {
        if valid_java(&candidate, major, deadline).await? {
            progress(InstallProgressUpdate::stage(
                InstallPhase::Ready,
                format!("Verified the current Temurin Java {major} runtime."),
            ));
            deadline.check_cancelled()?;
            return Ok(runtime(candidate));
        }
    }
    let stage = scratch(&root, "stage");
    let archive_path = scratch(&root, "zip");
    let result = async {
        let detail = format!("Downloading the current Temurin Java {major} runtime...");
        let archive = download_file_with_progress(
            &client,
            &url,
            &archive_path,
            DownloadIntegrity {
                sha256: Some(&checksum),
                size: Some(size),
                ..Default::default()
            },
            deadline,
            |bytes, total| {
                progress(InstallProgressUpdate::download(
                    &detail,
                    bytes,
                    total.or(Some(size)),
                ))
            },
        )
        .await?;
        progress(InstallProgressUpdate::stage(
            InstallPhase::Extracting,
            format!("Preparing an isolated Temurin Java {major} runtime..."),
        ));
        extract_archive(archive.path(), &stage, deadline).await?;
        let staged = extracted_java_root(&stage)?;
        progress(InstallProgressUpdate::stage(
            InstallPhase::Verifying,
            format!("Verifying Temurin Java {major} runtime..."),
        ));
        if !valid_java(&staged, major, deadline).await? {
            return Err(preparation_error(format!(
                "Downloaded Java runtime does not report Java {major}."
            )));
        }
        deadline.check_cancelled()?;
        let published = publish_runtime(&staged, &root, &checksum, "java", &checksum)?;
        Ok(runtime(published))
    }
    .await;
    // A cleanup failure means a child may still hold files. Preserve evidence.
    if !matches!(
        &result,
        Err(SteamCmdError::InstallProcessCleanupFailed { .. })
    ) {
        await_failed_directory_cleanup(vec![stage]).await;
    }
    // The downloader has joined pending file writes and closed its staging
    // handle before returning. Finish directory cleanup before probing a prior
    // runtime; a network outage does not invalidate that healthy installation.
    let result = match result {
        Err(error) => {
            reuse_existing_runtime(error, &root, bundled, major, deadline, progress).await
        }
        ready => ready,
    };
    if result.is_ok() {
        progress(InstallProgressUpdate::stage(
            InstallPhase::Ready,
            format!("Temurin Java {major} runtime is ready."),
        ));
        deadline.check_cancelled()?;
    }
    result
}

async fn reuse_existing_runtime(
    error: SteamCmdError,
    root: &Path,
    bundled: &Path,
    major: u16,
    deadline: InstallDeadline,
    progress: &mut impl FnMut(InstallProgressUpdate),
) -> Result<PortableRuntime, SteamCmdError> {
    if !source_unavailable(&error) {
        return Err(error);
    }
    reuse_checked_runtime(
        error,
        java_candidates(root, bundled),
        major,
        deadline,
        progress,
        |candidate, deadline| async move { valid_java(&candidate, major, deadline).await },
    )
    .await
}

fn java_candidates(root: &Path, bundled: &Path) -> Vec<PathBuf> {
    let mut candidates = cache_roots(root, "java");
    candidates.push(bundled.to_owned());
    candidates
}

async fn reuse_checked_runtime<P, Fut>(
    error: SteamCmdError,
    candidates: Vec<PathBuf>,
    major: u16,
    deadline: InstallDeadline,
    progress: &mut impl FnMut(InstallProgressUpdate),
    probe: P,
) -> Result<PortableRuntime, SteamCmdError>
where
    P: FnMut(PathBuf, InstallDeadline) -> Fut,
    Fut: std::future::Future<Output = Result<bool, SteamCmdError>>,
{
    if !source_unavailable(&error) {
        return Err(error);
    }
    let candidate = compatible_runtime(candidates, deadline, probe).await?;
    let Some(candidate) = candidate else {
        return Err(error);
    };
    degraded(progress, &format!("Java {major}"), &error);
    deadline.check_cancelled()?;
    Ok(runtime(candidate))
}

pub(super) fn minecraft_bundle(install: &Path) -> Result<JavaBundle, SteamCmdError> {
    let metadata = read_json(&minecraft_metadata_path(install))?;
    let major = metadata
        .get("required_java_major")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u16::try_from(value).ok())
        .filter(|major| (8..=99).contains(major))
        .ok_or_else(|| {
            preparation_error(
                "Installed Minecraft metadata has no valid required Java major version.",
            )
        })?;
    Ok(JavaBundle {
        root: install.join("jre"),
        major,
        archive_sha256: metadata
            .get("jre_archive_sha256")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    })
}

pub(super) fn bundled_major(root: &Path) -> Result<u16, SteamCmdError> {
    let file = fs::File::open(root.join("release"))
        .map_err(|error| preparation_error(format!("The package Java runtime is damaged and its release metadata cannot be read: {error}. Repair the server program.")))?;
    let mut bytes = Vec::new();
    file.take(65_537)
        .read_to_end(&mut bytes)
        .map_err(|error| preparation_error(error.to_string()))?;
    if bytes.len() > 65_536 {
        return Err(preparation_error(
            "Package Java release metadata exceeds 64 KiB.",
        ));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| preparation_error("Package Java release metadata is not UTF-8."))?;
    parse_bundled_major(text)
}

fn parse_bundled_major(text: &str) -> Result<u16, SteamCmdError> {
    let field = |key: &str| -> Option<&str> {
        let prefix = format!("{key}=");
        let mut values = text.lines().filter_map(|line| line.strip_prefix(&prefix));
        let value = values.next()?.strip_prefix('"')?.strip_suffix('"')?;
        if values.next().is_some() {
            None
        } else {
            Some(value)
        }
    };
    let version = field("JAVA_VERSION").ok_or_else(|| {
        preparation_error(
            "Package Java release metadata has no unique JAVA_VERSION; repair the server program.",
        )
    })?;
    if !matches!(field("OS_ARCH"), Some("amd64" | "x86_64" | "x64"))
        || (text.lines().any(|line| line.starts_with("OS_NAME="))
            && field("OS_NAME") != Some("Windows"))
        || version.is_empty()
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b"._+".contains(&byte))
    {
        return Err(preparation_error(
            "Package Java release metadata does not identify a stable Windows x64 runtime; repair the server program.",
        ));
    }
    parse_major(&format!("\"{version}\"" )).filter(|major| (8..=99).contains(major))
        .ok_or_else(|| preparation_error("Package Java release metadata has an unsupported JAVA_VERSION; repair the server program."))
}

fn extracted_java_root(stage: &Path) -> Result<PathBuf, SteamCmdError> {
    let entries = fs::read_dir(stage).map_err(|error| preparation_error(error.to_string()))?;
    let mut candidates = entries
        .take(16)
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("bin/java.exe").is_file());
    let candidate = candidates
        .next()
        .ok_or_else(|| preparation_error("Java archive has no bin/java.exe."))?;
    if candidates.next().is_some() {
        return Err(preparation_error(
            "Java archive has multiple runtime roots.",
        ));
    }
    Ok(candidate)
}

async fn valid_java(
    root: &Path,
    major: u16,
    deadline: InstallDeadline,
) -> Result<bool, SteamCmdError> {
    if !root.join("bin/server/jvm.dll").is_file() {
        return Ok(false);
    }
    probe_major(&root.join("bin/java.exe"), deadline)
        .await
        .map(|actual| actual == Some(major))
}

pub(super) async fn probe_major(
    executable: &Path,
    deadline: InstallDeadline,
) -> Result<Option<u16>, SteamCmdError> {
    if !executable.is_file() {
        return Ok(None);
    }
    java_major_version(executable, deadline.limited_to(Duration::from_secs(15))).await
}

fn runtime(root: PathBuf) -> PortableRuntime {
    PortableRuntime {
        executable: Some(root.join("bin/java.exe")),
        environment: BTreeMap::new(),
    }
}

#[cfg(test)]
#[path = "portable_java_runtime_tests.rs"]
mod tests;
