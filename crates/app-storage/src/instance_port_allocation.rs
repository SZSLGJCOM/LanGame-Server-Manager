use std::collections::{HashMap, HashSet};

use app_core::{ModulePortGroupSpec, PortBinding};
use sqlx::{Sqlite, Transaction};

use crate::StorageError;

const DST_LAN_DISCOVERY_PORT_MIN: u16 = 10_998;
const DST_LAN_DISCOVERY_PORT_MAX: u16 = 11_018;

fn normalize_port_binding(port: &PortBinding) -> PortBinding {
    PortBinding {
        name: port.name.trim().to_string(),
        protocol: port.protocol.trim().to_ascii_lowercase(),
        port: port.port,
    }
}

pub(super) async fn persist_instance_ports(
    tx: &mut Transaction<'_, Sqlite>,
    instance_id: &str,
    module_id: &str,
    ports: &[PortBinding],
    port_groups: &[ModulePortGroupSpec],
    current_ports: Option<&[PortBinding]>,
) -> Result<Vec<PortBinding>, StorageError> {
    let normalized_ports = ports.iter().map(normalize_port_binding).collect::<Vec<_>>();
    let mut port_indexes = HashMap::new();
    for (index, port) in normalized_ports.iter().enumerate() {
        if port_indexes.insert(port.name.clone(), index).is_some() {
            return Err(StorageError::DuplicatePortNameInRequest {
                name: port.name.clone(),
            });
        }
    }

    let mut member_groups = HashMap::new();
    for (group_index, group) in port_groups.iter().enumerate() {
        let legacy_tcp = |ports: &[PortBinding]| {
            app_core::terraria::is_legacy_tcp_registration(module_id, group, ports)
        };
        if legacy_tcp(&normalized_ports) && current_ports.is_some_and(legacy_tcp) {
            continue;
        }
        if let Some(offsets) = group.member_offsets.as_ref() {
            if let Some(offset_member) = offsets
                .keys()
                .find(|member| !group.members.contains(member))
            {
                return Err(StorageError::InvalidPortGroupRequest {
                    group_id: group.id.clone(),
                    message: format!("offset references unknown binding `{offset_member}`"),
                });
            }
            if let Some(member) = group
                .members
                .iter()
                .find(|member| !offsets.contains_key(member.as_str()))
            {
                return Err(StorageError::InvalidPortGroupRequest {
                    group_id: group.id.clone(),
                    message: format!("binding `{member}` is missing an offset"),
                });
            }
        }

        let mut endpoint_shapes = HashSet::new();
        for member in &group.members {
            let Some(index) = port_indexes.get(member).copied() else {
                return Err(StorageError::InvalidPortGroupRequest {
                    group_id: group.id.clone(),
                    message: format!("missing binding `{member}`"),
                });
            };
            if member_groups.insert(member.clone(), group_index).is_some() {
                return Err(StorageError::InvalidPortGroupRequest {
                    group_id: group.id.clone(),
                    message: format!("binding `{member}` belongs to multiple groups"),
                });
            }
            let binding = &normalized_ports[index];
            let offset = port_group_member_offset(group, member);
            if !endpoint_shapes.insert((binding.protocol.clone(), offset)) {
                return Err(StorageError::InvalidPortGroupRequest {
                    group_id: group.id.clone(),
                    message: format!(
                        "protocol `{}` is repeated at offset {offset}",
                        binding.protocol
                    ),
                });
            }
        }
    }

    if current_ports.is_some() {
        let mut seen = HashMap::new();
        for port in &normalized_ports {
            let endpoint = (port.protocol.clone(), port.port);
            if let Some(previous_name) = seen.insert(endpoint, port.name.as_str()) {
                let previous_group = member_groups.get(previous_name);
                let current_group = member_groups.get(port.name.as_str());
                if previous_group.is_some() && previous_group == current_group {
                    continue;
                }
                return Err(StorageError::DuplicatePortInRequest {
                    protocol: port.protocol.clone(),
                    port: port.port,
                });
            }
        }
    }

    let mut reserved = occupied_ports(tx, instance_id, &normalized_ports).await?;
    let mut assigned_ports = vec![None; normalized_ports.len()];
    let mut allocated_groups = HashSet::new();

    for (index, port) in normalized_ports.iter().enumerate() {
        if let Some(group_index) = member_groups.get(&port.name).copied() {
            if !allocated_groups.insert(group_index) {
                continue;
            }
            let group = &port_groups[group_index];
            let member_indexes = group
                .members
                .iter()
                .map(|member| port_indexes[member])
                .collect::<Vec<_>>();
            let requested_base_port = resolve_group_requested_base_port(
                group,
                &member_indexes,
                &normalized_ports,
                current_ports,
            )?;
            let has_nonzero_offset = port_group_has_nonzero_offset(group);
            let assigned_base_port =
                if current_ports.is_some() && requested_base_port == 0 && !has_nonzero_offset {
                    0
                } else {
                    next_available_port_for_group(
                        group,
                        &member_indexes,
                        &normalized_ports,
                        requested_base_port,
                        &reserved,
                    )?
                };
            for member_index in member_indexes {
                let protocol = normalized_ports[member_index].protocol.as_str();
                let member = &normalized_ports[member_index].name;
                let offset = port_group_member_offset(group, member);
                let assigned_port = assigned_base_port + offset;
                if !reserved.insert((protocol, assigned_port)) {
                    return Err(StorageError::PortAllocationExhausted {
                        protocol: protocol.to_owned(),
                        start_port: requested_base_port,
                    });
                }
                assigned_ports[member_index] = Some(assigned_port);
            }
            continue;
        }

        let assigned_port = if current_ports.is_some() && port.port == 0 {
            0
        } else {
            let allocation_range =
                automatic_port_allocation_range(module_id, port, current_ports.is_none());
            next_available_port(port, allocation_range, &reserved)?
        };
        if !reserved.insert((port.protocol.as_str(), assigned_port)) {
            return Err(StorageError::PortAllocationExhausted {
                protocol: port.protocol.clone(),
                start_port: port.port,
            });
        }
        assigned_ports[index] = Some(assigned_port);
    }

    let mut saved = normalized_ports;
    for (port, assigned) in saved.iter_mut().zip(assigned_ports) {
        port.port = assigned.ok_or_else(|| StorageError::PortBindingNotAllocated {
            name: port.name.clone(),
        })?;
    }

    // Re-saving unrelated settings should preserve port IDs and creation times.
    if let Some(current) = current_ports {
        if current.len() == saved.len()
            && current
                .iter()
                .zip(&saved)
                .all(|(a, b)| a.name == b.name && a.protocol == b.protocol && a.port == b.port)
        {
            return Ok(saved);
        }
        sqlx::query("DELETE FROM instance_ports WHERE instance_id = ?1")
            .bind(instance_id)
            .execute(&mut **tx)
            .await?;
    }
    for port in &saved {
        sqlx::query(
            "INSERT INTO instance_ports (instance_id, name, port, protocol) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(instance_id)
        .bind(&port.name)
        .bind(i64::from(port.port))
        .bind(&port.protocol)
        .execute(&mut **tx)
        .await?;
    }
    Ok(saved)
}

/// A transaction observes one reservation set. Read at most the 65,535 usable
/// endpoints per requested protocol, regardless of how many candidates collide.
async fn occupied_ports<'a>(
    tx: &mut Transaction<'_, Sqlite>,
    instance_id: &str,
    ports: &'a [PortBinding],
) -> Result<HashSet<(&'a str, u16)>, StorageError> {
    let protocols = ports
        .iter()
        .map(|port| port.protocol.as_str())
        .collect::<HashSet<_>>();
    let mut reserved = HashSet::new();
    for protocol in protocols {
        let occupied = sqlx::query_scalar::<_, u16>(
            "SELECT port FROM instance_ports WHERE protocol = ?1 AND instance_id <> ?2 AND port BETWEEN 1 AND 65535",
        )
        .bind(protocol)
        .bind(instance_id)
        .fetch_all(&mut **tx)
        .await?;
        reserved.extend(occupied.into_iter().map(|port| (protocol, port)));
    }
    Ok(reserved)
}

