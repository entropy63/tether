//! Making the file for this PC: which card, what may be missing, and its name.

use std::net::Ipv4Addr;

use crate::packet::{self, Card, Link};
use crate::pc::Pc;
use crate::values;

/// The port Tether listens on unless it is taken: `DEFAULT_PORT` of `tether-link`,
/// which would bring all of its own needs along. A test compares the two.
const TETHER: u16 = 47820;

/// What this PC lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Name,
    /// No real network card with a way out.
    Card,
    /// There is one, but its address is not one of a home network.
    Home,
    Tailscale,
}

/// This PC, and whether it is on Wi-Fi only.
pub fn this_pc(name: &str, cards: &[Card]) -> Result<(Pc, bool), Vec<Missing>> {
    let mut good: Vec<(&Card, [u8; 6])> = cards
        .iter()
        .filter(|c| c.up && !c.tailscale && c.link != Link::Other && c.way_out.is_some())
        .filter_map(|c| Some((c, c.mac.filter(|mac| values::is_one_card(*mac))?)))
        .collect();
    good.sort_by_key(|(c, _)| (c.link == Link::Wifi, c.way_out));
    let home = |c: &Card| c.ipv4.iter().map(|(ip, _)| *ip).find(Ipv4Addr::is_private);
    let card = good.iter().find_map(|(c, mac)| Some((*mac, home(c)?, c.link == Link::Wifi)));
    let away = packet::own_address(cards);

    let mut missing = Vec::new();
    if !values::is_name(name) {
        missing.push(Missing::Name);
    }
    if card.is_none() {
        missing.push(if good.is_empty() { Missing::Card } else { Missing::Home });
    }
    if away.is_none() {
        missing.push(Missing::Tailscale);
    }
    match (card, away) {
        (Some((mac, lan, only_wifi)), Some(away)) if missing.is_empty() => {
            Ok((Pc { name: name.into(), mac, lan, away, port: TETHER }, only_wifi))
        }
        _ => Err(missing),
    }
}

/// The name of the new file, `time` counted from 1.
pub fn file_name(pc: &str, time: u32) -> String {
    let plain = |c: char| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '-' };
    let name: String = pc.trim().chars().map(plain).collect();
    let more = if time > 1 { format!(" ({time})") } else { String::new() };
    format!("Tether Wake for {name}{more}.exe")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::pretend;

    fn card(n: u8, ip: [u8; 4], link: Link) -> Card {
        Card {
            mac: Some([2, 0, 0, 0, 0, n]),
            ipv4: vec![(ip.into(), 24)],
            up: true,
            link,
            way_out: Some(25),
            ..Card::default()
        }
    }
    fn wired() -> Card {
        card(1, [192, 168, 1, 10], Link::Wired)
    }
    fn wifi() -> Card {
        card(2, [192, 168, 1, 11], Link::Wifi)
    }
    fn tailscale() -> Card {
        Card { tailscale: true, way_out: None, ..card(3, [100, 101, 102, 103], Link::Other) }
    }

    #[test]
    fn the_port_is_tethers() {
        let there = include_str!("../../tether-link/src/lib.rs");
        assert!(there.contains(&format!("pub const DEFAULT_PORT: u16 = {TETHER};")));
    }

    #[test]
    fn wired_comes_before_wifi() {
        for cards in [[wired(), wifi(), tailscale()], [tailscale(), wifi(), wired()]] {
            assert_eq!(this_pc("My-PC", &cards), Ok((pretend(), false)));
        }
        // Also when Windows itself prefers the Wi-Fi.
        let slow = Card { way_out: Some(9000), ..wired() };
        assert_eq!(this_pc("My-PC", &[wifi(), slow, tailscale()]), Ok((pretend(), false)));
        let (pc, only_wifi) = this_pc("My-PC", &[wifi(), tailscale()]).unwrap();
        assert!(only_wifi && pc.mac == [2, 0, 0, 0, 0, 2] && pc.lan.octets() == [192, 168, 1, 11]);
    }

    #[test]
    fn of_two_wired_ones_the_one_windows_uses() {
        let second = Card { way_out: Some(5), ..card(7, [10, 0, 0, 7], Link::Wired) };
        assert_eq!(this_pc("My-PC", &[wired(), second, tailscale()]).unwrap().0.lan.octets(), [10, 0, 0, 7]);
    }

    #[test]
    fn cards_that_never_count() {
        for useless in [
            // A virtual machine's or a VPN's.
            Card { link: Link::Other, ..wired() },
            Card { tailscale: true, ipv4: vec![], ..wired() },
            Card { up: false, ..wired() },
            Card { way_out: None, ..wired() },
            Card { mac: None, ..wired() },
            Card { mac: Some([0; 6]), ..wired() },
        ] {
            assert_eq!(this_pc("My-PC", &[useless.clone(), tailscale()]), Err(vec![Missing::Card]), "{useless:?}");
            // And they are not in the way of a good one.
            assert!(this_pc("My-PC", &[useless, wifi(), tailscale()]).unwrap().1);
        }
    }

    #[test]
    fn all_that_is_missing_is_said() {
        assert_eq!(this_pc("My-PC", &[]), Err(vec![Missing::Card, Missing::Tailscale]));
        assert_eq!(this_pc(" ", &[wired(), tailscale()]), Err(vec![Missing::Name]));
        assert_eq!(this_pc("My-PC", &[wired()]), Err(vec![Missing::Tailscale]));
        let off = Card { up: false, ..tailscale() };
        assert_eq!(this_pc("My-PC", &[wired(), off]), Err(vec![Missing::Tailscale]));
        // Straight on the internet, or on a network of the provider.
        for ip in [[8, 8, 8, 8], [100, 70, 0, 5], [169, 254, 1, 1]] {
            let cards = [card(1, ip, Link::Wired), tailscale()];
            assert_eq!(this_pc("My-PC", &cards), Err(vec![Missing::Home]));
        }
        // A second address of the same card, or another card, will do.
        let mut both = wired();
        both.ipv4.insert(0, ([169, 254, 1, 1].into(), 16));
        assert_eq!(this_pc("My-PC", &[both, tailscale()]), Ok((pretend(), false)));
        let cards = [card(1, [8, 8, 8, 8], Link::Wired), wifi(), tailscale()];
        assert!(this_pc("My-PC", &cards).unwrap().1);
    }

    #[test]
    fn names_of_files() {
        assert_eq!(file_name("My-PC", 1), "Tether Wake for My-PC.exe");
        assert_eq!(file_name("My-PC", 2), "Tether Wake for My-PC (2).exe");
        assert_eq!(file_name("My-PC", 10), "Tether Wake for My-PC (10).exe");
        assert_eq!(file_name("Büro_1.a", 1), "Tether Wake for Büro_1.a.exe");
        assert_eq!(file_name(r"..\a/b:c*?<>|d", 1), "Tether Wake for ..-a-b-c-----d.exe");
        // One that turns the reading direction around could hide the ".exe".
        assert_eq!(file_name("a\u{202e}b\"", 1), "Tether Wake for a-b-.exe");
        assert_eq!(file_name(" a ", 1), "Tether Wake for a.exe");
    }
}
