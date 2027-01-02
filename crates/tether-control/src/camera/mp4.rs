//! A film as an MP4 file, of pictures that are encoded already. Bytes only: no disk, no clock.
//!
//! While it grows, each second is a whole piece of its own (`moof` and `mdat`), so that a file cut off
//! anywhere plays up to its last piece. At the end one table of everything ([`Mp4::end`]) goes behind them,
//! and 16 bytes at the front ([`Mp4::patch`]) make one large `mdat` of all that came before it: nothing is
//! copied, and every program sees an ordinary file.

use std::io::{self, Read, Seek, SeekFrom};

use super::sound::{RATE, SILENCE};

/// Of all times of the pictures, in a second.
pub const SECOND: u64 = 90_000;
/// Of the whole film, as its head tells it.
const HEAD_SECOND: u64 = 1000;
/// No head of ours or of a piece is larger: of more than that nothing is read.
const MOST: u64 = 16 << 20;

// What may stand in H.264 as a unit of its own.
const SPS: u8 = 7;
const PPS: u8 = 8;
/// Where a picture begins, where the video ends, filling: nothing of it belongs in a file.
const NOT_KEPT: [u8; 6] = [SPS, PPS, 9, 10, 11, 12];

/// The units of a picture as it comes over the wire (Annex B): each after 0, 0, 1.
fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = after_mark(data).map(|(_, rest)| rest);
    std::iter::from_fn(move || {
        let from = rest?;
        let (unit, next) = match after_mark(from) {
            Some((at, next)) => (&from[..at], Some(next)),
            None => (from, None),
        };
        rest = next;
        // Zeros before the next mark belong to nobody: a unit never ends with one.
        let length = unit.iter().rposition(|b| *b != 0).map_or(0, |last| last + 1);
        Some(&unit[..length])
    })
    .filter(|unit| !unit.is_empty())
}

/// Where the next mark begins, and what follows it.
fn after_mark(data: &[u8]) -> Option<(usize, &[u8])> {
    let mut at = 2;
    // By the third byte: three steps at a time wherever it is larger than 1.
    while at < data.len() {
        match data[at] {
            0 => at += 1,
            1 if data[at - 1] == 0 && data[at - 2] == 0 => return Some((at - 2, &data[at + 1..])),
            _ => at += 3,
        }
    }
    None
}

/// The picture as it stands in the file: each unit after its length.
pub fn picture(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    for unit in units(data).filter(|unit| !NOT_KEPT.contains(&(unit[0] & 31))) {
        out.extend((unit.len() as u32).to_be_bytes());
        out.extend(unit);
    }
    out
}

/// What a decoder has to know before the first picture. Another one needs another file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    sps: Vec<u8>,
    pps: Vec<u8>,
    pub width: u16,
    pub height: u16,
}

impl Kind {
    /// Of a picture that stands on its own.
    pub fn of(data: &[u8]) -> Option<Kind> {
        let find = |kind| units(data).find(|unit| unit[0] & 31 == kind).filter(|unit| unit.len() < 1 << 16);
        let (sps, pps) = (find(SPS)?, find(PPS)?);
        let (width, height) = size(sps)?;
        Some(Kind { sps: sps.into(), pps: pps.into(), width, height })
    }
}

/// Reads the bits of an SPS, without the bytes that only keep marks out of it.
struct Bits {
    data: Vec<u8>,
    at: usize,
}

impl Bits {
    fn new(unit: &[u8]) -> Self {
        let mut data: Vec<u8> = Vec::with_capacity(unit.len());
        let mut zeros = 0;
        for &byte in unit {
            if zeros >= 2 && byte == 3 {
                zeros = 0;
                continue;
            }
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            data.push(byte);
        }
        Self { data, at: 0 }
    }

    fn bits(&mut self, many: usize) -> Option<u32> {
        (0..many).try_fold(0, |all, _| {
            let bit = self.data.get(self.at / 8)? >> (7 - self.at % 8) & 1;
            self.at += 1;
            Some(all << 1 | u32::from(bit))
        })
    }

    /// A number of any length, not below 0.
    fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bits(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.bits(zeros)?)
    }

    fn signed(&mut self) -> Option<i32> {
        let n = self.number()?;
        let half = n.div_ceil(2) as i32;
        Some(if n % 2 == 1 { half } else { -half })
    }
}

