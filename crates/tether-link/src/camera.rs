//! The phone as the PC's camera. See `docs/camera.md`.
//!
//! The PC calls: its answer to [`crate::types::Request::Wait`] holds a [`CameraCall`]. The
//! phone then opens a connection of its own. After [`crate::types::Request::Camera`] is
//! answered with [`crate::types::Response::Camera`], that connection carries only the packets
//! of this module from the phone, and short words back from the PC:
//!
//! * Phone to PC: 4 bytes of length, 1 byte of kind, the body.
//! * PC to phone: [`SHOWN`], [`WANT_KEY`], [`HERE`] or [`STOP`], or [`USE`], [`VIEW`] or [`PHOTO`] with
//!   what follows it.
//!
//! The phone sends a picture only while few earlier ones are unanswered, so a slow network
//! means fewer pictures and not a growing delay. Nothing here keeps or logs a picture.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use rustls::{ClientConnection, ServerConnection, StreamOwned};
use serde::{Deserialize, Serialize};

use crate::files::Felt;
use crate::identity::Fingerprint;
use crate::store::PairedPhone;
use crate::timed::Timed;

/// The PC has taken one picture.
pub const SHOWN: u8 = b'a';
/// The PC needs a picture that stands on its own.
pub const WANT_KEY: u8 = b'k';
/// Nothing to say but "still here".
pub const HERE: u8 = b'p';
/// Another lens or size from now on: 1 byte of length and a [`CameraInfo`] follow.
pub const USE: u8 = b'u';
/// As [`USE`], when only the zoom or the place in the picture is another: the video goes on.
pub const VIEW: u8 = b'v';
/// Take a photo: 1 byte of length and a [`PhotoAsk`] follow. Only to a phone that [`Can`]: an older
/// one would take each of its bytes for a word.
pub const PHOTO: u8 = b'f';
/// Not wanted any more. The connection closes.
pub const STOP: u8 = b's';

/// A picture larger than this would be a fault: at 28 Mbit/s it is more than a second of video.
pub const MAX_PICTURE: usize = 4 * 1024 * 1024;
/// A piece of sound larger than this would be a fault: at 128 kbit/s it is some 340 bytes.
pub const MAX_SOUND: usize = 8 * 1024;
/// Nothing from the other side for this long: it is gone.
pub const SILENCE: Duration = Duration::from_secs(4);
/// Each side says something at least this often.
pub const BEAT: Duration = Duration::from_millis(500);
/// Longest wait of the PC for the phone before it looks whether it has something to say.
/// Only while a phone is connected.
pub const STEP: Duration = Duration::from_millis(50);
/// While the person drags, the phone hears of it at most this often, and only the newest.
pub const VIEW_EVERY: Duration = Duration::from_millis(50);

/// What a phone calls one of its lenses. Means something to that phone alone. Short by its
/// type, so nothing long can come from outside.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LensId {
    text: [u8; LensId::MAX],
    length: u8,
}

impl LensId {
    pub const MAX: usize = 16;

    /// 1 to 16 letters that can be seen, of ASCII.
    pub fn new(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let good = (1..=Self::MAX).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_graphic);
        good.then(|| {
            let mut text = [0; Self::MAX];
            text[..bytes.len()].copy_from_slice(bytes);
            Self { text, length: bytes.len() as u8 }
        })
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.text[..usize::from(self.length)]).unwrap_or_default()
    }
}

impl std::fmt::Debug for LensId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

impl Serialize for LensId {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LensId {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Self::new(&text).ok_or_else(|| serde::de::Error::custom("not the name of a lens"))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LensKind {
    Main,
    Wide,
    Tele,
    Front,
    /// Not one lens but all of that side together: the phone changes them by itself while it
    /// zooms.
    Auto,
    /// Also one of a later phone.
    #[serde(other)]
    Other,
}

/// One lens of a phone, as the phone tells it. Nothing here is guessed from the model.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Lens {
    pub id: LensId,
    /// It looks at the person who looks at the screen.
    pub front: bool,
    pub kind: LensKind,
    /// Against the main one, in hundredths as every zoom here: 60, 100, 300, 1000.
    pub zoom: u16,
    /// What [`CameraView::zoom`] may be: 100 and up, and for [`LensKind::Auto`] also less.
    #[serde(default = "whole")]
    pub least: u16,
    #[serde(default = "whole")]
    pub most: u16,
    /// Zoomed in, it can also show what is not in the middle.
    #[serde(default)]
    pub moves: bool,
    /// The heights of the pictures, 16:9, that the lens and the encoder can do 30 times a
    /// second, smallest first.
    pub sizes: Vec<u16>,
    /// Those of [`RATES`] at which it can be held, whatever the light is. None: an older phone,
    /// which takes nothing but 30 and must not be told that a rate is to be held.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rates: Vec<Rate>,
}

/// Pictures a second at which a lens can be held.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub fps: u8,
    /// The height of the largest picture that it can do so often.
    pub most: u16,
}

fn whole() -> u16 {
    WHOLE
}

/// Not zoomed.
pub const WHOLE: u16 = 100;
/// The most that is made of one lens, and of all lenses together.
pub const MAX_ZOOM: u16 = 800;
pub const MAX_AUTO_ZOOM: u16 = 3000;

impl Lens {
    /// What the person is shown for this [`CameraView::zoom`]: against the main lens, so 600 for
    /// a lens of 3x that is zoomed 2x.
    pub fn total(&self, zoom: u16) -> u16 {
        let total = u32::from(self.zoom) * u32::from(zoom) / u32::from(WHOLE);
        u16::try_from(total).unwrap_or(u16::MAX)
    }

    /// The [`CameraView::zoom`] for a total, as near as this lens can.
    pub fn zoom_for(&self, total: u16) -> u16 {
        let zoom = (u32::from(total) * u32::from(WHOLE) + u32::from(self.zoom) / 2) / u32::from(self.zoom.max(1));
        u16::try_from(zoom).unwrap_or(u16::MAX).clamp(self.least, self.most)
    }

    /// The height of the largest picture at this rate. `None`: it cannot be held at it.
    pub fn most_at(&self, fps: u8) -> Option<u16> {
        self.rates.iter().find(|rate| rate.fps == fps).map(|rate| rate.most)
    }

    /// The largest one that is not above `height`, or else the smallest there is.
    pub fn fit(&self, height: u16) -> Option<u16> {
        self.sizes.iter().rev().find(|h| **h <= height).or(self.sizes.first()).copied()
    }
}

/// At most so many lenses of a phone, and sizes of a lens, are looked at.
pub const MAX_LENSES: usize = 8;
pub const MAX_SIZES: usize = 12;

/// What the PC offers the person, where the lens has it.
pub const HEIGHTS: [u16; 6] = [360, 540, 720, 1080, 1440, 2160];
/// Until the person chooses.
pub const FIRST_HEIGHT: u16 = 720;

/// Pictures a second that the PC offers the person, where the lens can be held at them.
pub const RATES: [u8; 4] = [15, 24, 30, 60];
/// In place of one of them: up to 30, and fewer in dim light, for a brighter picture.
pub const AUTO: u8 = 0;
/// Until the person chooses.
pub const FIRST_RATE: u8 = 30;

/// Only what makes sense of the lenses a phone has told.
pub fn clean(lenses: Vec<Lens>) -> Vec<Lens> {
    let mut good: Vec<Lens> = Vec::new();
    for mut lens in lenses {
        lens.sizes.retain(|height| is_height(*height));
        lens.sizes.sort_unstable();
        lens.sizes.dedup();
        lens.sizes.truncate(MAX_SIZES);
        let smallest = lens.sizes.first().copied().unwrap_or_default();
        lens.rates.retain(|rate| RATES.contains(&rate.fps) && rate.most >= smallest);
        lens.rates.sort_unstable_by_key(|rate| (rate.fps, std::cmp::Reverse(rate.most)));
        lens.rates.dedup_by_key(|rate| rate.fps);
        if lens.kind == LensKind::Auto {
            (lens.least, lens.most) = (lens.least.clamp(20, WHOLE), lens.most.clamp(WHOLE, MAX_AUTO_ZOOM));
            // Its zoom is the total, and the picture would jump with each change of the lens.
            (lens.zoom, lens.moves) = (WHOLE, false);
        } else {
            (lens.least, lens.most) = (WHOLE, lens.most.clamp(WHOLE, MAX_ZOOM));
        }
        let new = good.iter().all(|l| l.id != lens.id);
        if new && !lens.sizes.is_empty() && (20..=MAX_AUTO_ZOOM).contains(&lens.zoom) && good.len() < MAX_LENSES {
            good.push(lens);
        }
    }
    good
}

/// The phone's word in its wait: may its camera be turned on, and the last call it knows.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct CameraReady {
    pub on: bool,
    pub seen: u64,
    /// It is a tablet, so that the PC can call it by what it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tablet: bool,
    /// What it can send. None: nothing, and it is not called.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lenses: Vec<Lens>,
    /// What it can do besides. Nothing: an older one, which must not be asked for any of it.
    #[serde(default, skip_serializing_if = "Can::is_nothing")]
    pub can: Can,
}

/// What a phone can do as the camera besides the video. On the wire a list of words; those of a later
/// phone are passed over.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(from = "Vec<String>", into = "Vec<&'static str>")]
pub struct Can {
    /// It understands [`PHOTO`].
    pub photo: bool,
    /// It understands [`CameraInfo::times`].
    pub times: bool,
    /// It understands [`CameraInfo::sound`], and the person lets it have the microphone.
    pub sound: bool,
    /// It understands that too, but the person does not let it have the microphone: there is a switch for it on
    /// the phone. Neither of the two: an older phone.
    pub mute: bool,
}

impl Can {
    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

impl From<Vec<String>> for Can {
    fn from(words: Vec<String>) -> Self {
        let has = |word: &str| words.iter().any(|w| w == word);
        Self { photo: has("photo"), times: has("times"), sound: has("sound"), mute: has("mute") }
    }
}

impl From<Can> for Vec<&'static str> {
    fn from(can: Can) -> Self {
        let words = [(can.photo, "photo"), (can.times, "times"), (can.sound, "sound"), (can.mute, "mute")];
        words.into_iter().filter(|(can, _)| *can).map(|(_, word)| word).collect()
    }
}

impl CameraReady {
    /// What this phone is to hear at once while `call` stands for it (`None`: none does).
    /// `None`: nothing new, so its wait goes on.
    pub fn news(&self, call: Option<CameraCall>) -> Option<CameraCall> {
        let call = call.unwrap_or_default();
        (self.on && call.call != self.seen).then_some(call)
    }
}

/// Which device is the camera, as another one hears it in its [`crate::State`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CameraChosen {
    /// It is the one that hears this.
    pub here: bool,
    /// What the PC calls it.
    pub name: String,
}

/// The call that stands now. `call` 0: none any more.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraCall {
    pub call: u64,
    pub width: u16,
    pub height: u16,
    pub fps: u8,
    /// As in [`CameraInfo`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steady: bool,
    /// Only while there is a call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<LensId>,
}

impl CameraCall {
    pub fn new(call: u64, info: &CameraInfo) -> Self {
        let CameraInfo { lens, width, height, fps, steady, .. } = *info;
        Self { call, width, height, fps, steady, lens: Some(lens) }
    }

    /// With a size that can be: only for what the phone opens its camera with at first, since
    /// [`CameraInfo`] is what counts.
    pub(crate) fn fit(self) -> Self {
        if self.call == 0 || is_size(self.width, self.height, self.fps) {
            return self;
        }
        Self { width: width(FIRST_HEIGHT), height: FIRST_HEIGHT, fps: FIRST_RATE, steady: false, ..self }
    }
}

/// The part of the lens's picture that is sent.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct CameraView {
    /// In hundredths: 100 is the whole picture, 200 half of its width and height.
    pub zoom: u16,
    /// Where in the whole picture, as the lens gives it and before any turn: 0 is the middle,
    /// -1000 its left or upper edge, 1000 the right or lower one. So it is within the picture
    /// whatever the zoom is.
    pub x: i16,
    pub y: i16,
}

/// The edges of the picture for [`CameraView::x`] and `y`.
pub const EDGE: i16 = 1000;

impl Default for CameraView {
    fn default() -> Self {
        Self { zoom: WHOLE, x: 0, y: 0 }
    }
}

impl CameraView {
    fn is_valid(&self) -> bool {
        let edge = -EDGE..=EDGE;
        (20..=MAX_AUTO_ZOOM).contains(&self.zoom) && edge.contains(&self.x) && edge.contains(&self.y)
    }

