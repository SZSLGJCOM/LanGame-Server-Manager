//! Reviewed upstream packages for the optional local Enshrouded server connector.
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use super::io;

pub(crate) const GAME_SHA256: &str =
    "41bef0566eefafc2c40e44d40d3c95249c718958f11a4677980a063e9fa35ea3";
pub(crate) const MAX_DLL_SIZE: usize = 2_590_208;
const RELEASES: &str = "https://github.com/gettakaro/connectors/releases/download";
const ROLLING_TAG: &str = "enshrouded-dev";
const ENTRY: &str = "TakaroEnshrouded/dbghelp.dll";
static PACKAGE_LOCK: Mutex<()> = Mutex::new(());

struct Package {
    tag: &'static str,
    version: &'static str,
    revision: &'static str,
    archive_size: usize,
    archive_sha256: &'static str,
    dll_size: usize,
    dll_sha256: &'static str,
}

const RELEASE_CANDIDATE: Package = Package {
    tag: "pr-1072-enshrouded",
    version: "0.13.0",
    revision: "15b217d",
    archive_size: 1_048_976,
    archive_sha256: "c1cbd2112a4734fefa5ec9bcb0ad831ab87bcf8f4dd2361705bfb7e5ecf8d8e3",
    dll_size: 2_590_208,
    dll_sha256: "de4184f8be7fe3b161747a2c4e7a0f988d234743d55033dc475f440ef82031b4",
};

// The preview tag moves. Each reviewed archive remains reusable from the
// data directory after the upstream maintainer replaces the release assets.
const PACKAGES: &[Package] = &[
    Package {
        tag: ROLLING_TAG,
        version: "0.12.1",
        revision: "c4775811",
        archive_size: 1_048_974,
        archive_sha256: "94a52f33ed3c40319575e36adbf6a32e5a2ab4f29f01f58c77a44c59bf4c95e0",
        dll_size: 2_590_208,
        dll_sha256: "7efd5beffc7626329a02b2577083f2b1365e4585d9c4c0dd03763bfe5ea1f104",
    },
    RELEASE_CANDIDATE,
    Package {
        tag: ROLLING_TAG,
        version: "0.12.1",
        revision: "1b867910",
        archive_size: 1_048_973,
        archive_sha256: "8f76f0176bd3b9555f21514e425f044d7d1823e6404a78721c6ba79fe34b53cf",
        dll_size: 2_590_208,
        dll_sha256: "b2367b23edb4c9acdeb35d5e50f4b09100d7a22a3dc4e84a631a74f462c50926",
    },
    Package {
        tag: ROLLING_TAG,
        version: "0.12.1",
        revision: "c5a75632",
        archive_size: 1_048_661,
        archive_sha256: "5e5cc1d04c87694e5f8d11e12215fcf30c4942897d1ab4dd19badca279f01f3f",
        dll_size: 2_588_160,
        dll_sha256: "1cc60a00040878a497a4dec1851b58d2fde04337d2691359e0aa8ec2abdcf463",
    },
    Package {
        tag: ROLLING_TAG,
        version: "0.12.1",
        revision: "099b6b89",
        archive_size: 1_048_662,
        archive_sha256: "17f24efd4544e89baa757948738463445ff3261a3a5e968381fd133193f4ffbc",
        dll_size: 2_588_160,
        dll_sha256: "8cf581c2e7ed4e73d1781e50f41b97e66223a4edca1b50f1c3674eef1be925ab",
    },
    Package {
        tag: ROLLING_TAG,
        version: "0.12.1",
        revision: "2e8500a1",
        archive_size: 1_048_660,
        archive_sha256: "ef56e17265dfb9613a1a96f7e55796ad8636b8887c5ee4b3512a592f9e59b349",
        dll_size: 2_588_160,
        dll_sha256: "8249f12877fdbfd9dc6e8efa9affd4aa3c0a665d583a57267295404e2e7112a4",
    },
    Package {
        tag: "pr-1072-enshrouded",
        version: "0.13.0",
        revision: "a8c2a76",
        archive_size: 1_048_663,
        archive_sha256: "695a4074662d17748c6840349f5691134e5ae60030d5edb74317fcea858afd98",
        dll_size: 2_588_160,
        dll_sha256: "0749552428127a16c7ef54619392724b35efb9956f0632541e48d73d8eb52e73",
    },
    Package {
        tag: "pr-1072-enshrouded",
        version: "0.13.0",
        revision: "58f3e1a",
        archive_size: 1_048_659,
        archive_sha256: "504a124bdb448ccea93347255606218317ca85604bcf4310a456e557f060829f",
        dll_size: 2_588_160,
        dll_sha256: "b8829f0423afa5e3fa008fb197fabf38c993cbb3ba5c51c7624fc2901b5db606",
    },
];

impl Package {
    fn filename(&self) -> String {
        format!(
            "takaro-enshrouded-plugin-proton-1321983-{}-dev.{}.zip",
            self.version, self.revision
        )
    }

