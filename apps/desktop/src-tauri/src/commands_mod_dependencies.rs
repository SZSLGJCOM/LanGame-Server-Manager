use super::*;
use std::collections::VecDeque;

const MAX_DEPENDENCY_DEPTH: usize = 16;

/// Walk breadth-first so a shared dependency enters at its shortest depth.
/// Keep exact versions distinct until the installed or incoming package is checked.
#[derive(Default)]
pub(super) struct DependencyQueue<'a> {
    seen: HashSet<&'a str>,
    pending: VecDeque<(&'a str, usize)>,
}

impl<'a> DependencyQueue<'a> {
    fn insert(&mut self, key: &'a str, depth: usize) -> Result<bool, String> {
        if !self.seen.insert(key) {
            return Ok(false);
        }
        if self.seen.len() > MAX_START_PACKAGES || depth > MAX_DEPENDENCY_DEPTH {
            return Err(graph_limit());
        }
        self.pending.push_back((key, depth));
        Ok(true)
    }

    pub(super) fn extend(
        &mut self,
        dependencies: &'a [String],
        depth: usize,
    ) -> Result<(), String> {
        if dependencies.len() > MAX_START_PACKAGES {
            return Err(graph_limit());
        }
        for dependency in dependencies {
            self.insert(dependency, depth)?;
        }
        Ok(())
    }

    pub(super) fn pop(&mut self) -> Option<(&'a str, usize)> {
        self.pending.pop_front()
    }
}

pub(super) fn verify_dependencies(
    target: &Path,
    manifest: &InstalledPackages,
    identities: &[OnlineModIdentity],
    runtime_dependencies: &[OnlineModIdentity],
) -> Result<(), String> {
    let incoming = identities
        .iter()
        .filter(|identity| identity.provider == "thunderstore")
        .map(|identity| (identity.project.as_str(), identity))
        .collect::<BTreeMap<_, _>>();
    let mut deadline = Instant::now() + Duration::from_secs(15);
    let mut pending = DependencyQueue::default();
    for identity in incoming.values() {
        pending.extend(&identity.dependencies, 0)?;
    }
    queue_affected_consumers(manifest, &incoming, &mut pending, deadline)?;
    let mut missing = std::collections::BTreeSet::new();
    while let Some((dependency, depth)) = pending.pop() {
        check_deadline(deadline)?;
        let (name, version) = parse_thunderstore_dependency(dependency)?;
        let dependencies = if runtime_dependencies.iter().any(|identity| {
            crate::commands::commands_mod_staging::reviewed_loader_satisfies(
                identity, name, version,
            )
        }) {
            Some(&[][..])
        } else if let Some(identity) = incoming.get(name) {
            // A replacement masks the old record even when its version does not
            // match: using the old bytes here would validate a broken final state.
            (identity.version == version).then_some(identity.dependencies.as_slice())
        } else if let Some(package) = manifest.packages.get(&format!("thunderstore-{name}")) {
            if !package.enabled
                || package.version.as_deref() != Some(version)
                || package.dependencies.is_none()
            {
                None
            } else {
                // The graph has a CPU traversal budget. Streaming a large existing
                // dependency must not consume it merely because disk I/O is slow.
                let reading = Instant::now();
                let current = fingerprint_tree(&target.join(&package.target_name))?;
                let patchers_valid = routed::verify_patchers(package, target, None).is_ok();
                deadline = deadline
                    .checked_add(reading.elapsed())
                    .ok_or("Thunderstore dependency verification clock overflowed")?;
                if patchers_valid
                    && management::verify_thunderstore_payload(package, &current).is_ok()
                {
                    package.dependencies.as_deref()
                } else {
                    None
                }
            }
        } else {
            None
        };
        match dependencies {
            Some(dependencies) => pending.extend(dependencies, depth + 1)?,
            None => {
                missing.insert(dependency);
            }
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let dependencies = missing.into_iter().collect::<Vec<_>>();
    Err(serde_json::json!({
        "code": "mod_dependencies_unverified", "dependencies": dependencies,
        "message": format!(
            "Required Thunderstore dependencies are missing, changed, or have an unverified version: {}. Include the exact dependency versions in this installation, or install the complete package manually. Loader packages must be installed separately in the server root.",
            dependencies.join(", ")
        ),
    }).to_string())
}

/// Validate existing consumers in the replacement's reverse dependency closure.
/// Unrelated old records without version/dependency evidence do not gate installs.
fn queue_affected_consumers<'a>(
    manifest: &'a InstalledPackages,
    incoming: &BTreeMap<&str, &OnlineModIdentity>,
    pending: &mut DependencyQueue<'a>,
    deadline: Instant,
) -> Result<(), String> {
    if incoming.is_empty() {
        return Ok(());
    }
    let mut reverse = BTreeMap::<&str, Vec<(&str, &InstalledPackage)>>::new();
    for (key, package) in &manifest.packages {
        check_deadline(deadline)?;
        if !package.enabled {
            continue;
        }
        let name = key.strip_prefix("thunderstore-").unwrap_or(key);
        if incoming.contains_key(name) {
            continue;
        }
        for dependency in package.dependencies.iter().flatten() {
            if let Ok((dependency_name, _)) = parse_thunderstore_dependency(dependency) {
                reverse
                    .entry(dependency_name)
                    .or_default()
                    .push((name, package));
            }
        }
    }
    let mut affected = DependencyQueue::default();
    for &name in incoming.keys() {
        affected.insert(name, 0)?;
    }
    while let Some((name, depth)) = affected.pop() {
        check_deadline(deadline)?;
        for &(consumer, package) in reverse.get(name).into_iter().flatten() {
            if affected.insert(consumer, depth + 1)? {
                pending.extend(package.dependencies.as_deref().unwrap_or_default(), 0)?;
            }
        }
    }
    Ok(())
}

fn graph_limit() -> String {
    "Thunderstore dependency graph exceeds its 128-package or 16-level limit".into()
}

fn check_deadline(deadline: Instant) -> Result<(), String> {
    if Instant::now() >= deadline {
        return Err("Thunderstore dependency verification exceeded its 15-second limit".into());
    }
    Ok(())
}

pub(super) fn parse_thunderstore_dependency(value: &str) -> Result<(&str, &str), String> {
    let valid = value.len() <= 300
        && value.rsplit_once('-').is_some_and(|(name, version)| {
            let parts = name.split('-').collect::<Vec<_>>();
            parts.len() == 2
                && parts.iter().all(|part| {
                    !part.is_empty()
                        && part.len() <= 128
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                })
                && version.split('.').count() == 3
                && version.split('.').all(|part| {
                    !part.is_empty()
                        && part.bytes().all(|byte| byte.is_ascii_digit())
                        && part.parse::<u32>().is_ok()
                })
        });
    if !valid {
        return Err("Thunderstore metadata contains an invalid dependency identity".into());
    }
    value
        .rsplit_once('-')
        .ok_or_else(|| "invalid Thunderstore dependency identity".into())
}
