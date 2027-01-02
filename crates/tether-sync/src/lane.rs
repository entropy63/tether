//! Files on a connection of their own ([`tether_link::files`]): the words, and what both sides
//! need. The PC's rules are in `hub/lane.rs`, the phone's in [`FetchLane`] and [`GiveLane`].
//! Described in docs/sync-protocol.md.

mod fetch;
mod give;

use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tether_link::files::{live, FileLine, Flow, PIECE, SMALL_PIECE, TELL_EVERY};
use tether_link::LinkError;

use crate::hub::version;
use crate::replica::{Progress, SyncError};
use crate::wire::{Part, Why};

pub use fetch::{FetchLane, Wanted};
pub use give::GiveLane;

/// Files asked for, or announced, before the first of them is through: so that small ones
/// follow each other without a wait in between.
pub(crate) const AHEAD: usize = 32;
/// How often, at most, anything is said about how far it is.
pub(crate) const TICK: Duration = Duration::from_millis(250);
/// How often a file is begun anew because it changed meanwhile.
pub(crate) const TRIES: u32 = 3;

/// `n` stands for one file going once. The phone counts them; no number comes twice on one
/// connection. Times are in milliseconds.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "w", rename_all = "snake_case")]
pub(crate) enum Word {
    /// Phone: send this. It has `offset` bytes of the version `tag`.
    Get { n: u32, id: String, part: Part, offset: u64, tag: u64 },
    /// PC: here it comes, from `from` on.
    Head { n: u32, total: u64, tag: u64, from: u64 },
    /// Phone: this is to come.
    Put { n: u32, id: String, part: Part, total: u64, tag: u64 },
    /// PC: send it from here on.
    Have { n: u32, from: u64 },
    /// Sender: that was all. `same`: the file is still the one it was at the start, else what
    /// went is of no use. `storage`: how long reading it took.
    End { n: u32, same: bool, storage: u64 },
    /// Receiver: all of it is here.
    Kept { n: u32, storage: u64 },
    /// Receiver: it has taken so many bytes of data since the connection began.
    Told { bytes: u64 },
    /// Either: this one is over.
    No { n: u32, why: Why },
    /// Phone: all files of this item have their names.
    Arrived { id: String, storage: u64 },
    /// Phone: it cannot send this item (any more).
    Cannot { id: String },
    #[serde(other)]
    Unknown,
}

/// What a transfer took, for one line in the log: never a name, an id or an address.
#[derive(Clone, Debug)]
pub(crate) struct Took {
    began: Instant,
    /// [`FileLine::waited`] at the start.
    waited: Duration,
    pub bytes: u64,
    pub files: usize,
    /// Reading or writing on this side, and on the other.
    pub storage: Duration,
    pub there: Duration,
}

impl Took {
    pub fn start() -> Self {
        Self::start_at(Duration::ZERO)
    }

    pub fn start_at(waited: Duration) -> Self {
        let none = Duration::ZERO;
        Self { began: Instant::now(), waited, bytes: 0, files: 0, storage: none, there: none }
    }

    fn speed(&self) -> String {
        let secs = self.began.elapsed().as_secs_f64().max(0.001);
        let mb = self.bytes as f64 / 1e6;
        format!("{mb:.1} MB in {secs:.2} s, {:.1} MB/s", mb / secs)
    }

    /// By requests and answers, as with an older app.
    pub fn in_pieces(&self, way: &str) -> String {
        format!("files: {way}, {}, piece by piece", self.speed())
    }

    pub fn on_lane(&self, way: &str, waited: Duration) -> String {
        format!(
            "files: {} {way}, {}, own connection; waited {:.2} s for the network, {:.2} s for storage here, {:.2} s there",
            self.files,
            self.speed(),
            waited.saturating_sub(self.waited).as_secs_f64(),
            self.storage.as_secs_f64(),
            self.there.as_secs_f64(),
        )
    }
}

pub(crate) fn millis(time: Duration) -> u64 {
    time.as_millis() as u64
}

/// What is sent.
pub(crate) enum Source {
    File(File),
    Memory(Vec<u8>),
}

/// One file on its way out.
pub(crate) struct Out {
    pub n: u32,
    pub id: String,
    pub part: Part,
    source: Source,
    pub total: u64,
    pub tag: u64,
    pub at: u64,
    storage: Duration,
}

impl Out {
    /// Only a plain file of at most the size that is allowed.
    pub fn file(n: u32, id: &str, part: Part, path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let data = file.metadata()?;
        if !data.is_file() || data.len() > part.limit() {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(Self::new(n, id, part, Source::File(file), data.len(), version(&data)))
    }

    pub fn memory(n: u32, id: &str, part: Part, bytes: Vec<u8>) -> Self {
        let total = bytes.len() as u64;
        Self::new(n, id, part, Source::Memory(bytes), total, 0)
    }

    fn new(n: u32, id: &str, part: Part, source: Source, total: u64, tag: u64) -> Self {
        Self { n, id: id.to_owned(), part, source, total, tag, at: 0, storage: Duration::ZERO }
    }

    pub fn start_from(&mut self, at: u64) -> io::Result<()> {
        if let Source::File(file) = &mut self.source {
            file.seek(SeekFrom::Start(at))?;
        }
        self.at = at;
        Ok(())
    }

    /// Fill `out`; `false` when there is less than there was at the start.
    fn read(&mut self, out: &mut [u8]) -> bool {
        let started = Instant::now();
        let read = match &mut self.source {
            Source::File(file) => file.read_exact(out).is_ok(),
            Source::Memory(bytes) => {
                let from = self.at as usize;
                bytes.get(from..from + out.len()).map(|b| out.copy_from_slice(b)).is_some()
            }
        };
        self.storage += started.elapsed();
        read
    }

    fn same(&self) -> bool {
        match &self.source {
            Source::File(file) => file.metadata().is_ok_and(|now| version(&now) == self.tag),
            Source::Memory(_) => true,
        }
    }
}

/// How a file ended.
pub(crate) struct Sent {
    /// It did not change meanwhile.
    pub same: bool,
    pub storage: Duration,
}

/// The sending side of a connection. Holds one piece in memory and no more.
pub(crate) struct Giver {
    pub flow: Flow,
    piece: Box<[u8]>,
}

impl Giver {
    pub fn new() -> Self {
        Self { flow: Flow::default(), piece: vec![0; PIECE].into() }
    }

