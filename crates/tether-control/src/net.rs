//! Which addresses to show the phone, and which cards to wake. Only rules; the
//! cards are read by the system part.

use std::net::Ipv4Addr;

use tether_link::WakeTarget;

/// The most cards or addresses that are passed on.
const MOST: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    pub mac: Option<[u8; 6]>,
    /// Address and length of the network part.
    pub ipv4: Vec<(Ipv4Addr, u8)>,
    pub up: bool,
    /// A real card, not one made by a virtual machine or a VPN.
    pub physical: bool,
    /// Wired Ethernet (Wi-Fi is not).
    pub ethernet: bool,
    /// Tailscale's own adapter.
    pub tailscale: bool,
}

/// The PC's address on Tailscale: what the phone uses away from home.
pub fn away_address(adapters: &[Adapter]) -> Option<Ipv4Addr> {
    adapters
        .iter()
        .filter(|a| a.up && a.tailscale)
        .flat_map(|a| &a.ipv4)
        .map(|(ip, _)| *ip)
        .find(|ip| tether_link::discovery::is_tailscale(*ip))
}

pub fn broadcast(ip: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    if prefix == 0 || prefix >= 31 {
        return Ipv4Addr::BROADCAST;
    }
    Ipv4Addr::from(u32::from(ip) | (u32::MAX >> prefix))
}

fn target(mac: [u8; 6], (ip, prefix): (Ipv4Addr, u8)) -> WakeTarget {
    let mac = mac.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":");
    WakeTarget { mac, broadcast: broadcast(ip, prefix).to_string() }
}

/// First the card that owns the address the phone reached (wired or not), then the
/// other wired cards that are up.
pub fn wake_targets(adapters: &[Adapter], reached: Ipv4Addr) -> Vec<WakeTarget> {
    // Tailscale cannot wake anything: it is gone while the PC sleeps.
    let owner = adapters.iter().filter(|a| a.up && !a.tailscale).find_map(|a| {
        let address = a.ipv4.iter().find(|(ip, _)| *ip == reached)?;
        Some(target(a.mac?, *address))
    });
    let others = adapters
        .iter()
        .filter(|a| a.up && a.physical && a.ethernet)
        .filter_map(|a| Some(target(a.mac?, *a.ipv4.first()?)));
    let mut out: Vec<WakeTarget> = Vec::new();
    for t in owner.into_iter().chain(others) {
        if out.len() < MOST && !out.iter().any(|o| o.mac == t.mac) {
            out.push(t);
        }
    }
    out
}

/// Home-network addresses for the QR code: those of real cards, or, when only a
/// virtual one has the address (a virtual machine switch), whatever there is.
pub fn pairing_addresses(adapters: &[Adapter]) -> Vec<Ipv4Addr> {
    let of = |physical_only: bool| {
        let mut out: Vec<Ipv4Addr> = Vec::new();
        for a in adapters.iter().filter(|a| a.up && (a.physical || !physical_only)) {
            for (ip, _) in &a.ipv4 {
                if ip.is_private() && !out.contains(ip) && out.len() < MOST {
                    out.push(*ip);
                }
            }
        }
        out
    };
    let real = of(true);
    if real.is_empty() {
        of(false)
    } else {
        real
    }
}

/// Windows' view of a network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Public,
    Private,
    Domain,
}

/// The firewall rule covers private networks only, so warn when the real cards see
/// nothing but public ones. Each entry is (on a real card, category).
pub fn only_public(networks: &[(bool, Category)]) -> bool {
    let real: Vec<Category> = networks.iter().filter(|n| n.0).map(|n| n.1).collect();
    let seen = if real.is_empty() { networks.iter().map(|n| n.1).collect() } else { real };
    !seen.is_empty() && seen.iter().all(|c| *c == Category::Public)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(n: u8, ip: [u8; 4], physical: bool, ethernet: bool) -> Adapter {
        let ipv4 = vec![(ip.into(), 24)];
        Adapter { mac: Some([2, 0, 0, 0, 0, n]), ipv4, up: true, physical, ethernet, tailscale: false }
    }

    #[test]
    fn broadcast_addresses() {
        let ip = Ipv4Addr::new(192, 168, 1, 20);
        assert_eq!(broadcast(ip, 24), Ipv4Addr::new(192, 168, 1, 255));
        assert_eq!(broadcast(ip, 16), Ipv4Addr::new(192, 168, 255, 255));
        assert_eq!(broadcast(ip, 32), Ipv4Addr::BROADCAST);
        assert_eq!(broadcast(ip, 0), Ipv4Addr::BROADCAST);
    }

    #[test]
    fn the_reached_card_comes_first_then_wired_ones() {
        let wired = card(1, [192, 168, 1, 10], true, true);
        let wifi = card(2, [192, 168, 1, 11], true, false);
        let virtual_ = card(3, [172, 20, 0, 1], false, true);
        let mut off = card(4, [10, 0, 0, 1], true, true);
        off.up = false;
        let all = [virtual_, off, wired, wifi];
        let macs = |reached: [u8; 4]| wake_targets(&all, reached.into()).into_iter().map(|t| t.mac).collect::<Vec<_>>();
        assert_eq!(macs([192, 168, 1, 11]), ["02:00:00:00:00:02", "02:00:00:00:00:01"]);
        assert_eq!(macs([192, 168, 1, 10]), ["02:00:00:00:00:01"]);
        assert_eq!(macs([127, 0, 0, 1]), ["02:00:00:00:00:01"]);
        assert_eq!(wake_targets(&all, [192, 168, 1, 11].into())[0].broadcast, "192.168.1.255");
    }

    #[test]
    fn qr_addresses_prefer_real_cards() {
        let wired = card(1, [192, 168, 1, 10], true, true);
        let virtual_ = card(3, [172, 20, 0, 1], false, true);
        let public = card(5, [8, 8, 8, 8], true, true);
        assert_eq!(pairing_addresses(&[virtual_.clone(), public.clone(), wired]), [Ipv4Addr::new(192, 168, 1, 10)]);
        assert_eq!(pairing_addresses(&[virtual_, public]), [Ipv4Addr::new(172, 20, 0, 1)]);
        assert!(pairing_addresses(&[]).is_empty());
    }

    #[test]
    fn the_away_address_is_tailscales() {
        let wired = card(1, [192, 168, 1, 10], true, true);
        let mut tail = card(6, [100, 101, 102, 103], false, false);
        // A home router may hand out this range too: only Tailscale's adapter counts.
        let provider = card(7, [100, 70, 0, 5], true, true);
        assert_eq!(away_address(&[wired.clone(), tail.clone()]), None);
        tail.tailscale = true;
        assert_eq!(away_address(&[provider, tail.clone()]), Some(Ipv4Addr::new(100, 101, 102, 103)));
        assert_eq!(wake_targets(&[tail.clone(), wired], [100, 101, 102, 103].into()).len(), 1);
        tail.up = false;
        assert_eq!(away_address(&[tail]), None);
    }

    #[test]
    fn public_network_warning() {
        use Category::*;
        assert!(!only_public(&[]));
        assert!(only_public(&[(true, Public)]));
        assert!(only_public(&[(true, Public), (false, Private)]));
        assert!(!only_public(&[(true, Private), (false, Public)]));
        assert!(!only_public(&[(true, Public), (true, Private)]));
        assert!(only_public(&[(false, Public)]));
    }
}