fn port_group_member_offset(group: &ModulePortGroupSpec, member: &str) -> u16 {
    group
        .member_offsets
        .as_ref()
        .and_then(|offsets| offsets.get(member))
        .copied()
        .unwrap_or(0)
}

fn port_group_has_nonzero_offset(group: &ModulePortGroupSpec) -> bool {
    group
        .member_offsets
        .as_ref()
        .is_some_and(|offsets| offsets.values().any(|offset| *offset != 0))
}

fn resolve_group_requested_base_port(
    group: &ModulePortGroupSpec,
    member_indexes: &[usize],
    requested_ports: &[PortBinding],
    current_ports: Option<&[PortBinding]>,
) -> Result<u16, StorageError> {
    if member_indexes
        .iter()
        .all(|index| requested_ports[*index].port == 0)
    {
        if port_group_has_nonzero_offset(group) {
            return Err(StorageError::InvalidPortGroupRequest {
                group_id: group.id.clone(),
                message: String::from("fixed-offset groups cannot use base port 0"),
            });
        }
        return Ok(0);
    }

    let mut requested_bases = HashSet::new();
    for member_index in member_indexes {
        let binding = &requested_ports[*member_index];
        if binding.port == 0 {
            continue;
        }
        let offset = port_group_member_offset(group, &binding.name);
        let base_port = binding.port.checked_sub(offset).ok_or_else(|| {
            StorageError::InvalidPortGroupRequest {
                group_id: group.id.clone(),
                message: format!(
                    "binding `{}` port {} is below its offset {offset}",
                    binding.name, binding.port
                ),
            }
        })?;
        requested_bases.insert(base_port);
    }
    if requested_bases.len() == 1 {
        let base_port = requested_bases.into_iter().next().unwrap_or(0);
        if base_port == 0 && port_group_has_nonzero_offset(group) {
            return Err(StorageError::InvalidPortGroupRequest {
                group_id: group.id.clone(),
                message: String::from("fixed-offset groups cannot use base port 0"),
            });
        }
        return Ok(base_port);
    }

    if let Some(current_ports) = current_ports {
        let current_by_name = current_ports
            .iter()
            .map(|port| (port.name.as_str(), port))
            .collect::<HashMap<_, _>>();
        let changed_members = member_indexes
            .iter()
            .filter(|index| {
                let requested = &requested_ports[**index];
                current_by_name
                    .get(requested.name.as_str())
                    .is_some_and(|current| current.port != requested.port)
            })
            .copied()
            .collect::<Vec<_>>();
        if changed_members.len() == 1 {
            let changed = &requested_ports[changed_members[0]];
            if changed.port != 0 {
                let offset = port_group_member_offset(group, &changed.name);
                let base_port = changed.port.checked_sub(offset).ok_or_else(|| {
                    StorageError::InvalidPortGroupRequest {
                        group_id: group.id.clone(),
                        message: format!(
                            "binding `{}` port {} is below its offset {offset}",
                            changed.name, changed.port
                        ),
                    }
                })?;
                if base_port == 0 && port_group_has_nonzero_offset(group) {
                    return Err(StorageError::InvalidPortGroupRequest {
                        group_id: group.id.clone(),
                        message: String::from("fixed-offset groups cannot use base port 0"),
                    });
                }
                return Ok(base_port);
            }
        }
    }

    if group.member_offsets.is_none() {
        return Ok(requested_bases.into_iter().max().unwrap_or(0));
    }

    Err(StorageError::InvalidPortGroupRequest {
        group_id: group.id.clone(),
        message: String::from("member ports resolve to conflicting base ports"),
    })
}