/// Width and height of the picture that is seen.
fn size(sps: &[u8]) -> Option<(u16, u16)> {
    let mut sps = Bits::new(sps.get(1..)?);
    let profile = sps.bits(8)?;
    sps.bits(16)?;
    sps.number()?;
    let mut chroma = 1;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        chroma = sps.number()?;
        if chroma == 3 {
            sps.bits(1)?;
        }
        sps.number()?;
        sps.number()?;
        sps.bits(1)?;
        if sps.bits(1)? == 1 {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if sps.bits(1)? == 1 {
                    let (mut last, mut next) = (8, 8);
                    for _ in 0..if list < 6 { 16 } else { 64 } {
                        if next != 0 {
                            next = (last + sps.signed()?) & 255;
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    sps.number()?;
    match sps.number()? {
        0 => {
            sps.number()?;
        }
        1 => {
            sps.bits(1)?;
            sps.signed()?;
            sps.signed()?;
            for _ in 0..sps.number()?.min(255) {
                sps.signed()?;
            }
        }
        _ => {}
    }
    sps.number()?;
    sps.bits(1)?;
    let (wide, high) = (sps.number()?.checked_add(1)?, sps.number()?.checked_add(1)?);
    let fields = 2 - sps.bits(1)?;
    if fields == 2 {
        sps.bits(1)?;
    }
    sps.bits(1)?;
    let mut cut = [0u32; 4];
    if sps.bits(1)? == 1 {
        for side in &mut cut {
            *side = sps.number()?;
        }
    }
    let (across, down) = match chroma {
        1 => (2, 2),
        2 => (2, 1),
        _ => (1, 1),
    };
    let seen = |blocks: u32, unit: u32, cut: [u32; 2]| {
        let all = blocks.checked_mul(16)?;
        let cut = cut[0].checked_add(cut[1])?.checked_mul(unit)?;
        u16::try_from(all.checked_sub(cut)?).ok().filter(|n| *n > 0)
    };
    let width = seen(wide, across, [cut[0], cut[1]])?;
    Some((width, seen(high.checked_mul(fields)?, down * fields, [cut[2], cut[3]])?))
}

/// One picture of the film, or one frame of its sound.
#[derive(Debug, PartialEq)]
pub struct Sample {
    /// Since the beginning of this file, in [`SECOND`]s; of sound in [`RATE`]s.
    pub time: u64,
    pub key: bool,
    /// As [`picture`] gives it. Of sound: one frame of AAC, without ADTS.
    pub data: Vec<u8>,
}

/// What a piece says of each of its samples: how long, how many bytes, and whether it stands on its own.
type Entry = (u32, u32, bool);

/// The pictures, or the sound: one after the other, in bytes that are written once.
struct Track {
    /// Of its times.
    second: u32,
    /// As they stand in its head, and go on from there: where and how it is shown, and how it is decoded.
    shown: Vec<u8>,
    handler: Vec<u8>,
    media: Vec<u8>,
    decoded: Vec<u8>,
    /// Of each sample: how long it stands, and its bytes, with [`KEY`] if it stands on its own.
    samples: Vec<(u32, u32)>,
    /// Of each piece: where its samples begin, and how many there are.
    pieces: Vec<(u64, u32)>,
    /// Where the next sample is expected.
    end: u64,
}

const KEY: u32 = 1 << 31;

/// A box: its length, its name, what is in it.
fn packed(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let length = 8 + parts.iter().map(|part| part.len()).sum::<usize>();
    let mut out = Vec::with_capacity(length);
    out.extend((length as u32).to_be_bytes());
    out.extend(name);
    parts.iter().for_each(|part| out.extend(*part));
    out
}

fn numbers(all: impl IntoIterator<Item = u32>) -> Vec<u8> {
    all.into_iter().flat_map(u32::to_be_bytes).collect()
}

/// Where a track is shown: unmoved, or turned to the right by so many quarters.
fn matrix(turn: u8, width: u16, height: u16) -> [u32; 9] {
    const ONE: u32 = 1 << 16;
    const LESS: u32 = ONE.wrapping_neg();
    let (w, h) = (u32::from(width) << 16, u32::from(height) << 16);
    let [a, b, c, d, x, y] = match turn % 4 {
        0 => [ONE, 0, 0, ONE, 0, 0],
        1 => [0, ONE, LESS, 0, h, 0],
        2 => [LESS, 0, 0, LESS, w, h],
        _ => [0, LESS, ONE, 0, 0, w],
    };
    [a, b, 0, c, d, 0, x, y, 1 << 30]
}

impl Track {
    fn video(kind: &Kind, turn: u8) -> Self {
        let (w, h) = (u32::from(kind.width), u32::from(kind.height));
        let size = w << 16 | h;
        let set = |unit: &[u8]| [&(unit.len() as u16).to_be_bytes()[..], unit].concat();
        let (sps, pps) = (set(&kind.sps), set(&kind.pps));
        // The profile as the SPS has it, lengths of 4 bytes, one of each.
        let head = [1, kind.sps[1], kind.sps[2], kind.sps[3], 0xFF, 0xE1];
        // From "High" on also the colours: one for four dots, 8 bits, as every phone sends.
        let more: &[u8] = if kind.sps[1] >= 100 { &[0xFD, 0xF8, 0xF8, 0] } else { &[] };
        let config = packed(b"avcC", &[&head, &sps, &[1], &pps, more]);
        let dots = 72 << 16;
        let entry = [&numbers([0, 1, 0, 0, 0, 0, size, dots, dots, 0])[..], &[0, 1], &[0; 32], &[0, 24, 255, 255]];
        let entry = packed(b"avc1", &[&entry.concat(), &config]);
        let place = matrix(turn, kind.width, kind.height);
        Self {
            second: SECOND as u32,
            shown: numbers([0].into_iter().chain(place).chain([w << 16, h << 16])),
            handler: [&numbers([0, 0])[..], b"vide", &[0; 12], b"Video\0"].concat(),
            media: packed(b"vmhd", &[&numbers([1, 0, 0])]),
            decoded: packed(b"stsd", &[&numbers([0, 1]), &entry]),
            samples: Vec::new(),
            pieces: Vec::new(),
            end: 0,
        }
    }

    /// AAC (LC) with [`RATE`] samples a second, one channel.
    fn sound() -> Self {
        // What a decoder has to know: boxes in each other, each a kind, a length and what is in it.
        const ABOUT: [u8; 2] = [0x11, 0x88];
        let decoder = [&[0x40, 0x15, 0, 0, 0][..], &numbers([192_000, 128_000]), &[5, 2], &ABOUT].concat();
        let all = [&[0, 1, 0, 4, decoder.len() as u8][..], &decoder, &[6, 1, 2]].concat();
        let about = packed(b"esds", &[&[0; 4], &[3, all.len() as u8], &all]);
        let entry = [&numbers([0, 1, 0, 0])[..], &[0, 1, 0, 16, 0, 0, 0, 0], &numbers([(RATE as u32) << 16])].concat();
        let entry = packed(b"mp4a", &[&entry, &about]);
        Self {
            second: RATE as u32,
            shown: numbers([1 << 24].into_iter().chain(matrix(0, 0, 0)).chain([0, 0])),
            handler: [&numbers([0, 0])[..], b"soun", &[0; 12], b"Sound\0"].concat(),
            media: packed(b"smhd", &[&numbers([0, 0])]),
            decoded: packed(b"stsd", &[&numbers([0, 1]), &entry]),
            samples: Vec::new(),
            pieces: Vec::new(),
            end: 0,
        }
    }

    /// Nobody was ever heard.
    fn silent(&self) -> bool {
        self.second == RATE as u32 && self.samples.iter().all(|(_, bytes)| *bytes == SILENCE.len() as u32 | KEY)
    }

    /// How long it plays, as the head of the film tells it.
    fn told(&self) -> u32 {
        (self.end * HEAD_SECOND).div_ceil(self.second.into()) as u32
    }

    /// The samples of a piece that begins at `time`, whose bytes begin at `at`. What was before it stands
    /// until then.
    fn adds(&mut self, time: u64, at: u64, entries: &[Entry]) {
        if let Some((last, _)) = self.samples.last_mut() {
            *last = last.saturating_add(u32::try_from(time.saturating_sub(self.end)).unwrap_or(u32::MAX));
            self.end = self.end.max(time);
        }
        self.pieces.push((at, entries.len() as u32));
        for (length, bytes, key) in entries {
            self.samples.push((*length, bytes | if *key { KEY } else { 0 }));
            self.end += u64::from(*length);
        }
    }

    /// `number`: of the track, from 1.
    fn to_bytes(&self, number: u32, made: u32) -> Vec<u8> {
        // On, and part of the film.
        let shown = [&numbers([3, made, made, number, 0, self.told(), 0, 0, 0])[..], &self.shown].concat();
        let long = [&numbers([1 << 24, 0, made, 0, made, self.second])[..], &self.end.to_be_bytes()].concat();
        // In no language.
        let long = packed(b"mdhd", &[&long, &[0x55, 0xC4, 0, 0]]);
        let here = packed(b"url ", &[&numbers([1])]);
        let here = packed(b"dinf", &[&packed(b"dref", &[&numbers([0, 1]), &here])]);
        let tables = packed(b"stbl", &[&self.decoded, &self.tables()]);
        let inner = packed(b"minf", &[&self.media, &here, &tables]);
        let media = packed(b"mdia", &[&long, &packed(b"hdlr", &[&self.handler]), &inner]);
        packed(b"trak", &[&packed(b"tkhd", &[&shown]), &media])
    }

    fn tables(&self) -> Vec<u8> {
        let table =
            |name, rows: Vec<u32>, wide: u32| packed(name, &[&numbers([0, rows.len() as u32 / wide]), &numbers(rows)]);
        // Equal ones after each other are one row.
        let mut times: Vec<u32> = Vec::new();
        for (length, _) in &self.samples {
            match times.as_mut_slice() {
                [.., many, last] if last == length => *many += 1,
                _ => times.extend([1, *length]),
            }
        }
        let mut chunks: Vec<u32> = Vec::new();
        for (i, (_, many)) in self.pieces.iter().enumerate() {
            if chunks.len() < 3 || chunks[chunks.len() - 2] != *many {
                chunks.extend([i as u32 + 1, *many, 1]);
            }
        }
        let keys = self.samples.iter().zip(1..).filter(|((_, bytes), _)| bytes & KEY != 0).map(|(_, n)| n).collect();
        let sizes =
            numbers([0, 0, self.samples.len() as u32].into_iter().chain(self.samples.iter().map(|s| s.1 & !KEY)));
        let places = if self.pieces.last().is_some_and(|(at, _)| *at > u32::MAX.into()) {
            let rows = self.pieces.iter().flat_map(|(at, _)| [(at >> 32) as u32, *at as u32]).collect();
            table(b"co64", rows, 2)
        } else {
            table(b"stco", self.pieces.iter().map(|(at, _)| *at as u32).collect(), 1)
        };
        let tables = [
            table(b"stts", times, 2),
            // With none in it: that nothing stands on its own, and nobody has said so yet.
            // Of sound each does, and no word is needed.
            if self.samples.is_empty() || self.second != SECOND as u32 { Vec::new() } else { table(b"stss", keys, 1) },
            table(b"stsc", chunks, 3),
            packed(b"stsz", &[&sizes]),
            places,
        ];
        tables.concat()
    }
}

/// A file that grows. What each call gives belongs at the end of it, in this order.
pub struct Mp4 {
    tracks: Vec<Track>,
    /// Since 1904, as such files count.
    made: u32,
    /// Bytes so far.
    length: u64,
    /// Pieces so far.
    many: u32,
}

/// What [`Mp4::piece`] gives: it counts only with [`Mp4::adds`].
pub struct Piece {
    pub bytes: Vec<u8>,
    runs: Vec<Run>,
}

/// What it has of one track: which, its first sample's time, where its bytes begin in the piece.
struct Run {
    track: usize,
    time: u64,
    at: u64,
    entries: Vec<Entry>,
}

impl Run {
    /// `until`: when the next sample begins.
    fn of(track: usize, samples: &[Sample], until: u64) -> Self {
        let time = samples.first().map_or(0, |first| first.time);
        let ends = samples.iter().skip(1).map(|next| next.time).chain([until]);
        let entry = |(s, end): (&Sample, u64)| {
            (end.saturating_sub(s.time).clamp(1, u32::MAX.into()) as u32, s.data.len() as u32, s.key)
        };
        Self { track, time, at: 0, entries: samples.iter().zip(ends).map(entry).collect() }
    }

    fn bytes(&self) -> u64 {
        self.entries.iter().map(|(_, bytes, _)| u64::from(*bytes)).sum()
    }

    fn to_bytes(&self) -> Vec<u8> {
        let rows = self.entries.iter().flat_map(|(length, bytes, key)| {
            let leans = if *key { 2 << 24 } else { 1 << 24 | 1 << 16 };
            [*length, *bytes, leans]
        });
        let rows: Vec<u8> = numbers([0x701, self.entries.len() as u32, self.at as u32].into_iter().chain(rows));
        let time = [&numbers([1 << 24])[..], &self.time.to_be_bytes()].concat();
        let track = packed(b"tfhd", &[&numbers([0x2_0000, self.track as u32 + 1])]);
        packed(b"traf", &[&track, &packed(b"tfdt", &[&time]), &packed(b"trun", &[&rows])])
    }
}

/// Where the 16 bytes are that change at the end.
const SPARE: u64 = 28;

impl Mp4 {
    /// `turn`: quarter turns to the right until the pictures are upright. `unix`: now, in seconds.
    /// `sound`: there may be some; a film in which nobody was heard has no track for it in the end.
    pub fn new(kind: &Kind, turn: u8, unix: u64, sound: bool) -> (Self, Vec<u8>) {
        let made = (unix + 2_082_844_800) as u32;
        let tracks = [Track::video(kind, turn)].into_iter().chain(sound.then(Track::sound)).collect();
        let mut file = Self { tracks, made, length: 0, many: 0 };
        let brands = b"isom\0\0\x02\0isomiso6mp41";
        let head = [packed(b"ftyp", &[brands]), packed(b"free", &[&[0; 8]]), file.head(true)].concat();
        file.length = head.len() as u64;
        (file, head)
    }

    /// Bytes so far, and how long its pictures play.
    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn time(&self) -> u64 {
        self.tracks[0].end
    }

    fn head(&self, grows: bool) -> Vec<u8> {
        let heard = self.tracks.iter().filter(|track| grows || !track.silent());
        let told = heard.clone().map(Track::told).max().unwrap_or(0);
        let next = heard.clone().count() as u32 + 1;
        let whole = [&numbers([0, self.made, self.made, HEAD_SECOND as u32, told, 1 << 16, 1 << 24, 0, 0])[..]];
        let whole = [whole.concat(), numbers(matrix(0, 0, 0)), numbers([0, 0, 0, 0, 0, 0, next])].concat();
        let tracks: Vec<u8> = heard.zip(1..).flat_map(|(t, number)| t.to_bytes(number, self.made)).collect();
        let more: Vec<u8> =
            (1..next).flat_map(|number| packed(b"trex", &[&numbers([0, number, 1, 0, 0, 0])])).collect();
        let more = if grows { packed(b"mvex", &[&more]) } else { Vec::new() };
        packed(b"moov", &[&packed(b"mvhd", &[&whole]), &tracks, &more])
    }

    /// Some pictures after each other as one piece, and `sound`; one of them may be none. `until`, for each: when
    /// the next one comes.
    pub fn piece(&self, samples: &[Sample], until: u64, sound: &[Sample], sound_until: u64) -> Piece {
        let runs = [Run::of(0, samples, until), Run::of(1, sound, sound_until)].into_iter();
        let mut runs: Vec<Run> = runs.filter(|run| !run.entries.is_empty()).collect();
        let head = |runs: &[Run]| {
            let tracks: Vec<u8> = runs.iter().flat_map(Run::to_bytes).collect();
            packed(b"moof", &[&packed(b"mfhd", &[&numbers([0, self.many + 1])]), &tracks])
        };
        // The bytes of the samples begin behind this box and the 8 of the next one.
        let mut at = head(&runs).len() as u64 + 8;
        for run in &mut runs {
            run.at = at;
            at += run.bytes();
        }
        let mut out = head(&runs);
        let bytes = at as usize - out.len();
        out.reserve(bytes);
        out.extend((bytes as u32).to_be_bytes());
        out.extend(b"mdat");
        samples.iter().chain(sound).for_each(|s| out.extend(&s.data));
        Piece { bytes: out, runs }
    }

    /// The piece is in the file.
    pub fn adds(&mut self, piece: &Piece) {
        self.counts(&piece.runs);
        self.length += piece.bytes.len() as u64;
        self.many += 1;
    }

    fn counts(&mut self, runs: &[Run]) {
        for run in runs {
            self.tracks[run.track].adds(run.time, self.length + run.at, &run.entries);
        }
    }

    /// The table of everything. The file is whole with it and [`Mp4::patch`].
    pub fn end(&self) -> Vec<u8> {
        self.head(false)
    }

    /// Where, and what: to be written only when the table is safely in the file.
    pub fn patch(&self) -> (u64, [u8; 16]) {
        let mut bytes = [0, 0, 0, 1, b'm', b'd', b'a', b't', 0, 0, 0, 0, 0, 0, 0, 0];
        bytes[8..].copy_from_slice(&(self.length - SPARE).to_be_bytes());
        (SPARE, bytes)
    }
}

// Afterwards: a file that was never ended.

/// What a file is that was left behind.
pub enum Left {
    /// It was ended.
    Whole,
    /// It goes so far, and this ends it.
    Grew(Mp4),
    /// No picture is in it.
    Nothing,
    /// None of ours, or too much is broken. Not to be touched.
    Odd,
}

/// The length of a box with its head, and its name.
fn box_at(head: &[u8]) -> Option<(u64, [u8; 4])> {
    let (length, name) = (head.first_chunk::<4>()?, head.get(4..)?.first_chunk::<4>()?);
    let length = match u32::from_be_bytes(*length) {
        1 => u64::from_be_bytes(*head.get(8..)?.first_chunk::<8>()?),
        length => length.into(),
    };
    (length >= 8).then_some((length, *name))
}

/// What is in each box of this name among those that `data` is.
fn all<'a>(mut data: &'a [u8], name: &[u8; 4]) -> impl Iterator<Item = &'a [u8]> + use<'a> {
    let name = *name;
    let boxes = std::iter::from_fn(move || {
        let (length, found) = box_at(data)?;
        let (this, rest) = data.split_at_checked(length as usize)?;
        data = rest;
        Some((found, &this[8..]))
    });
    boxes.filter(move |(found, _)| *found == name).map(|(_, inner)| inner)
}

/// The same of the first one.
fn within<'a>(data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    all(data, name).next()
}

fn path<'a>(data: &'a [u8], names: &[&[u8; 4]]) -> Option<&'a [u8]> {
    names.iter().try_fold(data, |data, name| within(data, name))
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*data.get(at..)?.first_chunk::<4>()?))
}