    /// Another zoom, with the same in the middle of the picture as far as the edges allow.
    pub fn zoomed(self, zoom: u16) -> Self {
        let free = |zoom: u16| (1.0 - f64::from(WHOLE) / f64::from(zoom.max(1))).max(0.0);
        let (was, is) = (free(self.zoom), free(zoom));
        let go = |place: i16| {
            let edge = f64::from(EDGE);
            if is == 0.0 {
                0
            } else {
                (f64::from(place) * was / is).round().clamp(-edge, edge) as i16
            }
        };
        Self { zoom, x: go(self.x), y: go(self.y) }
    }

    /// Which part of all that the lens sees this is, as it is seen: left, top, width and height
    /// in thousandths of the whole. `turn`: of [`Packet::Look`].
    pub fn part(self, turn: u8) -> [u16; 4] {
        let size = (f64::from(WHOLE) / f64::from(self.zoom.max(1))).min(1.0);
        let at = |place: i16| (1.0 - size) / 2.0 * (1.0 + f64::from(place) / f64::from(EDGE));
        let (mut left, mut top) = (at(self.x), at(self.y));
        for _ in 0..turn % 4 {
            (left, top) = (1.0 - top - size, left);
        }
        [left, top, size, size].map(|n| (n * 1000.0).round().clamp(0.0, 1000.0) as u16)
    }

    /// After the picture was dragged, from where it was when the drag began, so that it goes
    /// with the pointer. `right` and `down`: all of the way so far, in widths and heights of
    /// the picture as it is seen. `turn`: of [`Packet::Look`]. `mirrored`: as it is seen.
    pub fn dragged(self, right: f64, down: f64, turn: u8, mirrored: bool) -> Self {
        let right = if mirrored { -right } else { right };
        // Back to how the lens sees it.
        let (x, y) = match turn % 4 {
            0 => (right, down),
            1 => (down, -right),
            2 => (-right, -down),
            _ => (-down, right),
        };
        let free = f64::from(self.zoom) / f64::from(WHOLE) - 1.0;
        if free <= 0.0 {
            return self;
        }
        // The picture to the right shows what was to its left.
        let go = |from: i16, way: f64| {
            let edge = f64::from(EDGE);
            (f64::from(from) - way * 2.0 * edge / free).round().clamp(-edge, edge) as i16
        };
        Self { x: go(self.x, x), y: go(self.y, y), ..self }
    }
}

/// What the PC takes over the new connection, and with [`USE`] and [`VIEW`] from then on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraInfo {
    pub lens: LensId,
    pub width: u16,
    pub height: u16,
    pub fps: u8,
    /// Always so many, also in dim light. Else the lens may slow down there. Only to a phone that
    /// has told [`Lens::rates`], as any `fps` but 30.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steady: bool,
    /// The most the video may use, in bits a second.
    pub bitrate: u32,
    /// A [`Packet::Time`] is to go in front of each picture. Only to a phone that [`Can`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub times: bool,
    /// So is [`Packet::Sound`] to come, all the time. Only to a phone that [`Can`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sound: bool,
    #[serde(flatten)]
    pub view: CameraView,
}

impl CameraInfo {
    /// For pictures of this height, 16:9, not zoomed.
    pub fn new(lens: LensId, height: u16) -> Self {
        let view = CameraView::default();
        let (fps, steady, bitrate, times, sound) = (FIRST_RATE, false, bitrate(height), false, false);
        Self { lens, width: width(height), height, fps, steady, bitrate, times, sound, view }
    }

    /// The same, held at this one of [`RATES`]. The fewer pictures, the fewer bits; but the more for
    /// each, since more has moved from one to the next.
    pub fn held(self, rate: u8) -> Self {
        let percent = match rate {
            ..=15 => 60,
            16..=24 => 85,
            25..=30 => 100,
            _ => 150,
        };
        Self { fps: rate, steady: true, bitrate: bitrate(self.height) / 100 * percent, ..self }
    }

    pub fn is_valid(&self) -> bool {
        is_size(self.width, self.height, self.fps) && (1..=MAX_BITRATE).contains(&self.bitrate) && self.view.is_valid()
    }

    /// The same picture, whatever else is another.
    fn shows(&self, other: &Self) -> bool {
        let Self { times, sound, view, .. } = *other;
        Self { times, sound, view, ..*self } == *other
    }
}

/// What follows [`PHOTO`]: a photo with the lens in use, of what is seen now. It comes over a connection of its
/// own ([`crate::types::Request::CameraPhoto`]), or [`Packet::NoPhoto`] over this one.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhotoAsk {
    /// The PC's number for it, another one each time.
    pub photo: u64,
    /// The call it belongs to.
    pub call: u64,
}

impl PhotoAsk {
    /// With [`PHOTO`] in front, for [`CameraSink::say`].
    pub fn to_bytes(self) -> Vec<u8> {
        word(PHOTO, &self)
    }
}

/// A word with something after it, which is always far below 256 bytes.
fn word(word: u8, body: &impl Serialize) -> Vec<u8> {
    let body = serde_json::to_vec(body).unwrap_or_default();
    let mut out = vec![word, body.len() as u8];
    out.extend(body);
    out
}

/// Why the phone sends no photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoNo {
    /// It takes one already.
    Busy,
    /// The camera would not, or not in time. Also any reason of a later phone.
    Failed,
    /// It was taken and could not be sent.
    Lost,
}

/// What the phone on one connection was told last, and so what it is to hear: for
/// [`CameraSink::say`].
pub struct Told {
    info: CameraInfo,
    /// When it last heard of a zoom or a place.
    at: Option<Instant>,
}

impl Told {
    /// `info`: what the connection was answered with.
    pub fn new(info: CameraInfo) -> Self {
        Self { info, at: None }
    }

    /// The bytes to say when it is `info` now, whatever has changed it: none if that is what
    /// the phone knows, or if it must wait a moment.
    pub fn say(&mut self, info: CameraInfo, now: Instant) -> Vec<u8> {
        if info == self.info {
            return Vec::new();
        }
        // Times and sound are no reason for another camera either.
        let view = info.shows(&self.info);
        if view {
            if self.at.is_some_and(|at| now < at + VIEW_EVERY) {
                return Vec::new();
            }
            self.at = Some(now);
        }
        self.info = info;
        word(if view { VIEW } else { USE }, &info)
    }
}

/// 16:9 with whole and even sides.
fn is_height(height: u16) -> bool {
    (360..=4320).contains(&height) && height.is_multiple_of(18)
}

fn width(height: u16) -> u16 {
    height / 9 * 16
}

fn is_size(w: u16, height: u16, fps: u8) -> bool {
    is_height(height) && w == width(height) && RATES.contains(&fps)
}

/// Above what [`bitrate`] gives, so that a later PC may ask for more.
const MAX_BITRATE: u32 = 50_000_000;

/// The most the video may use at this height and 30 pictures a second, in bits a second.
pub fn bitrate(height: u16) -> u32 {
    let mbit = match height {
        ..=360 => 1,
        361..=540 => 2,
        541..=720 => 4,
        721..=1080 => 8,
        1081..=1440 => 14,
        _ => 28,
    };
    mbit * 1_000_000
}

/// Pictures that may be on the way at once: about 0.4 s of them.
pub fn window(fps: u8) -> u32 {
    (u32::from(fps) * 2 / 5).max(4)
}

/// Why the phone sends no video.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CameraNo {
    /// The switch on the phone is off.
    Off,
    /// Android wants the person to tap a notice first.
    Touch,
    /// Another app has the camera.
    InUse,
    /// The person pressed Stop on the phone.
    Stopped,
    TooHot,
    /// It did not start. Also any reason of a later phone.
    #[serde(other)]
    Failed,
}

/// Why the PC takes none.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NoCamera {
    /// The switch on the PC is off.
    Off,
    /// Another phone is the chosen one.
    Taken,
    /// The connection did not come from the home network.
    Home,
    /// That call is over. Also any reason of a later PC.
    #[serde(other)]
    Gone,
}

/// What the phone sends.
#[derive(Clone, PartialEq, Eq)]
pub enum Packet {
    /// One H.264 picture (Annex B). A `key` one carries what a decoder needs to start.
    Picture {
        key: bool,
        data: Vec<u8>,
    },
    /// From now on: quarter turns to the right until it is upright (0 to 3), front camera or
    /// not, and 0 cool, 1 warm (one size down), 2 hot (fewer pictures).
    Look {
        turn: u8,
        front: bool,
        warm: u8,
    },
    Beat,
    End(CameraNo),
    /// When the next picture was taken, in microseconds of the phone's clock. Only when asked for with
    /// [`CameraInfo::times`].
    Time(u64),
    /// One frame of AAC (LC, 48 kHz, mono, no ADTS), and when it began by the same clock. Empty: from then on
    /// there is none, until the next one that is not (no permission, a call has the microphone, a fault). Only when
    /// asked for with [`CameraInfo::sound`].
    Sound {
        time: u64,
        data: Vec<u8>,
    },
    /// In answer to [`PHOTO`].
    NoPhoto {
        photo: u64,
        why: PhotoNo,
    },
}

const DELTA: u8 = 1;
const KEY: u8 = 2;
const LOOK: u8 = 3;
const BEAT_KIND: u8 = 4;
const END: u8 = 5;
const TIME: u8 = 6;
const SOUND: u8 = 7;
const NO_PHOTO: u8 = 8;
const HEAD: usize = 5;

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "unreadable camera packet")
}

/// Never print a picture.
impl std::fmt::Debug for Packet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Packet::Picture { key, data } => {
                f.debug_struct("Picture").field("key", key).field("bytes", &data.len()).finish()
            }
            Packet::Look { turn, front, warm } => write!(f, "Look {turn} {front} {warm}"),
            Packet::Beat => f.write_str("Beat"),
            Packet::End(why) => write!(f, "End {why:?}"),
            Packet::Time(_) => f.write_str("Time"),
            Packet::Sound { data, .. } => f.debug_struct("Sound").field("bytes", &data.len()).finish(),
            Packet::NoPhoto { why, .. } => write!(f, "NoPhoto {why:?}"),
        }
    }
}

/// Of a time, or of the number of a photo.
const NUMBER: usize = 8;

/// Whether a body of this length may follow, asked before any of it is kept.
fn fits(kind: u8, length: usize) -> bool {
    match kind {
        DELTA | KEY => (1..=MAX_PICTURE).contains(&length),
        LOOK => length == 3,
        BEAT_KIND => length == 0,
        END => length == 1,
        TIME => length == NUMBER,
        SOUND => (NUMBER..=NUMBER + MAX_SOUND).contains(&length),
        NO_PHOTO => length == NUMBER + 1,
        _ => false,
    }
}

