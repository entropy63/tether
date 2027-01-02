//! The messages, their limits, and the checks on everything that arrives.
//! Described for the phone side in docs/sync-protocol.md.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use tether_clip::{Change, ChangeBody, Content, Stamp};

pub const VERSION: u32 = 1;
/// How changes are merged. 1: by their times, and the PC decides; what a [`Request`]
/// without a number means.
pub const BY_TIME: u32 = 1;
/// By the stamps in the marks, alike on both sides.
pub const BY_STAMP: u32 = 2;
/// Starts the epoch of a PC that goes by stamps with this partner. As the epoch is another
/// one then, a change of the rules (either side updated, or gone back to an older Tether)
/// makes both compare everything once.
pub const STAMPED: &str = "2-";
/// How much bigger than announced a file may arrive: it may have grown since it was
/// copied, but a few bytes announced must not turn into a full disk.
pub const GROWTH: u64 = 16 * 1024 * 1024;

/// Raw bytes in one piece of content. As base64 with its envelope it fits a frame.
pub const CHUNK: usize = 45_000;
/// Longer texts stay on their own device.
pub const MAX_TEXT: u64 = 4 * MB;
/// Pictures up to this size go across by themselves.
pub const AUTO_IMAGE: u64 = 10 * MB;
/// Bigger ones than this never go; in between they wait for Transfer.
pub const MAX_IMAGE: u64 = 64 * MB;
pub const MAX_THUMB: u64 = 64 * 1024;
/// One file of a copy.
pub const MAX_FILE: u64 = 8 * 1024 * MB;
/// Files of one copy that are offered for Transfer.
pub const MAX_FILES: usize = 100;
pub const MAX_NAME: usize = 120;
pub const MAX_TITLE: usize = 500;
/// The longest the PC holds a `wait` back.
pub const MAX_WAIT_SECS: u32 = 55;
/// A page of changes is closed before its messages get bigger than this.
pub const PAGE_BYTES: usize = 48_000;
/// Changes in one push or page.
pub const PAGE_ITEMS: usize = 100;
const MB: u64 = 1024 * 1024;

/// A piece of an item's content.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    /// UTF-8 of the plain text.
    Text,
    /// The PNG.
    Image,
    /// The small preview PNG.
    Thumb,
    /// The n-th file of a copy, counted from 0.
    File(u32),
}

impl Part {
    pub fn limit(self) -> u64 {
        match self {
            Part::Text => MAX_TEXT,
            Part::Image => MAX_IMAGE,
            Part::Thumb => MAX_THUMB,
            Part::File(_) => MAX_FILE,
        }
    }
}

/// What the phone asks.
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Ask {
    Hello,
    /// Changes made on the phone.
    Push {
        changes: Vec<Change>,
    },
    /// Changes on the PC after `cursor`.
    Pull {
        epoch: String,
        cursor: u64,
    },
    /// A piece of content from the PC.
    Get {
        id: String,
        part: Part,
        offset: u64,
    },
    /// A piece of content for the PC. `tag` changes when the source changed, so a
    /// half-sent older version is not continued.
    Put {
        id: String,
        part: Part,
        offset: u64,
        total: u64,
        #[serde(default)]
        tag: u64,
        data: String,
    },
    /// Answer when there is something new, or after `secs`.
    Wait {
        epoch: String,
        cursor: u64,
        secs: u32,
        /// This phone fetches files the person at the PC sends ([`Reply::News::offered`]).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        takes_files: bool,
    },
    /// The person on the phone stopped a transfer the PC asked for.
    Cancel {
        id: String,
    },
}

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub v: u32,
    /// The newest rules the sender knows: [`BY_TIME`] or [`BY_STAMP`].
    #[serde(default = "by_time", skip_serializing_if = "is_by_time")]
    pub rules: u32,
    /// The sender's clock, so that times can be put on the receiver's.
    pub now: u64,
    #[serde(flatten)]
    pub ask: Ask,
}

fn by_time() -> u32 {
    BY_TIME
}

