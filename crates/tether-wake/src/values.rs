//! What the values of the PC look like.

use std::net::Ipv4Addr;

pub const FIELDS: [&str; 5] = ["name", "mac", "lan", "away", "port"];

pub fn is_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 63 && !name.chars().any(char::is_control)
}

/// An address that belongs to one card, not to a group and not to none.
pub fn is_one_card(mac: [u8; 6]) -> bool {
    mac != [0; 6] && mac[0] & 1 == 0
}

pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let mut out = [0; 6];
    let mut parts = text.split([':', '-']);
    for byte in &mut out {
        let part = parts.next()?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Addresses Tailscale gives out: 100.64.0.0/10.
pub fn is_tailscale(ip: Ipv4Addr) -> bool {
    ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])
}

/// The name of the first field that is wrong.
pub fn check([name, mac, lan, away, port]: [&str; 5]) -> Result<(), &'static str> {
    let good = [
        is_name(name),
        parse_mac(mac).is_some_and(is_one_card),
        lan.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_private()),
        away.parse::<Ipv4Addr>().is_ok_and(is_tailscale),
        port.parse::<u16>().is_ok_and(|p| p != 0),
    ];
    match good.iter().position(|g| !g) {
        Some(i) => Err(FIELDS[i]),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: [&str; 5] = ["My-PC", "02:00:00:00:00:01", "192.168.1.10", "100.101.102.103", "47820"];

    #[test]
    fn network_card_addresses() {
        assert_eq!(parse_mac("AA-bb:cc:dd:ee:01"), Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x01]));
        for bad in ["", "aa:bb:cc:dd:ee", "aa:bb:cc:dd:ee:ff:00", "zz:bb:cc:dd:ee:ff", "+a:bb:cc:dd:ee:ff"] {
            assert_eq!(parse_mac(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn each_value_is_checked_and_named() {
        assert_eq!(check(GOOD), Ok(()));
        for (i, bad) in ["", "02:00", "8.8.8.8", "192.168.1.10", "0"].into_iter().enumerate() {
            let mut values = GOOD;
            values[i] = bad;
            assert_eq!(check(values), Err(FIELDS[i]));
            values[i] = "";
            assert_eq!(check(values), Err(FIELDS[i]));
        }
    }

    #[test]
    fn tailscale_range() {
        for (ip, yes) in
            [("100.64.0.0", true), ("100.127.255.255", true), ("100.63.0.1", false), ("100.128.0.1", false)]
        {
            assert_eq!(is_tailscale(ip.parse().unwrap()), yes, "{ip}");
        }
    }
}
