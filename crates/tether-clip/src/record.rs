//! The log: what a record holds, how it is framed, and how a damaged file is read.
//!
//! ```text
//! header:  "TCLP" | version | 3 zero bytes | sealed nothing (proves the key)
//! record:  marker | length | !length | sealed JSON
//! ```
//!
//! Every record holds the whole state of one item, so the newest one wins and no record
//! depends on another. The marker and the doubled length let reading carry on after a
//! damaged stretch, and tell a half-written last record from damage.

use crate::crypto::{Cipher, OVERHEAD};
use crate::{Kind, Place, Stamp};
use serde::{Deserialize, Serialize};
use std::io;

const FILE_MAGIC: [u8; 4] = *b"TCLP";
pub(crate) const VERSION: u8 = 1;
const PREFIX_LEN: usize = 8;
pub(crate) const HEADER_LEN: usize = PREFIX_LEN + OVERHEAD;

const MARKER: [u8; 4] = [0xF1, b'T', b'R', 0x1E];
const FRAME_LEN: usize = 12;

const HEADER_AAD: &[u8] = b"tether-clip header ";
const RECORD_AAD: &[u8] = b"tether-clip record";

/// A blob file and its length on disk.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub(crate) struct BlobRef {
    pub name: String,
    pub len: u64,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Body {
    /// `head` is the whole text when there is no blob, else its start (for list and search).
    Text {
        head: String,
        blob: Option<BlobRef>,
    },
    Image {
        width: u32,
        height: u32,
        png: BlobRef,
        thumb: Option<BlobRef>,
    },
    Files {
        paths: Vec<String>,
        bytes: u64,
    },
    /// The content is on the other device: files (names and sizes) or a big picture.
    Away {
        names: Vec<(String, u64)>,
        bytes: u64,
        width: u32,
        height: u32,
        thumb: Option<BlobRef>,
        /// The key of the device that has the content, on the PC. `None` in older records
        /// and on phones.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        home: Option<String>,
    },
}

/// The whole state of one item.
#[derive(Serialize, Deserialize)]
pub(crate) struct Entry {
    pub id: String,
    pub kind: Kind,
    pub private: bool,
    /// In the History tab.
    pub history: bool,
    /// In the Saved tab: when it was pinned, and a counter that orders equal times.
    pub saved: Option<(u64, u64)>,
    pub title: Option<String>,
    pub created_ms: u64,
    pub copied_ms: u64,
    /// Orders items copied in the same millisecond.
    pub seq: u64,
    /// Of the content, to know a repeat. Only ever stored encrypted.
    pub hash: String,
    pub body: Body,
    /// When `history` last changed (0 in records from 0.2.0: `copied_ms`).
    #[serde(default)]
    pub history_ms: u64,
    /// When `saved` or the title last changed.
    #[serde(default)]
    pub saved_ms: u64,
    #[serde(flatten)]
    pub sync: SyncMeta,
    /// The latest copy was made on the phone.
    #[serde(default)]
    pub from_phone: bool,
    /// The text read from a picture, on this device only. None: not read yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    #[serde(flatten)]
    pub stamps: Stamps,
    /// Where the latest copy was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Place>,
    /// For a body that is away: the device that has it, however many others passed it on.
    /// (`home` in [`Body::Away`] is the partner to ask for it.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lies: Option<Place>,
}

/// The stamps of the two marks. An older Tether drops all of it from what it writes; what
/// it leaves is the same as a record from before there were stamps.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Stamps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_stamp: Option<Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_stamp: Option<Stamp>,
    /// Marks changed here that have no stamp for it yet: the one stored is of the act
    /// before. Only on a phone, which makes stamps by the PC's clock.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pending: u8,
    /// Marks that stand differently here than the stamp says (cleaned, or copied again
    /// while sync was off). Never told to anyone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub own: u8,
}

impl Stamps {
    pub fn slot(&mut self, bit: u8) -> &mut Option<Stamp> {
        if bit == DIRTY_HISTORY {
            &mut self.history_stamp
        } else {
            &mut self.saved_stamp
        }
    }

    pub fn get(&self, bit: u8) -> Option<Stamp> {
        if bit == DIRTY_HISTORY {
            self.history_stamp
        } else {
            self.saved_stamp
        }
    }

    /// The mark stands as an arriving one said, with the stamp that came with it.
    pub fn take(&mut self, bit: u8, stamp: Option<Stamp>) {
        *self.slot(bit) = stamp;
        self.pending &= !bit;
        self.own &= !bit;
    }

    pub fn forget(&mut self, bit: u8) {
        self.take(bit, None);
    }
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// What sync keeps about a record, for items and deletions alike.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct SyncMeta {
    /// Goes up with every change made to the item, so the other side can ask for
    /// what is new (0 in records from 0.2.0).
    #[serde(default)]
    pub rev: u64,
    /// Changed here and not yet taken by the other side: [`DIRTY_HISTORY`], [`DIRTY_SAVED`].
    #[serde(default)]
    pub dirty: u8,
    /// Never leaves this device: copied while sync was off, or removed by cleaning.
    #[serde(default)]
    pub local: bool,
}

