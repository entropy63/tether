//! A photo from the phone that is the PC's camera, on a connection of its own: see "A photo" in
//! `docs/camera.md`. The PC has asked for it over the video's connection
//! ([`crate::camera::PHOTO`]), where a few megabytes would hold the video up.
//!
//! After [`crate::types::Request::CameraPhoto`] is answered with [`crate::types::Response::Files`]
//! the connection carries the frames of [`crate::files`]: the phone sends the photo as the data of
//! file 0, the PC says how much it has, and last whether it is kept.

use std::io::{self, ErrorKind};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::camera::NoCamera;
use crate::files::{live, Came, FileLine, Flow, PIECE, SILENCE, SMALL_PIECE, TELL_EVERY};

/// The largest photo that is taken. One of 12 megapixels has 4 to 15 MB.
pub const MAX_PHOTO: u64 = 64 * 1024 * 1024;
/// It is there after this long, or it does not come.
const WHOLE: Duration = Duration::from_secs(60);

/// What the PC says.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Word {
    /// So many bytes are here.
    Has(u64),
    /// All of it is, and it has its name.
    Kept,
    No(NotKept),
}

/// Why the PC could not keep it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotKept {
    /// The disk is full.
    Space,
    /// It could not be written. Also any reason of a later PC.
    #[serde(other)]
    Disk,
}

/// What the phone hears in place of "kept".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoRefused {
    /// The PC has not asked for it, or does not wait for it any more.
    Camera(NoCamera),
    Disk(NotKept),
}

/// Where the PC's part of the app puts a photo. Dropped before [`PhotoSink::keep`]: the connection
/// has ended, and nothing of it may stay.
pub trait PhotoSink: Send {
    fn piece(&mut self, bytes: &[u8]) -> Result<(), NotKept>;
    /// That was all of it.
    fn keep(self: Box<Self>) -> Result<(), NotKept>;
}

/// The PC's side.
pub(crate) fn serve(line: &mut FileLine, total: u64, mut sink: Box<dyn PhotoSink>) -> io::Result<()> {
    let until = Instant::now() + WHOLE;
    let (mut has, mut told) = (0, 0);
    let mut piece = vec![0; PIECE];
    while has < total {
        let left = until.saturating_duration_since(Instant::now());
        match line.next::<Word>(SILENCE.min(left))? {
            Some(Came::Data { n: 0, len }) if (1..=total - has).contains(&(len as u64)) => {
                let n = line.take(&mut piece[..len])?;
                if let Err(why) = sink.piece(&piece[..n]) {
                    return goodbye(line, Word::No(why));
                }
                has += n as u64;
                if has - told >= TELL_EVERY || line.drained() {
                    told = has;
                    line.word(&Word::Has(has))?;
                    line.flush()?;
                }
            }
            Some(_) => return Err(ErrorKind::InvalidData.into()),
            None => return Err(ErrorKind::TimedOut.into()),
        }
    }
    let word = sink.keep().map_or_else(Word::No, |()| Word::Kept);
    goodbye(line, word)
}

/// The phone closes when it has heard this. Closed here first, it might not hear it.
fn goodbye(line: &mut FileLine, word: Word) -> io::Result<()> {
    const LAST_WORD: Duration = Duration::from_secs(1);
    line.word(&word)?;
    line.flush()?;
    let until = Instant::now() + LAST_WORD;
    while let Ok(Some(Came::Data { len, .. })) = line.next::<Word>(until.saturating_duration_since(Instant::now())) {
        line.take(&mut vec![0; len])?;
    }
    Ok(())
}

/// The phone's side. Returns once the PC has kept it, or could not.
pub(crate) fn send(line: &mut FileLine, photo: &[u8]) -> io::Result<Result<(), NotKept>> {
    let (mut flow, mut rest) = (Flow::default(), photo);
    loop {
        if !rest.is_empty() && flow.room() {
            let (piece, more) = rest.split_at(rest.len().min(if live() { SMALL_PIECE } else { PIECE }));
            line.data(0, piece)?;
            line.flush()?;
            flow.went(piece.len(), Instant::now());
            rest = more;
        }
        let wait = if !rest.is_empty() && flow.room() { Duration::ZERO } else { SILENCE };
        match line.next(wait)? {
            Some(Came::Word(Word::Has(bytes))) if flow.told(bytes, Instant::now(), live()) => {}
            Some(Came::Word(Word::Kept)) if rest.is_empty() => return Ok(Ok(())),
            Some(Came::Word(Word::No(why))) => return Ok(Err(why)),
            Some(_) => return Err(ErrorKind::InvalidData.into()),
            None if wait.is_zero() => {}
            None => return Err(ErrorKind::TimedOut.into()),
        }
    }
}
