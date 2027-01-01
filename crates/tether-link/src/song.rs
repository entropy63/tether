//! The song that plays, with its picture, in both directions: the PC's for the phone's
//! Home, the phone's for the small window at the PC's clock. See `docs/song.md`.
//!
//! What somebody listens to is private. Nothing here prints it, and nothing writes it to
//! a disk.

use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};

/// Longest title and longest artist, in characters.
pub const MAX_SONG_TEXT: usize = 200;
/// Longest name of the app that plays it.
pub const MAX_SONG_APP: usize = 64;
/// Largest picture, in bytes.
pub const MAX_PICTURE: usize = 100_000;
/// Longest side of a picture. The side that sends it makes it so.
pub const PICTURE_SIDE: u32 = 640;
/// How much of a picture goes in one message: in base64 it must fit in
/// [`crate::frame::MAX_FRAME`] with what is around it.
pub const PICTURE_PART: usize = 45_000;
/// Longest a phone may ask the PC to hold a [`crate::types::Request::SongWait`], in
/// seconds: short, so that the PC soon stops looking once Home is closed.
pub const MAX_SONG_WAIT_SECS: u32 = 30;
/// A week: a stream may call itself endless, and a bar over more than this says nothing.
const MAX_MS: u64 = 7 * 24 * 3600 * 1000;

/// A song, or whatever else an app plays and gives a name to.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Song {
    pub title: String,
    pub artist: String,
    /// The app that plays it, for a person to read. May be empty.
    pub app: String,
    pub playing: bool,
    /// Where it is at the moment this is sent. The other side counts on from there by its
    /// own clock while [`Song::playing`], so nothing is sent just because time passes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_ms: Option<u64>,
    /// `None` for a radio station and whatever else has no end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_ms: Option<u64>,
    /// How fast it plays, in percent. 0, as from a side that does not say: 100.
    pub speed: u16,
    /// There is one after it, and one before it.
    pub next: bool,
    pub previous: bool,
    /// The [`Picture::id`] of its picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// What the PC plays now.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct SongNow {
    /// Says whether it is the same one; never 0.
    pub rev: u64,
    pub song: Option<Song>,
}

/// One line that is fit to show, with nothing in it that turns the text around. Unlike
/// names, it keeps the marks that Persian and Indic words are joined and parted with.
fn line(raw: &str, max: usize) -> String {
    let text: String = raw
        .trim_start()
        .chars()
        .map(|c| if c.is_whitespace() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c })
        .filter(|c| {
            !c.is_control()
                && !matches!(*c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}')
                && !matches!(*c, '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{061c}')
        })
        // Far more than is kept, so that a text of a megabyte is not carried around.
        .take(max * 4)
        .collect();
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(max).collect::<String>().trim_end().to_string()
}

impl Song {
    /// Make what another program, or the other side, says fit to show. `None` when there
    /// is nothing to call it by.
    pub fn clean(mut self) -> Option<Self> {
        self.title = line(&self.title, MAX_SONG_TEXT);
        self.artist = line(&self.artist, MAX_SONG_TEXT);
        self.app = line(&self.app, MAX_SONG_APP);
        if self.title.is_empty() {
            self.title = std::mem::take(&mut self.artist);
        }
        if self.title.is_empty() {
            return None;
        }
        self.length_ms = self.length_ms.filter(|l| (1..=MAX_MS).contains(l));
        self.position_ms = self.position_ms.map(|p| p.min(self.length_ms.unwrap_or(MAX_MS)));
        if !(10..=1000).contains(&self.speed) {
            self.speed = 100;
        }
        self.picture = self.picture.filter(|id| is_picture_id(id));
        Some(self)
    }

    /// How far it has come `ms` after it was read.
    pub fn after(&self, ms: u64) -> Option<u64> {
        let on = if self.playing { ms.saturating_mul(u64::from(self.speed)) / 100 } else { 0 };
        self.position_ms.map(|p| p.saturating_add(on).min(self.length_ms.unwrap_or(MAX_MS)))
    }
}

/// The picture of a song: a JPEG of at most [`MAX_PICTURE`] bytes, known by what is in it.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    id: String,
    jpeg: Arc<[u8]>,
}

impl Picture {
    /// `None` for what is no JPEG and for one that is too large.
    pub fn new(jpeg: &[u8]) -> Option<Self> {
        (jpeg.starts_with(&[0xff, 0xd8, 0xff]) && jpeg.len() <= MAX_PICTURE)
            .then(|| Self { id: picture_id(jpeg), jpeg: jpeg.into() })
    }

