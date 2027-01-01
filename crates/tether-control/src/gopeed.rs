//! The owner's download manager "Gopeed Custom": the narrow pipe it opens for Tether, and what
//! goes over it. Its side is described in its own `docs/tether-door.md`.
//!
//! It is a program of somebody else: what it says has a limit, is taken apart into what is known
//! here, and anything that does not fit ends the connection. Nothing here prints a name, a link
//! or a password.

use std::collections::hash_map::{Entry, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use tether_link::downloads::{
    self, After, AfterAction, AfterPhase, Download, DownloadState, UnpackState, Unpacking, Why, FILES_PAGE,
};
use zeroize::Zeroizing;

/// The version of its messages that is understood here.
const VERSION: u64 = 1;
/// The longest answer, with its line break.
const LONGEST: usize = 1024 * 1024;
/// So many parts of one list are read: many times more than anybody has.
const PARTS: usize = 200;
/// So many pages of finished downloads are looked through for one of them.
const PAGES: u32 = 10;

/// Why its pipe could not be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenNo {
    /// There is none.
    NotThere,
    /// All places are taken for the moment.
    Busy,
    /// Another program than the one the person confirmed has it. It was told nothing.
    Another,
    Failed,
}

/// The process behind the pipe.
pub trait Program: Send + Sync {
    /// How many bytes it has written since it began. Costs nothing, and the program does not
    /// notice. `None`: it has ended.
    fn wrote(&self) -> Option<u64>;
}

/// An open pipe to it.
pub trait Stream: Send {
    /// All of it, in time.
    fn send(&mut self, bytes: &[u8], until: Instant) -> bool;
    /// What has come, as soon as there is something. 0: it was closed. `None`: nothing in time.
    fn take(&mut self, room: &mut [u8], until: Instant) -> Option<usize>;
    /// It is still open, and nothing has come that was not asked for.
    fn quiet(&mut self) -> bool;
    fn program(&self) -> Arc<dyn Program>;
}

/// The download manager on this PC.
pub trait Gopeed: Send + Sync + 'static {
    /// Open its pipe. Only if `exe` is behind it, which is looked at anew every time.
    fn open(&self, exe: &Path) -> Result<Box<dyn Stream>, OpenNo>;
    /// The Gopeed Custom that has the pipe now. It is told nothing. `None` also for a program
    /// that is none: the person is not even to be offered it.
    fn behind(&self) -> Option<PathBuf>;
    /// Where it is on this PC, as far as Windows or the usual folders tell.
    fn installed(&self) -> Option<PathBuf>;
    fn is_there(&self, exe: &Path) -> bool;
    /// Whether exactly this program runs, with or without a pipe.
    fn runs(&self, exe: &Path) -> bool;
    /// Start it without its window, and never with administrator rights.
    fn start(&self, exe: &Path) -> Result<(), Why>;
}

/// Whether two paths are the same program, as Windows sees it.
pub fn is_same(a: &Path, b: &Path) -> bool {
    let (one, other) = (a.to_string_lossy(), b.to_string_lossy());
    // Both ways: the sign for Kelvin becomes a "k" in small letters, and is another one on a disk.
    a == b || one.to_lowercase() == other.to_lowercase() && one.to_uppercase() == other.to_uppercase()
}

/// One question. What is `None` is left out: it refuses what does not belong to an action.
#[derive(Serialize, Default)]
pub(crate) struct Question<'a> {
    #[serde(rename = "do")]
    pub what: &'static str,
    /// [`Line::ask`] counts it.
    pub n: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<&'a str>,
    /// Only ever `true`, and only to one that says it can: see [`List::can_keep`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<&'a str>,
    /// In base64.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torrent: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<&'a [u32]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<&'static str>,
}

impl Question<'_> {
    /// More than it takes in JSON, so that it never has to be copied to a larger place: a
    /// password would be left behind in the smaller one.
    fn room(&self) -> usize {
        let texts = [self.run, self.id, self.link, self.look, self.password];
        let texts: usize = texts.iter().flatten().map(|t| t.len() * 6).sum();
        512 + texts + self.torrent.map_or(0, str::len) + self.files.map_or(0, |f| f.len() * 11)
    }
}

/// What is left of the time for several questions.
pub(crate) fn left(until: Instant) -> Duration {
    until.saturating_duration_since(Instant::now())
}

/// Why a question has no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum No {
    /// It says why. The connection is still good; after all others it is not.
    Why(Why),
    /// It never got the question.
    NotSent,
    /// It got the question, and then the connection ended.
    Closed,
    /// Nothing came in time, or nothing that makes sense.
    Silent,
}

/// A connection, and the number of its last question.
pub(crate) struct Line {
    stream: Box<dyn Stream>,
    n: i64,
    pub used: Instant,
}

