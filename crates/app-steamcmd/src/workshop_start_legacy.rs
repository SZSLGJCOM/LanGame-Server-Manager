//! Certify existing bytes before reserving space for a native Workshop write.
use super::*;
use crate::workshop_cache_integrity::{self as integrity, Evidence};

impl StartupCache {
    pub(super) fn backfill_legacy(
        &self,
        state: &LocalState,
        id: &str,
        manifest: u64,
        path: &Path,
        cancel: &InstallCancellation,
    ) -> io::Result<bool> {
        let receipt = match self.check_legacy_item(state, id, manifest, cancel) {
            Ok(Some(receipt)) => receipt,
            Ok(None) => return Ok(false),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return Err(error),
            // Only the existing protected repair path may act on uncertain cache data.
            Err(_) => {
                check_cancel(cancel)?;
                return Ok(false);
            }
        };
        write_receipt(path, &receipt, cancel)?;
        Ok(true)
    }

    fn check_legacy_item(
        &self,
        state: &LocalState,
        id: &str,
        manifest: u64,
        cancel: &InstallCancellation,
    ) -> io::Result<Option<Receipt>> {
        let mut revisions = state.sources.iter().filter_map(|items| items.get(id));
        let Some(&installed) = revisions.next() else {
            return Ok(None);
        };
        if installed.manifest != manifest
            || revisions.any(|other| *other != installed)
            || !state.shards_match(id, installed)
        {
            return Ok(None);
        }
        let (evidence, receipt_roots) = self.legacy_evidence(state, id, manifest)?;
        // As in the native cache inspector, use the first complete source.
        let mut selected = None;
        for (index, (root, inventory)) in self.sources.iter().zip(&state.sources).enumerate() {
            if inventory.contains_key(id)
                && let Some(stamps) = tree_if_present(&root.join(id), cancel)?
                && complete(&stamps, installed.bytes)
            {
                selected = Some((index, stamps));
                break;
            }
        }
        let Some((source, cache)) = selected else {
            return Ok(None);
        };
        if !evidence.matches_file_sizes(file_sizes(&cache)) {
            return Ok(None);
        }
        let mut deployed = Vec::with_capacity(state.loading.len());
        for root in &state.loading {
            let Some(target) = tree_if_present(&root.join(id), cancel)? else {
                return Ok(None);
            };
            if !file_sizes(&target).eq(file_sizes(&cache)) {
                // Existing protection decides how to preserve extra operator files.
                return Ok(None);
            }
            deployed.push(target);
        }

        let payload = self.sources[source].join(id);
        let (files, sha1s) = integrity::inventory_with_progress(
            &payload,
            cancel,
            evidence.needs_sha1(),
            &mut |_, _| {},
        )?;
        evidence.verify(installed, &files, &sha1s)?;
        for root in &state.loading {
            if integrity::inventory(&root.join(id), cancel)? != files {
                return Ok(None);
            }
        }
        if tree(&payload, cancel)? != cache {
            return Ok(None);
        }
        for (root, before) in state.loading.iter().zip(&deployed) {
            if tree(&root.join(id), cancel)? != *before {
                return Ok(None);
            }
        }
        // Steam may update its ACF independently while a large legacy package is read.
        for (root, was) in self.sources.iter().zip(&state.sources) {
            let now = read_installed_inventory(root, self.app, true).map_err(io::Error::other)?;
            if now.get(id) != was.get(id) {
                return Ok(None);
            }
        }
        if matches!(self.loading, LoadingRoots::Dst(_)) {
            for root in &state.loading {
                let now =
                    read_installed_inventory(root, self.app, true).map_err(io::Error::other)?;
                if now.get(id) != Some(&installed) {
                    return Ok(None);
                }
            }
        }
        Ok(Some(Receipt {
            version: 1,
            app: self.app,
            id: id.into(),
            manifest,
            source,
            cache,
            deployed,
            retained: Default::default(),
            legacy_files: if receipt_roots.contains(&source) {
                Default::default()
            } else {
                files
            },
        }))
    }

    /// Look up file-level evidence before walking a potentially large old cache.
    /// A sibling with the same manifest may supply hashes without reading its payload.
    fn legacy_evidence(
        &self,
        state: &LocalState,
        id: &str,
        manifest: u64,
    ) -> io::Result<(Evidence, Vec<usize>)> {
        let mut recorded = None;
        let mut receipt_roots = Vec::new();
        for (index, (root, inventory)) in self.sources.iter().zip(&state.sources).enumerate() {
            if !inventory.contains_key(id) {
                continue;
            }
            match integrity::matching_validated_files(root, self.app, id, manifest) {
                Ok(Some(files)) => {
                    if recorded.as_ref().is_some_and(|earlier| *earlier != files) {
                        return Err(steam_depot::invalid(
                            "conflicting Workshop validation receipts",
                        ));
                    }
                    receipt_roots.push(index);
                    recorded = Some(files);
                }
                Ok(None) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        let evidence = match recorded {
            Some(files) => Evidence::Receipt(files),
            None => {
                integrity::manifest_evidence(&self.steamcmd, &self.install, self.app, manifest)?
            }
        };
        Ok((evidence, receipt_roots))
    }
}

fn file_sizes(tree: &Tree) -> impl Iterator<Item = (&str, u64)> {
    tree.iter()
        .filter_map(|(name, stamp)| stamp.map(|file| (name.as_str(), file.size)))
}