impl Packet {
    /// The packet of this kind with this body, if there is such a one. An `End` for a reason
    /// of a later phone is [`CameraNo::Failed`].
    pub fn from_parts(kind: u8, body: &[u8]) -> Option<Packet> {
        if !fits(kind, body.len()) {
            return None;
        }
        Some(match (kind, body) {
            (DELTA | KEY, data) => Packet::Picture { key: kind == KEY, data: data.to_vec() },
            (LOOK, &[turn @ 0..=3, front @ 0..=1, warm @ 0..=2]) => Packet::Look { turn, front: front == 1, warm },
            (BEAT_KIND, _) => Packet::Beat,
            (END, &[why]) => Packet::End(match why {
                b'o' => CameraNo::Off,
                b't' => CameraNo::Touch,
                b'u' => CameraNo::InUse,
                b's' => CameraNo::Stopped,
                b'h' => CameraNo::TooHot,
                _ => CameraNo::Failed,
            }),
            (TIME | SOUND | NO_PHOTO, body) => {
                let (number, rest) = body.split_first_chunk::<NUMBER>()?;
                let number = u64::from_be_bytes(*number);
                match (kind, rest) {
                    (TIME, _) => Packet::Time(number),
                    (SOUND, data) => Packet::Sound { time: number, data: data.to_vec() },
                    (_, [b'b']) => Packet::NoPhoto { photo: number, why: PhotoNo::Busy },
                    (_, [b'l']) => Packet::NoPhoto { photo: number, why: PhotoNo::Lost },
                    _ => Packet::NoPhoto { photo: number, why: PhotoNo::Failed },
                }
            }
            _ => return None,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let (small, long);
        let (kind, body): (u8, &[u8]) = match self {
            Packet::Picture { key, data } => (if *key { KEY } else { DELTA }, data),
            Packet::Look { turn, front, warm } => {
                small = [*turn, u8::from(*front), *warm];
                (LOOK, &small)
            }
            Packet::Beat => (BEAT_KIND, &[]),
            Packet::End(why) => (
                END,
                match why {
                    CameraNo::Off => b"o",
                    CameraNo::Touch => b"t",
                    CameraNo::InUse => b"u",
                    CameraNo::Stopped => b"s",
                    CameraNo::TooHot => b"h",
                    CameraNo::Failed => b"f",
                },
            ),
            Packet::Time(time) => {
                long = time.to_be_bytes().to_vec();
                (TIME, &long)
            }
            Packet::Sound { time, data } => {
                long = [&time.to_be_bytes(), &data[..]].concat();
                (SOUND, &long)
            }
            Packet::NoPhoto { photo, why } => {
                let why = match why {
                    PhotoNo::Busy => b"b",
                    PhotoNo::Failed => b"f",
                    PhotoNo::Lost => b"l",
                };
                long = [&photo.to_be_bytes(), &why[..]].concat();
                (NO_PHOTO, &long)
            }
        };
        let mut out = Vec::with_capacity(HEAD + body.len());
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.push(kind);
        out.extend_from_slice(body);
        out
    }

    /// Whether the other side would take it.
    pub(crate) fn is_valid(&self) -> bool {
        match self {
            Packet::Picture { data, .. } => fits(KEY, data.len()),
            Packet::Look { turn, warm, .. } => *turn <= 3 && *warm <= 2,
            Packet::Sound { data, .. } => fits(SOUND, NUMBER + data.len()),
            Packet::Beat | Packet::End(_) | Packet::Time(_) | Packet::NoPhoto { .. } => true,
        }
    }
}

/// Puts packets together from pieces of any size. Holds at most one packet and what came
/// with it.
#[derive(Default)]
pub struct Assembler {
    bytes: Vec<u8>,
    /// Up to here they have been given out.
    at: usize,
}

impl Assembler {
    pub fn push(&mut self, piece: &[u8]) {
        // What was read is dropped in one go, not packet by packet.
        if self.at > 0 {
            self.bytes.drain(..self.at);
            self.at = 0;
        }
        self.bytes.extend_from_slice(piece);
    }

    /// The next whole packet; `None` when more must arrive first.
    pub fn next_packet(&mut self) -> io::Result<Option<Packet>> {
        let Some((head, rest)) = self.bytes[self.at..].split_at_checked(HEAD) else { return Ok(None) };
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if !fits(head[4], length) {
            return Err(bad());
        }
        let Some(body) = rest.get(..length) else { return Ok(None) };
        let packet = Packet::from_parts(head[4], body).ok_or_else(bad)?;
        self.at += HEAD + length;
        Ok(Some(packet))
    }
}

/// Where the PC's part of the app takes the video. Used from the connection's own thread;
/// dropped when the connection is over, however it ends.
pub trait CameraSink: Send {
    /// Every packet but a beat. A [`Packet::Time`] belongs to the picture after it. `false`: this connection is not wanted any more. It may wait
    /// for room, well below [`SILENCE`]: then the answer is late, and the phone sends fewer
    /// pictures.
    fn take(&mut self, packet: Packet) -> bool;
    /// Bytes for the phone ([`WANT_KEY`], [`Told::say`]), asked for at least every [`STEP`].
    /// `None`: not wanted any more.
    fn say(&mut self) -> Option<Vec<u8>>;
}

/// Take the phone's video until either side ends it. `stop`: the link is closing.
pub(crate) fn serve(
    tls: &mut StreamOwned<ServerConnection, Timed>,
    sink: &mut dyn CameraSink,
    stop: &dyn Fn() -> bool,
) -> io::Result<()> {
    tls.sock.relax(STEP)?;
    tls.sock.sock.set_write_timeout(Some(SILENCE))?;
    let (mut parts, mut bytes, mut answers) = (Assembler::default(), Vec::new(), Vec::new());
    let (mut heard, mut said) = (Instant::now(), Instant::now());
    while !stop() {
        bytes.clear();
        answers.clear();
        listen(tls, &mut bytes)?;
        if !bytes.is_empty() {
            heard = Instant::now();
        } else if heard.elapsed() >= SILENCE {
            return Err(io::ErrorKind::TimedOut.into());
        }
        parts.push(&bytes);
        while let Some(packet) = parts.next_packet()? {
            match packet {
                Packet::Beat => {}
                Packet::End(_) => {
                    sink.take(packet);
                    return Ok(());
                }
                packet => {
                    let picture = matches!(packet, Packet::Picture { .. });
                    if !sink.take(packet) {
                        return goodbye(tls);
                    }
                    if picture {
                        answers.push(SHOWN);
                    }
                }
            }
        }
        match sink.say() {
            Some(more) => answers.extend(more),
            None => return goodbye(tls),
        }
        if answers.is_empty() && said.elapsed() >= BEAT {
            answers.push(HERE);
        }
        if !answers.is_empty() {
            tls.write_all(&answers)?;
            tls.flush()?;
            said = Instant::now();
        }
    }
    goodbye(tls)
}

/// What the phone has sent, waiting at most [`STEP`] for the first of it.
fn listen(tls: &mut StreamOwned<ServerConnection, Timed>, out: &mut Vec<u8>) -> io::Result<()> {
    fn text(tls: &mut StreamOwned<ServerConnection, Timed>, out: &mut Vec<u8>) {
        let mut piece = [0; 16 * 1024];
        while let Ok(n @ 1..) = tls.conn.reader().read(&mut piece) {
            out.extend_from_slice(&piece[..n]);
        }
    }
    // What came together with the request, or with the last of the handshake.
    text(tls, out);
    if !out.is_empty() {
        return Ok(());
    }
    // Only looked at: Windows may lose what arrives just as a read gives up, and here that
    // happens many times a second.
    match tls.sock.sock.peek(&mut [0]) {
        Ok(_) => {}
        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(()),
        Err(e) => return Err(e),
    }
    if tls.conn.read_tls(&mut tls.sock.sock)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    tls.conn.process_new_packets().map_err(io::Error::other)?;
    text(tls, out);
    Ok(())
}

fn goodbye(tls: &mut StreamOwned<ServerConnection, Timed>) -> io::Result<()> {
    tls.write_all(&[STOP])?;
    tls.flush()?;
    // There may be pictures on the way.
    tls.sock.leave(LAST_WORD);
    Ok(())
}

/// How long a side that ends the connection waits at most for the other to have heard so.
const LAST_WORD: Duration = Duration::from_millis(500);

/// What the PC says while the video goes, put together from pieces of any size.
struct Words {
    info: CameraInfo,
    /// Asked for, and not yet looked at.
    photo: Option<PhotoAsk>,
    /// The beginning of a word: at most the 257 bytes of one.
    part: Vec<u8>,
}

impl Words {
    fn new(info: CameraInfo) -> Self {
        Self { info, photo: None, part: Vec::new() }
    }

    /// The first byte of each word in `said`, which may end in the middle of one.
    fn understand(&mut self, said: &[u8]) -> io::Result<Vec<u8>> {
        self.part.extend_from_slice(said);
        let (mut words, mut at) = (Vec::new(), 0);
        while let Some(&word) = self.part.get(at) {
            if [USE, VIEW, PHOTO].contains(&word) {
                let rest = &self.part[at + 1..];
                let Some((length, rest)) = rest.split_first() else { break };
                let Some(body) = rest.get(..usize::from(*length)) else { break };
                if word == PHOTO {
                    self.photo = Some(serde_json::from_slice(body).map_err(|_| bad())?);
                } else {
                    let info = serde_json::from_slice(body).ok().filter(CameraInfo::is_valid);
                    self.info = info.ok_or_else(bad)?;
                }
                at += 1 + body.len();
            }
            // Any other word of a later PC means nothing here.
            if [SHOWN, WANT_KEY, HERE, USE, VIEW, PHOTO, STOP].contains(&word) {
                words.push(word);
            }
            at += 1;
        }
        self.part.drain(..at);
        Ok(words)
    }
}

/// The phone's video to the PC, once [`crate::Session::camera`] has started it.
pub struct CameraStream {
    tls: StreamOwned<ClientConnection, Timed>,
    words: Words,
    /// The PC's last word, whatever it was.
    heard: Instant,
    /// The phone has said its last word.
    over: bool,
    /// Of the picture that comes next: both go as one.
    time: Option<Packet>,
    _live: Felt,
}

impl CameraStream {
    pub(crate) fn new(tls: StreamOwned<ClientConnection, Timed>, info: CameraInfo) -> Self {
        let (words, heard) = (Words::new(info), Instant::now());
        Self { tls, words, heard, over: false, time: None, _live: Felt::new() }
    }

    /// What is to be sent, as the PC said last.
    pub fn info(&self) -> CameraInfo {
        self.words.info
    }

    /// The photo that the PC has asked for with [`PHOTO`], once.
    pub fn photo(&mut self) -> Option<PhotoAsk> {
        self.words.photo.take()
    }

    /// Send one packet, and return what the PC has said meanwhile, without waiting for it:
    /// [`SHOWN`], [`WANT_KEY`], [`HERE`], [`USE`], [`VIEW`], [`PHOTO`] and [`STOP`]. At least every
    /// [`BEAT`]. After `USE` and `VIEW` there is a new [`CameraStream::info`], after `PHOTO` a
    /// [`CameraStream::photo`]. A time goes with the picture after it; a time or a sound that the PC has not asked
    /// for is left out, since an older one would end the connection.
    /// After `STOP` nothing is sent any more, and the next call fails.
    pub fn swap(&mut self, packet: &Packet) -> io::Result<Vec<u8>> {
        if self.over {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if !packet.is_valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.tls.sock.sock.set_nonblocking(true)?;
        let said = self.hear()?;
        if said.contains(&STOP) {
            self.over = true;
            return Ok(said);
        }
        match packet {
            Packet::Time(_) => self.time = self.words.info.times.then(|| packet.clone()),
            Packet::Sound { .. } if !self.words.info.sound => {}
            Packet::Picture { .. } => {
                let mut bytes = self.time.take().map_or_else(Vec::new, |time| time.to_bytes());
                bytes.extend(packet.to_bytes());
                self.send(&bytes)?;
            }
            _ => self.send(&packet.to_bytes())?,
        }
        if matches!(packet, Packet::End(_)) {
            self.over = true;
            self.tls.sock.sock.set_nonblocking(false)?;
            self.tls.sock.leave(LAST_WORD);
        }
        Ok(said)
    }

    /// Never inside a write that waits: not every system ends such a one when the connection
    /// is cut from another thread.
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        const FULL: Duration = Duration::from_millis(5);
        // A network that is not done after this long is gone; until then it only slows the
        // pictures down.
        self.tls.sock.within(SILENCE);
        let mut rest = bytes;
        loop {
            let done = if rest.is_empty() { self.tls.flush().map(|()| 0) } else { self.tls.write(rest) };
            match done {
                Ok(0) if rest.is_empty() => return Ok(()),
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => rest = &rest[n..],
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(FULL),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn hear(&mut self) -> io::Result<Vec<u8>> {
        // Of what the PC may say between two calls this is many times the most.
        const MOST: u64 = 8 * 1024;
        let (mut said, mut gone) = (Vec::new(), false);
        loop {
            // Also what came together with the answer to the request.
            let mut text = self.tls.conn.reader().take(MOST + 1 - said.len() as u64);
            // Anything but "no more for now": the PC has closed, or has said too much.
            gone |= !matches!(text.read_to_end(&mut said), Err(e) if e.kind() == io::ErrorKind::WouldBlock);
            if said.len() as u64 > MOST {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if gone {
                break;
            }
            match self.tls.conn.read_tls(&mut self.tls.sock.sock) {
                Ok(1..) => gone = self.tls.conn.process_new_packets().is_err(),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                // What came before the end is still heard.
                Ok(0) | Err(_) => gone = true,
            }
        }
        if !said.is_empty() {
            self.heard = Instant::now();
        } else if gone {
            return Err(io::ErrorKind::UnexpectedEof.into());
        } else if self.heard.elapsed() >= SILENCE {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.words.understand(&said)
    }

    /// For tests of what the PC takes: any bytes.
    #[doc(hidden)]
    pub fn send_raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.tls.sock.sock.set_nonblocking(true)?;
        self.send(bytes)
    }
}

/// Which of the PC's phones is its camera.
///
/// The person chooses one, by turning the switch on on that phone or by picking it on the PC,
/// and it stays that one until they choose another. Only the chosen one is ever called: while
/// it is away or its switch is off, no other camera goes on in its place.
#[derive(Default)]
pub struct CameraPhones {
    kept: CameraKept,
    known: Vec<Known>,
    /// Until the camera goes off.
    views: Vec<(Fingerprint, LensId, CameraView)>,
}

/// What is to be kept for the next time Tether runs.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct CameraKept {
    pub chosen: Option<Fingerprint>,
    pub devices: Vec<Device>,
}

/// What a phone has told of itself, and what the person chose for it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub phone: Fingerprint,
    pub tablet: bool,
    pub lenses: Vec<Lens>,
    /// The side that is to be used. Chosen on the PC or on the phone, whichever was last.
    pub front: bool,
    /// The phone is to change the lens by itself, where it can.
    pub auto: bool,
    /// The lens last used on each side, one of each at most.
    pub used: Vec<LensId>,
    /// The heights chosen for lenses.
    pub heights: Vec<(LensId, u16)>,
    /// The rates chosen for lenses, [`AUTO`] among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rates: Vec<(LensId, u8)>,
}

impl Device {
    fn new(phone: Fingerprint) -> Self {
        let (lenses, used, heights, rates) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        Self { phone, tablet: false, lenses, front: true, auto: false, used, heights, rates }
    }

    fn named(&self, id: LensId) -> Option<&Lens> {
        self.lenses.iter().find(|l| l.id == id)
    }

    /// The lens to use. One that is not there any more: the main one of the same side; no lens
    /// on that side: one of the other.
    pub fn lens(&self) -> Option<&Lens> {
        let side = |front: bool| {
            let mut all = self.lenses.iter().filter(move |l| l.front == front);
            let auto = all.clone().find(|l| l.kind == LensKind::Auto);
            let used = all.clone().find(|l| self.used.contains(&l.id));
            let main = all.clone().find(|l| matches!(l.kind, LensKind::Main | LensKind::Front));
            let other = all.find(|l| l.kind != LensKind::Auto);
            auto.filter(|_| self.auto).or(used).or(main).or(other).or(auto)
        };
        side(self.front).or_else(|| side(!self.front))
    }

    /// Whether the side in use has lenses that the phone can change by itself.
    pub fn can_auto(&self) -> bool {
        let front = self.lens().is_some_and(|l| l.front);
        self.lenses.iter().any(|l| l.front == front && l.kind == LensKind::Auto)
    }

    /// What the person chose for this lens, as far as it has it.
    pub fn height(&self, lens: &Lens) -> Option<u16> {
        let chosen = self.heights.iter().find(|(id, _)| *id == lens.id);
        lens.fit(chosen.map_or(FIRST_HEIGHT, |(_, height)| *height))
    }

    /// The pictures a second the person chose for this lens, as far as it has them at
    /// [`Device::height`], or [`AUTO`]. `None`: it has told of none, so there is nothing to choose.
    pub fn rate(&self, lens: &Lens) -> Option<u8> {
        if lens.rates.is_empty() {
            return None;
        }
        let height = self.height(lens)?;
        let chosen = self.rates.iter().find(|(id, _)| *id == lens.id).map(|(_, rate)| *rate);
        let has = |rate: &u8| *rate == AUTO || lens.most_at(*rate).is_some_and(|most| height <= most);
        chosen.filter(has).or(Some(FIRST_RATE).filter(has)).or(Some(AUTO))
    }

    /// Keeps this height for a lens, and nothing of one that is not there any more.
    fn keep_height(&mut self, lens: LensId, height: u16) {
        let heights = std::mem::take(&mut self.heights);
        let other = |(id, _): &(LensId, u16)| *id != lens && self.named(*id).is_some();
        self.heights = heights.into_iter().filter(other).chain([(lens, height)]).collect();
    }

    fn keep_rate(&mut self, lens: LensId, rate: u8) {
        let rates = std::mem::take(&mut self.rates);
        let other = |(id, _): &(LensId, u8)| *id != lens && self.named(*id).is_some();
        self.rates = rates.into_iter().filter(other).chain([(lens, rate)]).collect();
    }
}

/// A phone that has waited since Tether started.
struct Known {
    phone: Fingerprint,
    said: Said,
    can: Can,
    waits: u32,
    left: Option<Instant>,
}

/// What a phone last said of its camera.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Said {
    /// Nothing, as an older one.
    Nothing,
    Off,
    On,
}

/// How a phone stands as the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// An app uses it now.
    InUse,
    /// It can be called.
    Ready,
    /// Its switch is off.
    Off,
    /// Not at home, switched off, or not heard of since Tether started.
    Away,
    /// It waits for the PC and does not speak of a camera, or has no lens: an older one.
    Cannot,
}

/// A paired phone for the PC's settings page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraPhone {
    pub phone: Fingerprint,
    pub name: String,
    pub chosen: bool,
    pub stands: Stands,
    /// `None`: it has never spoken of a camera.
    pub device: Option<Device>,
}

impl CameraPhones {
    /// A wait ends and begins anew all the time; a phone is away only after this.
    pub const AWAY: Duration = Duration::from_secs(4);