#[derive(Deserialize)]
struct Head {
    v: u64,
    #[serde(default)]
    n: i64,
    ok: bool,
    #[serde(default)]
    code: Code,
}

impl Line {
    pub fn new(stream: Box<dyn Stream>) -> Self {
        Self { stream, n: 0, used: Instant::now() }
    }

    pub fn program(&self) -> Arc<dyn Program> {
        self.stream.program()
    }

    pub fn ask<A: DeserializeOwned>(&mut self, question: Question, most: Duration) -> Result<A, No> {
        if !self.stream.quiet() {
            return Err(No::NotSent);
        }
        let until = Instant::now() + most;
        self.n += 1;
        let question = Question { n: self.n, ..question };
        let mut line = Zeroizing::new(Vec::with_capacity(question.room()));
        serde_json::to_writer(&mut *line, &question).map_err(|_| No::NotSent)?;
        line.push(b'\n');
        if !self.stream.send(&line, until) {
            // It may have taken all but the end: that is no question.
            return Err(if Instant::now() < until { No::NotSent } else { No::Silent });
        }
        drop(line);
        let answer = self.answer(until)?;
        self.used = Instant::now();
        let head: Head = serde_json::from_slice(&answer).map_err(|_| No::Silent)?;
        if head.v != VERSION || head.n != self.n {
            return Err(No::Silent);
        }
        if !head.ok {
            return Err(No::Why(head.code.0));
        }
        serde_json::from_slice(&answer).map_err(|_| No::Silent)
    }

    /// One line, and nothing after it.
    fn answer(&mut self, until: Instant) -> Result<Vec<u8>, No> {
        let mut answer = Vec::new();
        let mut room = [0u8; 16 * 1024];
        loop {
            let length = match self.stream.take(&mut room, until) {
                None => return Err(No::Silent),
                Some(0) => return Err(No::Closed),
                Some(length) => length.min(room.len()),
            };
            let came = &room[..length];
            let end = came.iter().position(|b| *b == b'\n');
            if answer.len() + length > LONGEST || end.is_some_and(|at| at + 1 != length) {
                return Err(No::Silent);
            }
            answer.extend_from_slice(came);
            if end.is_some() {
                return Ok(answer);
            }
        }
    }
}

/// One of its codes. They are Tether's own, but for the line in the middle.
#[derive(Clone, Copy, Default)]
struct Code(Why);

impl<'de> Deserialize<'de> for Code {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let code = String::deserialize(from)?.replace('-', "_");
        Ok(Self(serde_json::from_value(code.into()).unwrap_or_default()))
    }
}

#[derive(Deserialize)]
struct Reason {
    #[serde(default)]
    code: Code,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TheirUnpack {
    #[serde(default)]
    state: UnpackState,
    #[serde(default)]
    percent: u8,
    why: Option<Reason>,
}

/// A download in its words.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TheirRow {
    id: String,
    name: String,
    state: DownloadState,
    size: Option<u64>,
    done: u64,
    speed: Option<u64>,
    files: Option<u32>,
    torrent: bool,
    uploading: bool,
    up_speed: Option<u64>,
    can_unpack: bool,
    unpack: Option<TheirUnpack>,
    why: Option<Reason>,
    added: u64,
    finished: Option<u64>,
}

impl TheirRow {
    /// `None`: it has no proper id.
    fn ours(self) -> Option<Download> {
        let why = |reason: Option<Reason>| reason.map(|r| r.code.0);
        Download {
            id: self.id,
            name: self.name,
            state: self.state,
            size: self.size,
            done: self.done,
            speed: self.speed,
            files: self.files,
            torrent: self.torrent,
            uploading: self.uploading,
            up_speed: self.up_speed,
            can_unpack: self.can_unpack,
            unpack: self.unpack.map(|u| Unpacking { state: u.state, percent: u.percent, why: why(u.why) }),
            why: why(self.why),
            added: self.added,
            finished: self.finished,
        }
        .clean()
    }
}