    fn payload(&self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        if bytes.len() != self.archive_size || io::digest(bytes) != self.archive_sha256 {
            return Err("The Takaro release archive failed its size or SHA-256 check.".into());
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| "The Takaro release archive cannot be read.")?;
        let entry = zip
            .by_name(ENTRY)
            .map_err(|_| "The Takaro release is missing its connector.")?;
        if !entry.is_file() || entry.size() != self.dll_size as u64 {
            return Err("The Takaro release contains an unexpected connector.".into());
        }
        let mut payload = Vec::with_capacity(self.dll_size);
        entry
            .take(self.dll_size as u64 + 1)
            .read_to_end(&mut payload)
            .map_err(|_| "The Takaro release connector could not be read.")?;
        if payload.len() != self.dll_size || io::digest(&payload) != self.dll_sha256 {
            return Err("The Takaro release connector failed its SHA-256 check.".into());
        }
        Ok(payload)
    }
}

pub(crate) fn approved_dll(bytes: &[u8]) -> bool {
    reviewed_version(bytes).is_some()
}

pub(crate) fn reviewed_version(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() > MAX_DLL_SIZE {
        return None;
    }
    let hash = io::digest(bytes);
    PACKAGES
        .iter()
        .find(|package| package.dll_size == bytes.len() && package.dll_sha256 == hash)
        .map(|package| package.version)
}

pub(crate) fn preferred_hash() -> &'static str {
    PACKAGES[0].dll_sha256
}

pub(crate) struct Connector {
    pub dll: Vec<u8>,
    // A cached revision says nothing about what the publisher offers today.
    pub preferred_withdrawn: bool,
}

/// Called from the stopped-instance blocking worker, after checking instance
/// ownership. The only network source is the reviewed upstream release.
pub(crate) fn load(data_root: &Path, preferred_only: bool) -> Result<Connector, String> {
    let _lock = PACKAGE_LOCK
        .lock()
        .map_err(|_| "Cannot lock the Takaro package store.")?;
    let directory = data_root.join("extensions/enshrouded");
    super::ensure_cache(&directory)?;
    let _pin = io::pin_directory(&directory)?;
    let candidates = if preferred_only {
        &PACKAGES[..1]
    } else {
        PACKAGES
    };
    for package in candidates {
        let path = directory.join(package.filename());
        if path
            .try_exists()
            .map_err(|_| "Cannot inspect the Takaro package store.")?
        {
            return Ok(Connector {
                dll: package.payload(&io::read_regular(&path, package.archive_size)?)?,
                preferred_withdrawn: false,
            });
        }
    }
    let downloads = [&PACKAGES[0], &RELEASE_CANDIDATE];
    let candidates = if preferred_only {
        &downloads[..1]
    } else {
        &downloads
    };
    download_reviewed(&directory, candidates)
}

fn download_reviewed(directory: &Path, candidates: &[&Package]) -> Result<Connector, String> {
    let client = super::update::github_client(Duration::from_secs(120))?;
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|_| "Cannot start the Takaro package download.")?;
    let offline = |error: String| {
        format!(
            "{error} Place a reviewed upstream ZIP in {} for offline installation.",
            directory.display()
        )
    };
    for (index, package) in candidates.iter().enumerate() {
        let name = package.filename();
        let url = format!("{RELEASES}/{}/{name}", package.tag);
        let Some(bytes) = runtime
            .block_on(super::update::download_if_published(
                &client,
                &url,
                package.archive_size,
            ))
            .map_err(offline)?
        else {
            continue;
        };
        let dll = package.payload(&bytes)?;
        io::publish(&directory.join(name), &bytes)?;
        return Ok(Connector {
            dll,
            preferred_withdrawn: index > 0,
        });
    }
    Err(offline(
        "The publisher removed the requested reviewed Takaro package.".into(),
    ))
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires the withdrawn 099b6b89 upstream URL and the published 0.13.0 release candidate"]
async fn clean_install_falls_back_to_the_reviewed_independent_release_after_removal() {
    tokio::task::spawn_blocking(|| {
        let directory = super::tests::Scratch::new();
        let removed = PACKAGES.iter().find(|p| p.revision == "099b6b89").unwrap();
        let connector = download_reviewed(&directory.0, &[removed, &RELEASE_CANDIDATE]).unwrap();
        assert!(connector.preferred_withdrawn);
        let payload = connector.dll;
        assert_eq!(reviewed_version(&payload), Some(RELEASE_CANDIDATE.version));
        assert!(!directory.0.join(removed.filename()).exists());
        let cached = io::read_regular(
            &directory.0.join(RELEASE_CANDIDATE.filename()),
            RELEASE_CANDIDATE.archive_size,
        )
        .unwrap();
        assert_eq!(io::digest(&cached), RELEASE_CANDIDATE.archive_sha256);
        assert_eq!(RELEASE_CANDIDATE.payload(&cached).unwrap(), payload);
    })
    .await
    .unwrap();
}