pub(crate) const DIRTY_HISTORY: u8 = 1;
pub(crate) const DIRTY_SAVED: u8 = 2;

#[derive(Serialize, Deserialize)]
pub(crate) enum Record {
    Put(Box<Entry>),
    /// A tombstone: the item is gone, and nothing of its content is kept.
    Dead {
        id: String,
        ms: u64,
        #[serde(default)]
        history_ms: u64,
        #[serde(default)]
        saved_ms: u64,
        #[serde(flatten)]
        sync: SyncMeta,
        /// Of the deleted content, so that sync can tell an older copy of the same
        /// thing on the other device from a new one. Only ever stored encrypted.
        #[serde(default)]
        hash: String,
        #[serde(flatten)]
        stamps: Stamps,
        /// Where it was copied, for when it is saved again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Place>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        from_phone: bool,
    },
}

/// A new log: just the header.
pub(crate) fn header(cipher: &Cipher) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(HEADER_LEN);
    out.extend_from_slice(&FILE_MAGIC);
    out.extend_from_slice(&[VERSION, 0, 0, 0]);
    let check = cipher.seal(&header_aad(&out), &[])?;
    out.extend_from_slice(&check);
    Ok(out)
}

fn header_aad(prefix: &[u8]) -> Vec<u8> {
    [HEADER_AAD, prefix].concat()
}

/// The log's format version, if the header is intact and was written with this key.
pub(crate) fn header_version(cipher: &Cipher, data: &[u8]) -> Option<u8> {
    let head = data.get(..HEADER_LEN)?;
    let (prefix, check) = head.split_at(PREFIX_LEN);
    cipher.open(&header_aad(prefix), check.to_vec()).ok()?;
    (prefix[..4] == FILE_MAGIC).then_some(prefix[4])
}