fn is_by_time(rules: &u32) -> bool {
    *rules == BY_TIME
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// "Sync with phone" is off, or the history cannot be opened.
    Off,
    /// The item or content is not there (any more).
    Gone,
    /// The message or content breaks a rule.
    Bad,
    /// The disk is full or refuses.
    Full,
    /// The person stopped this transfer, or it was never asked for.
    Cancelled,
    /// The two apps are too different.
    Version,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub id: String,
    pub parts: Vec<Part>,
}

/// What the PC answers.
#[derive(Serialize, Deserialize)]
#[serde(tag = "re", rename_all = "snake_case")]
pub enum Reply {
    Hello {
        epoch: String,
        /// The rules this phone and the PC go by from here on, as in [`Request::rules`].
        #[serde(default = "by_time", skip_serializing_if = "is_by_time")]
        rules: u32,
    },
    /// `done` are taken. For `need`, send the parts and push those changes again.
    /// `renamed` pairs are (phone's id, PC's id) for content the PC already knew:
    /// the phone takes the PC's id.
    Pushed {
        done: Vec<String>,
        need: Vec<Need>,
        #[serde(default)]
        renamed: Vec<(String, String)>,
    },
    Page {
        epoch: String,
        changes: Vec<Change>,
        /// Ask from here next.
        cursor: u64,
        more: bool,
    },
    Data {
        total: u64,
        tag: u64,
        data: String,
    },
    /// How much of the part the PC holds now: send from here.
    Have {
        offset: u64,
    },
    News {
        changes: bool,
        /// Items whose content the person at the PC wants (Transfer).
        wanted: Vec<String>,
        /// Items the person at the PC pressed "Send" for: fetch their files now.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        offered: Vec<String>,
    },
    No {
        why: Why,
    },
}

#[derive(Serialize, Deserialize)]
pub struct Answer {
    pub now: u64,
    #[serde(flatten)]
    pub reply: Reply,
}

pub fn encode(data: &[u8]) -> String {
    STANDARD.encode(data)
}

pub fn decode(data: &str) -> Option<Vec<u8>> {
    // Longer than a whole piece: not looked at.
    if data.len() > CHUNK.div_ceil(3) * 4 + 4 {
        return None;
    }
    STANDARD.decode(data).ok()
}

pub fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// What an item can be called between two devices that go by stamps: see [`Change::id`].
pub fn is_name(name: &str) -> bool {
    is_id(name) || is_hash(name)
}

/// Width and height from a PNG's header.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let word = |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
    Some((word(16), word(20)))
}

/// A picture small enough in pixels to be decoded without trouble.
fn sane_png(png: &[u8], side: u32) -> Option<(u32, u32)> {
    let (w, h) = png_size(png)?;
    let fits = w >= 1 && h >= 1 && w <= side && h <= side && u64::from(w) * u64::from(h) <= 64_000_000;
    fits.then_some((w, h))
}

pub fn is_thumb(png: &[u8]) -> bool {
    png.len() as u64 <= MAX_THUMB && sane_png(png, 256).is_some()
}

pub fn picture(png: Vec<u8>, thumb: Vec<u8>) -> Option<Content> {
    let (width, height) = sane_png(&png, 16_384)?;
    let thumb = if is_thumb(&thumb) { thumb } else { Vec::new() };
    Some(Content::Image { png, width, height, thumb })
}

pub fn text(bytes: Vec<u8>) -> Option<Content> {
    let text = String::from_utf8(bytes).ok()?;
    (!text.is_empty() && text.len() as u64 <= MAX_TEXT).then_some(Content::Text { text, html: None, rtf: None })
}

/// The same as [`check`], for a change that comes with stamps.
pub fn check_stamped(change: &mut Change) -> bool {
    let named = match &change.body {
        Some(ChangeBody::Text { hash, .. } | ChangeBody::Image { hash, .. }) => change.id == *hash,
        _ => is_id(&change.id),
    };
    let sane = |s: Option<Stamp>| s.is_some_and(|s| s.count <= Stamp::MAX_COUNT);
    let stamped = [change.history, change.saved].into_iter().flatten().all(|m| sane(m.stamp));
    for place in [&mut change.from, &mut change.home].into_iter().flatten() {
        cut(&mut place.name, MAX_NAME);
    }
    named && stamped && change.hash.as_ref().is_none_or(|h| is_hash(h)) && fits(change)
}