    /// 16 hex digits.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn jpeg(&self) -> &[u8] {
        &self.jpeg
    }

    /// The part that begins at `from`; `None` when that is not inside it.
    pub fn part(&self, from: u32) -> Option<PicturePart> {
        let rest = self.jpeg.get(from as usize..).filter(|r| !r.is_empty())?;
        let part = &rest[..rest.len().min(PICTURE_PART)];
        Some(PicturePart {
            id: self.id.clone(),
            size: self.jpeg.len() as u32,
            from,
            data: base64::engine::general_purpose::STANDARD.encode(part),
        })
    }
}

fn picture_id(jpeg: &[u8]) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA256, jpeg);
    hash.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether this looks like the id of a picture: 16 small hex digits.
pub fn is_picture_id(id: &str) -> bool {
    crate::types::is_app_id(id)
}

/// A piece of a picture. A whole one does not fit in a message.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct PicturePart {
    pub id: String,
    /// Bytes of the whole picture.
    pub size: u32,
    /// Where this piece begins.
    pub from: u32,
    /// In base64.
    pub data: String,
}

/// Puts the pieces together again, on either side.
#[derive(Default)]
pub struct Parts {
    id: String,
    size: usize,
    bytes: Vec<u8>,
}

/// How a picture stands after a piece.
#[derive(Debug, PartialEq, Eq)]
pub enum Pieces {
    /// Go on from here.
    More(u32),
    Whole(Picture),
    /// The piece does not belong here, or what came is not the picture it was called.
    Bad,
}

impl Parts {
    /// A piece that begins at 0 begins a new picture.
    pub fn add(&mut self, part: &PicturePart) -> Pieces {
        if part.from == 0 {
            *self = Self { id: part.id.clone(), size: part.size as usize, bytes: Vec::new() };
        }
        let taken = (|| {
            let fits = is_picture_id(&part.id)
                && part.id == self.id
                && part.size as usize == self.size
                && (1..=MAX_PICTURE).contains(&self.size)
                && part.from as usize == self.bytes.len()
                && part.data.len() <= PICTURE_PART.div_ceil(3) * 4;
            let piece = fits.then(|| base64::engine::general_purpose::STANDARD.decode(&part.data).ok()).flatten()?;
            (!piece.is_empty() && self.bytes.len() + piece.len() <= self.size).then(|| self.bytes.extend(piece))
        })();
        if taken.is_none() {
            *self = Self::default();
            return Pieces::Bad;
        }
        if self.bytes.len() < self.size {
            return Pieces::More(self.bytes.len() as u32);
        }
        let whole = std::mem::take(self);
        match Picture::new(&whole.bytes) {
            Some(picture) if picture.id == whole.id => Pieces::Whole(picture),
            _ => Pieces::Bad,
        }
    }
}

/// Never print what somebody listens to.
impl std::fmt::Debug for Song {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.playing { "Song, playing" } else { "Song" })
    }
}

impl std::fmt::Debug for SongNow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.song.is_some() { "SongNow with one" } else { "SongNow without" })
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture of {} bytes", self.jpeg.len())
    }
}

