use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use super::list_directories_sorted;

/// Project Zomboid selects folders at build.major precision, ignoring the patch.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Build(u32, u32);

impl Build {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if !text.bytes().all(|b| b == b'.' || b.is_ascii_digit()) {
            return None;
        }
        let mut parts = text.split('.');
        let build = parts.next()?.parse().ok()?;
        let major = parts.next().unwrap_or("0").parse().ok()?;
        if let Some(patch) = parts.next() {
            patch.parse::<u32>().ok()?;
        }
        parts.next().is_none().then_some(Self(build, major))
    }
}

/// The launch log carries the game version but can outlive an upgrade. Match
/// its revision to the installed game's GitVersion constant before using it.
pub(super) fn installed(install_root: &Path, config_file: &Path) -> Option<Build> {
    let config = config_file.parent()?.canonicalize().ok()?;
    let log = config
        .join("runtime-home/Zomboid/server-console.txt")
        .canonicalize()
        .ok()?;
    if !log.starts_with(config) || !log.is_file() {
        return None;
    }
    let mut header = Vec::new();
    File::open(log)
        .ok()?
        .take(64 * 1024)
        .read_to_end(&mut header)
        .ok()?;
    let header = String::from_utf8_lossy(&header);
    let mut fields = header
        .lines()
        .find_map(|line| line.split_once("> version=").map(|(_, body)| body))?
        .split_ascii_whitespace();
    let build = Build::parse(fields.next()?)?;
    let jar = install_root.join("java/projectzomboid.jar");
    if build.0 < 42 && !jar.exists() && install_root.join("zombie/core/Core.class").is_file() {
        return Some(build);
    }
    let revision = fields.next()?.as_bytes();
    if !(7..=40).contains(&revision.len()) || !revision.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut archive = zip::ZipArchive::new(BufReader::new(File::open(jar).ok()?)).ok()?;
    let mut metadata = Vec::new();
    archive
        .by_name("zombie/GitVersion.class")
        .ok()?
        .take(4096)
        .read_to_end(&mut metadata)
        .ok()?;
    metadata
        .windows(revision.len())
        .any(|value| value == revision)
        .then_some(build)
}

pub(super) fn content_roots(
    mod_dir: &Path,
    build: Option<Build>,
) -> Result<(PathBuf, Option<PathBuf>), &'static str> {
    if build.is_some_and(|v| v.0 < 42) {
        return Ok((mod_dir.to_owned(), None));
    }
    let mut selected = None;
    let mut common = None;
    for path in list_directories_sorted(mod_dir) {
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.eq_ignore_ascii_case("common") {
            common = Some(path);
            continue;
        }
        let Some(candidate) = Build::parse(name) else {
            continue;
        };
        if candidate.0 < 42
            || build.is_some_and(|v| candidate > v)
            || !path.join("mod.info").is_file()
        {
            continue;
        }
        if let Some((current, _)) = &selected {
            if build.is_none() {
                return Err("Start this server once to identify the compatible Workshop version.");
            }
            if candidate < *current {
                continue;
            }
        }
        selected = Some((candidate, path));
    }
    if let Some((_, path)) = selected {
        return Ok((path, common));
    }
    if build.is_none() && mod_dir.join("mod.info").is_file() {
        return Ok((mod_dir.to_owned(), None));
    }
    if let Some(shared) = common.filter(|p| p.join("mod.info").is_file()) {
        return Ok((shared, None));
    }
    if build.is_none() {
        return Ok((mod_dir.to_owned(), None));
    }
    Err("No compatible Workshop version was found for this Project Zomboid server.")
}