/// A box of a file: its length, its name, and what is in it unless that is pictures.
type Box4 = (u64, [u8; 4], Vec<u8>);

/// Looks through a file that [`Mp4`] has made. Of the pictures themselves nothing is read.
pub fn left(file: &mut (impl Read + Seek)) -> io::Result<Left> {
    let all = file.seek(SeekFrom::End(0))?;
    let mut next = |at: u64| -> io::Result<Option<Box4>> {
        file.seek(SeekFrom::Start(at))?;
        let mut head = Vec::new();
        file.by_ref().take(16).read_to_end(&mut head)?;
        let Some((length, name)) = box_at(&head).filter(|(length, _)| *length <= all - at) else { return Ok(None) };
        let mut inner = Vec::new();
        if &name != b"mdat" && length <= MOST {
            file.seek(SeekFrom::Start(at + 8))?;
            file.by_ref().take(length - 8).read_to_end(&mut inner)?;
        }
        Ok(Some((length, name, inner)))
    };
    if all == 0 {
        return Ok(Left::Nothing);
    }
    let Some((SPARE, [b'f', b't', b'y', b'p'], _)) = next(0)? else { return Ok(Left::Odd) };
    let mut at = match next(SPARE)? {
        Some((length, [b'm', b'd', b'a', b't'], _)) => {
            let ended = matches!(next(SPARE + length)?, Some((_, [b'm', b'o', b'o', b'v'], _)));
            return Ok(if ended { Left::Whole } else { Left::Odd });
        }
        Some((16, [b'f', b'r', b'e', b'e'], _)) => SPARE + 16,
        _ => return Ok(Left::Odd),
    };
    let Some((length, [b'm', b'o', b'o', b'v'], head)) = next(at)? else { return Ok(Left::Odd) };
    at += length;
    let Some((tracks, made)) = known(&head) else { return Ok(Left::Odd) };
    let mut grew = Mp4 { tracks, made, length: at, many: 0 };
    while let Some((length, [b'm', b'o', b'o', b'f'], piece)) = next(at)? {
        let Some((data, [b'm', b'd', b'a', b't'], _)) = next(at + length)? else { break };
        let Some(runs) = runs(&piece, grew.tracks.len()) else { break };
        if runs.iter().map(Run::bytes).sum::<u64>() != data - 8 {
            break;
        }
        grew.counts(&runs);
        at += length + data;
        (grew.length, grew.many) = (at, grew.many + 1);
    }
    Ok(match grew.many {
        // One piece that was being written is no loss; anything more is somebody's film.
        0 if all - at < MOST => Left::Nothing,
        0 => Left::Odd,
        _ => Left::Grew(grew),
    })
}