/// Bring an arriving change within the rules; `false` means it is not taken at all.
pub fn check(change: &mut Change) -> bool {
    is_id(&change.id) && fits(change)
}

fn fits(change: &mut Change) -> bool {
    if let Some(t) = &mut change.title {
        cut(t, MAX_TITLE);
    }
    let gone = change.is_deletion();
    match &mut change.body {
        // A deletion, or marks that leave the item nowhere.
        None => gone,
        Some(ChangeBody::Text { hash, len, text }) => {
            is_hash(hash) && *len <= MAX_TEXT && text.as_ref().is_none_or(|t| t.len() as u64 == *len && !t.is_empty())
        }
        Some(ChangeBody::Image { hash, len, thumb, .. }) => {
            is_hash(hash) && *len <= MAX_IMAGE && u64::from(*thumb) <= MAX_THUMB
        }
        Some(ChangeBody::Files { files }) => {
            files.truncate(MAX_FILES);
            for f in files.iter_mut() {
                cut(&mut f.name, MAX_NAME);
                if f.size > MAX_FILE {
                    f.size = MAX_FILE;
                }
            }
            !files.is_empty()
        }
    }
}

/// At most `max` bytes, cut between characters; a file name keeps its ending.
pub fn cut(s: &mut String, max: usize) {
    if s.len() <= max {
        return;
    }
    let ending = match s.rfind('.') {
        Some(dot) if s.len() - dot <= 16 && dot > 0 => s[dot..].to_owned(),
        _ => String::new(),
    };
    let mut end = max - ending.len();
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
    s.push_str(&ending);
}

/// Put a time from the other clock on ours. 0 (never) stays 0, and nothing lands in
/// the future.
pub fn shift(at: u64, theirs: u64, ours: u64) -> u64 {
    if at == 0 {
        return 0;
    }
    let moved = if ours >= theirs { at.saturating_add(ours - theirs) } else { at.saturating_sub(theirs - ours) };
    moved.clamp(1, ours.max(1))
}

pub fn shift_change(change: &mut Change, theirs: u64, ours: u64) {
    change.created = shift(change.created, theirs, ours);
    for mark in [&mut change.history, &mut change.saved].into_iter().flatten() {
        mark.at = shift(mark.at, theirs, ours);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_move_to_the_receivers_clock() {
        // The sender is an hour ahead.
        assert_eq!(shift(3_600_500, 3_601_000, 1_000), 500);
        assert_eq!(shift(500, 1_000, 10_000), 9_500);
        assert_eq!(shift(0, 5, 10), 0);
        assert_eq!(shift(99_999, 100, 200), 200, "never in the future");
        assert_eq!(shift(5, 1_000, 200), 1, "never at or before the start");
    }

    #[test]
    fn long_names_keep_their_ending() {
        let mut name = format!("{}.jpeg", "é".repeat(100));
        cut(&mut name, MAX_NAME);
        assert!(name.len() <= MAX_NAME && name.ends_with(".jpeg"));
    }

    #[test]
    fn a_full_piece_fits_one_frame() {
        let ask = Ask::Put {
            id: "f".repeat(32),
            part: Part::File(99),
            offset: u64::MAX,
            total: u64::MAX,
            tag: u64::MAX,
            data: encode(&vec![255; CHUNK]),
        };
        let json = serde_json::to_vec(&Request { v: 1, rules: BY_STAMP, now: u64::MAX, ask }).unwrap();
        assert!(json.len() < tether_link::frame::MAX_FRAME - 1024, "{}", json.len());
        assert_eq!(decode(&encode(&vec![7; CHUNK])).unwrap().len(), CHUNK);
        assert!(decode(&encode(&vec![7; CHUNK + 100])).is_none());
    }
}
