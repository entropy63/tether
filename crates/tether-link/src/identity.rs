//! Each side's own key and self-signed certificate, made once on the device.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::fmt;

/// SHA-256 of a certificate. This is what each side remembers about the other.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    pub fn of(cert_der: &[u8]) -> Self {
        let d = ring::digest::digest(&ring::digest::SHA256, cert_der);
        let mut out = [0; 32];
        out.copy_from_slice(d.as_ref());
        Self(out)
    }

    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != 64 || !s.is_ascii() {
            return None;
        }
        let mut out = [0; 32];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(out))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({}…)", &self.to_hex()[..8])
    }
}

impl Serialize for Fingerprint {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Fingerprint {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::from_hex(&s).ok_or_else(|| serde::de::Error::custom("not a fingerprint"))
    }
}

/// Certificate and private key. Store [`Identity::to_bytes`] only after encrypting
/// it with the platform (Windows DPAPI, Android Keystore).
#[derive(Clone)]
pub struct Identity {
    pub(crate) cert_der: Vec<u8>,
    pub(crate) key_der: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    cert: String,
    key: String,
}

impl Identity {
    pub fn generate() -> Result<Self, String> {
        let made = rcgen::generate_simple_self_signed(vec!["tether".to_string()])
            .map_err(|_| "could not make a key".to_string())?;
        Ok(Self { cert_der: made.cert.der().to_vec(), key_der: made.signing_key.serialize_der() })
    }

    pub fn fingerprint(&self) -> Fingerprint {
        Fingerprint::of(&self.cert_der)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let stored = Stored { cert: STANDARD.encode(&self.cert_der), key: STANDARD.encode(&self.key_der) };
        serde_json::to_vec(&stored).unwrap_or_default()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let s: Stored = serde_json::from_slice(bytes).ok()?;
        let id = Self { cert_der: STANDARD.decode(s.cert).ok()?, key_der: STANDARD.decode(s.key).ok()? };
        (!id.cert_der.is_empty() && !id.key_der.is_empty()).then_some(id)
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identity({:?})", self.fingerprint())
    }
}
