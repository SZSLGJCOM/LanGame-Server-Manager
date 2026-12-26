use super::{DIRECTORY, OWNER, Ownership, Profile, io, redloader};
use std::{collections::BTreeMap, fs::File, path::Path};

#[path = "commands_managed_save_compiler.rs"]
mod compiler;

const PROTOCOL: &str = include_str!("../../../../modules/corekeeper/control/SaveProtocol.cs");
const FILES: &str = include_str!("../../../../modules/corekeeper/control/SaveFiles.cs");
const CORE: &str = include_str!("../../../../modules/corekeeper/control/CoreKeeperSave.cs");
const CORE_EXTRA: &[(&str, &str)] = &[(
    "CoreKeeperSaveNative.cs",
    include_str!("../../../../modules/corekeeper/control/CoreKeeperSaveNative.cs"),
)];
const VRISING: &str = include_str!("../../../../modules/vrising/control/VRisingSave.cs");
const SONS: &str = include_str!("../../../../modules/sonsoftheforest/control/SonsSave.cs");
const SONS_COMPLETION: &str =
    include_str!("../../../../modules/sonsoftheforest/control/SonsSaveCompletion.cs");
const BAROTRAUMA: &str = include_str!("../../../../modules/barotrauma/control/BarotraumaSave.cs");
const CORE_MANIFEST: &str = include_str!("../../../../modules/corekeeper/control/ModManifest.json");
const SONS_MANIFEST: &str =
    include_str!("../../../../modules/sonsoftheforest/control/manifest.json");
fn source(game: Profile) -> &'static str {
    match game.module {
        "corekeeper" => CORE,
        "vrising" => VRISING,
        "sonsoftheforest" => SONS,
        _ => BAROTRAUMA,
    }
}
fn extra_sources(game: Profile) -> &'static [(&'static str, &'static str)] {
    match game.module {
        "corekeeper" => CORE_EXTRA,
        "sonsoftheforest" => &[("SonsSaveCompletion.cs", SONS_COMPLETION)],
        _ => &[],
    }
}
pub(super) fn source_hash(game: Profile) -> String {
    let extra = extra_sources(game)
        .iter()
        .map(|(name, source)| format!("{name}\0{source}\0"))
        .collect::<String>();
    io::digest(
        format!(
            "compiler-v1\0{PROTOCOL}\0{FILES}\0{}\0{CORE_MANIFEST}\0{SONS_MANIFEST}\0{extra}",
            source(game),
        )
        .as_bytes(),
    )
}
fn paths(game: Profile) -> Vec<&'static str> {
    let mut paths = vec![game.plugin];
    if game.module == "corekeeper" {
        paths
            .push("CoreKeeperServer_Data/StreamingAssets/Mods/LanGameSaveControl/ModManifest.json");
    }
    if game.module == "sonsoftheforest" {
        paths.push("Mods/LanGame.Sons.Save/manifest.json");
    }
    paths
}
fn retired_paths(game: Profile) -> &'static [&'static str] {
    if game.module == "vrising" {
        &[
            "BepInEx/plugins/LgsmVRisingSaveControl.dll",
            "BepInEx/plugins/LanGame.VRising.Save.minhook.LICENSE.txt",
        ]
    } else {
        &[]
    }
}
fn owned_paths(game: Profile) -> Vec<&'static str> {
    paths(game)
        .into_iter()
        .chain(retired_paths(game).iter().copied())
        .collect()
}
pub(super) fn inspect_ancestors(root: &Path, parent: &Path) -> Result<Vec<File>, String> {
    let mut pins = io::pin_directories(root)?;
    io::pin_existing_directories(root, parent, &mut pins)?;
    Ok(pins)
}
pub(super) fn create_directories(root: &Path, parent: &Path) -> Result<Vec<File>, String> {
    let mut pins = io::pin_directories(root)?;
    let relative = parent
        .strip_prefix(root)
        .map_err(|_| "Save extension destination escaped the program directory.")?;
    let mut path = root.to_owned();
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err("Invalid save extension destination.".into());
        }
        path.push(component);
        match std::fs::create_dir(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
        pins.push(io::pin_directory(&path)?);
    }
    Ok(pins)
}

