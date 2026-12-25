//! The PC's list of paired phones: a small JSON file. It holds certificate
//! fingerprints, which are not secrets, so only its integrity matters.

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::identity::Fingerprint;

pub const MAX_PHONES: usize = 8;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PairedPhone {
    pub fingerprint: Fingerprint,
    pub name: String,
    /// Seconds since 1970.
    pub paired_at: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct File_ {
    #[serde(default)]
    phones: Vec<PairedPhone>,
}

pub struct PhoneStore {
    path: PathBuf,
    phones: Vec<PairedPhone>,
}

impl PhoneStore {
    /// A missing or damaged file means no phone is paired: it fails closed.
    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let phones = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<File_>(&b).ok())
            .map(|f| f.phones)
            .unwrap_or_default();
        Self { path, phones }
    }

    pub fn phones(&self) -> &[PairedPhone] {
        &self.phones
    }

    pub fn is_paired(&self, fp: Fingerprint) -> bool {
        self.phones.iter().any(|p| p.fingerprint == fp)
    }

    /// Adds or renames. The oldest goes when the list is full.
    pub fn add(&mut self, phone: PairedPhone) -> std::io::Result<()> {
        let mut next = self.phones.clone();
        next.retain(|p| p.fingerprint != phone.fingerprint);
        next.push(phone);
        if next.len() > MAX_PHONES {
            next.remove(0);
        }
        self.save(next)
    }

    /// Returns whether it was there.
    pub fn remove(&mut self, fp: Fingerprint) -> std::io::Result<bool> {
        let mut next = self.phones.clone();
        next.retain(|p| p.fingerprint != fp);
        if next.len() == self.phones.len() {
            return Ok(false);
        }
        // Forget it now even if the disk refuses, so it cannot be used meanwhile.
        self.phones = next.clone();
        self.save(next)?;
        Ok(true)
    }

    fn save(&mut self, phones: Vec<PairedPhone>) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        let json = serde_json::to_vec_pretty(&File_ { phones: phones.clone() }).map_err(std::io::Error::other)?;
        {
            let mut f = File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &self.path)?;
        self.phones = phones;
        Ok(())
    }
}

/// A name from the phone is shown on the PC, so keep it short and printable.
pub fn clean_name(raw: &str) -> String {
    clean_text(raw, 40, "Phone")
}

/// Text from the other side made fit to show: one line, nothing that reorders it,
/// at most `max` characters.
pub(crate) fn clean_text(raw: &str, max: usize, if_empty: &str) -> String {
    let name: String = raw
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(max)
        .collect();
    let name = name.trim();
    if name.is_empty() {
        if_empty.to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(n: u8) -> PairedPhone {
        PairedPhone { fingerprint: Fingerprint([n; 32]), name: format!("p{n}"), paired_at: n.into() }
    }

    #[test]
    fn add_remove_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        let mut s = PhoneStore::load(&path);
        s.add(phone(1)).unwrap();
        s.add(phone(2)).unwrap();
        assert!(PhoneStore::load(&path).is_paired(Fingerprint([1; 32])));
        assert!(s.remove(Fingerprint([1; 32])).unwrap());
        assert!(!s.remove(Fingerprint([1; 32])).unwrap());
        assert!(!PhoneStore::load(&path).is_paired(Fingerprint([1; 32])));
    }

    #[test]
    fn a_damaged_file_means_nobody_is_paired() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        fs::write(&path, "nonsense").unwrap();
        assert!(PhoneStore::load(&path).phones().is_empty());
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Ali\u{202e}\n S23 "), "Ali S23");
        assert_eq!(clean_name(""), "Phone");
        assert_eq!(clean_name(&"x".repeat(100)).len(), 40);
    }
}