impl std::fmt::Debug for PicturePart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PicturePart from {} of {}", self.from, self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Song {
        Song { title: "Evening Ferry".into(), artist: "The Paper Boats".into(), playing: true, ..Song::default() }
    }

    fn jpeg(len: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
        bytes[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
        bytes
    }

    #[test]
    fn text_is_one_line_and_every_script_stays_whole() {
        let clean = |t: &str| Song { title: t.into(), ..song() }.clean().unwrap().title;
        assert_eq!(clean("  Evening\r\n\tFerry\u{0}\u{7}  "), "Evening Ferry");
        assert_eq!(clean("\u{202e}yrreF\u{2069}"), "yrreF");
        for whole in ["عبّارة المساء", "می\u{200c}خواهم", "夜のフェリー", "क्\u{200d}ष", "👩\u{200d}🎤 Live"]
        {
            assert_eq!(clean(whole), whole);
        }
        assert_eq!(clean(&"ع".repeat(5_000)).chars().count(), MAX_SONG_TEXT);
        assert_eq!(clean(&format!("{}x", " ".repeat(5_000))), "x");
    }

    #[test]
    fn a_song_without_a_name_is_none() {
        assert_eq!(Song { title: " \n".into(), artist: "\u{200b}".into(), ..song() }.clean(), None);
        let only = Song { title: String::new(), ..song() }.clean().unwrap();
        assert_eq!((only.title.as_str(), only.artist.as_str()), ("The Paper Boats", ""));
    }

    #[test]
    fn times_and_speed_are_within_reason() {
        let clean = |position_ms, length_ms, speed| {
            let s = Song { position_ms, length_ms, speed, picture: Some("../x".into()), ..song() }.clean().unwrap();
            assert_eq!(s.picture, None);
            (s.position_ms, s.length_ms, s.speed)
        };
        assert_eq!(clean(Some(90), Some(60), 0), (Some(60), Some(60), 100));
        assert_eq!(clean(None, Some(0), 150), (None, None, 150));
        assert_eq!(clean(Some(u64::MAX), Some(u64::MAX), 60_000), (Some(MAX_MS), None, 100));
    }

    #[test]
    fn it_counts_on_only_while_it_plays() {
        let s = Song { position_ms: Some(1_000), length_ms: Some(5_000), speed: 150, ..song() };
        assert_eq!(s.after(2_000), Some(4_000));
        assert_eq!(s.after(u64::MAX), Some(5_000));
        assert_eq!(Song { playing: false, ..s.clone() }.after(2_000), Some(1_000));
        assert_eq!(Song { position_ms: None, ..s }.after(2_000), None);
    }

    #[test]
    fn a_picture_goes_in_parts_and_comes_together() {
        for len in [4, PICTURE_PART, PICTURE_PART + 1, MAX_PICTURE] {
            let picture = Picture::new(&jpeg(len)).unwrap();
            let (mut parts, mut from) = (Parts::default(), 0);
            loop {
                let part = picture.part(from).unwrap();
                assert!(serde_json::to_vec(&part).unwrap().len() < crate::frame::MAX_FRAME - 256);
                match parts.add(&part) {
                    Pieces::More(next) => from = next,
                    Pieces::Whole(got) => break assert_eq!(got, picture),
                    Pieces::Bad => panic!("{len}"),
                }
            }
            assert_eq!(picture.part(len as u32), None);
        }
        assert_eq!(Picture::new(&jpeg(MAX_PICTURE + 1)), None);
        assert_eq!(Picture::new(b"GIF89a"), None);
    }

    #[test]
    fn parts_that_do_not_belong_together_are_no_picture() {
        let (one, two) = (Picture::new(&jpeg(50_000)).unwrap(), Picture::new(&jpeg(60_000)).unwrap());
        let mut parts = Parts::default();
        // The song changed on the way.
        assert_eq!(parts.add(&one.part(0).unwrap()), Pieces::More(PICTURE_PART as u32));
        assert_eq!(parts.add(&two.part(PICTURE_PART as u32).unwrap()), Pieces::Bad);
        // And what is left of the first one is not taken up again.
        assert_eq!(parts.add(&one.part(PICTURE_PART as u32).unwrap()), Pieces::Bad);
        let part = one.part(0).unwrap();
        for bad in [
            PicturePart { size: u32::MAX, ..part.clone() },
            PicturePart { size: 10, ..part.clone() },
            PicturePart { size: 0, ..part.clone() },
            PicturePart { data: "no base64".into(), ..part.clone() },
            PicturePart { data: String::new(), ..part.clone() },
            PicturePart { data: "A".repeat(60_004), size: 99_999, ..part.clone() },
            PicturePart { id: "short".into(), ..part.clone() },
        ] {
            assert_eq!(parts.add(&bad), Pieces::Bad);
        }
        // Called by another picture's name.
        let small = Picture::new(&jpeg(40)).unwrap();
        assert_eq!(parts.add(&PicturePart { id: one.id().into(), ..small.part(0).unwrap() }), Pieces::Bad);
        assert_eq!(parts.add(&small.part(0).unwrap()), Pieces::Whole(small));
    }

    #[test]
    fn nothing_prints_it() {
        let picture = Picture::new(&jpeg(40)).unwrap();
        let s = Song { app: "Music".into(), picture: Some(picture.id().into()), ..song() };
        let said = format!("{s:?} {:?} {picture:?} {:?}", SongNow { rev: 1, song: Some(s.clone()) }, picture.part(0));
        for private in ["Evening", "Paper", "Music", picture.id()] {
            assert!(!said.contains(private), "{said}");
        }
    }
}
