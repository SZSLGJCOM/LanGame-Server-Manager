//! The live ownership record selects packages; file observations can only
//! accelerate comparison. Publication also verifies the original bytes.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::commands) struct CachedThunderstorePackage {
    pub(in crate::commands) project: String,
    pub(in crate::commands) version: String,
    pub(in crate::commands) dependencies: Vec<String>,
}

#[derive(Clone)]
pub(in crate::commands) struct ThunderstoreStartPlan {
    pub(in crate::commands) runtime: ThunderstoreGameProfile,
    pub(in crate::commands) references: Vec<String>,
    pub(in crate::commands) packages: Vec<CachedThunderstorePackage>,
    pub(in crate::commands) source_required: Vec<String>,
    snapshots: BTreeMap<PathBuf, BTreeMap<String, String>>,
    record: BTreeMap<String, String>,
    record_path: PathBuf,
}

impl ThunderstoreStartPlan {
    /// Verify the originals moved by publication before transaction cleanup.
    /// A racing operator write preserves both the new payload and old recovery
    /// tree; it cannot authorize a cached-start warning.
    pub(in crate::commands) fn verify_backup(
        &self,
        backup: &Path,
        publication_root: &Path,
        replacements: &HashSet<PathBuf>,
    ) -> Result<(), String> {
        let mut original = self.original_files(publication_root)?;
        let record = self
            .record_path
            .strip_prefix(publication_root)
            .map_err(|_| "Thunderstore ownership record belongs to another publication root")?;
        let actual = StartupDigests::backup_tree(backup)?;
        if actual.get(&manual_mod_relative_path_key(record)?) != self.record.get("") {
            return Err("Thunderstore original ownership record changed during publication; recovery files were retained".into());
        }
        for (relative, hash) in actual {
            if original.remove(&relative) != Some(hash.as_str()) {
                return Err("Thunderstore operator data changed during publication; original recovery files were retained".into());
            }
        }
        for relative in replacements {
            let key = manual_mod_relative_path_key(relative)?;
            let prefix = format!("{key}/");
            if original.contains_key(&key)
                || original
                    .range(prefix.clone()..)
                    .next()
                    .is_some_and(|(path, _)| path.starts_with(&prefix))
            {
                return Err("Thunderstore original payload changed during publication; recovery files were retained".into());
            }
        }
        Ok(())
    }
    fn original_files(&self, publication_root: &Path) -> Result<BTreeMap<String, &str>, String> {
        let mut files = BTreeMap::new();
        for (path, entries) in &self.snapshots {
            let relative_root = path
                .strip_prefix(publication_root)
                .map_err(|_| "Thunderstore snapshot belongs to another publication root")?;
            let prefix = manual_mod_relative_path_key(relative_root)?;
            for (relative, hash) in entries {
                let name = if prefix.is_empty() {
                    relative.clone()
                } else if relative.is_empty() {
                    prefix.clone()
                } else {
                    format!("{prefix}/{relative}")
                };
                files.insert(name, hash.as_str());
            }
        }
        Ok(files)
    }
    pub(in crate::commands) fn item_ids(&self) -> Vec<String> {
        self.packages
            .iter()
            .map(|package| package.project.clone())
            .collect()
    }
    pub(in crate::commands) fn verify_unchanged(
        &self,
        target: &ResolvedManualModTarget,
    ) -> Result<(), String> {
        if fingerprint_tree(&target.target_path.join(ONLINE_MOD_MANIFEST))? != self.record {
            return Err("Thunderstore Mod ownership or version intent changed during startup; retry after confirming the Mod selection".into());
        }
        let mut actual = StartupDigests::default();
        for (path, expected) in &self.snapshots {
            if actual.tree(path)? != *expected {
                return Err("Thunderstore actual Mod payload or operator data changed during the update; automatic publication and cached startup were refused".into());
            }
        }
        Ok(())
    }

    pub(in crate::commands) fn same_payload(&self, other: &Self) -> bool {
        self.runtime.loader.map(|loader| &loader.version)
            == other.runtime.loader.map(|loader| &loader.version)
            && self.record == other.record
            && self.snapshots == other.snapshots
    }
}