pub(super) fn native_files(game: Profile) -> Result<Vec<(&'static str, &'static str)>, String> {
    Ok(match game.module {
        "corekeeper" => vec![
            (
                "CoreKeeperServer_Data/Managed/Pug.Other.dll",
                "631b58cfb806e838bc0c770963b3ec13edeba368007e2ad91e280bd7bf8ad2b0",
            ),
            (
                "CoreKeeperServer_Data/Managed/PugMod.SDK.Runtime.dll",
                "ed2157a69174d6e85331d2744e3e3c9c43fa7e1e69be344aac1158c3f711ec5d",
            ),
            (
                "CoreKeeperServer_Data/Managed/UnityEngine.CoreModule.dll",
                "d184eb633e67cd97d5a0eb0faf3a8f05bdfe17e56c3cef5595cf15c685030aa6",
            ),
            (
                "CoreKeeperServer_Data/Managed/netstandard.dll",
                "6ae62e082dc494a2433984177f60ca4db5fae69b1f360a8b33754172b310b8c5",
            ),
            (
                "CoreKeeperServer_Data/Managed/Unity.Entities.dll",
                "e4f03d5dcc4547f2730218fd128e918a26d24590f31b827d334c09a0de2e762a",
            ),
            (
                "CoreKeeperServer_Data/Managed/Pug.ECS.Components.dll",
                "c2822ba48eec76430167963ddfd885eb2d5225cf5193850f1833583a27401d0f",
            ),
        ],
        "vrising" => vec![
            ("GameAssembly.dll", VRISING_PACKAGES[0].0),
            (
                "VRisingServer_Data/il2cpp_data/Metadata/global-metadata.dat",
                VRISING_PACKAGES[0].1,
            ),
        ],
        "sonsoftheforest" => vec![
            (
                "GameAssembly.dll",
                "deadbef72344c5d19e2572e607f0c1ecbd0b85200ec9b98d5939753cde5929a2",
            ),
            (
                "SonsOfTheForestDS_Data/il2cpp_data/Metadata/global-metadata.dat",
                "d9df15ce6470003dcffe1149a2d11625fa6b3feb7db509bcd65e3b268bfe448c",
            ),
        ],
        "barotrauma" => vec![
            ("DedicatedServer.dll", BAROTRAUMA_PACKAGES[0].0),
            ("BarotraumaCore.dll", BAROTRAUMA_PACKAGES[0].1),
        ],
        _ => return Err("This module has no verified managed save build.".into()),
    })
}

pub(super) fn verify_native(root: &Path, game: Profile) -> Result<(), String> {
    pin_native(root, game).map(|_| ())
}

pub(super) fn pin_native(root: &Path, game: Profile) -> Result<Vec<File>, String> {
    pin_supported_native(root, game)?.ok_or_else(|| format!(
        "The {} server build has not been verified for native saving. Existing files were preserved.",
        game.module
    ))
}

/// A game update can replace or remove assemblies used by the optional save extension.
pub(super) fn pin_supported_native(
    root: &Path,
    game: Profile,
) -> Result<Option<Vec<File>>, String> {
    let mut pins = io::pin_directories(root)?;
    let mut files = native_files(game)?;
    let mut index = 0;
    while index < files.len() {
        let path = root.join(files[index].0);
        if !io::pin_existing_directories(
            root,
            path.parent().ok_or("Invalid native path")?,
            &mut pins,
        )? {
            return Ok(None);
        }
        let Some((file, bytes)) = io::pin_optional_regular(&path, 512 * 1024 * 1024)? else {
            return Ok(None);
        };
        if !matches_native_file(game, index, &io::digest(&bytes), &mut files) {
            return Ok(None);
        }
        pins.push(file);
        index += 1;
    }
    Ok(Some(pins))
}