fn ours(rows: Vec<TheirRow>) -> Vec<Download> {
    rows.into_iter().filter_map(TheirRow::ours).collect()
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct TheirAfter {
    can: bool,
    action: String,
    phase: AfterPhase,
    seconds: u32,
    paused: u32,
    failed: bool,
}

impl TheirAfter {
    pub fn ours(self) -> After {
        let action = match self.action.as_str() {
            "nothing" | "" => AfterAction::Nothing,
            "sleep" => AfterAction::Sleep,
            "shutdown" => AfterAction::ShutDown,
            _ => AfterAction::Unknown,
        };
        let Self { can, phase, seconds, paused, failed, .. } = self;
        After { can, action, phase, seconds, paused, failed }
    }
}

#[derive(Deserialize)]
struct TheirList {
    run: String,
    counter: u64,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    more: bool,
    #[serde(default)]
    rows: Vec<TheirRow>,
    #[serde(default)]
    gone: Vec<String>,
    #[serde(default)]
    finished: u32,
    #[serde(default)]
    after: TheirAfter,
    #[serde(default, rename = "canKeep")]
    can_keep: bool,
}

/// All that is new since a place in its list.
#[derive(Default)]
pub(crate) struct List {
    /// Where to go on from: the run and the counter.
    pub place: (String, u64),
    pub full: bool,
    pub rows: Vec<Download>,
    pub gone: Vec<String>,
    pub finished: u32,
    pub after: After,
    /// It can take one that is not finished off the list and keep what has arrived. An older one
    /// does not say so.
    pub can_keep: bool,
}

/// Read what is new since `place`, all parts of it, which may take `most` together.
pub(crate) fn list(line: &mut Line, place: Option<&(String, u64)>, most: Duration) -> Result<List, No> {
    let until = Instant::now() + most;
    let mut news = List::default();
    let mut place = place.cloned();
    for _ in 0..PARTS {
        let (run, since) = (place.as_ref().map(|p| p.0.as_str()), place.as_ref().map(|p| p.1));
        let part: TheirList = line.ask(Question { what: "list", run, since, ..Default::default() }, left(until))?;
        if part.full {
            // Also when it was started anew in the middle.
            news = List { full: true, ..List::default() };
        }
        news.rows.extend(ours(part.rows));
        news.gone.extend(part.gone);
        news.place = (part.run, part.counter);
        (news.finished, news.after, news.can_keep) = (part.finished, part.after.ours(), part.can_keep);
        if !part.more {
            return Ok(news);
        }
        place = Some(news.place.clone());
    }
    Err(No::Silent)
}

#[derive(Deserialize)]
struct TheirPage {
    #[serde(default)]
    page: u32,
    #[serde(default)]
    pages: u32,
    #[serde(default)]
    count: u32,
    #[serde(default)]
    rows: Vec<TheirRow>,
}

pub(crate) fn finished(line: &mut Line, page: u32, most: Duration) -> Result<downloads::FinishedPage, No> {
    let question = Question { what: "finished", page: Some(page), ..Default::default() };
    let TheirPage { page, pages, count, rows } = line.ask(question, most)?;
    Ok(downloads::FinishedPage { page, pages, count, rows: ours(rows) })
}

/// Look for a download from the beginning, for no longer than `most`. `None`: it has none with this
/// id, or it is one that finished very long ago.
pub(crate) fn find(line: &mut Line, id: &str, most: Duration) -> Result<Option<Download>, No> {
    let until = Instant::now() + most;
    let known = list(line, None, most)?.rows.into_iter().rfind(|r| r.id == id);
    if known.is_some() {
        return Ok(known);
    }
    for page in 1..=PAGES {
        let page = finished(line, page, left(until))?;
        if let Some(row) = page.rows.into_iter().find(|r| r.id == id) {
            return Ok(Some(row));
        }
        if page.page >= page.pages {
            break;
        }
    }
    Ok(None)
}

#[derive(Deserialize)]
struct OneRow {
    row: TheirRow,
}

/// Something that answers with the download as it is then.
pub(crate) fn row(line: &mut Line, question: Question, most: Duration) -> Result<Download, No> {
    let id = question.id;
    let row = line.ask::<OneRow>(question, most)?.row.ours();
    row.filter(|r| Some(r.id.as_str()) == id).ok_or(No::Silent)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TheirRemoved {
    moved: u32,
    stayed: u32,
    why: Option<Reason>,
    folder_stays: bool,
}

pub(crate) fn removed(line: &mut Line, question: Question, most: Duration) -> Result<downloads::DownloadsAnswer, No> {
    let TheirRemoved { moved, stayed, why, folder_stays } = line.ask(question, most)?;
    Ok(downloads::DownloadsAnswer::Removed { moved, stayed, why: why.map(|w| w.code.0), folder_stays })
}

#[derive(Deserialize)]
struct Begun {
    look: String,
}

/// Begin a look: its id.
pub(crate) fn look(line: &mut Line, question: Question, most: Duration) -> Result<String, No> {
    let look = line.ask::<Begun>(question, most)?.look;
    downloads::is_download_id(&look).then_some(look).ok_or(No::Silent)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TheirFile {
    n: u32,
    name: String,
    folder: String,
    size: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TheirFound {
    state: String,
    why: Option<Reason>,
    name: String,
    size: Option<u64>,
    torrent: bool,
    web_page: bool,
    count: u32,
    page: u32,
    pages: u32,
    files: Vec<TheirFile>,
    folders: Vec<TheirFile>,
}

/// How a look stands.
pub(crate) enum Looked {
    Looking,
    Failed(Why),
    /// With its own numbers for the files of this page.
    Ready(downloads::Found, Vec<u32>),
}

pub(crate) fn look_result(line: &mut Line, look: &str, page: u32, most: Duration) -> Result<Looked, No> {
    let page = page.max(1);
    let question = Question { what: "look-result", look: Some(look), page: Some(page), ..Default::default() };
    let found: TheirFound = line.ask(question, most)?;
    // The phone is promised the numbers from 0 to the last, without gaps: the place in the list.
    let begins = (page as usize - 1).saturating_mul(FILES_PAGE);
    let theirs = found.files.iter().map(|f| f.n).collect();
    let here = (found.count as usize).saturating_sub(begins).min(FILES_PAGE);
    let file = |(at, f): (usize, TheirFile)| downloads::FoundFile {
        n: (begins + at) as u32,
        name: f.name,
        folder: f.folder,
        size: f.size,
    };
    Ok(match found.state.as_str() {
        "looking" => Looked::Looking,
        "failed" => Looked::Failed(found.why.map_or(Why::Unknown, |w| w.code.0)),
        // With one too few or too many nobody knows which is which.
        "ready" if found.files.len() != here => return Err(No::Silent),
        "ready" => {
            let found = downloads::Found {
                name: found.name,
                size: found.size,
                torrent: found.torrent,
                web_page: found.web_page,
                count: found.count,
                page: found.page,
                pages: found.pages,
                files: found.files.into_iter().enumerate().map(file).collect(),
                folders: found.folders.into_iter().map(|f| downloads::Folder { n: f.n, name: f.name }).collect(),
            };
            Looked::Ready(found, theirs)
        }
        _ => return Err(No::Silent),
    })
}

/// Its own numbers for the files at these `places`. `known` has those of the pages that a phone has
/// looked at; the other pages are asked for.
pub(crate) fn numbers(
    line: &mut Line,
    look: &str,
    places: &[u32],
    known: &mut HashMap<u32, Vec<u32>>,
    until: Instant,
) -> Result<Vec<u32>, No> {
    let mut number = |place: &u32| {
        let (page, at) = (place / FILES_PAGE as u32 + 1, *place as usize % FILES_PAGE);
        let theirs = match known.entry(page) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => match look_result(line, look, page, left(until))? {
                Looked::Ready(_, theirs) => new.insert(theirs),
                Looked::Failed(why) => return Err(No::Why(why)),
                Looked::Looking => return Err(No::Why(Why::NotReady)),
            },
        };
        theirs.get(at).copied().ok_or(No::Why(Why::BadFiles))
    };
    places.iter().map(&mut number).collect()
}

#[derive(Deserialize)]
struct Done {}

/// Something that answers with nothing but "ok".
pub(crate) fn done(line: &mut Line, question: Question, most: Duration) -> Result<(), No> {
    line.ask::<Done>(question, most).map(|_| ())
}

#[derive(Deserialize)]
struct TheirAdded {
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    missing: u32,
}

pub(crate) fn download(line: &mut Line, question: Question, most: Duration) -> Result<(Vec<String>, u32), No> {
    line.ask::<TheirAdded>(question, most).map(|a| (a.ids, a.missing))
}

#[derive(Deserialize)]
struct OneAfter {
    after: TheirAfter,
}

pub(crate) fn after(line: &mut Line, action: AfterAction, most: Duration) -> Result<After, No> {
    let action = match action {
        AfterAction::Sleep => "sleep",
        AfterAction::ShutDown => "shutdown",
        AfterAction::Nothing | AfterAction::Unknown => "nothing",
    };
    let question = Question { what: "after", action: Some(action), ..Default::default() };
    line.ask::<OneAfter>(question, most).map(|a| a.after.ours())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_the_same_only_if_windows_says_so() {
        let same = |a: &str, b: &str| is_same(Path::new(a), Path::new(b));
        assert!(same(r"C:\Desktop\Gopeed.exe", r"c:\DESKTOP\gopeed.EXE"));
        assert!(same(r"C:\Übung\مجلد\a.exe", r"c:\übung\مجلد\A.EXE"));
        // Letters that only look alike, or are one in another writing: other folders on a disk.
        assert!(!same(r"C:\Desktop\a.exe", "C:\\Des\u{212a}top\\a.exe"));
        assert!(!same(r"C:\Files\a.exe", "C:\\F\u{131}les\\a.exe"));
        assert!(!same(r"C:\Strasse\a.exe", r"C:\Straße\a.exe"));
    }
}
