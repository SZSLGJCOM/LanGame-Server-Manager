//! Keep Keen's private XML values (including password material and player lists)
//! in the instance profile. Only the fields in the rendered template are managed.
use super::managed_config_merge::{materialization_error, read_required_rendered_file};
use super::{
    ManagedConfigMergePlan, ManagedConfigMutation, ModuleSupportMaterializationContext,
    StorageError, escape_xml_attribute, instance_root_from_config_dir,
};
use crate::instance_file_patch::io::{guard_directories, is_link, read_bytes};
use quick_xml::Reader;
use quick_xml::events::Event;
use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

const FILENAME: &str = "SpaceEngineers-Dedicated.cfg";
const ROOT: &str = "MyConfigDedicated";
const SESSION: &str = "SessionSettings";

pub(super) fn materialize(
    context: &ModuleSupportMaterializationContext<'_>,
    files: &mut ManagedConfigMutation,
) -> Result<(), StorageError> {
    let profile = instance_root_from_config_dir(context.config_dir).join("data");
    let _guard = guard_directories(&profile)?;
    let destination = profile.join(FILENAME);
    let invalid =
        |message: &str| materialization_error(context.module_id, &destination, message.into());
    let name = context
        .settings
        .get("world_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| invalid("Choose a Space Engineers world name."))?;
    let world = select_world(context.saves_dir, name)?;
    let source =
        read_required_rendered_file(&context.config_dir.join(FILENAME), context.module_id)?;
    let rendered =
        resolve_paths(&source, context.install_root, world.as_deref()).map_err(invalid)?;
    let original = match fs::symlink_metadata(&destination) {
        Ok(_) => Some(read_bytes(&destination)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(StorageError::ReadConfig {
                path: destination,
                source,
            });
        }
    };
    let replacement = match original.as_deref() {
        Some(bytes) => {
            let existing = std::str::from_utf8(bytes)
                .map_err(|_| invalid("The existing Space Engineers config is not UTF-8."))?;
            merge(existing, &rendered, ROOT).map_err(invalid)?
        }
        None => rendered,
    }
    .into_bytes();
    if original.as_ref() == Some(&replacement) {
        return Ok(());
    }
    files.apply(vec![ManagedConfigMergePlan {
        destination_path: destination,
        original,
        replacement,
    }])
}

// Never start a new game over a damaged save, or follow a stale LastSession.sbl
// after a restore. Keen reads the absolute LoadWorld path on every launch.
fn select_world(saves: &Path, name: &str) -> Result<Option<PathBuf>, StorageError> {
    let invalid = |message: &str| StorageError::InvalidModuleSetting {
        module_id: "spaceengineers".into(),
        field: "world_name".into(),
        message: message.into(),
    };
    if !app_core::is_space_engineers_world_name(name) {
        return Err(invalid("Choose a single Space Engineers world folder."));
    }
    let world = saves.join(name);
    let metadata = |path: &Path| match fs::symlink_metadata(path) {
        Ok(entry) if is_link(&entry) => Err(invalid(
            "World paths cannot contain links or reparse points.",
        )),
        Ok(entry) => Ok(Some(entry)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StorageError::ReadPath {
            path: path.to_owned(),
            source,
        }),
    };
    if metadata(saves)?.is_none() || metadata(&world)?.is_none() {
        return Ok(None);
    }
    let _guard = guard_directories(&world)?;
    // Keen rebuilds the binary cache from the XML sector. A cache alone
    // produces "Sector could not be loaded" and a misleading exit code of 0.
    for file in ["Sandbox.sbc", "SANDBOX_0_0_0_.sbs"] {
        if !metadata(&world.join(file))?.is_some_and(|entry| entry.is_file() && entry.len() != 0) {
            return Err(invalid(
                "The selected world is missing its checkpoint or sector data. Restore the complete save or choose a new name.",
            ));
        }
    }
    // Keen can recreate a missing configuration from the checkpoint. A
    // present configuration takes precedence and may contain the world's mods.
    if metadata(&world.join("Sandbox_config.sbc"))?
        .is_some_and(|entry| !entry.is_file() || entry.len() == 0)
    {
        return Err(invalid(
            "Sandbox_config.sbc is empty or invalid. Restore the complete world from a backup.",
        ));
    }
    if metadata(&world.join("SANDBOX_0_0_0_.sbsB5"))?.is_some_and(|entry| !entry.is_file()) {
        return Err(invalid("Invalid Space Engineers sector cache."));
    }
    Ok(Some(world))
}

fn resolve_paths(
    rendered: &str,
    install: &Path,
    world: Option<&Path>,
) -> Result<String, &'static str> {
    let mut xml = rendered.to_owned();
    let mut load = false;
    let mut premade = false;
    let escaped = |path: &Path| {
        path.to_str()
            .map(escape_xml_attribute)
            .ok_or("Invalid world path.")
    };
    // Replace complete child elements, never strings inside an operator's name.
    for (name, span) in layout(rendered, ROOT)?.children.into_iter().rev() {
        match name.as_str() {
            "LoadWorld" => {
                let value = match world {
                    Some(world) => format!("<LoadWorld>{}</LoadWorld>", escaped(world)?),
                    None => "<LoadWorld />".to_owned(),
                };
                xml.replace_range(span, &value);
                load = true;
            }
            "PremadeCheckpointPath" => {
                let scenario = rendered[span.clone()]
                    .strip_prefix("<PremadeCheckpointPath>")
                    .and_then(|s| s.strip_suffix("</PremadeCheckpointPath>"))
                    .filter(|s| app_core::is_windows_save_name(s))
                    .ok_or("Invalid Space Engineers scenario folder.")?;
                let path = install.join("Content").join("CustomWorlds").join(scenario);
                xml.replace_range(
                    span,
                    &format!(
                        "<PremadeCheckpointPath>{}</PremadeCheckpointPath>",
                        escaped(&path)?
                    ),
                );
                premade = true;
            }
            _ => {}
        }
    }
    if !load || !premade {
        return Err("Incomplete Space Engineers world selection template.");
    }
    Ok(xml)
}