fn matches_native_file(
    game: Profile,
    index: usize,
    digest: &str,
    files: &mut Vec<(&'static str, &'static str)>,
) -> bool {
    if index == 0 {
        match game.module {
            "corekeeper" => return select_corekeeper_files(digest, files),
            "barotrauma" | "vrising" => {
                let packages = if game.module == "vrising" {
                    VRISING_PACKAGES
                } else {
                    BAROTRAUMA_PACKAGES
                };
                let Some(&(primary, dependency)) = packages.iter().find(|pair| pair.0 == digest)
                else {
                    return false;
                };
                files[0].1 = primary;
                files[1].1 = dependency;
            }
            _ => {}
        }
    }
    files[index].1 == digest
}

pub(super) fn corekeeper_native_files(
    root: &Path,
    game: Profile,
) -> Result<Vec<(&'static str, &'static str)>, String> {
    let mut files = native_files(game)?;
    let primary = io::read_regular(&root.join(files[0].0), 512 * 1024 * 1024)?;
    if !select_corekeeper_files(&io::digest(&primary), &mut files) {
        return Err("This Core Keeper build has not been verified for native saving.".into());
    }
    Ok(files)
}

fn select_corekeeper_files(primary: &str, files: &mut Vec<(&'static str, &'static str)>) -> bool {
    const SERIES_1_3_1: [&str; 2] = [
        "255071580fed4d6ff31c713a6b6e57e3ee4da4f39b0aedea30ba75af719ccf70",
        "b687127873be72230e586dcdd0822950b6eab0471d4e55c263d0c09ef1cba713",
    ];
    match primary {
        "631b58cfb806e838bc0c770963b3ec13edeba368007e2ad91e280bd7bf8ad2b0" => {}
        "74836f1660d8e3dd9f7893fecf7a10827dff7c92a73d76139ff6cb5c93544c23" => {
            // The 1.3.0.7 security update replaced Pug.Other only.
            files[0].1 = "74836f1660d8e3dd9f7893fecf7a10827dff7c92a73d76139ff6cb5c93544c23";
        }
        "042b6db4b62a34c5354b19e478302b723b3c89a4e6c6912ffd0ce91c78311938" => {
            // Build 25537714 uses the same native save API. Select its whole
            // dependency tuple; independently mixing admitted DLLs is invalid.
            files[0].1 = "042b6db4b62a34c5354b19e478302b723b3c89a4e6c6912ffd0ce91c78311938";
            files[1].1 = "6f1bd3ea3c46c7e6392c42f27bca6baf1bfb13a4eaa89756941eb51e193e7664";
            files[4].1 = "d73687d44b81ceccb1f0416cd373d75e2dc58d8d998ed26310e31f48650a6c1d";
            files[5].1 = "564660969f1c3630fbe6e133e118ced32906682bc8b53839a139211cc4fd177f";
        }
        "3345ee780cf91988cf189d57e2f9efb98c1aba5a70c3a9d0d23793ce27fde709" => {
            files[0].1 = "3345ee780cf91988cf189d57e2f9efb98c1aba5a70c3a9d0d23793ce27fde709";
            files[1].1 = "149fbe2991ea37912a15e256953c14a0d9065515afa7f18d27c77ee9df39aaa8";
            files[4].1 = "81d2778e6a89cbbe033c56a2dd89a2d96331729e59491a862b43be028ef00d6d";
            files[5].1 = "546a070f9bbe87c4749a06d6c17dfd91f97fa45412228f8bc6ee1aaff1901eaa";
            files.push((
                "CoreKeeperServer_Data/Managed/Pug.ECS.SystemGroups.dll",
                "85d56b8bb091b8b3cb7e84d17972207903751eebd945da0dc220f0b675a1009f",
            ));
        }
        "00ab56b820184a6641c520da101c94f10d0d397ac3ab06681758c926dab69df0" => {
            files[0].1 = "00ab56b820184a6641c520da101c94f10d0d397ac3ab06681758c926dab69df0";
            files[1].1 = "fda91b9bceee1f9981c899e82cbff8d14e8e74e22cc2d5f4451c306ff5a2518b";
            files[4].1 = "58d855449c256c961ba6d775a213873fd9fe873bd8b9a958c0d9b8bd98bb6c52";
            files[5].1 = "b5709f76a05a7f2957b361e3f27d8ee619811b4a6598e017140cb53917f57c8a";
            files.push((
                "CoreKeeperServer_Data/Managed/Pug.ECS.SystemGroups.dll",
                "eeaa096a6037b814e571fff68c6665bed24cf58dfb45b1a4d208445fc1eadbc3",
            ));
        }
        _ => {
            let Some(digest) = SERIES_1_3_1.into_iter().find(|&digest| digest == primary) else {
                return false;
            };
            files[0].1 = digest;
            files[1].1 = "9bfd90a44be0deee7611447d956a4a20c2d788f9cd5415240198efbf7898dbc1";
            files[4].1 = "bcd59ce2bc10f1269fcbabe8787e1a50dc7ad55b32def09e2a36710433921698";
            files[5].1 = "de19cd1a4e2ca3e3b1de6fced68d7293a0b6ab992899202bbe1d587b5f2b8554";
            files.push((
                "CoreKeeperServer_Data/Managed/Pug.ECS.SystemGroups.dll",
                "3bb28694146109d84eedda2c2304e48bf34cad8c03f252dead8ef1ea50a5582f",
            ));
        }
    }
    true
}

