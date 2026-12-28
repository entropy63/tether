//! The "magic packet", and from where it goes out.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::thread;
use std::time::Duration;

use crate::values::is_tailscale;

pub const PORTS: [u16; 2] = [9, 7];
/// A single packet can be lost on Wi-Fi.
const TIMES: u32 = 3;
const GAP: Duration = Duration::from_millis(100);

/// A network card of this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub mac: Option<[u8; 6]>,
    /// Address and length of the network part.
    pub ipv4: Vec<(Ipv4Addr, u8)>,
    pub up: bool,
    /// Tailscale's own adapter.
    pub tailscale: bool,
    /// Only where it was asked for, as the next one.
    pub link: Link,
    /// It leads out of the home network. The lower the number, the sooner Windows
    /// takes it.
    pub way_out: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// Not real hardware, or neither of these two.
    #[default]
    Other,
    Wired,
    Wifi,
}

/// One of our addresses, and where to send from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub from: Ipv4Addr,
    pub to: Vec<Ipv4Addr>,
}

/// Six bytes of 0xFF, then the address sixteen times.
pub fn magic(mac: [u8; 6]) -> [u8; 102] {
    let mut packet = [0xFF; 102];
    for place in packet[6..].as_chunks_mut::<6>().0 {
        *place = mac;
    }
    packet
}

fn broadcast(ip: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    if prefix == 0 || prefix >= 31 {
        return Ipv4Addr::BROADCAST;
    }
    Ipv4Addr::from(u32::from(ip) | (u32::MAX >> prefix))
}

/// Every address of a card that is up, but Tailscale's: a sleeping PC is not there.
pub fn sources(cards: &[Card]) -> Vec<Source> {
    let mut out: Vec<Source> = Vec::new();
    for (from, prefix) in cards.iter().filter(|c| c.up && !c.tailscale).flat_map(|c| &c.ipv4) {
        if from.is_loopback() || from.is_unspecified() || out.iter().any(|s| s.from == *from) {
            continue;
        }
        let mut to = vec![broadcast(*from, *prefix), Ipv4Addr::BROADCAST];
        to.dedup();
        out.push(Source { from: *from, to });
    }
    out
}

/// This computer's own address on Tailscale. A home router may use the same range,
/// so only Tailscale's adapter counts.
pub fn own_address(cards: &[Card]) -> Option<Ipv4Addr> {
    let mut all = cards.iter().filter(|c| c.up && c.tailscale).flat_map(|c| &c.ipv4).map(|(ip, _)| *ip);
    all.find(|ip| is_tailscale(*ip))
}

/// One round: the packet three times from every address, each from a socket of its
/// own, because Windows else picks one card, maybe that of a virtual machine.
pub fn send(sources: &[Source], ports: &[u16], packet: &[u8]) {
    let bound = |s: &Source| {
        let socket = UdpSocket::bind(SocketAddrV4::new(s.from, 0)).ok()?;
        socket.set_broadcast(true).ok()?;
        Some((socket, s.to.clone()))
    };
    let sockets: Vec<_> = sources.iter().filter_map(bound).collect();
    for time in 0..TIMES {
        if time > 0 {
            thread::sleep(GAP);
        }
        for (socket, to) in &sockets {
            for ip in to {
                for port in ports {
                    // A card that just went away must not stop the others.
                    let _ = socket.send_to(packet, SocketAddrV4::new(*ip, *port));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(ip: [u8; 4], prefix: u8) -> Card {
        Card { mac: Some([2, 0, 0, 0, 0, 9]), ipv4: vec![(ip.into(), prefix)], up: true, ..Card::default() }
    }

    #[test]
    fn the_packet() {
        let mac = [2, 0, 0, 0, 0, 1];
        let packet = magic(mac);
        assert_eq!(packet[..6], [0xFF; 6]);
        assert_eq!(packet[6..].chunks(6).filter(|c| *c == mac).count(), 16);
    }

    #[test]
    fn it_goes_out_of_every_card_but_tailscales() {
        let wifi = card([192, 168, 1, 20], 24);
        let virtual_ = card([172, 20, 0, 1], 20);
        let odd = card([10, 0, 0, 5], 32);
        let loopback = card([127, 0, 0, 1], 8);
        let off = Card { up: false, ..card([192, 168, 7, 7], 24) };
        let tail = Card { tailscale: true, ..card([100, 101, 102, 104], 32) };
        let all = [virtual_, off, tail, loopback, wifi.clone(), wifi, odd];
        let ip = |a: &str| a.parse::<Ipv4Addr>().unwrap();
        let source = |from: &str, to: &[&str]| Source { from: ip(from), to: to.iter().map(|t| ip(t)).collect() };
        let expected = [
            source("172.20.0.1", &["172.20.15.255", "255.255.255.255"]),
            source("192.168.1.20", &["192.168.1.255", "255.255.255.255"]),
            source("10.0.0.5", &["255.255.255.255"]),
        ];
        assert_eq!(sources(&all), expected);
        assert_eq!(own_address(&all), Some(ip("100.101.102.104")));
        assert!(sources(&[]).is_empty());
    }

    #[test]
    fn only_tailscales_adapter_has_our_address() {
        // Some providers give out the same range.
        assert_eq!(own_address(&[card([100, 70, 0, 5], 24)]), None);
        let mut tail = Card { tailscale: true, ..card([169, 254, 1, 1], 16) };
        assert_eq!(own_address(std::slice::from_ref(&tail)), None);
        tail.ipv4.push(([100, 70, 0, 5].into(), 32));
        assert_eq!(own_address(std::slice::from_ref(&tail)), Some([100, 70, 0, 5].into()));
        tail.up = false;
        assert_eq!(own_address(&[tail]), None);
    }

    /// Only to receivers on this machine: nothing leaves it.
    #[test]
    fn three_times_to_each_port() {
        let open = || UdpSocket::bind("127.0.0.1:0").unwrap();
        let (a, b) = (open(), open());
        let ports = [a.local_addr().unwrap().port(), b.local_addr().unwrap().port()];
        let from = Ipv4Addr::LOCALHOST;
        // A source that cannot be used (not ours) does not stop the good one.
        let sources = [Source { from: Ipv4Addr::new(192, 0, 2, 1), to: vec![from] }, Source { from, to: vec![from] }];
        send(&sources, &ports, &magic([2, 0, 0, 0, 0, 1]));
        for receiver in [a, b] {
            receiver.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut buffer = [0; 200];
            for _ in 0..3 {
                let (length, sender) = receiver.recv_from(&mut buffer).unwrap();
                assert_eq!(buffer[..length], magic([2, 0, 0, 0, 0, 1]));
                assert_eq!(sender.ip(), from);
            }
            receiver.set_nonblocking(true).unwrap();
            assert!(receiver.recv_from(&mut buffer).is_err());
        }
    }
}
