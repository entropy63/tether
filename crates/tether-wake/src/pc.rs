//! The one PC a personal copy of this program can wake.

use std::net::{Ipv4Addr, SocketAddr};

use crate::values::{self, FIELDS};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pc {
    pub name: String,
    pub mac: [u8; 6],
    pub lan: Ipv4Addr,
    pub away: Ipv4Addr,
    pub port: u16,
}

impl Pc {
    /// The name of the first field that is wrong, never its value.
    pub fn checked(given: [&str; 5]) -> Result<Pc, &'static str> {
        values::check(given)?;
        let [name, mac, lan, away, port] = given;
        // All of these are checked, so none of them fails here.
        let rest = || Some((values::parse_mac(mac)?, lan.parse().ok()?, away.parse().ok()?, port.parse().ok()?));
        let (mac, lan, away, port) = rest().ok_or(FIELDS[0])?;
        Ok(Pc { name: name.into(), mac, lan, away, port })
    }

    /// Five lines, always in the same order and spelling.
    pub fn text(&self) -> String {
        let mac = self.mac.map(|byte| format!("{byte:02x}")).join(":");
        let values = [self.name.clone(), mac, self.lan.to_string(), self.away.to_string(), self.port.to_string()];
        FIELDS.iter().zip(values).map(|(field, value)| format!("{field}={value}\n")).collect()
    }

    /// Only exactly what `text` writes.
    pub fn from_text(text: &str) -> Option<Pc> {
        let mut lines = text.split('\n');
        let mut given = [""; 5];
        for (value, field) in given.iter_mut().zip(FIELDS) {
            *value = lines.next()?.strip_prefix(field)?.strip_prefix('=')?;
        }
        let pc = Pc::checked(given).ok()?;
        // Whatever else is different, such as another spelling or a line too many.
        (pc.text() == text).then_some(pc)
    }

    /// Where Tether answers when the PC is on: at home and over Tailscale.
    pub fn doors(&self) -> [SocketAddr; 2] {
        [self.lan, self.away].map(|ip| (ip, self.port).into())
    }
}

/// A made-up PC. Tests never know the real one.
#[cfg(test)]
pub fn pretend() -> Pc {
    Pc {
        name: "My-PC".into(),
        mac: [2, 0, 0, 0, 0, 1],
        lan: Ipv4Addr::new(192, 168, 1, 10),
        away: Ipv4Addr::new(100, 101, 102, 103),
        port: 47820,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "name=My-PC\nmac=02:00:00:00:00:01\nlan=192.168.1.10\naway=100.101.102.103\nport=47820\n";

    #[test]
    fn there_and_back() {
        let pc = pretend();
        assert_eq!(pc.text(), TEXT);
        assert_eq!(Pc::from_text(TEXT), Some(pc.clone()));
        assert_eq!(pc.doors(), ["192.168.1.10:47820".parse().unwrap(), "100.101.102.103:47820".parse().unwrap()]);
        for name in ["Büro = 1", "a\u{4e2d}b", &"ü".repeat(63)] {
            let pc = Pc { name: name.into(), ..pc.clone() };
            assert_eq!(Pc::from_text(&pc.text()), Some(pc));
        }
    }

    #[test]
    fn the_field_that_is_wrong_is_named() {
        let good = ["My-PC", "02:00:00:00:00:01", "192.168.1.10", "100.101.102.103", "47820"];
        assert_eq!(Pc::checked(good), Ok(pretend()));
        assert_eq!(Pc::checked(["My-PC", "02:00:00:00:00:01", "8.8.8.8", "100.101.102.103", "0"]), Err("lan"));
    }

    #[test]
    fn nothing_but_the_exact_form() {
        for (from, to) in [
            // A wrong value in each line.
            ("My-PC", ""),
            ("My-PC", "My\u{7}PC"),
            ("02:00:00:00:00:01", "01:00:00:00:00:01"),
            ("192.168.1.10", "8.8.8.8"),
            ("100.101.102.103", "100.1.2.3"),
            ("47820", "0"),
            ("47820", "70000"),
            // Right values in another spelling.
            ("02:00", "02-00"),
            ("47820", "+47820"),
            ("47820", "047820"),
            // Lines that are missing, too many, in another order or not ended.
            ("name=My-PC\n", ""),
            ("lan=192.168.1.10\n", ""),
            ("lan=", "LAN="),
            ("port=47820\n", "port=47820"),
            ("port=47820\n", "port=47820\nmore=1\n"),
            ("port=47820\n", "port=47820\n\n"),
            ("name=My-PC\n", "\nname=My-PC\n"),
            ("name=My-PC\n", "name=My-PC\r\n"),
            ("name=My-PC\nmac=02:00:00:00:00:01\n", "mac=02:00:00:00:00:01\nname=My-PC\n"),
        ] {
            let text = TEXT.replacen(from, to, 1);
            assert_ne!(text, TEXT);
            assert_eq!(Pc::from_text(&text), None, "{text:?}");
        }
        assert_eq!(Pc::from_text(""), None);
    }
}