const VRISING_PACKAGES: &[(&str, &str)] = &[
    (
        "ff366577fb0c707c42b8bde242304653aaa37f6ff0665ab9520150ceb692aed1",
        "58d3cea9b9b546ad3d734ba2a7296ac3c9820491eec7bb108a03cfbcb1065f85",
    ),
    (
        "443d2a5cfd072d852cf9157d17a85532ee47449f67bd588026fe594336b51e0e",
        "e6bd49cd7860fea4478b25e84d3574f357c92271a198b901863031e1e3eeee0e",
    ),
];

const BAROTRAUMA_PACKAGES: &[(&str, &str)] = &[
    (
        "18278624996b543a2595a0ea9c0c4c14881d511ac307e1a69028d6579e67ad3c",
        "72acd77784b83a0e09584262ab1eea9ee40395b95f3a2e3ec3974da0bc0151b3",
    ),
    (
        "d058bbde56286699aa3ffcdd95e87d4d1e430b184ecc3c4007ea442ee9518a46",
        "48d637d505a2af5136feaafa871e5057e1f280a56f502d08e52f372816efe606",
    ),
    (
        "8b39b613abc8de1f53248f085d36b9646af79e6a1f7028e3491354d6d7a82a02",
        "e04362c36714bb5e64d610eb05d94b29168829a5f52da600b09b303836ce53cb",
    ),
    (
        "856615129b76a6e8435e658b27cb972ba9133201c5b4ca4232c302c063568efe",
        "10d211d41b371ceed9f4645fabd544a8458bd436e83983b7233cfd5ec8462aa0",
    ),
    (
        "d7b4f223a45616f7c62b15502e81e4ee2e026375683bf37db2e6cbfb591ff009",
        "9a7ec797429bb8ba41e01bae8f653820f87482fbd8b10c4625af585c43558061",
    ),
    (
        "4c76031398c15199f7eda98bc8ca2d1563e315727b39903c32fe22d8bb35e548",
        "7d36ee458d400afb9ac72b78e7f55c8759f84316eb65b8f9b58b63fc912e1b98",
    ),
];

#[cfg(test)]
#[path = "commands_barotrauma_save_build_tests.rs"]
mod barotrauma_tests;

/// Remove only this extension's verified scan entries. Keep its receipt and
/// control data so a supported build can use the ordinary publication path again.
pub(super) fn deactivate_owned(root: &Path, game: Profile) -> Result<(), String> {
    let _root = io::pin_directories(root)?;
    let record = root.join(OWNER);
    let owner_pin = if let Some(previous) = io::read_optional(&record, 65536)? {
        let (pin, bytes) = io::pin_regular(&record, 65536)?;
        if previous != bytes {
            return Err("The save extension ownership changed; it was preserved.".into());
        }
        Some(pin)
    } else {
        None
    };
    // Inspect every destination before retiring the first one, including an
    // unowned installation and an interrupted owned publication.
    let Some(owner) = inspect(root, game)? else {
        return Ok(());
    };
    if owner_pin.is_none() {
        return Err("The save extension ownership changed; it was preserved.".into());
    }
    for relative in owned_paths(game) {
        let path = root.join(relative);
        if let Some(bytes) = io::read_optional(&path, 4 * 1024 * 1024)? {
            let hash = io::digest(&bytes);
            if owner.files.get(relative) != Some(&hash)
                && owner.pending_files.get(relative) != Some(&hash)
            {
                return Err(
                    "A save extension changed during deactivation; it was preserved.".into(),
                );
            }
            io::remove_owned(&path, &hash)?;
        }
    }
    Ok(())
}

