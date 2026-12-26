//! Reviewed upstream packages for the optional local Enshrouded server connector.
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use super::io;

pub(crate) const MAX_DLL_SIZE: usize = STABLE.dll_size;
const RELEASES: &str = "https://github.com/gettakaro/connectors/releases/download";
const ENTRY: &str = "TakaroEnshrouded/dbghelp.dll";
static PACKAGE_LOCK: Mutex<()> = Mutex::new(());

struct Package {
    filename: &'static str,
    version: &'static str,
    archive_size: usize,
    archive_sha256: &'static str,
    dll_size: usize,
    dll_sha256: &'static str,
}

const STABLE: Package = Package {
    filename: "takaro-enshrouded-plugin-proton-1326332-0.15.1.zip",
    version: "0.15.1",
    archive_size: 1_063_145,
    archive_sha256: "7289b9a5de5f4d87ad03b73ecdb3718aacb298965ff87f4c3a795daa921eebf2",
    dll_size: 2_625_024,
    dll_sha256: "aeca9bbcb51c8d99385dcac3ef1c56d1471df9f0dd410210c94b0c3037215c80",
};

const STABLE_0_14: Package = Package {
    filename: "takaro-enshrouded-plugin-proton-1326332-0.14.0.zip",
    version: "0.14.0",
    archive_size: 1_049_237,
    archive_sha256: "f7924be5e2513609c8b0f4551189f1d2544ad2df8e95171e6bac0cd9b4208edd",
    dll_size: 2_594_304,
    dll_sha256: "5a6529e7b3671a0ff718f413ebf9f00fb6c2b37640b50e7bbdfa8c4d55438ee2",
};

#[derive(Clone, Copy)]
pub(crate) struct Build {
    pub executable: &'static str,
    pub version: &'static str,
    packages: &'static [Package],
}

pub(crate) const GAME_1326332: Build = Build {
    executable: "8fbc801bcbe6645cf0a37f8f98a7d9352e475506bb7118640f55e9037814a427",
    version: "1326332",
    packages: &[STABLE, STABLE_0_14],
};

pub(crate) const GAME_1321983: Build = Build {
    executable: "41bef0566eefafc2c40e44d40d3c95249c718958f11a4677980a063e9fa35ea3",
    version: "1321983",
    // Withdrawn previews can still be used offline on their original server.
    packages: &[
        STABLE,
        STABLE_0_14,
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.12.1-dev.c4775811.zip",
            version: "0.12.1",
            archive_size: 1_048_974,
            archive_sha256: "94a52f33ed3c40319575e36adbf6a32e5a2ab4f29f01f58c77a44c59bf4c95e0",
            dll_size: 2_590_208,
            dll_sha256: "7efd5beffc7626329a02b2577083f2b1365e4585d9c4c0dd03763bfe5ea1f104",
        },
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.13.0-dev.15b217d.zip",
            version: "0.13.0",
            archive_size: 1_048_976,
            archive_sha256: "c1cbd2112a4734fefa5ec9bcb0ad831ab87bcf8f4dd2361705bfb7e5ecf8d8e3",
            dll_size: 2_590_208,
            dll_sha256: "de4184f8be7fe3b161747a2c4e7a0f988d234743d55033dc475f440ef82031b4",
        },
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.12.1-dev.1b867910.zip",
            version: "0.12.1",
            archive_size: 1_048_973,
            archive_sha256: "8f76f0176bd3b9555f21514e425f044d7d1823e6404a78721c6ba79fe34b53cf",
            dll_size: 2_590_208,
            dll_sha256: "b2367b23edb4c9acdeb35d5e50f4b09100d7a22a3dc4e84a631a74f462c50926",
        },
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.12.1-dev.c5a75632.zip",
            version: "0.12.1",
            archive_size: 1_048_661,
            archive_sha256: "5e5cc1d04c87694e5f8d11e12215fcf30c4942897d1ab4dd19badca279f01f3f",
            dll_size: 2_588_160,
            dll_sha256: "1cc60a00040878a497a4dec1851b58d2fde04337d2691359e0aa8ec2abdcf463",
        },
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.12.1-dev.099b6b89.zip",
            version: "0.12.1",
            archive_size: 1_048_662,
            archive_sha256: "17f24efd4544e89baa757948738463445ff3261a3a5e968381fd133193f4ffbc",
            dll_size: 2_588_160,
            dll_sha256: "8cf581c2e7ed4e73d1781e50f41b97e66223a4edca1b50f1c3674eef1be925ab",
        },
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.12.1-dev.2e8500a1.zip",
            version: "0.12.1",
            archive_size: 1_048_660,
            archive_sha256: "ef56e17265dfb9613a1a96f7e55796ad8636b8887c5ee4b3512a592f9e59b349",
            dll_size: 2_588_160,
            dll_sha256: "8249f12877fdbfd9dc6e8efa9affd4aa3c0a665d583a57267295404e2e7112a4",
        },
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.13.0-dev.a8c2a76.zip",
            version: "0.13.0",
            archive_size: 1_048_663,
            archive_sha256: "695a4074662d17748c6840349f5691134e5ae60030d5edb74317fcea858afd98",
            dll_size: 2_588_160,
            dll_sha256: "0749552428127a16c7ef54619392724b35efb9956f0632541e48d73d8eb52e73",
        },
        Package {
            filename: "takaro-enshrouded-plugin-proton-1321983-0.13.0-dev.58f3e1a.zip",
            version: "0.13.0",
            archive_size: 1_048_659,
            archive_sha256: "504a124bdb448ccea93347255606218317ca85604bcf4310a456e557f060829f",
            dll_size: 2_588_160,
            dll_sha256: "b8829f0423afa5e3fa008fb197fabf38c993cbb3ba5c51c7624fc2901b5db606",
        },
    ],
};

