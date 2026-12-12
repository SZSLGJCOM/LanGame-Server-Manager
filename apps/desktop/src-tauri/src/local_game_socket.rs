//! Verifies that a connected IPv4 loopback peer belongs to the expected game process.
use app_core::ProcessIdentity;
use std::net::{SocketAddr, SocketAddrV4};
use tokio::net::TcpStream;

#[derive(Clone, Copy)]
struct Row {
    state: u32,
    local_address: u32,
    local_port: u32,
    remote_address: u32,
    remote_port: u32,
    pid: u32,
}

fn peer_row(row: Row, local: SocketAddrV4, remote: SocketAddrV4, pid: u32) -> bool {
    row.state == 5
        && row.pid == pid
        && row.local_address.to_ne_bytes() == remote.ip().octets()
        && row.remote_address.to_ne_bytes() == local.ip().octets()
        && u16::from_be(row.local_port as u16) == remote.port()
        && u16::from_be(row.remote_port as u16) == local.port()
}

#[cfg(windows)]
fn rows() -> Result<Vec<Row>, String> {
    use std::ffi::c_void;
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetExtendedTcpTable(
            table: *mut c_void,
            size: *mut u32,
            order: i32,
            family: u32,
            class: i32,
            reserved: u32,
        ) -> u32;
    }
    // AF_INET, TCP_TABLE_OWNER_PID_ALL. Microsoft documents the six DWORD
    // MIB_TCPROW_OWNER_PID fields and network byte order for both ports.
    let mut size = 0;
    let first = unsafe { GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, 2, 5, 0) };
    if !matches!(first, 0 | 122) {
        return Err("Cannot verify the owner of the local game connection.".into());
    }
    for _ in 0..3 {
        if !(4..=4 * 1024 * 1024).contains(&size) {
            break;
        }
        let mut words = vec![0_u32; (size as usize).div_ceil(4)];
        let result =
            unsafe { GetExtendedTcpTable(words.as_mut_ptr().cast(), &mut size, 0, 2, 5, 0) };
        if result == 122 {
            continue;
        }
        if result != 0 || size as usize > words.len() * 4 || size < 4 {
            break;
        }
        let count = words[0] as usize;
        if count > (size as usize - 4) / 24 {
            break;
        }
        return Ok(words[1..1 + count * 6]
            .as_chunks::<6>()
            .0
            .iter()
            .map(|word| Row {
                state: word[0],
                local_address: word[1],
                local_port: word[2],
                remote_address: word[3],
                remote_port: word[4],
                pid: word[5],
            })
            .collect());
    }
    Err("Cannot obtain the TCP connection owner table.".into())
}
#[cfg(not(windows))]
fn rows() -> Result<Vec<Row>, String> {
    Err("Local game connection ownership verification requires Windows.".into())
}

pub(crate) fn verify_peer(
    stream: &TcpStream,
    pid: u32,
    identity: &ProcessIdentity,
) -> Result<(), String> {
    let (SocketAddr::V4(local), SocketAddr::V4(remote)) = (
        stream
            .local_addr()
            .map_err(|_| "Local game connection is unavailable.")?,
        stream
            .peer_addr()
            .map_err(|_| "Local game connection is unavailable.")?,
    ) else {
        return Err("Local game connections must use IPv4 loopback.".into());
    };
    if !local.ip().is_loopback()
        || !remote.ip().is_loopback()
        || !rows()?
            .into_iter()
            .any(|row| peer_row(row, local, remote, pid))
        || app_runtime::inspect_process_identity(pid)
            .ok()
            .flatten()
            .as_ref()
            != Some(identity)
    {
        return Err("The current game process does not own the connected socket.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn peer_ownership_requires_the_server_direction_and_entire_four_tuple() {
        let client = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 41001);
        let server = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1234);
        let row = Row {
            state: 5,
            local_address: u32::from_ne_bytes([127, 0, 0, 1]),
            local_port: u16::to_be(1234) as u32,
            remote_address: u32::from_ne_bytes([127, 0, 0, 1]),
            remote_port: u16::to_be(41001) as u32,
            pid: 42,
        };
        assert!(peer_row(row, client, server, 42));
        assert!(!peer_row(row, client, server, 43));
        assert!(!peer_row(row, server, client, 42));
        assert!(!peer_row(Row { state: 2, ..row }, client, server, 42));
        assert!(!peer_row(
            Row {
                remote_port: u16::to_be(41002) as u32,
                ..row
            },
            client,
            server,
            42
        ));
        assert!(!peer_row(
            Row {
                local_address: 0,
                ..row
            },
            client,
            server,
            42
        ));
    }
}