/// The tracks of a film that grew, still with nothing in them, and when it was made.
fn known(head: &[u8]) -> Option<(Vec<Track>, u32)> {
    let again = |data: &[u8], name| Some(packed(name, &[within(data, name)?]));
    let pictures = |track: &[u8]| {
        let inner = path(track, &[b"mdia", b"minf"])?;
        Some(Track {
            second: SECOND as u32,
            shown: within(track, b"tkhd")?.get(36..)?.into(),
            handler: path(track, &[b"mdia", b"hdlr"])?.into(),
            media: again(inner, b"vmhd")?,
            decoded: again(within(inner, b"stbl")?, b"stsd")?,
            samples: Vec::new(),
            pieces: Vec::new(),
            end: 0,
        })
    };
    // Always the pictures first; the sound is always the same.
    let mut all = all(head, b"trak");
    let tracks = [pictures(all.next()?)?].into_iter().chain(all.next().map(|_| Track::sound())).collect();
    Some((tracks, number(within(head, b"mvhd")?, 4)?))
}

/// What a piece says of its samples, for each of its tracks.
fn runs(piece: &[u8], tracks: usize) -> Option<Vec<Run>> {
    let runs: Vec<Run> = all(piece, b"traf").map(run).collect::<Option<_>>()?;
    let good = !runs.is_empty() && runs.iter().all(|run| run.track < tracks && !run.entries.is_empty());
    good.then_some(runs)
}

