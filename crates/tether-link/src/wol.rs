//! Wake on LAN: the "magic packet" sent to the sleeping PC's network card.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use crate::types::WakeTarget;

pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let mut out = [0; 6];
    let mut parts = text.split([':', '-']);
    for byte in &mut out {
        let part = parts.next()?;
        if part.len() != 2 {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Six bytes of 0xFF, then the address sixteen times.
pub fn magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut packet = [0xFF; 102];
    for chunk in packet[6..].chunks_exact_mut(6) {
        chunk.copy_from_slice(&mac);
    }
    packet
}

/// Send to every known adapter. Returns an error only if nothing could be sent.
pub fn wake(targets: &[WakeTarget]) -> io::Result<()> {
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let mut sent = false;
    let mut error = io::Error::new(io::ErrorKind::InvalidInput, "no network card stored");
    for target in targets {
        let Some(mac) = parse_mac(&target.mac) else { continue };
        let packet = magic_packet(mac);
        let mut to = vec![Ipv4Addr::BROADCAST];
        if let Ok(b) = target.broadcast.parse::<Ipv4Addr>() {
            to.insert(0, b);
        }
        // Three rounds: a single UDP packet can be lost on Wi-Fi.
        for round in 0..3 {
            if round > 0 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            for ip in &to {
                for port in [9, 7] {
                    match socket.send_to(&packet, SocketAddrV4::new(*ip, port)) {
                        Ok(_) => sent = true,
                        Err(e) => error = e,
                    }
                }
            }
        }
    }
    if sent {
        Ok(())
    } else {
        Err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_and_packet() {
        let mac = parse_mac("AA-bb:cc:dd:ee:01").unwrap();
        assert_eq!(mac, [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x01]);
        let p = magic_packet(mac);
        assert_eq!(&p[..6], &[0xff; 6]);
        assert_eq!(&p[96..], &mac);
        assert!(parse_mac("aa:bb:cc:dd:ee").is_none());
        assert!(parse_mac("aa:bb:cc:dd:ee:ff:00").is_none());
        assert!(parse_mac("zz:bb:cc:dd:ee:ff").is_none());
    }

    #[test]
    fn nothing_stored_is_an_error() {
        assert!(wake(&[]).is_err());
    }
}
