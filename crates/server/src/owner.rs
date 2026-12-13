//! Whose program is on the other end of a connection. Other users on this
//! computer can reach localhost too, so only programs of the user running
//! the server get a session.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use anyhow::{Context, Result};

/// True when the program that opened the connection from `peer` to
/// `server` runs as the same user as this server.
pub(crate) fn same_user(peer: SocketAddr, server: SocketAddr) -> Result<bool> {
    // SAFETY: geteuid has no preconditions and cannot fail.
    let us = unsafe { libc::geteuid() };
    Ok(peer_uid(peer, server)? == Some(us))
}

/// The user who owns the socket at `peer` that talks to `server`. Linux
/// lists every TCP socket with its owner.
#[cfg(target_os = "linux")]
fn peer_uid(peer: SocketAddr, server: SocketAddr) -> Result<Option<u32>> {
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let text =
            std::fs::read_to_string(table).with_context(|| format!("could not read {table}"))?;
        if let Some(uid) = proc_net_uid(&text, peer, server) {
            return Ok(Some(uid));
        }
    }
    Ok(None)
}

/// macOS has no such list. `lsof` shows another user's sockets only to
/// root, and names each socket's owner.
#[cfg(target_os = "macos")]
fn peer_uid(peer: SocketAddr, server: SocketAddr) -> Result<Option<u32>> {
    lsof_uid(peer, server)
}

/// `lsof`, by its full path on macOS: an app opened from Finder or
/// Spotlight may have a PATH without `/usr/sbin`.
#[cfg(any(target_os = "macos", test))]
const LSOF: &str = if cfg!(target_os = "macos") {
    "/usr/sbin/lsof"
} else {
    "lsof"
};

#[cfg(any(target_os = "macos", test))]
fn lsof_uid(peer: SocketAddr, server: SocketAddr) -> Result<Option<u32>> {
    let out = std::process::Command::new(LSOF)
        .args([
            "-nP",
            "-Fun",
            &format!("-iTCP@{}:{}", peer.ip(), peer.port()),
        ])
        .output()
        .context("could not run lsof")?;
    // lsof fails when it finds nothing.
    Ok(lsof_output_uid(
        &String::from_utf8_lossy(&out.stdout),
        peer,
        server,
    ))
}

/// The owner of the socket from `local` to `remote` in `/proc/net/tcp` or
/// `tcp6`. Columns: number, local address, remote address, state, queues,
/// timer, retransmits, uid, …
fn proc_net_uid(table: &str, local: SocketAddr, remote: SocketAddr) -> Option<u32> {
    table.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let matches = same_addr(proc_net_addr(fields.get(1)?)?, local)
            && same_addr(proc_net_addr(fields.get(2)?)?, remote);
        if matches {
            fields.get(7)?.parse().ok()
        } else {
            None
        }
    })
}

/// An address as `/proc/net/tcp` writes it: the IP in hex, as 32-bit
/// words in this machine's byte order, then `:` and the port in hex.
fn proc_net_addr(text: &str) -> Option<SocketAddr> {
    let (ip, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let mut bytes = Vec::with_capacity(16);
    for word in ip.as_bytes().chunks(8) {
        let word = u32::from_str_radix(std::str::from_utf8(word).ok()?, 16).ok()?;
        bytes.extend_from_slice(&word.to_ne_bytes());
    }
    let ip: IpAddr = match bytes.len() {
        4 => Ipv4Addr::from(<[u8; 4]>::try_from(bytes).ok()?).into(),
        16 => Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?).into(),
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

/// Equal, also when one is IPv4 written as IPv6, as `tcp6` does for
/// programs that reach IPv4 through an IPv6 socket.
fn same_addr(a: SocketAddr, b: SocketAddr) -> bool {
    a.ip().to_canonical() == b.ip().to_canonical() && a.port() == b.port()
}

/// The owner of the socket from `local` to `remote` in `lsof -Fun`
/// output: a `u` line names each process's user, then an `n` line names
/// each of its sockets, like `n127.0.0.1:50000->127.0.0.1:7878`.
#[cfg(any(target_os = "macos", test))]
fn lsof_output_uid(output: &str, local: SocketAddr, remote: SocketAddr) -> Option<u32> {
    let want = format!("{local}->{remote}");
    let mut uid = None;
    for line in output.lines() {
        if let Some(u) = line.strip_prefix('u') {
            uid = u.parse().ok();
        } else if line.strip_prefix('n') == Some(want.as_str()) {
            return uid;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    // Written on a little-endian machine, like every machine we ship for.
    const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1EC6 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1 1 0000000000000000 100 0 0 10 0
   1: 0100007F:C350 0100007F:1EC6 01 00000000:00000000 00:00000000 00000000  1001        0 2 1 0000000000000000 20 4 30 10 -1
   2: 0100007F:1EC6 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 3 1 0000000000000000 20 4 30 10 -1
";

    #[test]
    fn proc_net_names_the_owner_of_the_client_side() {
        let (client, server) = (addr("127.0.0.1:50000"), addr("127.0.0.1:7878"));
        // Not row 2: that is the server's own side, owned by the server.
        assert_eq!(proc_net_uid(TCP, client, server), Some(1001));
        assert_eq!(proc_net_uid(TCP, addr("127.0.0.1:50001"), server), None);
    }

    #[test]
    fn proc_net_reads_ipv4_through_ipv6() {
        let tcp6 = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid
   0: 0000000000000000FFFF00000100007F:C350 0000000000000000FFFF00000100007F:1EC6 01 00000000:00000000 00:00000000 00000000  1002
";
        let (client, server) = (addr("127.0.0.1:50000"), addr("127.0.0.1:7878"));
        assert_eq!(proc_net_uid(tcp6, client, server), Some(1002));
    }

    #[test]
    fn lsof_names_the_owner_of_the_client_side() {
        let out = "p100\nu1000\nf7\nn127.0.0.1:7878->127.0.0.1:50000\np200\nu1001\nf9\nn127.0.0.1:50000->127.0.0.1:7878\n";
        let (client, server) = (addr("127.0.0.1:50000"), addr("127.0.0.1:7878"));
        assert_eq!(lsof_output_uid(out, client, server), Some(1001));
        assert_eq!(lsof_output_uid(out, addr("127.0.0.1:50001"), server), None);
    }

    /// A real connection from this test to a listener in it, as `lsof` or
    /// `/proc` sees it.
    fn connection() -> (
        SocketAddr,
        SocketAddr,
        std::net::TcpStream,
        std::net::TcpListener,
    ) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = listener.local_addr().unwrap();
        let client = std::net::TcpStream::connect(server).unwrap();
        (client.local_addr().unwrap(), server, client, listener)
    }

    #[test]
    fn our_own_connection_is_ours() {
        let (peer, server, _client, _listener) = connection();
        assert!(same_user(peer, server).unwrap());
    }

    #[test]
    fn lsof_finds_our_own_connection() {
        if std::process::Command::new(LSOF).arg("-v").output().is_err() {
            return;
        }
        let (peer, server, _client, _listener) = connection();
        let us = unsafe { libc::geteuid() };
        assert_eq!(lsof_uid(peer, server).unwrap(), Some(us));
    }

    #[test]
    fn an_unknown_connection_is_not_ours() {
        let (_, server, _client, _listener) = connection();
        assert!(!same_user(addr("127.0.0.1:1"), server).unwrap());
    }
}