    /// `kept`: what [`CameraPhones::kept`] said when Tether ran the last time.
    pub fn new(mut kept: CameraKept) -> Self {
        for device in &mut kept.devices {
            device.lenses = clean(std::mem::take(&mut device.lenses));
        }
        Self { kept, ..Self::default() }
    }

    /// The phone to call.
    pub fn chosen(&self) -> Option<Fingerprint> {
        self.kept.chosen
    }

    /// To be saved when one of the functions below gives `true`.
    pub fn kept(&self) -> &CameraKept {
        &self.kept
    }

    /// What `phone` may hear of the choice: nothing if it does not speak of a camera.
    pub fn chosen_for(&self, phone: Fingerprint) -> Option<Fingerprint> {
        let speaks = self.known(phone).is_some_and(|k| k.said != Said::Nothing);
        self.chosen().filter(|_| speaks)
    }

    fn known(&self, phone: Fingerprint) -> Option<&Known> {
        self.known.iter().find(|k| k.phone == phone)
    }

    /// What is known of `phone`, if it has ever spoken of a camera.
    pub fn device(&self, phone: Fingerprint) -> Option<&Device> {
        self.kept.devices.iter().find(|d| d.phone == phone)
    }

    /// What `phone` can do besides the video, as it said last. Not kept: it says so in every wait.
    /// `None`: it has said nothing of a camera since Tether started.
    pub fn can(&self, phone: Fingerprint) -> Option<Can> {
        self.known(phone).filter(|known| known.said != Said::Nothing).map(|known| known.can)
    }

    /// Changes what is kept of `phone`. `true`: it has changed.
    fn change(&mut self, phone: Fingerprint, what: impl FnOnce(&mut Device)) -> bool {
        let Some(device) = self.kept.devices.iter_mut().find(|d| d.phone == phone) else { return false };
        let before = device.clone();
        what(device);
        *device != before
    }

    /// What `phone` is to send while an app has opened pictures of `app` lines, `fps` a second: never
    /// more than the app takes. `None`: it has told of no lens.
    pub fn info(&self, phone: Fingerprint, app: u16, fps: u8) -> Option<CameraInfo> {
        let device = self.device(phone)?;
        let lens = device.lens()?;
        let height = lens.fit(device.height(lens)?.min(app))?;
        // Some bytes with each picture, so always: a recording that begins changes nothing.
        let (times, view) = (self.can(phone).is_some_and(|can| can.times), self.view_of(phone, lens));
        let info = CameraInfo { times, view, ..CameraInfo::new(lens.id, height) };
        // For an app that takes fewer: the most that it does.
        let fewer = || lens.rates.iter().rev().find(|r| r.fps <= fps && height <= r.most).map(|r| r.fps);
        let rate = device.rate(lens).and_then(|rate| if rate > fps { fewer() } else { Some(rate) });
        Some(rate.filter(|rate| *rate != AUTO).map_or(info, |rate| info.held(rate)))
    }

    fn view_of(&self, phone: Fingerprint, lens: &Lens) -> CameraView {
        let kept = self.views.iter().find(|(p, id, _)| (*p, *id) == (phone, lens.id));
        let view = kept.map_or_else(CameraView::default, |(_, _, view)| *view);
        let (x, y) = if lens.moves { (view.x, view.y) } else { (0, 0) };
        CameraView { zoom: view.zoom.clamp(lens.least, lens.most), x, y }
    }

    /// Zoom and place of the lens in use.
    pub fn view(&self, phone: Fingerprint) -> Option<CameraView> {
        self.device(phone)?.lens().map(|lens| self.view_of(phone, lens))
    }

    /// Another zoom or place for the lens in use, as far as it can: see [`Lens::least`],
    /// `most` and `moves`. Nothing of it is saved.
    pub fn look(&mut self, phone: Fingerprint, view: CameraView) {
        let Some(lens) = self.device(phone).and_then(Device::lens).map(|l| l.id) else { return };
        self.views.retain(|(p, id, _)| (*p, *id) != (phone, lens));
        let (x, y) = (view.x.clamp(-EDGE, EDGE), view.y.clamp(-EDGE, EDGE));
        self.views.push((phone, lens, CameraView { x, y, ..view }));
    }

    /// No app uses the camera any more: the next one begins with whole pictures.
    pub fn off(&mut self) {
        self.views.clear();
    }

    /// Let `phone` change its lens by itself, or not. Nothing if it cannot. The picture stays
    /// about as large and as smooth as it was. `true`: it has changed.
    pub fn use_auto(&mut self, phone: Fingerprint, on: bool) -> bool {
        let before = self.device(phone).and_then(|d| Some((d.lens()?, d.height(d.lens()?)?, d.rate(d.lens()?))));
        let Some((lens, height, rate)) = before else { return false };
        let zoom = lens.total(self.view_of(phone, lens).zoom);
        let changed = self.change(phone, |device| {
            if on && !device.can_auto() {
                return;
            }
            device.auto = on;
            let auto = device.lens().filter(|l| l.kind == LensKind::Auto).map(|l| l.id);
            if let Some(auto) = auto.filter(|auto| device.heights.iter().all(|(id, _)| id != auto)) {
                device.heights.push((auto, height));
            }
            if let (Some(auto), Some(rate)) = (auto.filter(|a| device.rates.iter().all(|(id, _)| id != a)), rate) {
                device.rates.push((auto, rate));
            }
        });
        if changed && on {
            self.look(phone, CameraView { zoom, ..CameraView::default() });
        }
        changed
    }

    /// Whether `phone` would use its front camera.
    pub fn front(&self, phone: Fingerprint) -> Option<bool> {
        self.device(phone)?.lens().map(|l| l.front)
    }

    /// Front or back from now on, with the lens last used there: "Flip", and the phone's own
    /// choice ([`crate::Request::CameraSide`]). Nothing if there is no such lens. `true`: it has
    /// changed.
    pub fn use_side(&mut self, phone: Fingerprint, front: bool) -> bool {
        self.change(phone, |device| {
            if device.lenses.iter().any(|l| l.front == front) {
                device.front = front;
            }
        })
    }

    /// This lens from now on. Nothing if the phone has not told of it. Where the phone changes
    /// the lens by itself, it goes on doing so, and zooms to where this lens begins. `true`: what
    /// is kept has changed.
    pub fn use_lens(&mut self, phone: Fingerprint, lens: LensId) -> bool {
        let Some(device) = self.device(phone) else { return false };
        let one = device.named(lens).filter(|l| l.kind != LensKind::Auto);
        let Some((front, zoom)) = one.map(|l| (l.front, l.zoom)) else { return false };
        if device.auto && device.lenses.iter().any(|l| l.front == front && l.kind == LensKind::Auto) {
            let changed = self.use_side(phone, front);
            self.look(phone, CameraView { zoom, ..CameraView::default() });
            return changed;
        }
        self.change(phone, |device| {
            device.front = front;
            let used = std::mem::take(&mut device.used);
            let other = |id: &LensId| device.named(*id).is_some_and(|l| l.front != front);
            device.used = used.into_iter().filter(other).chain([lens]).collect();
        })
    }

