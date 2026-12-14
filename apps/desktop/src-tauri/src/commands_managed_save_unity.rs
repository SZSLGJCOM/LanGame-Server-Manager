//! Prime the first-run IL2CPP cache without changing loader configuration.
use super::{
    InstanceDetails, io, payload, process, profile, redloader, root,
    spawn_blocking_storage_context_task,
};
use std::{fs, path::Path};

pub(super) struct Libraries {
    loader: &'static str,
    player_sha256: &'static str,
    player_bytes: usize,
    url: &'static str,
    bytes: usize,
    sha256: &'static str,
}

fn libraries(module: &str) -> Option<Libraries> {
    match module {
        "vrising" => Some(Libraries {
            loader: "BepInEx",
            player_bytes: 30_907_312,
            player_sha256: "f13b562edf6f3812d79345bbb382c1742dae639a291905ba36dd4729f74e5340",
            url: "https://unity.bepinex.dev/libraries/2022.3.58.zip",
            bytes: 1_898_155,
            sha256: "37b5b6d5f3a8761ecd8415302f0283e86c552c822a456faaec33aae533ba32ae",
        }),
        "sonsoftheforest" => Some(Libraries {
            loader: "_Redloader",
            player_bytes: 30_280_112,
            player_sha256: "1b463734d2c0380fbde11a9d011d45a03ec0ae5280e8a3cfb6f54a052b873ed1",
            url: "https://unity.bepinex.dev/libraries/2022.2.16.zip",
            bytes: 1_866_648,
            sha256: "2341efc7635e0982e93c61680a8ce6c99de2ea0e2ab1bc2785d44b1d2b7f838e",
        }),
        _ => None,
    }
}

fn absent(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

impl Libraries {
    // A repair, upgrade or adoption also downloads an archive. Only an untouched
    // loader may use the default source without inspecting operator settings.
    fn fresh(&self, runtime: &Path) -> bool {
        [
            self.loader,
            "doorstop_config.ini",
            "winhttp.dll",
            "version.dll",
            "dotnet",
            ".doorstop_version",
            ".langame-vrising-loader.json",
            ".langame-sons-save-loader.json",
        ]
        .iter()
        .all(|name| absent(&runtime.join(name)))
    }

    pub(super) fn for_start(details: &InstanceDetails) -> Result<Option<Self>, String> {
        let Some(libs) = libraries(&details.summary.module_id) else {
            return Ok(None);
        };
        let runtime = root(details)?;
        let _pins = io::pin_directories(&runtime)?;
        Ok(libs.fresh(&runtime).then_some(libs))
    }

    pub(super) async fn prepare<L: crate::state::StorageContextTaskLease>(
        self,
        details: &InstanceDetails,
        operation: &L,
    ) -> Result<(), String> {
        let runtime = root(details)?;
        let player = runtime.join("UnityPlayer.dll");
        let loader = runtime.join(self.loader);
        let expected = self.player_sha256;
        let player_bytes = self.player_bytes;
        let check = loader.clone();
        let pins = spawn_blocking_storage_context_task(operation, move || {
            let mut pins = io::pin_directories(&check)?;
            if !absent(&check.join("unity-libs"))
                || !fs::symlink_metadata(&player).is_ok_and(|m| m.len() == player_bytes as u64)
            {
                return Ok(None);
            }
            let Some((file, bytes)) = io::pin_optional_regular(&player, player_bytes)? else {
                return Ok(None);
            };
            if io::digest(&bytes) != expected {
                return Ok(None);
            }
            pins.push(file);
            Ok::<_, String>(Some(pins))
        })
        .await
        .map_err(|_| "Unity library inspection failed.")??;
        let Some(pins) = pins else { return Ok(()) };
        let archive = redloader::download_verified(self.url, self.bytes, self.sha256)
            .await
            .map_err(|e| match e {
                redloader::DownloadFailure::Local(issue)
                | redloader::DownloadFailure::Remote(issue) => issue,
            })?;
        let details = details.clone();
        spawn_blocking_storage_context_task(operation, move || {
            let _pins = pins;
            process::ensure_instance_scope(
                &details,
                &runtime,
                profile(&details.summary.module_id)?,
                None,
            )?;
            self.publish(&loader, &archive)
        })
        .await
        .map_err(|_| "Unity library cache worker failed.")?
    }

    fn publish(&self, loader: &Path, bytes: &[u8]) -> Result<(), String> {
        let destination = loader.join("unity-libs");
        if !absent(&destination) {
            return Ok(());
        }
        let _pins = payload::create_directories(loader, &destination)?;
        let (_, name) = self
            .url
            .rsplit_once('/')
            .ok_or("Missing Unity archive name.")?;
        io::replace_owned(&destination.join(name), None, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;

    #[test]
    fn first_launch_preserves_existing_loader_settings_and_late_cache_files() {
        for (module, name) in [
            ("vrising", "2022.3.58.zip"),
            ("sonsoftheforest", "2022.2.16.zip"),
        ] {
            let fixture = Fixture::new();
            let root = &fixture.0;
            let libs = libraries(module).unwrap();
            assert!(libs.fresh(root));
            let config = root.join("doorstop_config.ini");
            fs::write(&config, b"custom").unwrap();
            assert!(!libs.fresh(root));
            fs::remove_file(config).unwrap();
            let loader = root.join(libs.loader);
            fs::create_dir(&loader).unwrap();
            assert!(!libs.fresh(root));
            libs.publish(&loader, b"archive").unwrap();
            let path = loader.join("unity-libs").join(name);
            assert_eq!(fs::read(&path).unwrap(), b"archive");
            fs::write(&path, b"operator").unwrap();
            libs.publish(&loader, b"another archive").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"operator");
            fs::remove_file(path).unwrap();
            assert!(!libs.fresh(root));
        }
    }
}