/// One framed record, ready to append.
pub(crate) fn frame(cipher: &Cipher, record: &Record) -> io::Result<Vec<u8>> {
    let json = serde_json::to_vec(record).map_err(io::Error::other)?;
    let sealed = cipher.seal(RECORD_AAD, &json)?;
    let len = u32::try_from(sealed.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut out = Vec::with_capacity(FRAME_LEN + sealed.len());
    out.extend_from_slice(&MARKER);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(!len).to_le_bytes());
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// The length of the sealed part, if `data` starts with an intact frame.
fn frame_body_len(data: &[u8]) -> Option<usize> {
    let head = data.get(..FRAME_LEN)?;
    let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    (head[..4] == MARKER && word(4) == !word(8)).then_some(word(4) as usize)
}

/// Is `data` exactly one frame? (Does not open it.)
pub(crate) fn is_whole_frame(data: &[u8]) -> bool {
    frame_body_len(data).is_some_and(|body| data.len().checked_sub(FRAME_LEN) == Some(body))
}

/// The record at the start of `data` and how many bytes it takes.
pub(crate) fn read_frame(cipher: &Cipher, data: &[u8]) -> Option<(usize, Record)> {
    let end = FRAME_LEN.checked_add(frame_body_len(data)?)?;
    let sealed = data.get(FRAME_LEN..end)?.to_vec();
    let json = cipher.open(RECORD_AAD, sealed).ok()?;
    Some((end, serde_json::from_slice(&json).ok()?))
}

/// Is `tail`, the unreadable end of a log, what an interrupted append leaves?
fn is_half_written(tail: &[u8]) -> bool {
    // The file grew but the data never arrived.
    if tail.iter().all(|&b| b == 0) {
        return true;
    }
    if tail.len() < FRAME_LEN {
        let n = tail.len().min(MARKER.len());
        return tail[..n] == MARKER[..n];
    }
    match frame_body_len(tail) {
        Some(body) if body > tail.len() - FRAME_LEN => true,
        Some(body) => body == tail.len() - FRAME_LEN && tail.ends_with(&[0; 16]),
        None => false,
    }
}

pub(crate) struct Scan {
    /// Records read.
    pub read: usize,
    /// Unreadable stretches, not counting a half-written last record.
    pub damaged: usize,
    /// Where the next record goes if the file is kept as it is.
    pub end: usize,
}

/// Read every record that can still be read, in order, giving each its place and length.
pub(crate) fn scan(cipher: &Cipher, data: &[u8], mut each: impl FnMut(usize, usize, Record)) -> Scan {
    let mut scan = Scan { read: 0, damaged: 0, end: data.len().min(HEADER_LEN) };
    let mut pos = scan.end;
    while pos < data.len() {
        if let Some((len, record)) = read_frame(cipher, &data[pos..]) {
            each(pos, len, record);
            scan.read += 1;
            pos += len;
            scan.end = pos;
            continue;
        }
        match (pos + 1..data.len()).find(|&p| frame_body_len(&data[p..]).is_some()) {
            Some(next) => {
                scan.damaged += 1;
                pos = next;
                scan.end = pos;
            }
            None => {
                if !is_half_written(&data[pos..]) {
                    scan.damaged += 1;
                }
                break;
            }
        }
    }
    scan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dead(n: u64) -> Record {
        Record::Dead {
            id: format!("{n:032}"),
            ms: n,
            history_ms: 0,
            saved_ms: 0,
            sync: SyncMeta::default(),
            hash: String::new(),
            stamps: Stamps::default(),
            from: None,
            from_phone: false,
        }
    }

    fn log_of(c: &Cipher, n: u64) -> (Vec<u8>, Vec<usize>) {
        let mut data = header(c).unwrap();
        let mut starts = Vec::new();
        for i in 0..n {
            starts.push(data.len());
            data.extend(frame(c, &dead(i)).unwrap());
        }
        (data, starts)
    }

    fn read(c: &Cipher, data: &[u8]) -> (Vec<u64>, Scan) {
        let mut got = Vec::new();
        let s = scan(c, data, |_, _, r| {
            if let Record::Dead { ms, .. } = r {
                got.push(ms);
            }
        });
        (got, s)
    }

    #[test]
    fn header_proves_the_key() {
        let c = Cipher::new(&[1; 32]);
        let h = header(&c).unwrap();
        assert_eq!(h.len(), HEADER_LEN);
        assert_eq!(header_version(&c, &h), Some(VERSION));
        assert_eq!(header_version(&Cipher::new(&[2; 32]), &h), None);
        assert_eq!(header_version(&c, &h[..HEADER_LEN - 1]), None);
        for i in 0..h.len() {
            let mut bent = h.clone();
            bent[i] ^= 4;
            assert_eq!(header_version(&c, &bent), None, "byte {i}");
        }
    }

    #[test]
    fn every_cut_of_the_last_record_is_half_written_not_damaged() {
        let c = Cipher::new(&[1; 32]);
        let (data, starts) = log_of(&c, 3);
        for cut in starts[2]..data.len() {
            let (got, s) = read(&c, &data[..cut]);
            assert_eq!((got, s.damaged, s.end), (vec![0, 1], 0, starts[2]), "cut at {cut}");
        }
    }

    #[test]
    fn zeros_after_the_last_record_are_half_written_too() {
        let c = Cipher::new(&[1; 32]);
        let (data, starts) = log_of(&c, 2);
        let mut padded = data.clone();
        padded.extend([0; 500]);
        let (got, s) = read(&c, &padded);
        assert_eq!((got, s.damaged, s.end), (vec![0, 1], 0, data.len()));
        // The frame arrived but the end of its body did not.
        let mut hollow = data.clone();
        for b in &mut hollow[starts[1] + FRAME_LEN + 5..] {
            *b = 0;
        }
        let (got, s) = read(&c, &hollow);
        assert_eq!((got, s.damaged, s.end), (vec![0], 0, starts[1]));
    }

    #[test]
    fn a_flipped_byte_anywhere_loses_at_most_its_own_record() {
        let c = Cipher::new(&[1; 32]);
        let (data, starts) = log_of(&c, 4);
        for i in HEADER_LEN..data.len() {
            let mut bent = data.clone();
            bent[i] ^= 0x10;
            let hit = starts.iter().rposition(|&s| s <= i).unwrap() as u64;
            let (got, s) = read(&c, &bent);
            let expected: Vec<u64> = (0..4).filter(|&n| n != hit).collect();
            assert_eq!((got, s.damaged), (expected, 1), "byte {i}");
        }
    }

    #[test]
    fn neighbouring_damage_and_garbage_are_counted_and_skipped() {
        let c = Cipher::new(&[1; 32]);
        let (mut data, starts) = log_of(&c, 4);
        data[starts[1] + 20] ^= 1;
        data[starts[2] + 20] ^= 1;
        let (got, s) = read(&c, &data);
        assert_eq!((got, s.damaged), (vec![0, 3], 2));
        data.extend_from_slice(b"some rubbish at the end of the file");
        assert_eq!(read(&c, &data).1.damaged, 3);
    }

    #[test]
    fn a_record_from_before_homes_reads_and_writes_as_it_was() {
        let old = r#"{"Away":{"names":[["a.pdf",3]],"bytes":3,"width":0,"height":0,"thumb":null}}"#;
        let body: Body = serde_json::from_str(old).unwrap();
        assert!(matches!(&body, Body::Away { home: None, .. }));
        assert_eq!(serde_json::to_string(&body).unwrap(), old);
    }
}