    /// Pictures of this height from that lens from now on. Nothing if the lens has no such ones,
    /// or they are not among [`HEIGHTS`]. If they are too large for the rate that is chosen, it is
    /// [`FIRST_RATE`] again. `true`: it has changed.
    pub fn use_height(&mut self, phone: Fingerprint, lens: LensId, height: u16) -> bool {
        self.change(phone, |device| {
            let Some(one) = device.named(lens).filter(|l| HEIGHTS.contains(&height) && l.sizes.contains(&height))
            else {
                return;
            };
            let rate = device.rates.iter().find(|(id, _)| *id == lens).and_then(|(_, rate)| one.most_at(*rate));
            let too_large = rate.is_some_and(|most| height > most);
            device.keep_height(lens, height);
            if too_large {
                device.keep_rate(lens, FIRST_RATE);
            }
        })
    }

    /// So many pictures a second from that lens from now on, or [`AUTO`]. If its pictures are too large
    /// for that, they are the largest that are not. Nothing if the lens cannot be held at them.
    /// `true`: it has changed.
    pub fn use_rate(&mut self, phone: Fingerprint, lens: LensId, rate: u8) -> bool {
        self.change(phone, |device| {
            let Some(one) = device.named(lens).filter(|l| !l.rates.is_empty()) else { return };
            let most = if rate == AUTO { Some(u16::MAX) } else { one.most_at(rate) };
            let Some(most) = most else { return };
            let too_large = device.height(one).is_some_and(|height| height > most);
            if too_large {
                let height = HEIGHTS.into_iter().rev().find(|h| *h <= most && one.sizes.contains(h));
                device.keep_height(lens, height.unwrap_or(most));
            }
            device.keep_rate(lens, rate);
        })
    }

    /// A wait of `phone` begins, at home. `ready` `None`: it did not speak of a camera.
    /// `true`: what is kept has changed, perhaps which one is chosen.
    pub fn comes(&mut self, phone: Fingerprint, ready: Option<&CameraReady>) -> bool {
        let said = match ready {
            None => Said::Nothing,
            Some(CameraReady { on: false, .. }) => Said::Off,
            Some(CameraReady { on: true, .. }) => Said::On,
        };
        let can = ready.map(|ready| ready.can).unwrap_or_default();
        let before = match self.known.iter_mut().find(|k| k.phone == phone) {
            Some(known) => {
                known.waits += 1;
                known.can = can;
                Some(std::mem::replace(&mut known.said, said))
            }
            None => {
                self.known.push(Known { phone, said, can, waits: 1, left: None });
                None
            }
        };
        let told = ready.is_some_and(|ready| {
            let new = self.device(phone).is_none();
            if new {
                self.kept.devices.push(Device::new(phone));
            }
            let other = self.change(phone, |device| {
                device.tablet = ready.tablet;
                if device.lenses != ready.lenses {
                    device.lenses.clone_from(&ready.lenses);
                }
            });
            new || other
        });
        let choose = said == Said::On
            && match before {
                // It was turned on.
                Some(Said::Off) => true,
                // It may have been on for long, so it takes nobody's place.
                None | Some(Said::Nothing) => self.chosen().is_none(),
                Some(Said::On) => false,
            };
        (choose && self.pick(phone)) || told
    }

    /// That wait is over.
    pub fn goes(&mut self, phone: Fingerprint, now: Instant) {
        if let Some(known) = self.known.iter_mut().find(|k| k.phone == phone) {
            known.waits = known.waits.saturating_sub(1);
            known.left = Some(now);
        }
    }

    /// The person picked this one on the PC. It must be paired. `true`: the choice has changed.
    pub fn pick(&mut self, phone: Fingerprint) -> bool {
        self.kept.chosen.replace(phone) != Some(phone)
    }

    /// It was removed from Tether. If it was the chosen one, none is, unless the switch is on
    /// on exactly one other. `true`: what is kept has changed.
    pub fn forget(&mut self, phone: Fingerprint) -> bool {
        self.known.retain(|k| k.phone != phone);
        self.views.retain(|(p, _, _)| *p != phone);
        let many = self.kept.devices.len();
        self.kept.devices.retain(|d| d.phone != phone);
        if self.chosen() != Some(phone) {
            return self.kept.devices.len() != many;
        }
        let on: Vec<_> = self.known.iter().filter(|k| k.said == Said::On).map(|k| k.phone).collect();
        self.kept.chosen = if let [only] = on[..] { Some(only) } else { None };
        true
    }

    /// How everyone stands who has spoken since Tether started, and when that changes by itself.
    pub fn all(&self, now: Instant) -> (Vec<(Fingerprint, Stands)>, Option<Instant>) {
        let all = self.known.iter().map(|k| (k.phone, self.how(k.phone, now))).collect();
        let away = |k: &Known| k.left.filter(|_| k.waits == 0).map(|left| left + Self::AWAY);
        (all, self.known.iter().filter_map(away).filter(|at| *at > now).min())
    }

    /// How the chosen one stands, for the words in the picture. `None`: none is chosen.
    /// Whether an app uses it is for the caller to know.
    pub fn stands(&self, now: Instant) -> Option<Stands> {
        self.chosen().map(|chosen| self.how(chosen, now))
    }

    fn how(&self, phone: Fingerprint, now: Instant) -> Stands {
        match self.known(phone) {
            Some(Known { said: Said::Off, .. }) => Stands::Off,
            Some(known) if known.waits > 0 || known.left.is_some_and(|left| now < left + Self::AWAY) => {
                if known.said == Said::On && self.front(phone).is_some() {
                    Stands::Ready
                } else {
                    Stands::Cannot
                }
            }
            _ => Stands::Away,
        }
    }