fn run(data: &[u8]) -> Option<Run> {
    let track = number(within(data, b"tfhd")?, 4)?.checked_sub(1)? as usize;
    let time = within(data, b"tfdt")?;
    let time = u64::from(number(time, 4)?) << 32 | u64::from(number(time, 8)?);
    let rows = within(data, b"trun")?;
    let (many, at, rows) = (number(rows, 4)? as usize, number(rows, 8)?.into(), rows.get(12..)?);
    let (rows, rest) = rows.as_chunks::<12>();
    if rows.len() != many || !rest.is_empty() {
        return None;
    }
    let row = |row: &[u8; 12]| Some((number(row, 0)?, number(row, 4)?, number(row, 8)? == 2 << 24));
    Some(Run { track, time, at, entries: rows.iter().map(row).collect::<Option<_>>()? })
}

#[cfg(test)]
pub mod tests {
    use std::io::Cursor;

    use super::*;

    /// The SPS of a simple encoder for pictures of this size.
    fn sps(width: u32, height: u32) -> Vec<u8> {
        let number = |n: u32| {
            let n = format!("{:b}", n + 1);
            "0".repeat(n.len() - 1) + &n
        };
        let blocks = |n: u32| n.div_ceil(16);
        let first = [0, 0, 2, 1].map(number).concat();
        let size = [blocks(width) - 1, blocks(height) - 1].map(number).concat();
        let cut = [0, blocks(width) * 16 - width, 0, blocks(height) * 16 - height].map(|n| number(n / 2)).concat();
        let mut bits = format!("{first}0{size}111{cut}01");
        bits += &"0".repeat(bits.len().next_multiple_of(8) - bits.len());
        let bytes = bits.as_bytes().chunks(8).map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 2).unwrap());
        [0x67, 66, 0, 30].into_iter().chain(bytes).collect()
    }

    /// As a phone sends it. What is in it is made up; no decoder would take it.
    pub fn frame(key: bool, lines: u32, number: u32) -> Vec<u8> {
        let inner = (0..40 + number % 7).flat_map(|i| [0x80 | i as u8, number as u8 | 0x80, 0xFF]);
        let unit = [if key { 0x65 } else { 0x41 }].into_iter().chain(inner);
        let mut out = Vec::new();
        if key {
            out.extend([0, 0, 0, 1, 9, 0x10, 0, 0, 0, 1]);
            out.extend(sps(lines * 16 / 9, lines));
            out.extend([0, 0, 0, 1, 0x68, 0xCE, 0x3C, 0x80]);
        }
        out.extend([0, 0, 1]);
        out.extend(unit);
        out
    }

    /// One picture as a player finds it.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Found {
        pub time: u64,
        pub length: u32,
        pub key: bool,
        pub data: Vec<u8>,
    }

    /// Of an ended file: its matrix, width and height, and every picture through its tables, as a program does
    /// that knows nothing of pieces.
    pub fn play(file: &[u8]) -> (Vec<u32>, Vec<Found>) {
        track(file, 0).expect("no pictures")
    }

    /// The same of its sound. `None`: it has none.
    pub fn play_sound(file: &[u8]) -> Option<Vec<Found>> {
        track(file, 1).map(|(_, found)| found)
    }

    fn track(file: &[u8], which: usize) -> Option<(Vec<u32>, Vec<Found>)> {
        let mut tops = Vec::new();
        let mut at = 0;
        while at < file.len() {
            let (length, name) = box_at(&file[at..]).unwrap();
            tops.push(name);
            at += length as usize;
        }
        assert_eq!((at, &tops[..]), (file.len(), &[*b"ftyp", *b"mdat", *b"moov"][..]), "an ordinary file");
        let (spare, _) = box_at(&file[28..]).unwrap();
        let head = &file[28 + spare as usize + 8..];
        assert!(within(head, b"mvex").is_none());
        let second = [SECOND, RATE][which] as u32;
        let head = all(head, b"trak").nth(which)?;
        let table = path(head, &[b"mdia", b"minf", b"stbl"]).unwrap();
        let rows = |name| {
            let data = within(table, name).unwrap_or(&[0; 8]);
            data[4..].chunks(4).map(|n| u32::from_be_bytes(n.try_into().unwrap())).collect::<Vec<_>>()
        };
        let (times, keys, chunks, sizes, places) =
            (rows(b"stts"), rows(b"stss"), rows(b"stsc"), rows(b"stsz"), rows(b"stco"));
        for (rows, wide) in [(&times, 2), (&keys, 1), (&chunks, 3), (&places, 1)] {
            assert_eq!(rows[0] as usize * wide, rows.len() - 1);
        }
        let lengths = times[1..].chunks(2).flat_map(|row| std::iter::repeat_n(row[1], row[0] as usize));
        let mut starts = Vec::new();
        for (chunk, place) in (1..).zip(&places[1..]) {
            let many = chunks[1..].chunks(3).take_while(|row| row[0] <= chunk).last().unwrap()[1];
            let mut at = *place as usize;
            for _ in 0..many {
                starts.push(at);
                at += sizes[2 + starts.len() - 1] as usize;
            }
        }
        assert_eq!((sizes[1] as usize, starts.len()), (sizes.len() - 2, sizes.len() - 2));
        let (mut time, mut found) = (0, Vec::new());
        for (i, length) in lengths.enumerate() {
            let data = file[starts[i]..][..sizes[2 + i] as usize].to_vec();
            found.push(Found { time, length, key: which == 1 || keys[1..].contains(&(i as u32 + 1)), data });
            time += u64::from(length);
        }
        assert_eq!(found.len(), starts.len());
        let long = path(head, &[b"mdia", b"mdhd"]).unwrap();
        assert_eq!((number(long, 20).unwrap(), u64::from(number(long, 28).unwrap())), (second, time));
        let shown = within(head, b"tkhd").unwrap()[40..].chunks(4);
        Some((shown.map(|n| u32::from_be_bytes(n.try_into().unwrap())).collect(), found))
    }

    #[test]
    fn a_picture_is_kept_as_it_is() {
        // Marks of three and four bytes, zeros between, a unit with zeros in it.
        let data =
            [0, 0, 0, 1, 9, 16, 0, 0, 1, 0x67, 1, 0, 0, 3, 1, 0, 0, 0, 1, 0x65, 0, 0, 3, 7, 0, 0, 0, 0, 1, 0x65, 5];
        assert_eq!(units(&data).map(<[u8]>::len).collect::<Vec<_>>(), [2, 6, 5, 2]);
        assert_eq!(picture(&data), [0, 0, 0, 5, 0x65, 0, 0, 3, 7, 0, 0, 0, 2, 0x65, 5]);
        for nothing in [&[][..], &[0, 0], &[1, 2, 3], &[0, 0, 1], &[0, 0, 0, 1, 0, 0, 0, 1]] {
            assert!(picture(nothing).is_empty() && Kind::of(nothing).is_none());
        }
    }

    #[test]
    fn the_size_is_read_from_the_video_itself() {
        for (width, height) in [(640, 360), (960, 540), (1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
            assert_eq!(size(&sps(width, height)), Some((width as u16, height as u16)));
        }
        // Of x264, "High", with bytes in it that only keep marks out.
        let real = [
            0x67, 0x64, 0, 0x28, 0xAC, 0xD9, 0x40, 0x78, 2, 0x27, 0xE5, 0x84, 0, 0, 3, 0, 4, 0, 0, 3, 0, 0xF0, 0x3C,
            0x60, 0xC6, 0x58,
        ];
        assert_eq!(size(&real), Some((1920, 1080)));
        // Cut off anywhere, and rubbish: no size, and no fault.
        (0..9).for_each(|end| assert_eq!(size(&real[..end]), None));
        let mut noise = 7u32;
        for _ in 0..20_000 {
            let unit: Vec<u8> = (0..24)
                .map(|_| {
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (noise >> 24) as u8
                })
                .collect();
            size(&unit);
        }
    }

    /// A film in which the pieces are as `pieces` says: when each picture comes, and until when the last one stands.
    fn film(turn: u8, pieces: &[(&[u64], u64)]) -> (Mp4, Vec<u8>, Vec<usize>) {
        film_with(turn, pieces, None)
    }

    /// `sound`: for each piece so many frames, each with its own number in it, or `0`: silence.
    fn film_with(turn: u8, pieces: &[(&[u64], u64)], sound: Option<&[&[u8]]>) -> (Mp4, Vec<u8>, Vec<usize>) {
        let kind = Kind::of(&frame(true, 720, 0)).unwrap();
        let (mut mp4, mut file) = Mp4::new(&kind, turn, 1_798_812_000, sound.is_some());
        let (mut ends, mut number) = (vec![file.len()], 0);
        let mut frames = 0;
        for (i, (times, until)) in pieces.iter().enumerate() {
            let sound: Vec<_> = sound
                .map_or(&[][..], |sound| sound[i])
                .iter()
                .map(|n| {
                    frames += 1;
                    let data = if *n == 0 { SILENCE.to_vec() } else { vec![*n; 300 + *n as usize] };
                    Sample { time: (frames - 1) * 1024, key: true, data }
                })
                .collect();
            let samples: Vec<_> = times
                .iter()
                .enumerate()
                .map(|(i, time)| {
                    number += 1;
                    Sample { time: *time, key: i == 0, data: picture(&frame(i == 0, 720, number)) }
                })
                .collect();
            let piece = mp4.piece(&samples, *until, &sound, frames * 1024);
            mp4.adds(&piece);
            file.extend(&piece.bytes);
            ends.push(file.len());
            assert_eq!(mp4.length(), file.len() as u64);
        }
        (mp4, file, ends)
    }

    fn ended(mp4: &Mp4, mut file: Vec<u8>) -> Vec<u8> {
        file.truncate(mp4.length() as usize);
        file.extend(mp4.end());
        let (at, bytes) = mp4.patch();
        file[at as usize..][..16].copy_from_slice(&bytes);
        file
    }

    // Uneven, one that is late, a break, and a piece of another length.
    const PIECES: [(&[u64], u64); 4] = [
        (&[0, 3000, 6000], 9100),
        (&[9100, 12_000, 30_000], 33_000),
        (&[933_000, 936_000], 939_000),
        (&[939_000], 942_000),
    ];

    #[test]
    fn an_ended_file_has_every_picture_in_its_place() {
        let (mp4, file, _) = film(1, &PIECES);
        let (shown, found) = play(&ended(&mp4, file));
        assert_eq!(
            found.iter().map(|f| f.time).collect::<Vec<_>>(),
            PIECES.iter().flat_map(|p| p.0.to_vec()).collect::<Vec<_>>()
        );
        // Over the break the last picture stands still.
        assert_eq!(found[5].length, 903_000);
        for (i, found) in found.iter().enumerate() {
            let key = [0, 3, 6, 8].contains(&i);
            assert_eq!((found.key, &found.data), (key, &picture(&frame(key, 720, i as u32 + 1))), "{i}");
        }
        // Upright: a quarter to the right, and moved back into view by the height.
        assert_eq!(shown, [0, 1 << 16, 0, 0xFFFF_0000, 0, 0, 720 << 16, 0, 1 << 30, 1280 << 16, 720 << 16]);
    }

    /// Whatever moment the power fails at: what was whole by then is there.
    #[test]
    fn cut_off_at_any_byte_it_is_mended() {
        let (mp4, file, ends) = film(0, &PIECES);
        let all = play(&ended(&mp4, file.clone())).1;
        // Also while the end was being written, and when that was done.
        let long = [&file[..], &mp4.end()].concat();
        for cut in 0..=long.len() {
            let whole = ends.iter().filter(|end| **end <= cut).count();
            let left = left(&mut Cursor::new(&long[..cut])).unwrap();
            match (whole, left) {
                (0, Left::Odd) => {}
                (0, Left::Nothing) => assert_eq!(cut, 0),
                (1, Left::Nothing) => {}
                (2.., Left::Grew(mended)) => {
                    assert_eq!(mended.length(), ends[whole - 1] as u64);
                    let (_, found) = play(&ended(&mended, long[..cut].to_vec()));
                    let many = [3, 6, 8, 9][whole - 2];
                    assert_eq!(found.len(), many);
                    assert!(found.iter().zip(&all).all(|(a, b)| (a.time, a.key, &a.data) == (b.time, b.key, &b.data)));
                }
                _ => panic!("{cut} {whole}"),
            }
        }
        assert!(matches!(left(&mut Cursor::new(ended(&mp4, file))).unwrap(), Left::Whole));
    }

    #[test]
    fn sound_has_its_own_track() {
        let sound: [&[u8]; 4] = [&[1, 2, 3], &[], &[0, 4], &[5]];
        let (mp4, file, ends) = film_with(0, &PIECES, Some(&sound));
        let whole = ended(&mp4, file.clone());
        // The pictures are what they would be without.
        let (without, other, _) = film(0, &PIECES);
        assert_eq!(play(&whole), play(&ended(&without, other)));
        let all = play_sound(&whole).unwrap();
        let sizes: Vec<_> = all.iter().map(|f| (f.time / 1024, f.length, f.data[0], f.data.len())).collect();
        assert_eq!(sizes[..3], [(0, 1024, 1, 301), (1, 1024, 2, 302), (2, 1024, 3, 303)]);
        assert_eq!(sizes[3..], [(3, 1024, 0, 4), (4, 1024, 4, 304), (5, 1024, 5, 305)]);
        // Mended wherever it is cut off, with the sound that was there.
        for cut in ends[0]..=file.len() {
            let pieces = ends.iter().filter(|end| **end <= cut).count() - 1;
            match left(&mut Cursor::new(&file[..cut])).unwrap() {
                Left::Nothing => assert_eq!(pieces, 0),
                Left::Grew(mended) => {
                    let found = play_sound(&ended(&mended, file[..cut].to_vec())).unwrap();
                    assert_eq!(found, all[..[0, 3, 3, 5, 6][pieces]]);
                }
                _ => panic!("{cut}"),
            }
        }
        // Nobody was heard: no track for it, as if none had been wanted.
        let (mp4, file, _) = film_with(0, &PIECES, Some(&[&[0, 0], &[0], &[], &[]]));
        let silent = ended(&mp4, file);
        assert_eq!((play(&silent), play_sound(&silent)), (play(&whole), None));
    }

    #[test]
    fn what_is_no_film_of_ours_is_left_alone() {
        let (mp4, file, ends) = film(0, &PIECES);
        for odd in [vec![1; 5000], b"RIFF....AVI ".to_vec(), vec![0; 300], file[..20].to_vec()] {
            assert!(matches!(left(&mut Cursor::new(odd)).unwrap(), Left::Odd));
        }
        // Broken in the middle, by a disk that wrote in another order: up to there.
        let mut broken = file.clone();
        broken[ends[2]..][..200].fill(0);
        let Left::Grew(mended) = left(&mut Cursor::new(&broken)).unwrap() else { panic!() };
        assert_eq!(mended.length(), ends[2] as u64);
        // Nothing of a long film can be read: nobody throws it away.
        broken[ends[0]..].fill(0);
        broken.resize(MOST as usize + 5000, 0);
        assert!(matches!(left(&mut Cursor::new(&broken)).unwrap(), Left::Odd));
        // An end that says it is longer than the file.
        let mut whole = ended(&mp4, file);
        whole.truncate(whole.len() - 1);
        assert!(matches!(left(&mut Cursor::new(whole)).unwrap(), Left::Odd));
    }

    /// Beyond 4 GB the places are told in 64 bits. Nothing so large is made here.
    #[test]
    fn a_large_film_has_large_places() {
        let (mut mp4, ..) = film(0, &PIECES[..1]);
        mp4.length = 5 << 30;
        let piece = mp4.piece(&[Sample { time: 9100, key: true, data: vec![0, 0, 0, 1, 5] }], 12_000, &[], 0);
        mp4.adds(&piece);
        let end = mp4.end();
        let table = path(&end[8..], &[b"trak", b"mdia", b"minf", b"stbl"]).unwrap();
        let places = within(table, b"co64").unwrap();
        assert_eq!((number(places, 4), number(places, 16)), (Some(2), Some(1)));
        assert_eq!(&mp4.patch().1[8..], &(mp4.length() - 28).to_be_bytes());
    }
}