    /// Send the next piece of `out`. `Some`: that was the last.
    pub fn go_on(&mut self, line: &mut FileLine, out: &mut Out) -> io::Result<Option<Sent>> {
        let left = out.total - out.at;
        let mut whole = true;
        if left > 0 {
            let most = if live() { SMALL_PIECE } else { PIECE };
            let piece = &mut self.piece[..left.min(most as u64) as usize];
            whole = out.read(piece);
            if whole {
                line.data(out.n, piece)?;
                self.flow.went(piece.len(), Instant::now());
                out.at += piece.len() as u64;
            }
        }
        if whole && out.at < out.total {
            return Ok(None);
        }
        let same = whole && out.same();
        line.word(&Word::End { n: out.n, same, storage: millis(out.storage) })?;
        Ok(Some(Sent { same, storage: out.storage }))
    }
}

/// Where one file goes that comes in.
pub(crate) enum Sink {
    File(File, PathBuf),
    Memory(Vec<u8>),
}

pub(crate) struct In {
    pub sink: Sink,
    pub total: u64,
    pub at: u64,
    pub storage: Duration,
}

impl In {
    pub fn add(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() as u64 > self.total - self.at {
            return Err(ErrorKind::InvalidData.into());
        }
        let started = Instant::now();
        match &mut self.sink {
            Sink::File(file, _) => file.write_all(bytes)?,
            Sink::Memory(all) => all.extend_from_slice(bytes),
        }
        self.storage += started.elapsed();
        self.at += bytes.len() as u64;
        Ok(())
    }
}

/// The receiving side of a connection: one piece in memory, and how much the other side has
/// been told of.
pub(crate) struct Taker {
    pub piece: Box<[u8]>,
    bytes: u64,
    told: u64,
}

impl Taker {
    pub fn new() -> Self {
        Self { piece: vec![0; PIECE].into(), bytes: 0, told: 0 }
    }

    /// Take the data that came into [`Taker::piece`].
    pub fn take(&mut self, line: &mut FileLine, len: usize) -> io::Result<()> {
        line.take(&mut self.piece[..len])?;
        self.bytes += len as u64;
        Ok(())
    }

    /// After it was written: so a slow disk holds the sender back.
    pub fn tell(&mut self, line: &mut FileLine) -> io::Result<()> {
        let new = self.bytes - self.told;
        if new >= TELL_EVERY || new >= SMALL_PIECE as u64 && line.drained() {
            self.told = self.bytes;
            line.word(&Word::Told { bytes: self.bytes })?;
        }
        Ok(())
    }
}

/// How an item stands on the phone after a step.
#[derive(Debug, PartialEq, Eq)]
pub struct Moved {
    pub id: String,
    /// An error is this item's own; the connection is still good.
    pub now: Result<Progress, SyncError>,
    /// When it is done: a line for the log.
    pub note: Option<String>,
}

pub(crate) fn lost(e: io::Error) -> SyncError {
    match e.kind() {
        ErrorKind::InvalidData | ErrorKind::InvalidInput => SyncError::Protocol,
        _ => SyncError::Link(LinkError::Unreachable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_from_a_later_version_is_passed_over() {
        let word: Word = serde_json::from_str(r#"{"w":"sing","n":4}"#).unwrap();
        assert!(matches!(word, Word::Unknown));
        let text = serde_json::to_string(&Word::Head { n: 1, total: 2, tag: 3, from: 0 }).unwrap();
        assert_eq!(text, r#"{"w":"head","n":1,"total":2,"tag":3,"from":0}"#);
    }

    #[test]
    fn the_longest_word_fits() {
        let id = "f".repeat(32);
        let word = Word::Get { n: u32::MAX, id, part: Part::File(u32::MAX), offset: u64::MAX, tag: u64::MAX };
        assert!(serde_json::to_vec(&word).unwrap().len() < tether_link::files::MAX_WORD / 4);
    }

    #[test]
    fn the_line_for_the_log_says_how_fast_and_what_it_waited_for() {
        let mut took = Took::start_at(Duration::from_secs(1));
        (took.bytes, took.files) = (200_000_000, 1);
        took.storage = Duration::from_millis(300);
        let line = took.on_lane("to a phone", Duration::from_secs(3));
        assert!(line.starts_with("files: 1 to a phone, 200.0 MB in 0.00 s, "), "{line}");
        assert!(line.ends_with("waited 2.00 s for the network, 0.30 s for storage here, 0.00 s there"), "{line}");
    }
}
