//! Encryption and randomness. Every sealed piece is `nonce | ciphertext | tag`.

use chacha20poly1305::aead::AeadInPlace;
use chacha20poly1305::{KeyInit, Tag, XChaCha20Poly1305, XNonce};
use std::io;

const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
/// Bytes that sealing adds.
pub(crate) const OVERHEAD: usize = NONCE_LEN + TAG_LEN;

pub(crate) const KEY_LEN: usize = 32;

/// The data key, ready for use. It is wiped from memory when dropped.
pub(crate) struct Cipher(XChaCha20Poly1305);

impl Cipher {
    pub fn new(key: &[u8; KEY_LEN]) -> Self {
        Cipher(XChaCha20Poly1305::new(key.into()))
    }

    /// Encrypt `plain` under a fresh random nonce. `aad` says what the piece belongs to;
    /// opening it needs exactly the same.
    pub fn seal(&self, aad: &[u8], plain: &[u8]) -> io::Result<Vec<u8>> {
        let nonce: [u8; NONCE_LEN] = random()?;
        let mut out = Vec::with_capacity(plain.len() + OVERHEAD);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(plain);
        let tag = self
            .0
            .encrypt_in_place_detached(XNonce::from_slice(&nonce), aad, &mut out[NONCE_LEN..])
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        out.extend_from_slice(&tag);
        Ok(out)
    }

    /// The plain bytes, or `InvalidData` when the piece is damaged or not ours.
    pub fn open(&self, aad: &[u8], mut sealed: Vec<u8>) -> io::Result<Vec<u8>> {
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        if sealed.len() < OVERHEAD {
            return Err(bad());
        }
        let tag_at = sealed.len() - TAG_LEN;
        let tag = *Tag::from_slice(&sealed[tag_at..]);
        sealed.truncate(tag_at);
        let (nonce, body) = sealed.split_at_mut(NONCE_LEN);
        self.0.decrypt_in_place_detached(XNonce::from_slice(nonce), aad, body, &tag).map_err(|_| bad())?;
        sealed.drain(..NONCE_LEN);
        Ok(sealed)
    }
}

/// Seals the data key under another key that the platform keeps safe. The phone uses
/// this: Android's Keystore unwraps `key`, which never touches the disk in the clear.
pub struct KeyProtector {
    cipher: Cipher,
}

impl KeyProtector {
    pub fn new(key: &[u8; KEY_LEN]) -> Self {
        Self { cipher: Cipher::new(key) }
    }
}

impl crate::Protector for KeyProtector {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        self.cipher.seal(b"tether key", plain).map_err(|e| e.to_string())
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        self.cipher.open(b"tether key", sealed.to_vec()).map_err(|e| e.to_string())
    }
}

pub(crate) fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("no source of randomness"))?;
    Ok(bytes)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes.iter().flat_map(|b| [DIGITS[usize::from(b >> 4)], DIGITS[usize::from(b & 15)]]).map(char::from).collect()
}

/// 32 hex digits: item ids and blob file names.
pub(crate) fn random_id() -> io::Result<String> {
    Ok(hex(&random::<16>()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_with_a_fresh_nonce_and_opens_only_with_the_same_binding() {
        let c = Cipher::new(&[7; KEY_LEN]);
        let a = c.seal(b"one", b"hello").unwrap();
        let b = c.seal(b"one", b"hello").unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 5 + OVERHEAD);
        assert_eq!(c.open(b"one", a.clone()).unwrap(), b"hello");
        assert!(c.open(b"two", a.clone()).is_err());
        assert!(Cipher::new(&[8; KEY_LEN]).open(b"one", a.clone()).is_err());
        for i in 0..a.len() {
            let mut bent = a.clone();
            bent[i] ^= 1;
            assert!(c.open(b"one", bent).is_err(), "byte {i}");
        }
        assert!(c.open(b"one", a[..OVERHEAD - 1].to_vec()).is_err());
    }

    #[test]
    fn ids_are_32_hex_digits_and_differ() {
        let a = random_id().unwrap();
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(a, random_id().unwrap());
        assert_eq!(hex(&[0x00, 0xff, 0x1a]), "00ff1a");
    }
}
