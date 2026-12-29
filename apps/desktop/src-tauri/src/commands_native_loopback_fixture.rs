#![cfg(all(test, windows))]

//! Only the external Windows Firewall call is simulated. The opt-in native
//! lifecycle still launches the package and verifies the real bound endpoints.
use super::{WindowsFirewallRuleSpec, build_instance_firewall_rule_specs, ordinary_path};
use app_core::{InstanceDetails, PortBinding};
use app_storage::StorageBootstrap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(PartialEq)]
struct Target {
    id: String,
    database: PathBuf,
    program: PathBuf,
    rules: Vec<WindowsFirewallRuleSpec>,
}

// The native test holds command_smoke_lock. Its launch can run on another thread.
static TARGET: Mutex<Option<Target>> = Mutex::new(None);

pub(in crate::commands::tests) struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        *TARGET.lock().unwrap() = None;
    }
}

pub(in crate::commands::tests) fn register(
    root: &Path,
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
) -> Result<Guard, String> {
    if ordinary_path(root)? != ordinary_path(&storage.paths.games_root)?
        || app_platform_win::WindowsPlatform::current_process_is_elevated()?
    {
        return Err("Loopback acceptance requires a non-elevated disposable library.".into());
    }
    let target = identify(storage, instance)?;
    let mut current = TARGET.lock().unwrap();
    if current.is_some() {
        return Err("A loopback acceptance is already active.".into());
    }
    if instance.summary.module_id == "theisle" {
        stage_evrima_engine(root, &target.id)?;
    }
    *current = Some(target);
    Ok(Guard)
}

// Keep operator-provided EOS configuration out of test arguments, rendered
// settings, and the reusable Steam package. Only the disposable instance reads it.
fn stage_evrima_engine(root: &Path, id: &str) -> Result<(), String> {
    let source = std::env::var_os("LANGAME_NATIVE_THEISLE_ENGINE_INI")
        .ok_or("Point LANGAME_NATIVE_THEISLE_ENGINE_INI at the server's private Engine.ini.")?;
    let source = ordinary_path(Path::new(&source))?;
    let meta = source.metadata().map_err(|error| error.to_string())?;
    if !meta.is_file() || !(1..=65536).contains(&meta.len()) {
        return Err("Expected a non-empty dedicated server Engine.ini.".into());
    }
    let instance = ordinary_path(root)?.join("i").join(id);
    let directory = instance.join("data");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    if ordinary_path(&directory)? != directory {
        return Err("Unexpected Evrima configuration directory.".into());
    }
    let mut input = std::fs::File::open(source).map_err(|error| error.to_string())?;
    let mut output = std::fs::File::create_new(directory.join("Engine.ini"))
        .map_err(|error| error.to_string())?;
    std::io::copy(&mut input, &mut output).map_err(|error| error.to_string())?;
    Ok(())
}

pub(in crate::commands) fn applies(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
) -> Result<bool, String> {
    let current = TARGET.lock().unwrap();
    let Some(target) = current.as_ref().filter(|t| t.id == instance.summary.id) else {
        return Ok(false);
    };
    if &identify(storage, instance)? != target {
        return Err("Loopback acceptance identity or port changed.".into());
    }
    Ok(true)
}

fn identify(storage: &StorageBootstrap, instance: &InstanceDetails) -> Result<Target, String> {
    let root = ordinary_path(&storage.paths.games_root)?;
    let database = ordinary_path(&storage.paths.database_path)?;
    let id = &instance.summary.id;
    let module = &instance.summary.module_id;
    let instance_root = root.join("i").join(id);
    let runtime = app_storage::resolve_instance_runtime_root(&instance_root)
        .map_err(|error| error.to_string())?;
    let entry = match module.as_str() {
        "minecraftbedrock" => "bedrock_server.exe",
        "spaceengineers" => "DedicatedServer64/SpaceEngineersDedicated.exe",
        "garrysmod" => "srcds_console_win64.exe",
        "left4dead2" => "srcds.exe",
        "theisle" => "TheIsle/Binaries/Win64/TheIsleServer-Win64-Shipping.exe",
        _ => return Err("Unsupported native loopback module.".into()),
    };
    let program = ordinary_path(&runtime.join(entry))?;
    if root.parent() != Some(ordinary_path(&std::env::temp_dir())?.as_path())
        || root.file_name().is_none_or(|name| name.len() != 1)
        || !id.strip_prefix("n-").is_some_and(|suffix| {
            suffix.len() == 16 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
        })
        || !database.starts_with(root.join("localappdata"))
        || ordinary_path(&storage.paths.instances_root)? != root.join("i")
        || ordinary_path(Path::new(&instance.config_file_path))?
            != instance_root.join("config/instance.json")
        || !program.is_file()
        || (program != instance_root.join("runtime").join(entry)
            && program != root.join(module).join(entry))
        || instance.summary.autostart
        || !valid_bindings(module, &instance.summary.bind_ip, &instance.ports)
    {
        return Err("Loopback acceptance requires its own disposable instance and ports.".into());
    }
    let rules = build_instance_firewall_rule_specs(
        id,
        &instance.summary.name,
        &instance.ports,
        Some("127.0.0.1"),
    );
    if rules.len() != instance.ports.len()
        || rules.iter().any(|rule| rule.local_address != "127.0.0.1")
    {
        return Err("Unexpected loopback firewall rule scope.".into());
    }
    Ok(Target {
        id: id.clone(),
        database,
        program,
        rules,
    })
}

fn valid_bindings(module: &str, ip: &str, ports: &[PortBinding]) -> bool {
    let expected: &[(&str, &str)] = match module {
        "minecraftbedrock" => &[("game", "tcp"), ("transport", "udp")],
        "spaceengineers" | "theisle" => &[("game", "udp")],
        "garrysmod" | "left4dead2" => &[("game", "udp"), ("rcon", "tcp")],
        _ => return false,
    };
    ip == "127.0.0.1"
        && ports.len() == expected.len()
        && expected.iter().all(|(name, protocol)| {
            ports.iter().any(|port| {
                port.name == *name
                    && port.protocol == *protocol
                    && port.port != 0
                    && port.port == ports[0].port
            })
        })
}

#[test]
fn only_declared_loopback_groups_qualify() {
    let mut ports = [
        PortBinding {
            name: "game".into(),
            protocol: "udp".into(),
            port: 32016,
        },
        PortBinding {
            name: "rcon".into(),
            protocol: "tcp".into(),
            port: 32016,
        },
    ];
    assert!(valid_bindings("spaceengineers", "127.0.0.1", &ports[..1]));
    assert!(valid_bindings("left4dead2", "127.0.0.1", &ports));
    assert!(!valid_bindings("unrelated", "127.0.0.1", &ports));
    assert!(!valid_bindings("minecraftbedrock", "127.0.0.1", &ports));
    assert!(!valid_bindings("garrysmod", "0.0.0.0", &ports));
    ports[1].port += 1;
    assert!(!valid_bindings("garrysmod", "127.0.0.1", &ports));
}