struct Layout {
    children: Vec<(String, Range<usize>)>,
    close: Range<usize>,
}

fn layout(document: &str, root: &str) -> Result<Layout, &'static str> {
    let body = document.strip_prefix('\u{feff}').unwrap_or(document);
    let prefix = document.len() - body.len();
    let mut reader = Reader::from_str(body);
    let mut inside = false;
    let mut close = None;
    let mut children = Vec::new();
    let mut names = std::collections::HashSet::new();
    loop {
        let start = prefix + reader.buffer_position() as usize;
        let event = reader
            .read_event()
            .map_err(|_| "Invalid Space Engineers XML.")?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(node) | Event::Empty(node) => {
                let tag = node.name();
                if !inside {
                    if close.is_some() || tag.as_ref() != root {
                        return Err("Unexpected Space Engineers XML root.");
                    }
                    if empty {
                        let end = prefix + reader.buffer_position() as usize;
                        close = Some(end - 2..end);
                    } else {
                        inside = true;
                    }
                    continue;
                }
                let key = tag.as_ref();
                if !names.insert(key.to_owned()) {
                    return Err("Duplicate Space Engineers XML field.");
                }
                if !empty {
                    reader
                        .read_to_end(tag)
                        .map_err(|_| "Invalid Space Engineers XML field.")?;
                }
                children.push((
                    key.to_owned(),
                    start..prefix + reader.buffer_position() as usize,
                ));
            }
            Event::End(node) if inside && node.name().as_ref() == root => {
                inside = false;
                close = Some(start..start);
            }
            Event::Comment(_) | Event::PI(_) => {}
            Event::Decl(_) if !inside && close.is_none() => {}
            Event::Text(text) if text.as_ref().chars().all(char::is_whitespace) => {}
            Event::Eof if !inside => break,
            _ => return Err("Unexpected Space Engineers XML content."),
        }
    }
    Ok(Layout {
        children,
        close: close.ok_or("Missing XML root.")?,
    })
}

fn merge(native: &str, rendered: &str, root: &str) -> Result<String, &'static str> {
    let existing = layout(native, root)?;
    let mut updates = layout(rendered, root)?
        .children
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let mut merged = String::with_capacity(native.len());
    let mut cursor = 0;
    for (key, span) in existing.children {
        if let Some(update) = updates.remove(&key) {
            merged.push_str(&native[cursor..span.start]);
            if root == ROOT && key == SESSION {
                merged.push_str(&merge(&native[span.clone()], &rendered[update], SESSION)?);
            } else {
                merged.push_str(&rendered[update]);
            }
            cursor = span.end;
        }
    }
    merged.push_str(&native[cursor..existing.close.start]);
    if !existing.close.is_empty() {
        merged.push('>');
    }
    for span in updates.into_values() {
        merged.push_str("\n  ");
        merged.push_str(&rendered[span]);
    }
    if !existing.close.is_empty() {
        merged.push_str(&format!("</{root}>"));
    }
    merged.push_str(&native[existing.close.end..]);
    Ok(merged)
}

#[cfg(test)]
#[path = "spaceengineers_tests.rs"]
mod tests;
