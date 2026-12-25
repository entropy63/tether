//! "Where is my PC?" over the home network, for when the router gave it a new
//! address. The answer is not trusted: TLS pinning proves who is really there.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use crate::identity::Fingerprint;

const QUERY: &[u8; 6] = b"TTHR?1";
const ANSWER: &[u8; 6] = b"TTHR!1";

/// Picks out which PC is meant. It is not a secret (it travels in the clear), and
/// nothing is decided on it.
fn tag(pc: Fingerprint) -> [u8; 16] {
    let mut input = b"tether-discover".to_vec();
    input.extend_from_slice(&pc.0);
    let mut out = [0; 16];
    out.copy_from_slice(&ring::digest::digest(&ring::digest::SHA256, &input).as_ref()[..16]);
    out
}

/// Addresses of a home network (or this machine). Anything else is ignored.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_local(IpAddr::V4(v4)),
            None => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// An address Tailscale gives out (100.64.0.0/10). Carriers use the range too, so
/// it says nothing about who is there: TLS pinning does.
pub fn is_tailscale(ip: Ipv4Addr) -> bool {
    ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])
}

/// The reply to a datagram, or `None` to stay silent.
pub fn answer(datagram: &[u8], from: IpAddr, pc: Fingerprint, port: u16) -> Option<Vec<u8>> {
    if !is_local(from) || datagram.len() != 22 || &datagram[..6] != QUERY || datagram[6..] != tag(pc) {
        return None;
    }
    let mut out = ANSWER.to_vec();
    out.extend_from_slice(&tag(pc));
    out.extend_from_slice(&port.to_be_bytes());
    Some(out)
}

/// Ask on each of `targets`. Every new address that answers is handed to `accept`,
/// until it takes one or the time is up.
pub fn find<T>(
    pc: Fingerprint,
    targets: &[Ipv4Addr],
    port: u16,
    wait: Duration,
    mut accept: impl FnMut(SocketAddr) -> Option<T>,
) -> io::Result<Option<T>> {
    let mut tried: Vec<SocketAddr> = Vec::new();
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let mut query = QUERY.to_vec();
    query.extend_from_slice(&tag(pc));
    let deadline = Instant::now() + wait;
    let mut next_send = Instant::now();
    let mut buf = [0u8; 64];
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Ok(None);
        }
        if now >= next_send {
            for ip in targets {
                let _ = socket.send_to(&query, SocketAddrV4::new(*ip, port));
            }
            next_send = now + Duration::from_millis(400);
        }
        let slice = next_send.min(deadline).saturating_duration_since(now).max(Duration::from_millis(1));
        socket.set_read_timeout(Some(slice))?;
        match socket.recv_from(&mut buf) {
            Ok((24, from)) if &buf[..6] == ANSWER && buf[6..22] == tag(pc) && is_local(from.ip()) => {
                let tcp = u16::from_be_bytes([buf[22], buf[23]]);
                let address = SocketAddr::new(from.ip(), tcp);
                if tried.len() < 4 && !tried.contains(&address) {
                    tried.push(address);
                    if let Some(found) = accept(address) {
                        return Ok(Some(found));
                    }
                }
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            // Windows reports an earlier unreachable send as an error on receive.
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_only_the_right_question_from_the_home_network() {
        let pc = Fingerprint::of(b"pc");
        let mut q = QUERY.to_vec();
        q.extend_from_slice(&tag(pc));
        let home: IpAddr = "192.168.1.5".parse().unwrap();
        assert!(answer(&q, home, pc, 1).is_some());
        assert!(answer(&q, "8.8.8.8".parse().unwrap(), pc, 1).is_none());
        assert!(answer(&q, home, Fingerprint::of(b"other"), 1).is_none());
        assert!(answer(&q[..21], home, pc, 1).is_none());
    }

    #[test]
    fn tailscale_addresses() {
        for (ip, yes) in [
            ("100.64.0.1", true),
            ("100.127.255.254", true),
            ("100.63.0.1", false),
            ("100.128.0.1", false),
            ("192.168.0.2", false),
        ] {
            assert_eq!(is_tailscale(ip.parse().unwrap()), yes, "{ip}");
        }
    }

    #[test]
    fn local_addresses() {
        for ip in [
            "10.0.0.1",
            "172.16.4.4",
            "192.168.0.9",
            "169.254.1.1",
            "127.0.0.1",
            "::1",
            "fe80::1",
            "fd00::2",
            "::ffff:192.168.1.2",
        ] {
            assert!(is_local(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "172.32.0.1", "100.64.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!is_local(ip.parse().unwrap()), "{ip}");
        }
    }
}
