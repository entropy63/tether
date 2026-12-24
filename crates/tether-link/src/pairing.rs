//! The QR code and the window of time in which it works.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::identity::Fingerprint;

/// How long a code works.
pub const CODE_LIFETIME: Duration = Duration::from_secs(120);
/// Wrong secrets before the code is thrown away.
pub const MAX_WRONG: u32 = 5;
const PREFIX: &str = "tether1:";

/// Everything in the QR code.
#[derive(Serialize, Deserialize, Clone)]
pub struct PairCode {
    #[serde(rename = "f")]
    pub pc: Fingerprint,
    #[serde(rename = "s")]
    pub secret: String,
    #[serde(rename = "p")]
    pub port: u16,
    #[serde(rename = "a")]
    pub addresses: Vec<Ipv4Addr>,
    #[serde(rename = "n")]
    pub pc_name: String,
}

impl std::fmt::Debug for PairCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairCode")
    }
}

impl PairCode {
    pub fn to_text(&self) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
    }

    /// `None` for any QR code that is not one of ours.
    pub fn parse(text: &str) -> Option<Self> {
        let data = text.trim().strip_prefix(PREFIX)?;
        if data.len() > 2048 {
            return None;
        }
        let code: PairCode = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(data).ok()?).ok()?;
        (code.addresses.len() <= 8).then_some(code)
    }
}

pub fn new_secret() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "no random numbers".to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Claim {
    Accepted,
    Wrong,
    Expired,
}

/// The one code the PC is showing now. Used up by the first right answer.
#[derive(Default)]
pub struct Window {
    open: Option<Open>,
}

struct Open {
    secret: String,
    until: Instant,
    wrong: u32,
}

impl Window {
    pub fn open(&mut self, secret: String, now: Instant) {
        self.open = Some(Open { secret, until: now + CODE_LIFETIME, wrong: 0 });
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Seconds left, or `None` when no code works.
    pub fn remaining(&self, now: Instant) -> Option<u64> {
        let open = self.open.as_ref()?;
        let left = open.until.checked_duration_since(now)?;
        (!left.is_zero()).then(|| left.as_secs().max(1))
    }

    pub fn claim(&mut self, secret: &str, now: Instant) -> Claim {
        if self.remaining(now).is_none() {
            self.open = None;
            return Claim::Expired;
        }
        let Some(open) = self.open.as_mut() else { return Claim::Expired };
        if same(open.secret.as_bytes(), secret.as_bytes()) {
            self.open = None;
            return Claim::Accepted;
        }
        open.wrong += 1;
        if open.wrong >= MAX_WRONG {
            self.open = None;
        }
        Claim::Wrong
    }
}

/// Compare without stopping at the first different byte.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_works_once() {
        let now = Instant::now();
        let mut w = Window::default();
        w.open("abc".into(), now);
        assert_eq!(w.claim("abc", now), Claim::Accepted);
        assert_eq!(w.claim("abc", now), Claim::Expired);
    }

    #[test]
    fn a_code_times_out() {
        let now = Instant::now();
        let mut w = Window::default();
        w.open("abc".into(), now);
        assert!(w.remaining(now + CODE_LIFETIME - Duration::from_secs(1)).is_some());
        assert_eq!(w.claim("abc", now + CODE_LIFETIME), Claim::Expired);
    }

    #[test]
    fn five_wrong_tries_burn_the_code() {
        let now = Instant::now();
        let mut w = Window::default();
        w.open("abc".into(), now);
        for _ in 0..MAX_WRONG {
            assert_eq!(w.claim("abd", now), Claim::Wrong);
        }
        assert_eq!(w.claim("abc", now), Claim::Expired);
    }

    #[test]
    fn nothing_works_before_a_code_is_shown_or_after_closing() {
        let now = Instant::now();
        let mut w = Window::default();
        assert_eq!(w.claim("", now), Claim::Expired);
        w.open("abc".into(), now);
        w.close();
        assert_eq!(w.claim("abc", now), Claim::Expired);
    }

    #[test]
    fn qr_text_round_trips_and_other_codes_are_ignored() {
        let code = PairCode {
            pc: Fingerprint::of(b"cert"),
            secret: new_secret().unwrap(),
            port: 47820,
            addresses: vec![Ipv4Addr::new(192, 168, 1, 10)],
            pc_name: "Ali-PC".into(),
        };
        let back = PairCode::parse(&code.to_text()).unwrap();
        assert_eq!((back.pc, back.secret, back.port), (code.pc, code.secret, code.port));
        assert!(PairCode::parse("https://example.com").is_none());
        assert!(PairCode::parse("tether1:%%%").is_none());
    }

    #[test]
    fn secrets_differ() {
        assert_ne!(new_secret().unwrap(), new_secret().unwrap());
        assert_eq!(new_secret().unwrap().len(), 22);
    }
}