pub(in crate::commands) fn inspect_thunderstore_startup(
    target: &ResolvedManualModTarget,
) -> Result<ThunderstoreStartPlan, String> {
    inspect_thunderstore_startup_with_cache(target, None)
}

fn verify_routed_files(
    package: &InstalledPackage,
    patchers: Option<&BTreeMap<String, String>>,
) -> Result<(), String> {
    if package.routed_files.is_empty() {
        return Ok(());
    }
    let patchers =
        patchers.ok_or("Native Thunderstore packages cannot own BepInEx runtime files")?;
    for (relative, hash) in &package.routed_files {
        if let Some(name) = relative.strip_prefix("BepInEx/patchers/")
            && patchers.get(&name.to_lowercase()) != Some(hash)
        {
            return Err(format!("Managed patcher is missing or changed: {relative}"));
        }
    }
    Ok(())
}

pub(in crate::commands) fn inspect_thunderstore_startup_with_cache(
    target: &ResolvedManualModTarget,
    cache_path: Option<&Path>,
) -> Result<ThunderstoreStartPlan, String> {
    validate_manual_mod_target_path(&target.target_path)?;
    management::ensure_no_pending_recovery(&target.target_path)?;
    let record_path = target.target_path.join(ONLINE_MOD_MANIFEST);
    let (manifest, source) = read_manifest_with_source(&record_path)
        .map_err(|_| "Cannot verify this instance's managed Mod ownership record".to_owned())?;
    let active = manifest
        .packages
        .iter()
        .filter(|(key, package)| package.enabled && key.starts_with("thunderstore-"))
        .collect::<Vec<_>>();
    if active.len() > MAX_START_PACKAGES {
        return Err("Thunderstore startup exceeds its 128-package bound".into());
    }
    let game = thunderstore_game_profile(&target.module_id)?;
    let mut result = ThunderstoreStartPlan {
        runtime: *game,
        references: Vec::new(),
        packages: Vec::new(),
        source_required: Vec::new(),
        snapshots: BTreeMap::new(),
        record: source
            .map(|bytes| (String::new(), digest_hex(&sha2::Sha256::digest(bytes))))
            .into_iter()
            .collect(),
        record_path,
    };
    if active.is_empty() {
        return Ok(result);
    }
    let root = target
        .target_path
        .ancestors()
        .nth(Path::new(game.target_relative).components().count())
        .ok_or("Thunderstore target has no runtime")?;
    if target.target_path != root.join(game.target_relative) {
        return Err("Thunderstore target belongs to a different runtime".into());
    }
    crate::commands::commands_mods::mod_online::validate_runtime(
        &target.module_id,
        "thunderstore",
        root,
        &target.target_path,
    )?;
    let mut digests = cache_path.map(StartupDigests::load).unwrap_or_default();
    if game.loader.is_some() {
        result.runtime.loader = enabled_runtime_loader(game, root)?;
        if result.runtime.loader.is_none() {
            return Err("Thunderstore startup requires this instance's verified compatible loader; install or verify it in the Mod page".into());
        }
    }
    for (key, package) in &active {
        digests.select_package(key, package, &target.target_path, root)?;
    }
    let plugins = digests.tree(&target.target_path)?;
    if plugins.get(ONLINE_MOD_MANIFEST) != result.record.get("") {
        return Err("Thunderstore Mod ownership changed during startup verification".into());
    }
    if game.loader.is_some() {
        for relative in ["BepInEx/config", "BepInEx/patchers"] {
            let path = root.join(relative);
            result.snapshots.insert(path.clone(), digests.tree(&path)?);
        }
    }
    let mut roots = Vec::new();
    for (key, package) in &active {
        let project = thunderstore_project(key)?;
        let path = target.target_path.join(&package.target_name);
        let package_name = package.target_name.to_lowercase();
        let prefix = format!("{package_name}/");
        let mut current: BTreeMap<String, String> = plugins
            .range(prefix.clone()..)
            .take_while(|(key, _)| key.starts_with(&prefix))
            .map(|(key, value)| (key[prefix.len()..].to_owned(), value.clone()))
            .collect();
        if let Some(hash) = plugins.get(&package_name) {
            current.insert(String::new(), hash.clone());
        }
        // Management uses the spelling from the ownership record. Windows finds
        // the same installed file after an operator changes only its case.
        for name in package.files.keys() {
            let key = name.to_lowercase();
            if key != *name
                && let Some(hash) = current.remove(&key)
            {
                current.insert(name.clone(), hash);
            }
        }
        management::validate_exclusive_files(package, &current)?;
        management::verify_package_hashes(package, &current)?;
        for (relative, hash) in &package.files {
            if (!protected_operator_mod_file(relative)
                || relative.eq_ignore_ascii_case("ModManifest.json"))
                && current.get(relative) != Some(hash)
            {
                return Err("A managed Thunderstore package has missing or changed payload/identity metadata; its bytes were preserved".into());
            }
        }
        if target.module_id == "corekeeper" {
            crate::commands::commands_mods::mod_online::validate_corekeeper_native_payload(&path)?;
        }
        verify_routed_files(
            package,
            result.snapshots.get(&root.join("BepInEx/patchers")),
        )?;
        let version = package.version.as_deref().filter(|version| {
            crate::commands::commands_mods::mod_online::valid_thunderstore_version(version)
        });
        let dependencies = package.dependencies.as_ref();
        if version.is_none() || dependencies.is_none() {
            result.source_required.push(project.into());
        }
        result.packages.push(CachedThunderstorePackage {
            project: project.into(),
            version: version.unwrap_or_default().into(),
            dependencies: dependencies.cloned().unwrap_or_default(),
        });
        match &package.thunderstore_intent {
            Some(ThunderstoreInstallIntent::Root { version }) => {
                roots.push((*key).clone());
                let (namespace, name) = project
                    .split_once('-')
                    .ok_or("Invalid Thunderstore identity")?;
                result.references.push(format!(
                    "https://thunderstore.io/package/{namespace}/{name}/{}",
                    version
                        .as_ref()
                        .map(|version| format!("{version}/"))
                        .unwrap_or_default()
                ));
            }
            None => result.source_required.push(project.into()),
            Some(ThunderstoreInstallIntent::Dependency) => {}
        }
    }
    result.snapshots.insert(target.target_path.clone(), plugins);
    // Every enabled package and its patchers were compared in the same scan.
    management::check_dependency_graph(
        &manifest,
        &active
            .iter()
            .map(|(key, _)| (*key).clone())
            .collect::<Vec<_>>(),
        |name, version| {
            Ok(result
                .runtime
                .loader
                .is_some_and(|loader| loader.supports_dependency(name, version)))
        },
        |_| Ok(()),
    )?;
    let mut reached = HashSet::new();
    let mut pending = roots;
    while let Some(key) = pending.pop() {
        if !reached.insert(key.clone()) {
            continue;
        }
        if reached.len() > 128 {
            return Err("Thunderstore dependency graph exceeds its bound".into());
        }
        if let Some(package) = manifest.packages.get(&key) {
            for dependency in package.dependencies.iter().flatten() {
                let (project, _) = dependencies::parse_thunderstore_dependency(dependency)?;
                pending.push(format!("thunderstore-{project}"));
            }
        }
    }
    for (key, package) in &active {
        if matches!(
            package.thunderstore_intent,
            Some(ThunderstoreInstallIntent::Dependency)
        ) && !reached.contains(*key)
        {
            result
                .source_required
                .push(thunderstore_project(key)?.into());
        }
    }
    result.source_required.sort();
    result.source_required.dedup();
    if result.references.len() > 32 {
        return Err("Thunderstore startup exceeds its 32-root-request bound".into());
    }
    if let Some(path) = cache_path
        && let Err(error) = digests.save(path)
    {
        eprintln!("Could not persist the Thunderstore startup cache: {error}");
    }
    Ok(result)
}

#[cfg(test)]
#[path = "commands_thunderstore_start_cache_tests.rs"]
mod tests;