pub(super) fn inspect(root: &Path, game: Profile) -> Result<Option<Ownership>, String> {
    let _root = io::pin_directories(root)?;
    let owner = io::read_optional(&root.join(OWNER), 65536)?
        .map(|b| decode(&b, game))
        .transpose()?;
    for relative in owned_paths(game) {
        let path = root.join(relative);
        let _pins = inspect_ancestors(root, path.parent().ok_or("Invalid extension path")?)?;
        let current = io::read_optional(&path, 4 * 1024 * 1024)?;
        if let Some(bytes) = current {
            let hash = io::digest(&bytes);
            if owner.as_ref().is_none_or(|o| {
                o.files.get(relative) != Some(&hash) && o.pending_files.get(relative) != Some(&hash)
            }) {
                return Err(
                    "An existing save extension file is unowned or changed; it was preserved."
                        .into(),
                );
            }
        }
    }
    let directory = root.join(DIRECTORY);
    if std::fs::symlink_metadata(&directory).is_ok() {
        let _pin = io::pin_directory(&directory)?;
        if owner.is_none() {
            return Err("An unowned save control directory exists; it was preserved.".into());
        }
    }
    Ok(owner)
}
fn decode(bytes: &[u8], game: Profile) -> Result<Ownership, String> {
    let owner: Ownership = serde_json::from_slice(bytes)
        .map_err(|_| "The save extension ownership record is invalid.")?;
    let allowed = owned_paths(game);
    if owner.protocol != 1
        || owner.module_id != game.module
        || owner
            .files
            .keys()
            .chain(owner.pending_files.keys())
            .any(|p| !allowed.contains(&p.as_str()))
    {
        return Err("The save extension ownership does not match this module.".into());
    }
    Ok(owner)
}
pub(super) fn verify_prepared(root: &Path, game: Profile) -> Result<Vec<File>, String> {
    let mut pins = io::pin_directories(root)?;
    pins.push(io::pin_directory(&root.join(DIRECTORY))?);
    let (file, bytes) = io::pin_regular(&root.join(OWNER), 65536)?;
    let owner = decode(&bytes, game)?;
    pins.push(file);
    if owner.source_sha256 != source_hash(game)
        || !owner.pending_files.is_empty()
        || owner.files.len() != paths(game).len()
    {
        return Err(
            "Prepare this save extension while the server is stopped before using it.".into(),
        );
    }
    for path in paths(game) {
        pins.extend(io::pin_directories(
            root.join(path).parent().ok_or("Invalid extension path")?,
        )?);
        let (file, bytes) = io::pin_regular(&root.join(path), 4 * 1024 * 1024)?;
        if owner.files.get(path) != Some(&io::digest(&bytes)) {
            return Err("The prepared save extension was changed; it was preserved.".into());
        }
        pins.push(file);
    }
    Ok(pins)
}

#[derive(Debug)]
pub(super) enum InstallOutcome {
    Ready,
    Unavailable(String),
}