    /// Those of the `paired` phones that can be the camera, or may be able to: one that waits
    /// without speaking of a camera is left out, unless it is the chosen one. `using`: the one
    /// whose video an app shows now.
    pub fn list(&self, paired: &[PairedPhone], using: Option<Fingerprint>, now: Instant) -> Vec<CameraPhone> {
        let look = |p: &PairedPhone| {
            let phone = p.fingerprint;
            let known = self.known(phone);
            let chosen = self.chosen() == Some(phone);
            (chosen || known.is_none_or(|k| k.said != Said::Nothing)).then(|| CameraPhone {
                phone,
                name: p.name.clone(),
                chosen,
                stands: if using == Some(phone) { Stands::InUse } else { self.how(phone, now) },
                device: self.device(phone).cloned(),
            })
        };
        paired.iter().filter_map(look).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_come_back_however_they_are_cut() {
        let all = [
            Packet::Look { turn: 3, front: true, warm: 2 },
            Packet::Picture { key: true, data: vec![7; 70_000] },
            Packet::Beat,
            Packet::Picture { key: false, data: vec![1] },
            Packet::End(CameraNo::InUse),
        ];
        let wire: Vec<u8> = all.iter().flat_map(Packet::to_bytes).collect();
        for cut in [1, 3, 5, 4096, wire.len()] {
            let (mut parts, mut got) = (Assembler::default(), Vec::new());
            for piece in wire.chunks(cut) {
                parts.push(piece);
                while let Some(packet) = parts.next_packet().unwrap() {
                    got.push(packet);
                }
            }
            assert_eq!(got, all, "in pieces of {cut}");
        }
    }

    #[test]
    fn the_bytes_on_the_wire() {
        let picture = |key| Packet::Picture { key, data: vec![9, 8] }.to_bytes();
        assert_eq!((picture(false), picture(true)), (vec![0, 0, 0, 2, 1, 9, 8], vec![0, 0, 0, 2, 2, 9, 8]));
        assert_eq!(Packet::Look { turn: 2, front: false, warm: 1 }.to_bytes(), [0, 0, 0, 3, 3, 2, 0, 1]);
        assert_eq!(Packet::Beat.to_bytes(), [0, 0, 0, 0, 4]);
        for (why, byte) in [
            (CameraNo::Off, b'o'),
            (CameraNo::Touch, b't'),
            (CameraNo::InUse, b'u'),
            (CameraNo::Stopped, b's'),
            (CameraNo::TooHot, b'h'),
            (CameraNo::Failed, b'f'),
        ] {
            assert_eq!(Packet::End(why).to_bytes(), [0, 0, 0, 1, 5, byte]);
            assert_eq!(Packet::from_parts(END, &[byte]), Some(Packet::End(why)));
        }
        assert_eq!(Packet::from_parts(END, b"?"), Some(Packet::End(CameraNo::Failed)), "of a later phone");
        assert_eq!(Packet::Time(258).to_bytes(), [0, 0, 0, 8, 6, 0, 0, 0, 0, 0, 0, 1, 2]);
        let sound = Packet::Sound { time: 258, data: vec![9, 8] };
        assert_eq!(sound.to_bytes(), [0, 0, 0, 10, 7, 0, 0, 0, 0, 0, 0, 1, 2, 9, 8]);
        let none = Packet::Sound { time: 258, data: vec![] };
        assert_eq!(none.to_bytes(), [0, 0, 0, 8, 7, 0, 0, 0, 0, 0, 0, 1, 2]);
        for (why, byte) in [(PhotoNo::Busy, b'b'), (PhotoNo::Failed, b'f'), (PhotoNo::Lost, b'l')] {
            let no = Packet::NoPhoto { photo: 3, why };
            assert_eq!(no.to_bytes(), [0, 0, 0, 9, 8, 0, 0, 0, 0, 0, 0, 0, 3, byte]);
        }
        let later = Packet::from_parts(NO_PHOTO, &[0, 0, 0, 0, 0, 0, 0, 3, b'?']);
        assert_eq!(later, Some(Packet::NoPhoto { photo: 3, why: PhotoNo::Failed }));
        for packet in [Packet::Time(u64::MAX), sound, none, Packet::NoPhoto { photo: u64::MAX, why: PhotoNo::Lost }] {
            let bytes = packet.to_bytes();
            assert!(packet.is_valid());
            assert_eq!(Packet::from_parts(bytes[4], &bytes[HEAD..]), Some(packet));
        }
    }

    #[test]
    fn a_length_that_cannot_be_is_refused_before_anything_is_kept() {
        let head = |length: u32, kind: u8| {
            let mut head = length.to_be_bytes().to_vec();
            head.push(kind);
            head
        };
        for (length, kind) in [
            (MAX_PICTURE as u32 + 1, KEY),
            (u32::MAX, DELTA),
            (0, DELTA),
            (2, LOOK),
            (1, BEAT_KIND),
            (0, END),
            (7, TIME),
            (9, TIME),
            (7, SOUND),
            (8 + MAX_SOUND as u32 + 1, SOUND),
            (8, NO_PHOTO),
            (10, NO_PHOTO),
            (5, 9),
            (0, 0),
        ] {
            let mut parts = Assembler::default();
            parts.push(&head(length, kind));
            assert_eq!(parts.next_packet().unwrap_err().kind(), io::ErrorKind::InvalidData, "{length} of kind {kind}");
        }
        // There are only four quarter turns, two cameras and three warmths.
        for look in [[4, 0, 0], [0, 2, 0], [0, 0, 3]] {
            let mut parts = Assembler::default();
            parts.push(&head(3, LOOK));
            parts.push(&look);
            assert!(parts.next_packet().is_err(), "{look:?}");
        }
        let mut parts = Assembler::default();
        parts.push(&head(MAX_PICTURE as u32, KEY));
        assert_eq!(parts.next_packet().unwrap(), None, "the largest one is waited for");
    }

    #[test]
    fn a_long_call_does_not_pile_up() {
        let picture = Packet::Picture { key: false, data: vec![1; 20_000] }.to_bytes();
        let mut parts = Assembler::default();
        for _ in 0..1000 {
            parts.push(&picture);
            assert!(parts.next_packet().unwrap().is_some());
            assert!(parts.next_packet().unwrap().is_none());
        }
        assert!(parts.bytes.capacity() < 4 * picture.len(), "{}", parts.bytes.capacity());
    }

    #[test]
    fn a_picture_is_never_printed() {
        let text = format!("{:?}", Packet::Picture { key: true, data: b"secret".to_vec() });
        assert_eq!(text, "Picture { key: true, bytes: 6 }");
    }

    #[test]
    fn an_hour_stays_within_the_plan() {
        let gb = |height| f64::from(bitrate(height)) * 3600.0 / 8e9;
        assert!((1.7..=1.9).contains(&gb(720)) && (3.5..=3.7).contains(&gb(1080)) && gb(2160) < 13.0);
        assert_eq!(HEIGHTS.map(|h| bitrate(h) / 1_000_000), [1, 2, 4, 8, 14, 28]);
        assert_eq!([60, 30, 24, 15, 5].map(window), [24, 12, 9, 6, 4]);
    }

    /// Fewer pictures need fewer bits, but each has more to tell of what has moved meanwhile.
    #[test]
    fn fewer_pictures_are_fewer_bits_and_none_is_worse() {
        for height in HEIGHTS {
            let whole = CameraInfo::new(id("0"), height);
            assert_eq!((whole.fps, whole.steady, whole.bitrate), (30, false, bitrate(height)));
            assert_eq!(whole.held(30), CameraInfo { steady: true, ..whole });
            let each = |rate: u8| f64::from(whole.held(rate).bitrate) / f64::from(rate);
            assert!(each(15) > each(24) && each(24) > each(30), "{height}");
            let bits = RATES.map(|rate| whole.held(rate).bitrate);
            assert!(bits.is_sorted() && bits[3] <= MAX_BITRATE, "{height}");
        }
        let small = CameraInfo::new(id("0"), 720);
        assert_eq!(RATES.map(|rate| small.held(rate).bitrate), [2_400_000, 3_400_000, 4_000_000, 6_000_000]);
    }

    #[test]
    fn a_phone_hears_of_a_call_once_and_of_its_end() {
        let call = CameraCall::new(7, &CameraInfo::new(id("0"), 720));
        let ready = |on, seen| CameraReady { on, seen, ..CameraReady::default() };
        assert_eq!(ready(true, 0).news(Some(call)), Some(call));
        assert_eq!(ready(true, 7).news(Some(call)), None);
        assert_eq!(ready(true, 7).news(None), Some(CameraCall::default()));
        assert_eq!(ready(true, 0).news(None), None);
        // Its switch is off: nobody calls it.
        assert_eq!(ready(false, 0).news(Some(call)), None);
        assert_eq!(ready(false, 7).news(None), None);
    }

    #[test]
    fn only_sizes_of_sixteen_to_nine() {
        let call = |width, height, fps| CameraCall { call: 7, width, height, fps, steady: false, lens: Some(id("0")) };
        let small = call(1280, 720, 30);
        for rate in RATES {
            let held = CameraCall { steady: true, ..call(1920, 1080, rate) };
            assert_eq!(held.fit(), held);
        }
        assert_eq!(CameraCall { steady: true, ..call(1920, 1080, 29) }.fit(), small, "as from a PC of before");
        for known in [small, call(640, 360, 30), call(960, 540, 30), call(1920, 1080, 30), call(2560, 1440, 30)] {
            assert_eq!(known.fit(), known);
        }
        for known in [call(3840, 2160, 30), call(7680, 4320, 30), CameraCall::default()] {
            assert_eq!(known.fit(), known);
        }
        for odd in [
            call(0, 0, 0),
            call(u16::MAX, u16::MAX, 255),
            call(1280, 720, 50),
            call(720, 1280, 30),
            call(1282, 721, 30),
        ] {
            assert_eq!(odd.fit(), small, "{odd:?}");
        }
        let info = CameraInfo::new(id("0"), 720);
        assert_eq!((info.width, info.bitrate), (1280, 4_000_000));
        assert!(info.is_valid() && RATES.iter().all(|rate| info.held(*rate).is_valid()));
        for odd in [
            CameraInfo { bitrate: 0, ..info },
            CameraInfo { bitrate: MAX_BITRATE + 1, ..info },
            CameraInfo { width: 1920, ..info },
            CameraInfo { fps: 0, ..info },
            CameraInfo { fps: 25, ..info },
            CameraInfo { fps: 120, steady: true, ..info },
        ] {
            assert!(!odd.is_valid(), "{odd:?}");
        }
    }

    #[test]
    fn the_name_of_a_lens_is_short() {
        for good in ["0", "0/5", "1234567890123456"] {
            assert_eq!(LensId::new(good).unwrap().as_str(), good);
            assert_eq!(serde_json::to_string(&id(good)).unwrap(), format!("{good:?}"));
        }
        for bad in ["", "12345678901234567", "a b", "\u{e4}", "\n"] {
            assert_eq!(LensId::new(bad), None, "{bad:?}");
            assert!(serde_json::from_value::<LensId>(bad.into()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn what_a_phone_tells_of_its_lenses_is_sifted() {
        let odd = lens("a", false, LensKind::Main, 100, &[1080, 720, 720, 0, 719, 2160, 100, 4320, 65_535]);
        let sizes: Vec<u16> = (20..=60).map(|i| i * 18).collect();
        let told = vec![
            odd,
            lens("a", true, LensKind::Front, 100, &[720]),
            lens("b", true, LensKind::Front, 100, &[]),
            lens("c", true, LensKind::Front, 0, &[720]),
            lens("d", true, LensKind::Front, 100, &sizes),
        ];
        let good = clean(told);
        assert_eq!(good.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["a", "d"]);
        assert_eq!(good[0].sizes, [720, 1080, 2160, 4320]);
        assert_eq!(good[1].sizes.len(), MAX_SIZES);
        assert_eq!(clean(good.clone()), good);
        // Rates that are not offered, and a phone that tells of none.
        let told = |rates: &[(u8, u16)]| {
            let rates = rates.iter().map(|(fps, most)| Rate { fps: *fps, most: *most }).collect();
            let rates = clean(vec![Lens { rates, ..front() }]).remove(0).rates;
            rates.iter().map(|r| (r.fps, r.most)).collect::<Vec<_>>()
        };
        let odd = [(60, 720), (30, 1080), (10, 1080), (24, 360), (15, 1080), (24, 1080), (0, 1080), (255, 1080)];
        assert_eq!(told(&odd), [(15, 1080), (24, 1080), (30, 1080), (60, 720)]);
        assert_eq!((told(&[(10, 1080), (60, 359)]), told(&[])), (vec![], vec![]), "60 is for none of its sizes");
        let many = (0..20).map(|i| lens(&i.to_string(), false, LensKind::Main, 100, &[720])).collect();
        assert_eq!(clean(many).len(), MAX_LENSES);
    }

    /// The words of the PC, cut anywhere.
    #[test]
    fn a_word_in_pieces_is_put_together() {
        let (first, other) = (CameraInfo::new(id("0"), 720), CameraInfo::new(id("0/5"), 2160));
        let wire: Vec<u8> = [
            &[SHOWN, b'?', WANT_KEY][..],
            &word(USE, &other),
            &PhotoAsk { photo: 3, call: 7 }.to_bytes(),
            &[HERE, STOP],
        ]
        .concat();
        for cut in [1, 2, 3, 7, wire.len()] {
            let (mut words, mut got) = (Words::new(first), Vec::new());
            for piece in wire.chunks(cut) {
                got.extend(words.understand(piece).unwrap());
            }
            assert_eq!(got, [SHOWN, WANT_KEY, USE, PHOTO, HERE, STOP], "in pieces of {cut}");
            assert_eq!(words.photo, Some(PhotoAsk { photo: 3, call: 7 }));
            assert_eq!(words.info, other);
        }
        let odd_rate = word(USE, &CameraInfo { fps: 99, ..first });
        for odd in [&[USE, 0][..], &[USE, 2, b'{', b'}'], &[PHOTO, 0], &[PHOTO, 2, b'{', b'}'], &odd_rate] {
            assert!(Words::new(first).understand(odd).is_err(), "{odd:?}");
        }
    }

    /// Dragging says little, and the last place is never lost.
    #[test]
    fn only_the_newest_place_is_told() {
        let (start, info) = (Instant::now(), CameraInfo::new(id("0"), 720));
        let at = |zoom, x| CameraInfo { view: CameraView { zoom, x, y: 0 }, ..info };
        let (mut told, mut phone, mut words) = (Told::new(info), Words::new(info), Vec::new());
        assert!(told.say(info, start).is_empty());
        // A second of dragging, looked at every 5 ms.
        for i in 0..200u64 {
            let bytes = told.say(at(300, i as i16), start + Duration::from_millis(5 * i));
            assert!(bytes.len() < 200);
            words.extend(phone.understand(&bytes).unwrap());
        }
        assert_eq!(words, [VIEW; 20]);
        assert_ne!(phone.info, at(300, 199));
        let bytes = told.say(at(300, 199), start + Duration::from_millis(1045));
        phone.understand(&bytes).unwrap();
        assert_eq!(phone.info, at(300, 199));
        // Another lens, size or rate does not wait, and has the place with it.
        for other in [CameraInfo { lens: id("2"), ..at(200, 7) }, at(200, 7).held(24), at(200, 7).held(30)] {
            let bytes = told.say(other, start + Duration::from_millis(1046));
            assert_eq!((phone.understand(&bytes).unwrap(), phone.info), (vec![USE], other));
        }
        // Sound and times are no other camera, so the picture goes on.
        let sounds = CameraInfo { sound: true, times: true, ..at(200, 7).held(30) };
        let bytes = told.say(sounds, start + Duration::from_millis(1200));
        assert_eq!((phone.understand(&bytes).unwrap(), phone.info), (vec![VIEW], sounds));
        // The longest there can be goes into its one byte of length.
        let view = CameraView { zoom: MAX_AUTO_ZOOM, x: -EDGE, y: -EDGE };
        let long = CameraInfo::new(id("1234567890123456"), 4320).held(30);
        let long = word(USE, &CameraInfo { view, times: true, sound: true, bitrate: MAX_BITRATE, ..long });
        assert_eq!(usize::from(long[1]), long.len() - 2);
        let long = PhotoAsk { photo: u64::MAX, call: u64::MAX }.to_bytes();
        assert_eq!(usize::from(long[1]), long.len() - 2);
        for view in [
            CameraView { zoom: 0, x: 0, y: 0 },
            CameraView { zoom: MAX_AUTO_ZOOM + 1, x: 0, y: 0 },
            CameraView { zoom: 100, x: 1001, y: 0 },
            CameraView { zoom: 100, x: 0, y: -1001 },
        ] {
            assert!(!CameraInfo { view, ..info }.is_valid(), "{view:?}");
        }
    }

    /// What is under the pointer stays there, however the phone is held.
    #[test]
    fn the_picture_goes_with_the_pointer() {
        /// Where a place of the lens's picture (0 to 1) is seen.
        fn seen(view: CameraView, (x, y): (f64, f64), turn: u8, mirrored: bool) -> (f64, f64) {
            let zoom = f64::from(view.zoom) / 100.0;
            let middle = |place: i16| 0.5 + f64::from(place) / 1000.0 * (1.0 - 1.0 / zoom) / 2.0;
            let (mut x, mut y) = ((x - middle(view.x)) * zoom + 0.5, (y - middle(view.y)) * zoom + 0.5);
            for _ in 0..turn {
                (x, y) = (1.0 - y, x);
            }
            (if mirrored { 1.0 - x } else { x }, y)
        }
        let before = CameraView { zoom: 400, x: 100, y: -200 };
        for turn in 0..4 {
            for mirrored in [false, true] {
                let after = before.dragged(0.25, -0.1, turn, mirrored);
                let (a, b) = (seen(before, (0.5, 0.5), turn, mirrored), seen(after, (0.5, 0.5), turn, mirrored));
                assert!((b.0 - a.0 - 0.25).abs() < 0.002 && (b.1 - a.1 + 0.1).abs() < 0.002, "{turn} {mirrored}");
            }
        }
        // Not beyond the edges, and not at all when all of it is seen.
        assert_eq!(before.dragged(9.0, -9.0, 0, false), CameraView { zoom: 400, x: -1000, y: 1000 });
        let whole = CameraView::default();
        assert_eq!(whole.dragged(0.5, 0.5, 0, false), whole);
    }

    #[test]
    fn zooming_keeps_the_middle_and_the_frame_shows_the_part() {
        let view = CameraView { zoom: 400, x: 500, y: -1000 };
        // 4x: a quarter wide; its middle is at 0.6875 of the width.
        assert_eq!(view.part(0), [563, 0, 250, 250]);
        // Upright, turned to the right: what was above is on the right.
        assert_eq!(view.part(1), [750, 563, 250, 250]);
        assert_eq!(view.part(3), [0, 188, 250, 250]);
        let nearer = view.zoomed(800);
        let [left, _, wide, _] = nearer.part(0);
        assert!((left + wide / 2).abs_diff(688) <= 1, "{left} {wide}");
        // Out again: no further than the edge.
        assert_eq!(view.zoomed(200).part(0), [438, 0, 500, 500]);
        assert_eq!(view.zoomed(100), CameraView::default());
        assert_eq!(CameraView { zoom: 60, x: 0, y: 0 }.part(0), [0, 0, 1000, 1000]);
    }

    fn auto() -> Lens {
        Lens { least: 60, most: 2000, moves: false, ..lens("a", false, LensKind::Auto, 100, &[720, 1080]) }
    }

    #[test]
    fn the_person_sees_the_total() {
        let tele = lens("3", false, LensKind::Tele, 300, &[720]);
        assert_eq!((tele.total(100), tele.total(200), tele.total(800)), (300, 600, 2400));
        assert_eq!((tele.zoom_for(600), tele.zoom_for(100), tele.zoom_for(u16::MAX)), (200, 100, 800));
        let wide = lens("2", false, LensKind::Wide, 60, &[720]);
        for total in [60, 75, 90, 120, 480] {
            assert!(wide.total(wide.zoom_for(total)).abs_diff(total) <= 1, "{total}");
        }
        assert_eq!((auto().total(60), auto().zoom_for(60)), (60, 60));
    }

    #[test]
    fn zoom_and_place_are_of_a_lens_until_the_camera_goes_off() {
        let mut still = back()[1].clone();
        (still.moves, still.most) = (false, 300);
        let mut phones = with(vec![front(), back()[0].clone(), still]);
        let view = |zoom, x, y| CameraView { zoom, x, y };
        let sent = |phones: &CameraPhones| phones.info(A, 720, 30).unwrap().view;
        phones.look(A, view(250, 500, -2000));
        assert_eq!(sent(&phones), view(250, 500, -1000));
        // Another lens begins with the whole picture; this one cannot go off the middle.
        phones.use_lens(A, id("0"));
        assert_eq!(sent(&phones), view(100, 0, 0));
        phones.look(A, view(5000, 500, 500));
        assert_eq!((sent(&phones), phones.view(A)), (view(300, 0, 0), Some(view(300, 0, 0))));
        phones.look(A, view(0, 0, 0));
        assert_eq!(sent(&phones), view(100, 0, 0));
        phones.use_side(A, true);
        assert_eq!(sent(&phones), view(250, 500, -1000));
        // Nothing of it is saved.
        assert!(!serde_json::to_string(phones.kept()).unwrap().contains("250"));
        phones.off();
        assert_eq!(sent(&phones), view(100, 0, 0));
        phones.look(B, view(200, 0, 0));
        assert_eq!(phones.view(B), None);
    }

    #[test]
    fn the_phone_changes_the_lens_by_itself() {
        let mut phones = with([vec![auto(), front()], back().to_vec()].concat());
        assert!(!phones.use_auto(A, true), "not in front");
        phones.use_side(A, false);
        assert_eq!(sends(&phones, 2160), Some(("0", 720)), "off at first");
        // As near as it was, and as sharp as it can.
        phones.use_lens(A, id("0"));
        phones.use_height(A, id("0"), 1440);
        phones.look(A, CameraView { zoom: 300, x: 500, y: 0 });
        assert!(phones.device(A).unwrap().can_auto() && phones.use_auto(A, true) && !phones.use_auto(A, true));
        let info = phones.info(A, 2160, 30).unwrap();
        assert_eq!((info.lens, info.height), (id("a"), 1080));
        assert_eq!(info.view, CameraView { zoom: 300, x: 0, y: 0 });
        phones.look(A, CameraView { zoom: 60, x: 500, y: 0 });
        assert_eq!(phones.view(A), Some(CameraView { zoom: 60, x: 0, y: 0 }));
        // In front there is no such thing; the switch stays as it is for the back.
        phones.use_side(A, true);
        assert!(!phones.device(A).unwrap().can_auto());
        assert_eq!(sends(&phones, 720), Some(("1", 720)));
        phones.use_side(A, false);
        assert_eq!(phones.info(A, 720, 30).unwrap().lens, id("a"));
        // It is no lens to choose. Choosing one goes to its zoom.
        assert!(!phones.use_lens(A, id("a")));
        assert!(!phones.use_lens(A, id("3")));
        assert_eq!(phones.info(A, 720, 30).unwrap().view.zoom, 1000);
        assert_eq!(phones.info(A, 720, 30).unwrap().lens, id("a"));
        phones.use_side(A, true);
        assert!(phones.use_lens(A, id("0")), "the other side");
        assert_eq!(phones.view(A), Some(CameraView { zoom: 100, x: 0, y: 0 }));
        assert!(phones.use_auto(A, false) && phones.use_lens(A, id("3")));
        assert_eq!(sends(&phones, 720), Some(("3", 540)));
        assert!(phones.use_auto(A, true) && phones.use_auto(A, false));
        assert_eq!(sends(&phones, 720), Some(("3", 540)));
        // A phone that tells of nothing else.
        assert_eq!(with(vec![auto()]).info(A, 720, 30).unwrap().lens, id("a"));
    }

    #[test]
    fn what_a_lens_can_do_has_limits() {
        let told = |kind, least, most| {
            let one = Lens { least, most, moves: true, ..lens("0", false, kind, 100, &[720]) };
            let one = clean(vec![one]).remove(0);
            (one.least, one.most, one.moves)
        };
        assert_eq!(told(LensKind::Main, 60, 9999), (100, 800, true));
        assert_eq!(told(LensKind::Main, 100, 0), (100, 100, true));
        assert_eq!(told(LensKind::Auto, 60, 9999), (60, 3000, false));
        assert_eq!(told(LensKind::Auto, 0, 0), (20, 100, false));
        let short = r#"{"id":"0","front":false,"kind":"main","zoom":100,"sizes":[720]}"#;
        let short: Lens = serde_json::from_str(short).unwrap();
        assert_eq!((short.least, short.most, short.moves), (100, 100, false));
        assert!(short.rates.is_empty() && !serde_json::to_string(&short).unwrap().contains("rates"));
    }

    /// The lens with these rates, as its phone tells them.
    fn at_rates(name: &str, rates: &[u8]) -> Lens {
        let most = |fps| if fps == 60 { 1080 } else { 2160 };
        let rates = rates.iter().map(|fps| Rate { fps: *fps, most: most(*fps) }).collect();
        Lens { rates, ..lens(name, false, LensKind::Main, 100, &[720, 1080, 2160]) }
    }

    fn rate_of(phones: &CameraPhones) -> (u8, bool) {
        let info = phones.info(A, 2160, 60).unwrap();
        (info.fps, info.steady)
    }

    #[test]
    fn sixty_and_the_largest_pictures_take_turns() {
        let mut phones = with(vec![at_rates("0", &[15, 24, 30, 60])]);
        let sent = |phones: &CameraPhones, app, fps| {
            let info = phones.info(A, app, fps).unwrap();
            (info.height, info.fps)
        };
        phones.use_rate(A, id("0"), 60);
        assert_eq!(sent(&phones, 2160, 60), (720, 60), "what fits stays");
        phones.use_height(A, id("0"), 2160);
        assert_eq!(sent(&phones, 2160, 60), (2160, 30));
        // For good: a smaller one does not bring it back.
        phones.use_height(A, id("0"), 1080);
        assert_eq!(sent(&phones, 2160, 60), (1080, 30));
        phones.use_height(A, id("0"), 2160);
        assert!(phones.use_rate(A, id("0"), 60));
        assert_eq!(sent(&phones, 2160, 60), (1080, 60), "the best that can do it");
        assert_eq!(phones.info(A, 2160, 60).unwrap().bitrate, 12_000_000);
        // An app that takes 30 gets 30, and it stays chosen.
        assert_eq!((sent(&phones, 2160, 30), sent(&phones, 720, 60)), ((1080, 30), (720, 60)));
        assert!(phones.info(A, 2160, 30).unwrap().steady);
        // The others can do all of them.
        phones.use_height(A, id("0"), 2160);
        for rate in [15, 24, AUTO] {
            phones.use_rate(A, id("0"), rate);
            assert_eq!(sent(&phones, 2160, 30), (2160, if rate == AUTO { 30 } else { rate }));
        }
        // It does so many only in sizes that are not offered by themselves.
        let odd = Lens { rates: vec![Rate { fps: 60, most: 900 }], sizes: vec![900, 1080], ..at_rates("0", &[]) };
        let mut phones = with(vec![odd]);
        phones.use_height(A, id("0"), 1080);
        phones.use_rate(A, id("0"), 60);
        assert_eq!((sent(&phones, 2160, 60), sent(&phones, 2160, 30)), ((900, 60), (900, 30)));
        assert!(!phones.info(A, 2160, 30).unwrap().steady, "it told of no 30");
    }

    #[test]
    fn each_lens_keeps_its_rate() {
        let wide = Lens { kind: LensKind::Wide, zoom: 60, ..at_rates("2", &[15, 30]) };
        let mut phones = with(vec![at_rates("0", &[15, 24, 30]), wide]);
        assert_eq!(rate_of(&phones), (30, true), "held at 30 until something is chosen");
        assert!(phones.use_rate(A, id("0"), 24) && !phones.use_rate(A, id("0"), 24));
        assert_eq!((rate_of(&phones), phones.info(A, 720, 30).unwrap().bitrate), ((24, true), 3_400_000));
        phones.use_lens(A, id("2"));
        assert_eq!(rate_of(&phones), (30, true));
        // Not of that lens, not one that is offered, not a lens, not a phone.
        assert!(!phones.use_rate(A, id("2"), 24) && !phones.use_rate(A, id("2"), 60));
        assert!(!phones.use_rate(A, id("9"), 15) && !phones.use_rate(B, id("2"), 15));
        assert!(phones.use_rate(A, id("2"), AUTO));
        assert_eq!(rate_of(&phones), (30, false), "as it was before there was a choice");
        phones.use_lens(A, id("0"));
        assert_eq!(rate_of(&phones), (24, true));
        // After a restart too.
        let kept = serde_json::to_string(phones.kept()).unwrap();
        let mut phones = CameraPhones::new(serde_json::from_str(&kept).unwrap());
        assert_eq!(rate_of(&phones), (24, true));
        // That lens has it no more: 30, or what there is.
        let told = |rates: &[u8]| CameraReady { on: true, lenses: vec![at_rates("0", rates)], ..Default::default() };
        phones.comes(A, Some(&told(&[15, 30])));
        assert_eq!(rate_of(&phones), (30, true));
        phones.comes(A, Some(&told(&[15])));
        assert_eq!(rate_of(&phones), (30, false));
        phones.comes(A, Some(&told(&[15, 24, 30])));
        assert_eq!(rate_of(&phones), (24, true), "it is back");
    }

    /// Phone 0.16.0 throws away any other rate, and its camera.json is there already.
    #[test]
    fn a_phone_that_tells_no_rate_is_asked_as_before() {
        let mut phones = with(vec![at_rates("0", &[])]);
        assert!(!phones.use_rate(A, id("0"), 15) && !phones.use_rate(A, id("0"), AUTO));
        let device = phones.device(A).unwrap();
        assert_eq!(device.rate(device.lens().unwrap()), None);
        let info = phones.info(A, 720, 60).unwrap();
        let said = [serde_json::to_string(&info).unwrap(), serde_json::to_string(&CameraCall::new(7, &info)).unwrap()];
        assert!(said.iter().all(|s| s.contains(r#""fps":30"#) && !s.contains("steady")), "{said:?}");
        // An older app on a phone that told them once.
        let mut phones = with(vec![at_rates("0", &[15, 24, 30])]);
        phones.use_rate(A, id("0"), 15);
        phones.comes(A, Some(&CameraReady { on: true, lenses: vec![at_rates("0", &[])], ..Default::default() }));
        assert_eq!((rate_of(&phones), phones.info(A, 720, 30).unwrap().bitrate), ((30, false), 4_000_000));
        // What PC 0.19.0 has saved: nobody has to choose anew.
        let kept = concat!(
            r#"{"chosen":"0101010101010101010101010101010101010101010101010101010101010101","devices":[{"phone":"#,
            r#""0101010101010101010101010101010101010101010101010101010101010101","tablet":false,"lenses":[{"id":"0","#,
            r#""front":false,"kind":"main","zoom":100,"least":100,"most":800,"moves":true,"sizes":[720,1080]}],"#,
            r#""front":false,"auto":false,"used":["0"],"heights":[["0",1080]]}]}"#
        );
        let phones = CameraPhones::new(serde_json::from_str(kept).unwrap());
        let info = phones.info(A, 2160, 30).unwrap();
        assert_eq!((phones.chosen(), info.height, info.fps, info.steady), (Some(A), 1080, 30, false));
        assert_eq!(serde_json::to_string(phones.kept()).unwrap(), kept, "and PC 0.19.0 reads what is saved now");
    }

    #[test]
    fn all_lenses_together_begin_with_the_rate_of_the_last() {
        let all = Lens { rates: at_rates("a", &[15, 24, 30]).rates, ..auto() };
        let mut phones = with(vec![at_rates("0", &[15, 24, 30]), all]);
        phones.use_rate(A, id("0"), 15);
        phones.use_auto(A, true);
        assert_eq!((phones.info(A, 720, 30).unwrap().lens, rate_of(&phones)), (id("a"), (15, true)));
        phones.use_rate(A, id("a"), 24);
        phones.use_auto(A, false);
        assert_eq!(rate_of(&phones), (15, true));
        phones.use_auto(A, true);
        assert_eq!(rate_of(&phones), (24, true));
    }

    fn id(text: &str) -> LensId {
        LensId::new(text).unwrap()
    }

    fn lens(name: &str, front: bool, kind: LensKind, zoom: u16, sizes: &[u16]) -> Lens {
        let (sizes, rates) = (sizes.into(), vec![]);
        Lens { id: id(name), front, kind, zoom, least: 100, most: 800, moves: true, sizes, rates }
    }

    fn front() -> Lens {
        lens("1", true, LensKind::Front, 100, &[360, 720, 1080])
    }

    fn back() -> [Lens; 3] {
        [
            lens("2", false, LensKind::Wide, 60, &[1080]),
            lens("0", false, LensKind::Main, 100, &[360, 540, 720, 1080, 1440, 2160, 4320]),
            lens("3", false, LensKind::Tele, 1000, &[360, 540]),
        ]
    }

    /// What one with these lenses is to send.
    fn with(lenses: Vec<Lens>) -> CameraPhones {
        let mut phones = CameraPhones::default();
        phones.comes(A, Some(&CameraReady { on: true, lenses, ..CameraReady::default() }));
        phones
    }

    fn sends(phones: &CameraPhones, app: u16) -> Option<(&'static str, u16)> {
        let info = phones.info(A, app, 30)?;
        let known = ["0", "1", "2", "3"].into_iter().find(|n| id(n) == info.lens)?;
        Some((known, info.height))
    }

    #[test]
    fn never_more_than_was_chosen_or_the_app_takes() {
        let mut phones = with([vec![front()], back().to_vec()].concat());
        assert_eq!(sends(&phones, 2160), Some(("1", 720)), "until something is chosen");
        assert!(phones.use_lens(A, id("0")));
        assert!(phones.use_height(A, id("0"), 2160) && !phones.use_height(A, id("0"), 2160));
        for (app, sent) in [(2160, 2160), (1080, 1080), (360, 360), (100, 360), (1000, 720)] {
            assert_eq!(sends(&phones, app), Some(("0", sent)), "{app}");
        }
        // Not among what the PC offers, not of that lens, and not a lens.
        assert!(!phones.use_height(A, id("0"), 4320) && !phones.use_height(A, id("2"), 2160));
        assert!(!phones.use_lens(A, id("9")) && !phones.use_lens(B, id("0")) && !phones.use_height(A, id("9"), 720));
        // A lens that cannot do 720: the next smaller, or else its smallest.
        phones.use_lens(A, id("3"));
        assert_eq!(sends(&phones, 2160), Some(("3", 540)));
        phones.use_lens(A, id("2"));
        assert_eq!(sends(&phones, 720), Some(("2", 1080)));
        // Each lens keeps its own.
        phones.use_lens(A, id("0"));
        assert_eq!(sends(&phones, 2160), Some(("0", 2160)));
    }

    #[test]
    fn flip_goes_to_the_lens_last_used_there() {
        let mut phones = with([back().to_vec(), vec![front()]].concat());
        assert_eq!((sends(&phones, 720), phones.front(A)), (Some(("1", 720)), Some(true)));
        assert!(phones.use_side(A, false) && !phones.use_side(A, false));
        assert_eq!((sends(&phones, 720), phones.front(A)), (Some(("0", 720)), Some(false)), "the main one");
        phones.use_lens(A, id("3"));
        phones.use_side(A, true);
        phones.use_side(A, false);
        assert_eq!(sends(&phones, 720), Some(("3", 540)));
        // That lens is gone: the main one, and the other side if it was the last on this.
        let told = |lenses| CameraReady { on: true, lenses, ..CameraReady::default() };
        assert!(phones.comes(A, Some(&told([back()[..2].to_vec(), vec![front()]].concat()))));
        assert_eq!(sends(&phones, 720), Some(("0", 720)));
        phones.comes(A, Some(&told(vec![front()])));
        assert_eq!((sends(&phones, 720), phones.front(A)), (Some(("1", 720)), Some(true)));
        assert!(!phones.use_side(A, false), "there is none");
        phones.comes(A, Some(&told(vec![])));
        assert_eq!((phones.info(A, 720, 30), phones.front(A)), (None, None));
        assert_eq!(phones.stands(Instant::now()), Some(Stands::Cannot));
    }

    const A: Fingerprint = Fingerprint([1; 32]);
    const B: Fingerprint = Fingerprint([2; 32]);
    fn said(on: bool) -> CameraReady {
        CameraReady { on, lenses: vec![front()], ..CameraReady::default() }
    }

    const C: Fingerprint = Fingerprint([3; 32]);

    #[test]
    fn the_last_choice_stays_until_it_is_changed() {
        let now = Instant::now();
        let mut phones = CameraPhones::default();
        assert_eq!((phones.chosen(), phones.stands(now)), (None, None));
        assert!(phones.comes(A, Some(&said(false))) && !phones.comes(B, None), "its lenses are to be kept");
        assert_eq!(phones.chosen(), None);
        // The first one that is turned on.
        assert!(phones.comes(A, Some(&said(true))));
        assert_eq!((phones.chosen(), phones.stands(now)), (Some(A), Some(Stands::Ready)));
        // Waiting anew chooses nothing; turning another one on does.
        assert!(!phones.comes(A, Some(&said(true))));
        phones.comes(B, Some(&said(false)));
        assert!(phones.comes(B, Some(&said(true))));
        assert!(!phones.comes(A, Some(&said(true))));
        assert_eq!(phones.chosen(), Some(B));
        // So does picking it on the PC, also one whose switch is off.
        assert!(phones.pick(A) && !phones.pick(A));
        assert_eq!(phones.chosen(), Some(A));
        phones.comes(B, Some(&said(false)));
        assert!(phones.pick(B));
        assert_eq!((phones.chosen(), phones.stands(now)), (Some(B), Some(Stands::Off)));
    }

    #[test]
    fn nobody_takes_the_place_of_the_chosen_one() {
        let now = Instant::now();
        let mut phones = CameraPhones::default();
        phones.comes(A, Some(&said(true)));
        phones.comes(B, Some(&said(true)));
        assert_eq!(phones.chosen(), Some(A), "B may have been on for long");
        phones.comes(A, Some(&said(false)));
        assert_eq!((phones.chosen(), phones.stands(now)), (Some(A), Some(Stands::Off)));
        phones.comes(A, Some(&said(true)));
        for _ in 0..3 {
            phones.goes(A, now);
        }
        // Between two waits it is not away.
        assert_eq!(phones.stands(now + Duration::from_secs(3)), Some(Stands::Ready));
        let later = now + CameraPhones::AWAY;
        assert_eq!((phones.chosen(), phones.stands(later)), (Some(A), Some(Stands::Away)));
        phones.comes(A, Some(&said(true)));
        assert_eq!(phones.stands(later), Some(Stands::Ready), "it is back");
        phones.comes(A, None);
        assert_eq!(phones.stands(later), Some(Stands::Cannot));
    }

    #[test]
    fn after_a_restart_it_is_the_same_one() {
        let now = Instant::now();
        let mut phones = CameraPhones::new(CameraKept { chosen: Some(A), ..CameraKept::default() });
        phones.comes(B, Some(&said(true)));
        assert_eq!((phones.chosen(), phones.stands(now)), (Some(A), Some(Stands::Away)));
        phones.comes(A, Some(&said(true)));
        assert_eq!(phones.stands(now), Some(Stands::Ready));
        // With sync off a phone waits only while its switch is on, so it says "off" before "on":
        // else the PC would not see it being pressed.
        phones.comes(C, Some(&said(false)));
        assert!(phones.comes(C, Some(&said(true))));
        assert_eq!(phones.chosen(), Some(C));
    }

    #[test]
    fn an_unpaired_phone_is_not_the_camera() {
        let on = |others: &[Fingerprint]| {
            let mut phones = CameraPhones::new(CameraKept { chosen: Some(A), ..CameraKept::default() });
            phones.comes(A, Some(&said(true)));
            for phone in others {
                phones.comes(*phone, Some(&said(true)));
            }
            phones
        };
        let mut phones = on(&[B]);
        phones.comes(C, Some(&said(false)));
        assert!(phones.forget(C) && !phones.forget(C) && phones.chosen() == Some(A));
        assert!(phones.forget(A));
        assert_eq!(phones.chosen(), Some(B), "the only one that is on");

        let mut phones = on(&[B, C]);
        assert!(phones.forget(A));
        assert_eq!(phones.chosen(), None, "which of the two is for the person to say");
        assert!(!phones.comes(B, Some(&said(true))), "waiting anew says nothing");
        assert!(!phones.comes(C, Some(&said(false))) && phones.comes(C, Some(&said(true))));
        assert_eq!(phones.chosen(), Some(C));

        let mut phones = on(&[]);
        assert!(phones.forget(A) && phones.chosen().is_none());
    }

    #[test]
    fn the_list_for_the_settings_page() {
        let now = Instant::now();
        let paired = |phone, name: &str| PairedPhone {
            fingerprint: phone,
            name: name.into(),
            paired_at: 0,
            own: None,
            added_by: None,
        };
        let paired = [paired(A, "Phone"), paired(B, "Tablet"), paired(C, "Old phone")];
        let list = |phones: &CameraPhones, using| -> Vec<_> {
            let rows = phones.list(&paired, using, now).into_iter();
            rows.map(|r| (r.phone, r.name, r.chosen, r.stands, r.device.map(|d| d.tablet))).collect()
        };
        let row = |phone, name: &str, chosen, stands, tablet| (phone, name.to_string(), chosen, stands, tablet);
        let tablet = |on| CameraReady { tablet: true, ..said(on) };
        let mut phones = CameraPhones::default();
        phones.comes(B, Some(&tablet(true)));
        // So that the words in the picture say "tablet" also after a restart, while it is away.
        let mut phones = CameraPhones::new(phones.kept().clone());
        assert_eq!(
            list(&phones, None),
            [
                row(A, "Phone", false, Stands::Away, None),
                row(B, "Tablet", true, Stands::Away, Some(true)),
                row(C, "Old phone", false, Stands::Away, None),
            ]
        );
        phones.comes(A, Some(&said(true)));
        phones.comes(B, Some(&tablet(false)));
        phones.comes(C, None);
        assert_eq!(
            list(&phones, Some(A)),
            [row(A, "Phone", false, Stands::InUse, Some(false)), row(B, "Tablet", true, Stands::Off, Some(true))]
        );
        assert_eq!(list(&phones, None)[0].3, Stands::Ready);
        phones.pick(C);
        assert_eq!(list(&phones, None)[2], row(C, "Old phone", true, Stands::Cannot, None));
    }

    #[test]
    fn all_that_was_chosen_is_kept() {
        let mut phones = with([back().to_vec(), vec![front()]].concat());
        phones.use_lens(A, id("0"));
        phones.use_height(A, id("0"), 1440);
        phones.use_side(A, true);
        let text = serde_json::to_string(phones.kept()).unwrap();
        let mut again = CameraPhones::new(serde_json::from_str(&text).unwrap());
        assert_eq!(again.kept(), phones.kept());
        assert!(!again.comes(
            A,
            Some(&CameraReady {
                on: true,
                lenses: [back().to_vec(), vec![front()]].concat(),
                ..CameraReady::default()
            })
        ));
        again.use_side(A, false);
        assert_eq!(sends(&again, 2160), Some(("0", 1440)));
        assert_eq!(serde_json::from_str::<CameraKept>("{}").unwrap(), CameraKept::default());
    }

    #[test]
    fn a_phone_hears_who_is_chosen_only_if_it_speaks_of_a_camera() {
        let mut phones = CameraPhones::default();
        phones.comes(A, Some(&said(true)));
        phones.comes(B, None);
        assert_eq!((phones.chosen_for(A), phones.chosen_for(B), phones.chosen_for(C)), (Some(A), None, None));
        phones.comes(B, Some(&said(false)));
        assert_eq!(phones.chosen_for(B), Some(A));
    }
}
