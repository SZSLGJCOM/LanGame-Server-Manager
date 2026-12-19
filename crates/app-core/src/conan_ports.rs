use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::{ModulePortGroupSpec, PortBinding};

/// The server binds this second UDP socket itself. It has no launch argument
/// and must never become an independent setting or a stored port registration.
pub fn peer(module_id: &str, ports: &[PortBinding]) -> Result<Option<PortBinding>, String> {
    if module_id != "conanexiles" {
        return Ok(None);
    }
    let Some(game) = ports
        .iter()
        .find(|p| p.name == "game" && p.port != 0 && p.protocol.eq_ignore_ascii_case("udp"))
    else {
        return Ok(None);
    };
    let port = game.port.checked_add(1).ok_or(
        "Conan Exiles also uses game port + 1. Choose a UDP game port below 65535 in Network settings.",
    )?;
    if ports
        .iter()
        .any(|p| p.port == port && p.protocol.eq_ignore_ascii_case("udp"))
    {
        return Err(format!(
            "Conan Exiles reserves UDP {port} (game port + 1). Choose a different query port in Network settings."
        ));
    }
    Ok(Some(PortBinding {
        name: "peer".into(),
        protocol: "udp".into(),
        port,
    }))
}

pub fn allocation_groups<'a>(
    module_id: &str,
    ports: &mut Vec<PortBinding>,
    groups: &'a [ModulePortGroupSpec],
) -> Result<Cow<'a, [ModulePortGroupSpec]>, String> {
    let mut groups = Cow::Borrowed(groups);
    if let Some(peer) = peer(module_id, ports)? {
        ports.push(peer);
        groups.to_mut().push(ModulePortGroupSpec {
            id: "game_peer".into(),
            members: vec!["game".into(), "peer".into()],
            member_offsets: Some(BTreeMap::from([("game".into(), 0), ("peer".into(), 1)])),
        });
    }
    Ok(groups)
}