fn next_available_port_for_group(
    group: &ModulePortGroupSpec,
    member_indexes: &[usize],
    ports: &[PortBinding],
    start_base_port: u16,
    reserved: &HashSet<(&str, u16)>,
) -> Result<u16, StorageError> {
    let endpoints = member_indexes
        .iter()
        .map(|&index| {
            let binding = &ports[index];
            (
                binding.protocol.as_str(),
                port_group_member_offset(group, &binding.name),
            )
        })
        .collect::<Vec<_>>();
    let maximum_offset = endpoints
        .iter()
        .map(|&(_, offset)| offset)
        .max()
        .unwrap_or(0);
    (start_base_port.max(1)..=u16::MAX - maximum_offset)
        .find(|&base| {
            endpoints
                .iter()
                .all(|&(protocol, offset)| !reserved.contains(&(protocol, base + offset)))
        })
        .ok_or_else(|| StorageError::PortAllocationExhausted {
            protocol: endpoints
                .iter()
                .map(|&(protocol, _)| protocol)
                .collect::<Vec<_>>()
                .join("+"),
            start_port: start_base_port,
        })
}

fn next_available_port(
    port: &PortBinding,
    allocation_range: Option<(u16, u16)>,
    reserved: &HashSet<(&str, u16)>,
) -> Result<u16, StorageError> {
    // Only games with a bounded discovery range may wrap below the request.
    let (minimum, maximum) = allocation_range.unwrap_or((port.port.max(1), u16::MAX));
    let first = port.port.clamp(minimum, maximum);
    (first..=maximum)
        .chain(minimum..first)
        .find(|&candidate| !reserved.contains(&(port.protocol.as_str(), candidate)))
        .ok_or_else(|| StorageError::PortAllocationExhausted {
            protocol: port.protocol.clone(),
            start_port: port.port,
        })
}