impl Package {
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

impl Build {
    pub(crate) fn for_executable(digest: &str) -> Option<Self> {
        [GAME_1326332, GAME_1321983]
            .into_iter()
            .find(|build| build.executable == digest)
    }

    pub(crate) fn reviewed_version(self, bytes: &[u8]) -> Option<&'static str> {
        self.match_dll(bytes.len(), &io::digest(bytes))
    }

    pub(crate) fn match_dll(self, size: usize, hash: &str) -> Option<&'static str> {
        self.packages
            .iter()
            .find(|package| package.dll_size == size && package.dll_sha256 == hash)
            .map(|package| package.version)
    }

    /// Called on a stopped instance's blocking worker after the ownership check.
    pub(crate) fn load(self, data_root: &Path, stable_only: bool) -> Result<Vec<u8>, String> {
        let _lock = PACKAGE_LOCK
            .lock()
            .map_err(|_| "Cannot lock the Takaro package store.")?;
        let directory = data_root.join("extensions/enshrouded");
        super::ensure_cache(&directory)?;
        let _pin = io::pin_directory(&directory)?;
        let candidates = if stable_only {
            &self.packages[..1]
        } else {
            self.packages
        };
        for package in candidates {
            let path = directory.join(package.filename);
            if path
                .try_exists()
                .map_err(|_| "Cannot inspect the Takaro package store.")?
            {
                return package.payload(&io::read_regular(&path, package.archive_size)?);
            }
        }
        download_stable(&directory)
    }
}

pub(crate) const PREFERRED_HASH: &str = STABLE.dll_sha256;

fn download_stable(directory: &Path) -> Result<Vec<u8>, String> {
    // Allow a slow release CDN to make progress while bounding the whole
    // operation, including transport retries and GitHub API fallback.
    const BUDGET: Duration = Duration::from_secs(180);
    let client = super::update::github_client(BUDGET)?;
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|_| "Cannot start the Takaro package download.")?;
    let url = format!(
        "{RELEASES}/enshrouded-v{}/{}",
        STABLE.version, STABLE.filename
    );
    let bytes = runtime
        .block_on(async {
            tokio::time::timeout(
                BUDGET,
                super::update::download(&client, &url, STABLE.archive_size),
            )
            .await
            .unwrap_or_else(|_| Err("The Takaro connector download timed out.".into()))
        })
        .map_err(|error| {
            format!(
                "{error} Place {} in {} for offline installation.",
                STABLE.filename,
                directory.display()
            )
        })?;
    let dll = STABLE.payload(&bytes)?;
    io::publish(&directory.join(STABLE.filename), &bytes)?;
    Ok(dll)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_legacy_servers_consider_cached_previews() {
        assert!(Build::for_executable("unknown").is_none());
        let legacy = Build::for_executable(GAME_1321983.executable).unwrap();
        let current = Build::for_executable(GAME_1326332.executable).unwrap();
        let preview = "7efd5beffc7626329a02b2577083f2b1365e4585d9c4c0dd03763bfe5ea1f104";
        assert_eq!(legacy.match_dll(2_590_208, preview), Some("0.12.1"));
        assert_eq!(current.match_dll(2_590_208, preview), None);
        for build in [legacy, current] {
            assert_eq!(build.match_dll(2_625_024, PREFERRED_HASH), Some("0.15.1"));
            assert_eq!(build.match_dll(2_594_304, PREFERRED_HASH), None);
            assert_eq!(
                build.match_dll(2_594_304, STABLE_0_14.dll_sha256),
                Some("0.14.0")
            );
        }
    }

    #[tokio::test]
    #[ignore = "downloads the official stable connector ZIP"]
    async fn stable_download_verifies_and_reuses_the_published_archive() {
        tokio::task::spawn_blocking(|| {
            let directory = super::super::tests::Scratch::new();
            let payload = GAME_1326332.load(&directory.0, false).unwrap();
            for build in [GAME_1326332, GAME_1321983] {
                assert_eq!(build.reviewed_version(&payload), Some(STABLE.version));
            }
            let cached = directory
                .0
                .join("extensions/enshrouded")
                .join(STABLE.filename);
            assert_eq!(
                io::digest(&std::fs::read(&cached).unwrap()),
                STABLE.archive_sha256
            );
            assert_eq!(GAME_1321983.load(&directory.0, false).unwrap(), payload);
            std::fs::write(cached, b"corrupted ZIP").unwrap();
            assert!(GAME_1326332.load(&directory.0, false).is_err());
        })
        .await
        .unwrap();
    }
}