pub(super) fn install(root: &Path, game: Profile, refresh: bool) -> Result<InstallOutcome, String> {
    let _root = io::pin_directories(root)?;
    super::process::ensure_scope(root, game, None)?;
    verify_native(root, game)?;
    let previous = inspect(root, game)?;
    if refresh && previous.is_none() {
        return Err("Save extension refresh cannot perform its first installation.".into());
    }
    if game.module == "vrising"
        && crate::commands::commands_mod_staging::runtime_loader_requires_archive("vrising", root)?
    {
        return Err(
            "Prepare the reviewed V Rising loader while the server is stopped first.".into(),
        );
    }
    if game.module == "sonsoftheforest" {
        redloader::verify(root)?;
    }
    if previous.as_ref().is_some_and(|owner| {
        owner.source_sha256 == source_hash(game)
            && owner.pending_files.is_empty()
            && owner.files.len() == paths(game).len()
    }) && paths(game).into_iter().all(|p| root.join(p).is_file())
    {
        return verify_prepared(root, game).map(|_| InstallOutcome::Ready);
    }
    let plugin = match compiler::compile(root, game) {
        Ok(plugin) => plugin,
        Err(compiler::CompileFailure::Unavailable(issue)) => {
            return Ok(InstallOutcome::Unavailable(issue));
        }
        Err(compiler::CompileFailure::Local(issue)) => return Err(issue),
    };
    publish_payload(root, game, plugin).map(|_| InstallOutcome::Ready)
}

pub(super) fn publish_payload(root: &Path, game: Profile, plugin: Vec<u8>) -> Result<(), String> {
    publish_payload_with(root, game, plugin, io::replace_owned)
}

fn publish_payload_with(
    root: &Path,
    game: Profile,
    plugin: Vec<u8>,
    mut publish: impl FnMut(&Path, Option<&[u8]>, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let _root = io::pin_directories(root)?;
    let mut files = BTreeMap::from([(game.plugin.to_owned(), plugin)]);
    if game.module == "corekeeper" {
        files.insert(paths(game)[1].into(), CORE_MANIFEST.as_bytes().to_vec());
    }
    if game.module == "sonsoftheforest" {
        files.insert(paths(game)[1].into(), SONS_MANIFEST.as_bytes().to_vec());
    }
    // Revalidate after compilation; an external replacement during that work
    // must never become a newly adopted rollback identity.
    super::process::ensure_scope(root, game, None)?;
    let previous = inspect(root, game)?;
    let previous_owner = io::read_optional(&root.join(OWNER), 65536)?;
    let mut owner = previous.unwrap_or(Ownership {
        protocol: 1,
        module_id: game.module.into(),
        source_sha256: String::new(),
        files: BTreeMap::new(),
        pending_files: BTreeMap::new(),
    });
    // Preserve the *actual* known previous/pending bytes for crash recovery.
    let mut originals = BTreeMap::new();
    for path in owned_paths(game) {
        let original = io::read_optional(&root.join(path), 4 * 1024 * 1024)?;
        if let Some(bytes) = &original {
            let hash = io::digest(bytes);
            if owner.files.get(path) != Some(&hash) && owner.pending_files.get(path) != Some(&hash)
            {
                return Err(
                    "A save extension changed during compilation; it was preserved.".into(),
                );
            }
            owner.files.insert(path.into(), hash);
        }
        originals.insert(path.to_owned(), original);
    }
    owner.pending_files = files
        .iter()
        .map(|(p, b)| (p.clone(), io::digest(b)))
        .collect();
    let intent = serde_json::to_vec(&owner).map_err(|e| e.to_string())?;
    io::replace_owned(&root.join(OWNER), previous_owner.as_deref(), &intent)?;
    for (path, bytes) in files {
        let original = originals
            .get(&path)
            .ok_or("Missing extension publication identity")?;
        let path = root.join(path);
        let _pins = create_directories(root, path.parent().ok_or("Invalid extension path")?)?;
        publish(&path, original.as_deref(), &bytes)?;
    }
    // The new managed entry no longer loads the observer. Retire its exact
    // owned sidecars only after publication; keep the intent until cleanup ends.
    for path in retired_paths(game) {
        if let Some(Some(bytes)) = originals.get(*path) {
            io::remove_owned(&root.join(path), &io::digest(bytes))?;
        }
    }
    let _control = create_directories(root, &root.join(DIRECTORY))?;
    owner.files = std::mem::take(&mut owner.pending_files);
    owner.source_sha256 = source_hash(game);
    io::replace_owned(
        &root.join(OWNER),
        Some(&intent),
        &serde_json::to_vec(&owner).map_err(|e| e.to_string())?,
    )?;
    verify_prepared(root, game).map(|_| ())
}

#[cfg(all(test, windows))]
#[path = "commands_managed_save_installation_tests.rs"]
mod installation_tests;