fn automatic_port_allocation_range(
    module_id: &str,
    port: &PortBinding,
    allocating_defaults: bool,
) -> Option<(u16, u16)> {
    let dst_player_port = module_id == "dontstarve"
        && port.protocol.eq_ignore_ascii_case("udp")
        && matches!(
            port.name.as_str(),
            "master" | "caves" | "islands" | "volcano"
        );
    if dst_player_port
        && (allocating_defaults
            || (DST_LAN_DISCOVERY_PORT_MIN..=DST_LAN_DISCOVERY_PORT_MAX).contains(&port.port))
    {
        Some((DST_LAN_DISCOVERY_PORT_MIN, DST_LAN_DISCOVERY_PORT_MAX))
    } else {
        None
    }
}

#[cfg(test)]
mod dst_port_allocation_tests {
    use super::*;

    #[test]
    fn all_four_dst_player_ports_use_the_native_lan_discovery_range() {
        for name in ["master", "caves", "islands", "volcano"] {
            let port = PortBinding {
                name: name.into(),
                protocol: "udp".into(),
                port: 10999,
            };
            assert_eq!(
                automatic_port_allocation_range("dontstarve", &port, true),
                Some((DST_LAN_DISCOVERY_PORT_MIN, DST_LAN_DISCOVERY_PORT_MAX))
            );
            assert_eq!(
                automatic_port_allocation_range("dontstarve", &port, false),
                Some((DST_LAN_DISCOVERY_PORT_MIN, DST_LAN_DISCOVERY_PORT_MAX))
            );
            assert_eq!(automatic_port_allocation_range("other", &port, true), None);
        }
        let port = PortBinding {
            name: "islands_steam_query".into(),
            protocol: "udp".into(),
            port: 27019,
        };
        assert_eq!(
            automatic_port_allocation_range("dontstarve", &port, true),
            None
        );
    }
}
