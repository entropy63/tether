//! The downloads of the PC's download manager, for all phones together (`docs/downloads.md`).
//!
//! There is one copy of its list here, kept by one thread, and every phone is served from that:
//! the download manager is asked once, however many phones look. The thread is there only while
//! a phone wants to know something, and a few seconds after. What a phone wants done goes over
//! connections of its own, so that a slow answer holds up nobody else; and nothing waits for
//! the download manager with a lock held, nor under any lock of the rest of Tether.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine;
use tether_link::downloads::board::Board;
use tether_link::downloads::{
    is_download_id, Download, DownloadState, DownloadsAnswer, DownloadsAre, DownloadsAsk, DownloadsCard, DownloadsDone,
    DownloadsNow, TorrentParts, TorrentPieces, UnpackState, Why,
};
use tether_link::Fingerprint;

use crate::gopeed::{self, Gopeed, Line, List, Looked, No, OpenNo, Program, Question};

/// How often things are done, and how long they may take.
#[derive(Clone, Copy, Debug)]
pub struct DownloadTimes {
    /// The list is asked for this often while a phone has the page open.
    pub page: Duration,
    /// And for the card on Home: while something downloads, and otherwise.
    pub card: Duration,
    pub card_idle: Duration,
    /// And for a phone that only wants to hear of finished ones, while something downloads.
    pub signal: Duration,
    /// How long after its last question a phone still counts as looking.
    pub linger: Duration,
    /// How long a connection that nobody uses stays open. The download manager itself ends it
    /// after 60 seconds.
    pub keep: Duration,
    /// How long the list may take.
    pub list: Duration,
    /// How long something to be done may take. The download manager itself answers after 20
    /// seconds, and after 60 where files are taken away.
    pub act: Duration,
    pub act_long: Duration,
    /// How long that waits for its turn.
    pub turn: Duration,
    /// So long after it was started the download manager may need to be there.
    pub start: Duration,
    /// A torrent that comes in pieces is dropped after this much silence.
    pub parts: Duration,
    /// How often a waiting phone is looked at: whether it is still connected, and what came of
    /// its link.
    pub look: Duration,
}

impl Default for DownloadTimes {
    fn default() -> Self {
        let secs = Duration::from_secs;
        Self {
            page: secs(1),
            card: secs(2),
            card_idle: secs(5),
            signal: secs(15),
            linger: secs(5),
            keep: secs(30),
            list: secs(5),
            act: secs(22),
            act_long: secs(62),
            turn: secs(3),
            start: secs(30),
            parts: secs(60),
            look: secs(1),
        }
    }
}

/// So many things are done at once. With the one for the list that makes the three that the
/// download manager takes.
const TURNS: u32 = 2;
/// So many finished downloads are remembered from the pages that phones have looked at.
const SERVED: usize = 1_000;
/// So many torrents may be on their way at once, from all phones.
const COMING: usize = 3;
/// With all places taken: try again so often, and so far apart.
const TRIES: u32 = 10;
const TRY_AGAIN: Duration = Duration::from_millis(100);
/// Less than any new download makes it write to its database, and more than its answers to
/// anybody else who only looks.
const WRITES: u64 = 4096;

/// What a phone wants to know, the most urgent first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wants {
    Page,
    Card,
    /// Only whether something has finished.
    Signal,
}

#[derive(Clone, Copy, Default)]
struct Waiters {
    now: u32,
    /// When the last one left.
    left: Option<Instant>,
}

struct Look {
    phone: Fingerprint,
    connection: u64,
    ready: Option<Ready>,
}

/// What a look has found.
#[derive(Clone)]
struct Ready {
    /// So many files.
    count: u32,
    /// The numbers of the folders.
    folders: Vec<u32>,
    /// The download manager's own numbers for the files, by the pages that the phone has seen. The
    /// phone knows the files by their place.
    files: HashMap<u32, Vec<u32>>,
}

struct Coming {
    connection: u64,
    parts: TorrentParts,
    at: Instant,
}

struct Inside {
    on: bool,
    /// The program the person confirmed.
    exe: Option<PathBuf>,
    /// Another one with every change of these two: whatever began before does not count.
    turn: u64,
    closed: bool,
    board: Board,
    /// Where to go on in its list.
    place: Option<(String, u64)>,
    /// When the list was last asked for, and when that was in milliseconds since 1970.
    looked: Option<Instant>,
    looked_at: Option<u64>,
    /// Ask now, whatever the time.
    hurry: bool,
    waiters: [Waiters; 3],
    /// The thread is there.
    working: bool,
    /// Connections that nobody uses at the moment.
    lines: Vec<Line>,
    acting: u32,
    looks: HashMap<String, Look>,
    coming: HashMap<Fingerprint, Coming>,
    /// Finished downloads that phones have seen on the pages.
    served: HashMap<String, Download>,
    /// It was started from here, and has not been there since.
    started: Option<Instant>,
}

impl Inside {
    fn starting(&self, times: &DownloadTimes) -> bool {
        self.started.is_some_and(|at| at.elapsed() < times.start)
    }

    /// Who wants to know, and until when if nobody waits just now.
    fn wants(&self, times: &DownloadTimes) -> Option<(Wants, Option<Instant>)> {
        [Wants::Page, Wants::Card, Wants::Signal].into_iter().find_map(|what| {
            let who = self.waiters[what as usize];
            let until = who.left.map(|at| at + times.linger).filter(|at| *at > Instant::now());
            (who.now > 0).then_some((what, None)).or(until.map(|at| (what, Some(at))))
        })
    }

    fn every(&self, what: Wants, times: &DownloadTimes) -> Duration {
        match (what, self.board.is()) {
            // It took long and brought nothing.
            (Wants::Page | Wants::Card, DownloadsAre::NoAnswer) => times.card_idle,
            (Wants::Page, _) => times.page,
            (Wants::Card, _) if self.board.is_busy() => times.card,
            (Wants::Card, _) => times.card_idle,
            (Wants::Signal, _) => times.signal,
        }
    }

    fn row(&self, id: &str) -> Option<&Download> {
        self.board.row(id).or_else(|| self.served.get(id))
    }
}

struct Shared {
    gopeed: Arc<dyn Gopeed>,
    times: DownloadTimes,
    inside: Mutex<Inside>,
    /// Something is new for the phones that wait.
    news: Condvar,
    /// Something is new for the thread, or a turn is free.
    work: Condvar,
    /// A download has finished, or the switch was used.
    signal: Box<dyn Fn() + Send + Sync>,
}

/// What came of asking for the list.
enum Told {
    List(List, Arc<dyn Program>),
    Not(DownloadsAre),
}

/// How the program on this PC stands, for the person at the PC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GopeedView {
    /// `None`: none was found.
    pub program: Option<PathBuf>,
    pub running: bool,
    /// It has its pipe for Tether open.
    pub open: bool,
    /// It is not the one the person confirmed: that one has to be confirmed anew.
    pub another: bool,
}

pub struct Downloads(Arc<Shared>);

fn lock(shared: &Shared) -> MutexGuard<'_, Inside> {
    shared.inside.lock().unwrap_or_else(|p| p.into_inner())
}

fn no(why: Why) -> DownloadsAnswer {
    DownloadsAnswer::No { why }
}

impl Downloads {
    /// Off until [`Self::set`] says otherwise. `signal` is called, with no lock held, when a
    /// download has finished.
    pub fn new(gopeed: Arc<dyn Gopeed>, times: DownloadTimes, signal: impl Fn() + Send + Sync + 'static) -> Self {
        let mut board = Board::default();
        board.set(DownloadsAre::Off, false);
        let inside = Inside {
            on: false,
            exe: None,
            turn: 0,
            closed: false,
            board,
            place: None,
            looked: None,
            looked_at: None,
            hurry: false,
            waiters: [Waiters::default(); 3],
            working: false,
            lines: Vec::new(),
            acting: 0,
            looks: HashMap::new(),
            coming: HashMap::new(),
            served: HashMap::new(),
            started: None,
        };
        let (inside, news, work) = (Mutex::new(inside), Condvar::new(), Condvar::new());
        Self(Arc::new(Shared { gopeed, times, inside, news, work, signal: Box::new(signal) }))
    }

    pub fn on(&self) -> bool {
        lock(&self.0).on
    }

    /// The switch, and the program the person confirmed. What phones wait for ends at once, and
    /// what they look at is stopped.
    pub fn set(&self, on: bool, exe: Option<PathBuf>) {
        let on = on && exe.is_some();
        let mut now = lock(&self.0);
        if (now.on, &now.exe) == (on, &exe) {
            return;
        }
        let before = std::mem::replace(&mut now.exe, exe);
        let looks: Vec<String> = now.looks.drain().map(|(id, _)| id).collect();
        now.on = on;
        now.turn += 1;
        (now.place, now.looked, now.looked_at, now.started) = (None, None, None, None);
        now.lines.clear();
        now.coming.clear();
        now.served.clear();
        now.board.set(if on { DownloadsAre::Unknown } else { DownloadsAre::Off }, false);
        if on && now.waiters.iter().any(|w| w.now > 0) {
            self.0.have_worker(&mut now);
        }
        drop(now);
        self.0.news.notify_all();
        self.0.work.notify_all();
        (self.0.signal)();
        if let Some(exe) = before {
            self.0.stop_looks(exe, looks);
        }
    }

    /// The person turns it on for the program that was `shown`. Whether that is still the one:
    /// if not, nothing changes, and there is another one to show.
    pub fn turn_on(&self, shown: &str) -> bool {
        let program = self.look().program.filter(|p| p.to_str() == Some(shown));
        let same = program.is_some();
        if same {
            self.set(true, program);
        }
        same
    }

    /// Tether is ending.
    pub fn close(&self) {
        let mut now = lock(&self.0);
        now.closed = true;
        now.lines.clear();
        drop(now);
        self.0.news.notify_all();
        self.0.work.notify_all();
    }

    /// How the program stands. It is told nothing. Looks at Windows, so not for a thread that
    /// draws.
    pub fn look(&self) -> GopeedView {
        let (confirmed, on_pc) = (lock(&self.0).exe.clone(), &self.0.gopeed);
        let behind = on_pc.behind();
        match (confirmed, behind) {
            (Some(exe), Some(other)) if !gopeed::is_same(&exe, &other) => {
                GopeedView { program: Some(other), running: true, open: true, another: true }
            }
            (_, Some(program)) => GopeedView { program: Some(program), running: true, open: true, another: false },
            (Some(exe), None) if on_pc.is_there(&exe) => {
                GopeedView { running: on_pc.runs(&exe), program: Some(exe), ..GopeedView::default() }
            }
            (confirmed, None) => {
                let program = on_pc.installed();
                let running = program.as_deref().is_some_and(|p| on_pc.runs(p));
                GopeedView { another: confirmed.is_some() && program.is_some(), running, program, open: false }
            }
        }
    }

    pub fn wait(&self, seen: u64, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<DownloadsNow> {
        self.watch(Wants::Page, timeout, gone, |board| board.now(seen))
    }

    pub fn card(&self, seen: u64, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<DownloadsCard> {
        let (began, times) = (Instant::now(), &self.0.times);
        self.watch(Wants::Card, timeout, gone, |board| {
            // Somebody clears the finished ones on a page: Home need not count along.
            let pace = if board.is_busy() { times.card } else { times.card_idle };
            let early = began.elapsed() < pace.min(timeout);
            board.card(seen).filter(|_| !(early && board.card_can_wait(seen)))
        })
    }

    fn watch<T>(
        &self,
        what: Wants,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
        news: impl Fn(&Board) -> Option<T>,
    ) -> Option<T> {
        let _here = self.here(what);
        let (began, times) = (Instant::now(), &self.0.times);
        // What is known from before was true for a while, if somebody looked at it just now.
        let fresh = |at: Instant| at + times.card_idle + times.list > began;
        let mut now = lock(&self.0);
        loop {
            if !now.on || now.looked.is_some_and(fresh) {
                if let Some(news) = news(&now.board) {
                    return Some(news);
                }
            }
            let left = (began + timeout).saturating_duration_since(Instant::now());
            if now.closed || left.is_zero() || gone() {
                return None;
            }
            now = self.0.news.wait_timeout(now, left.min(times.look)).unwrap_or_else(|p| p.into_inner()).0;
        }
    }

    fn here(&self, what: Wants) -> Here<'_> {
        let mut now = lock(&self.0);
        now.waiters[what as usize].now += 1;
        self.0.have_worker(&mut now);
        drop(now);
        self.0.work.notify_all();
        Here(&self.0, what)
    }

    /// While this is held, a phone waits to hear of finished downloads.
    pub fn listen(&self) -> impl Drop + '_ {
        self.here(Wants::Signal)
    }

    /// How many have finished since `mark`. `None`: switched off.
    pub fn done(&self, mark: u64) -> Option<DownloadsDone> {
        let now = lock(&self.0);
        now.on.then(|| now.board.done(mark))
    }

    /// Have something done.
    pub fn act(
        &self,
        phone: Fingerprint,
        connection: u64,
        ask: DownloadsAsk,
        gone: &dyn Fn() -> bool,
    ) -> DownloadsAnswer {
        let (on, turn) = {
            let now = lock(&self.0);
            (now.on && !now.closed, now.turn)
        };
        if !on {
            return no(Why::Off);
        }
        let answer = self.0.act(phone, connection, turn, ask, gone).unwrap_or_else(no);
        let now = lock(&self.0);
        match (now.turn == turn, now.on) {
            (true, _) => answer,
            // It may have been done. Nobody is to see any more of it.
            (false, false) => no(Why::Off),
            (false, true) => no(Why::Closing),
        }
    }

    /// This connection of a phone has ended: nobody wants to know any more what it looked at.
    pub fn ended(&self, phone: Fingerprint, connection: u64) {
        let mut now = lock(&self.0);
        if now.coming.get(&phone).is_some_and(|c| c.connection == connection) {
            now.coming.remove(&phone);
        }
        let mut looks = Vec::new();
        now.looks.retain(|id, look| {
            let ends = (look.phone, look.connection) == (phone, connection);
            if ends {
                looks.push(id.clone());
            }
            !ends
        });
        let exe = now.exe.clone();
        drop(now);
        if let Some(exe) = exe {
            self.0.stop_looks(exe, looks);
        }
    }

    /// Whether a thread is there, how many connections are kept, and how many looks.
    pub fn holds(&self) -> (bool, usize, usize) {
        let now = lock(&self.0);
        (now.working, now.lines.len(), now.looks.len())
    }
}

/// A phone that waits.
struct Here<'a>(&'a Shared, Wants);

impl Drop for Here<'_> {
    fn drop(&mut self) {
        let mut now = lock(self.0);
        let who = &mut now.waiters[self.1 as usize];
        who.now -= 1;
        who.left = Some(Instant::now());
    }
}

/// One of the [`TURNS`].
struct Turn<'a>(&'a Shared);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        lock(self.0).acting -= 1;
        self.0.work.notify_all();
    }
}

impl Shared {
    fn open(&self, exe: &Path) -> Result<Line, OpenNo> {
        let mut tries = 0;
        loop {
            match self.gopeed.open(exe) {
                Err(OpenNo::Busy) if tries < TRIES => std::thread::sleep(TRY_AGAIN),
                opened => return opened.map(Line::new),
            }
            tries += 1;
        }
    }

    /// What it means for the phone that there is no connection.
    fn without(&self, exe: &Path, no: OpenNo) -> DownloadsAre {
        match no {
            OpenNo::NotThere if !self.gopeed.is_there(exe) => DownloadsAre::NoGopeed,
            OpenNo::NotThere if self.gopeed.runs(exe) => DownloadsAre::DoorClosed,
            OpenNo::NotThere => DownloadsAre::NotRunning,
            OpenNo::Another => DownloadsAre::NoGopeed,
            OpenNo::Busy | OpenNo::Failed => DownloadsAre::NoAnswer,
        }
    }

    // The thread that keeps the list.

    fn have_worker(self: &Arc<Self>, now: &mut Inside) {
        if now.working || now.closed || !now.on {
            return;
        }
        let shared = self.clone();
        let started = std::thread::Builder::new().name("downloads".into()).spawn(move || shared.keep_list());
        now.working = started.is_ok();
    }

    fn keep_list(self: Arc<Self>) {
        let times = &self.times;
        let mut line: Option<Line> = None;
        let mut program: Option<(Arc<dyn Program>, u64)> = None;
        let mut now = lock(&self);
        let mut turn = now.turn;
        loop {
            if turn != now.turn {
                (line, program, turn) = (None, None, now.turn);
            }
            let old = |at: Instant, most: Duration| at.elapsed() >= most;
            now.coming.retain(|_, c| !old(c.at, times.parts));
            now.lines.retain(|l| !old(l.used, times.keep));
            line = line.filter(|l| !old(l.used, times.keep));
            let wants = now.wants(times);
            if now.closed || !now.on || wants.is_none() && now.coming.is_empty() {
                now.lines.clear();
                now.working = false;
                return;
            }
            let hurry = std::mem::take(&mut now.hurry);
            let due = wants.map(|(what, _)| match now.looked {
                Some(at) if !hurry => at + now.every(what, times),
                _ => Instant::now(),
            });
            if let Some(due) =
                due.filter(|d| *d > Instant::now()).or(due.is_none().then(|| Instant::now() + times.look))
            {
                // Not beyond the time that something here gets old.
                let ends = wants.and_then(|w| w.1).into_iter();
                let ends = ends.chain(now.coming.values().map(|c| c.at + times.parts));
                let ends = ends.chain(now.lines.iter().chain(&line).map(|l| l.used + times.keep));
                let left = ends.fold(due, Instant::min).saturating_duration_since(Instant::now());
                let left = left.max(Duration::from_millis(1));
                now = self.work.wait_timeout(now, left).unwrap_or_else(|p| p.into_inner()).0;
                continue;
            }
            // Nothing goes on, and one only wants to hear of finished ones: a download that began
            // since makes the program write.
            let only_signal = wants.is_some_and(|w| w.0 == Wants::Signal);
            let idle = only_signal && !hurry && now.board.is() == DownloadsAre::List && !now.board.is_busy();
            let (exe, place) = (now.exe.clone(), now.place.clone());
            let since = now.looked_at.unwrap_or(u64::MAX);
            drop(now);
            let asked_at = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64);
            let quiet = |(program, before): &(Arc<dyn Program>, u64)| {
                program.wrote().is_some_and(|wrote| wrote.saturating_sub(*before) < WRITES)
            };
            let told = match &exe {
                _ if idle && program.as_ref().is_some_and(quiet) => None,
                Some(exe) => Some(self.ask_list(&mut line, exe, place.as_ref())),
                None => Some(Told::Not(DownloadsAre::NoGopeed)),
            };
            now = lock(&self);
            if turn != now.turn {
                continue;
            }
            now.looked = Some(Instant::now());
            let done = now.board.done(0).mark;
            match told {
                None => {}
                Some(Told::List(list, behind)) => {
                    // As of now: its answer is behind it.
                    program = behind.wrote().map(|wrote| (behind, wrote));
                    (now.place, now.looked_at, now.started) = (Some(list.place), Some(asked_at), None);
                    now.board.change(list.full, list.rows, &list.gone, since);
                    now.board.keeps(list.can_keep);
                    now.board.head(list.finished, list.after);
                }
                Some(Told::Not(is)) => {
                    // All of it again, once it is back.
                    (now.place, program) = (None, None);
                    // Just started, it runs a moment before its pipe is there.
                    let not_there = matches!(is, DownloadsAre::NotRunning | DownloadsAre::DoorClosed);
                    let starting = not_there && now.starting(times);
                    let is = if starting { DownloadsAre::NotRunning } else { is };
                    now.board.set(is, starting);
                }
            }
            // A phone may wait for the first look and not only for news.
            self.news.notify_all();
            if now.board.done(0).mark != done {
                drop(now);
                (self.signal)();
                now = lock(&self);
            }
        }
    }

    fn ask_list(&self, line: &mut Option<Line>, exe: &Path, place: Option<&(String, u64)>) -> Told {
        // Once more if the connection had ended since the last time.
        for _ in 0..2 {
            let mut open = match line.take() {
                Some(line) => line,
                None => match self.open(exe) {
                    Ok(line) => line,
                    Err(no) => return Told::Not(self.without(exe, no)),
                },
            };
            match gopeed::list(&mut open, place, self.times.list) {
                Ok(list) => {
                    let program = open.program();
                    *line = Some(open);
                    return Told::List(list, program);
                }
                Err(No::NotSent | No::Closed) => {}
                Err(No::Silent | No::Why(_)) => break,
            }
        }
        Told::Not(DownloadsAre::NoAnswer)
    }

    // What a phone wants done.

    fn turn(&self) -> Result<Turn<'_>, Why> {
        let until = Instant::now() + self.times.turn;
        let mut now = lock(self);
        while now.acting >= TURNS {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || now.closed {
                return Err(Why::Busy);
            }
            now = self.work.wait_timeout(now, left).unwrap_or_else(|p| p.into_inner()).0;
        }
        now.acting += 1;
        Ok(Turn(self))
    }

    /// Ask something over a connection that is free, or a new one.
    fn talk<T>(&self, turn: u64, mut ask: impl FnMut(&mut Line) -> Result<T, No>) -> Result<T, Why> {
        let _turn = self.turn()?;
        for _ in 0..2 {
            let (exe, free) = {
                let mut now = lock(self);
                if now.turn != turn {
                    return Err(Why::Closing);
                }
                (now.exe.clone().ok_or(Why::NoGopeed)?, now.lines.pop())
            };
            let opened = free.map_or_else(|| self.open(&exe), Ok);
            let mut line = opened.map_err(|no| match self.without(&exe, no) {
                DownloadsAre::NotRunning => Why::NotRunning,
                DownloadsAre::NoGopeed => Why::NoGopeed,
                DownloadsAre::DoorClosed => Why::DoorClosed,
                _ => Why::NoAnswer,
            })?;
            // That may have taken a moment, and it was switched off in it.
            if lock(self).turn != turn {
                return Err(Why::Closing);
            }
            let answer = ask(&mut line);
            if matches!(answer, Ok(_) | Err(No::Why(_))) {
                let mut now = lock(self);
                // Without the thread nobody would close it again.
                if now.working && now.turn == turn {
                    now.lines.push(line);
                }
            }
            match answer {
                Ok(answer) => return Ok(answer),
                Err(No::Why(why)) => return Err(why),
                // It cannot have done anything. The others that were kept are as old.
                Err(No::NotSent) => lock(self).lines.clear(),
                Err(No::Closed) => return Err(Why::Closing),
                Err(No::Silent) => return Err(Why::NoAnswer),
            }
        }
        Err(Why::NoAnswer)
    }

    /// The list has changed by our own doing.
    fn hurry(&self) {
        lock(self).hurry = true;
        self.work.notify_all();
    }

    /// Whether `allowed` lets this be done to a download of this PC. What is known here may be
    /// old, so before a no the download manager is asked.
    fn check(&self, turn: u64, id: &str, allowed: impl Fn(&Download) -> Result<(), Why>) -> Result<(), Why> {
        if lock(self).row(id).is_some_and(|row| allowed(row).is_ok()) {
            return Ok(());
        }
        let row = self.talk(turn, |line| gopeed::find(line, id, self.times.list))?;
        allowed(&row.ok_or(Why::NoSuch)?)
    }

    fn act(
        self: &Arc<Self>,
        phone: Fingerprint,
        connection: u64,
        turn: u64,
        ask: DownloadsAsk,
        gone: &dyn Fn() -> bool,
    ) -> Result<DownloadsAnswer, Why> {
        use DownloadState::*;
        let times = &self.times;
        let state = |fine: bool| if fine { Ok(()) } else { Err(Why::WrongState) };
        let unpacks =
            |row: &Download| row.unpack.is_some_and(|u| matches!(u.state, UnpackState::Waiting | UnpackState::Running));
        // Finished, and nothing is being done to it.
        let resting = |row: &Download| match row.state {
            Finished if unpacks(row) => Err(Why::Busy),
            is => state(is == Finished),
        };
        let row = |what, id: &str, allowed: &dyn Fn(&Download) -> Result<(), Why>| {
            self.check(turn, id, allowed)?;
            let question = || Question { what, id: Some(id), ..Default::default() };
            let row = self.talk(turn, |line| gopeed::row(line, question(), times.act))?;
            self.hurry();
            Ok(DownloadsAnswer::Row { row })
        };
        let off_the_list =
            |what, id: &str, keep: Option<bool>, most, allowed: &dyn Fn(&Download) -> Result<(), Why>| {
                self.check(turn, id, allowed)?;
                let question = || Question { what, id: Some(id), keep, ..Default::default() };
                let removed = self.talk(turn, |line| gopeed::removed(line, question(), most))?;
                lock(self).served.remove(id);
                self.hurry();
                Ok(removed)
            };
        match ask {
            DownloadsAsk::Start => self.start(turn).map(|_| DownloadsAnswer::Ok),
            DownloadsAsk::Pause { id } => row("pause", &id, &|r| {
                state(matches!(r.state, Downloading | Waiting | Paused) || r.state == Finished && r.uploading)
            }),
            DownloadsAsk::GoOn { id } => {
                row("go-on", &id, &|r| state(matches!(r.state, Downloading | Waiting | Paused)))
            }
            DownloadsAsk::TryAgain { id } => row("try-again", &id, &|r| state(matches!(r.state, Downloading | Failed))),
            DownloadsAsk::Remove { id } => off_the_list("remove", &id, None, times.act, &resting),
            DownloadsAsk::RemoveFile { id } => off_the_list("remove-file", &id, None, times.act_long, &resting),
            // Never without the word in the place of a no: that would delete what is to be kept.
            DownloadsAsk::Cancel { keep: true, .. } if !lock(self).board.can_keep() => Err(Why::Unsupported),
            DownloadsAsk::Cancel { id, keep } => {
                let unfinished = |r: &Download| state(matches!(r.state, Downloading | Waiting | Paused | Failed));
                let removed = off_the_list("cancel", &id, keep.then_some(true), times.act_long, &unfinished);
                removed.map_err(|why| match why {
                    // An older one has taken its place since, which does not know the word.
                    Why::BadRequest if keep => {
                        self.hurry();
                        Why::Unsupported
                    }
                    why => why,
                })
            }
            DownloadsAsk::Finished { page } => {
                let page = self.talk(turn, |line| gopeed::finished(line, page, times.act))?;
                let mut now = lock(self);
                if now.served.len() + page.rows.len() > SERVED {
                    now.served.clear();
                }
                // Not those of a program that is not the one any more.
                if now.turn == turn {
                    now.served.extend(page.rows.iter().map(|r| (r.id.clone(), r.clone())));
                }
                Ok(DownloadsAnswer::Finished(page))
            }
            DownloadsAsk::Look { link } => self.look(phone, connection, turn, Some(&link), None),
            DownloadsAsk::LookTorrent { size, from, data } => {
                let pieces = {
                    let mut now = lock(self);
                    if now.turn != turn {
                        return Err(Why::Off);
                    }
                    let known = now.coming.get(&phone).is_some_and(|c| c.connection == connection);
                    if from == 0 && !now.coming.contains_key(&phone) && now.coming.len() >= COMING {
                        return Err(Why::Busy);
                    }
                    if from > 0 && !known {
                        return Err(Why::BadRequest);
                    }
                    // One for each phone: a new one takes the place of the one before.
                    let at = Instant::now();
                    let new = Coming { connection, parts: TorrentParts::default(), at };
                    let coming = now.coming.entry(phone).or_insert(new);
                    (coming.connection, coming.at) = (connection, at);
                    let pieces = coming.parts.add(size, from, &data);
                    if !matches!(pieces, TorrentPieces::More(_)) {
                        now.coming.remove(&phone);
                    }
                    self.have_worker(&mut now);
                    pieces
                };
                match pieces {
                    TorrentPieces::More(from) => Ok(DownloadsAnswer::More { from }),
                    TorrentPieces::Bad(why) => Err(why),
                    TorrentPieces::Whole(torrent) => {
                        let torrent = base64::engine::general_purpose::STANDARD.encode(torrent);
                        self.look(phone, connection, turn, None, Some(&torrent))
                    }
                }
            }
            DownloadsAsk::LookResult { look, page, secs } => {
                self.look_result(phone, connection, turn, &look, page, secs, gone)
            }
            DownloadsAsk::LookStop { look } => {
                self.my_look(phone, connection, &look)?;
                lock(self).looks.remove(&look);
                let question = || Question { what: "look-stop", look: Some(&look), ..Default::default() };
                self.talk(turn, |line| gopeed::done(line, question(), times.act))?;
                Ok(DownloadsAnswer::Ok)
            }
            DownloadsAsk::Download { look, folder, files } => {
                let mut ready = self.my_look(phone, connection, &look)?.ok_or(Why::NotReady)?;
                if !ready.folders.contains(&folder) {
                    return Err(Why::BadFolder);
                }
                let places = files.map(|f| f.numbers());
                if places.as_ref().is_some_and(|f| f.is_empty() || f.iter().any(|n| *n >= ready.count)) {
                    return Err(Why::BadFiles);
                }
                let (ids, missing) = self.talk(turn, |line| {
                    let until = Instant::now() + times.act;
                    let files = match &places {
                        Some(places) => Some(gopeed::numbers(line, &look, places, &mut ready.files, until)?),
                        None => None,
                    };
                    let question = Question {
                        what: "download",
                        look: Some(&look),
                        folder: Some(folder),
                        files: files.as_deref(),
                        ..Default::default()
                    };
                    gopeed::download(line, question, gopeed::left(until))
                })?;
                lock(self).looks.remove(&look);
                self.hurry();
                Ok(DownloadsAnswer::Added { ids, missing })
            }
            DownloadsAsk::Unpack { id, delete, password } => {
                self.check(turn, &id, |r| {
                    resting(r)?;
                    r.can_unpack.then_some(()).ok_or(Why::NoArchive)
                })?;
                let question = || Question {
                    what: if delete { "unpack-delete" } else { "unpack" },
                    id: Some(&id),
                    password: password.as_ref().map(|p| p.text()),
                    ..Default::default()
                };
                let row = self.talk(turn, |line| gopeed::row(line, question(), times.act))?;
                self.hurry();
                Ok(DownloadsAnswer::Row { row })
            }
            DownloadsAsk::After { action } => {
                let after = self.talk(turn, |line| gopeed::after(line, action, times.act))?;
                self.hurry();
                Ok(DownloadsAnswer::After { after })
            }
            DownloadsAsk::Unknown => Err(Why::UnknownAction),
        }
    }

    /// Start exactly the program that the person confirmed. Only one at a time, and only if it
    /// is not there.
    fn start(self: &Arc<Self>, turn: u64) -> Result<(), Why> {
        let exe = {
            let mut now = lock(self);
            if now.turn != turn {
                return Err(Why::Closing);
            }
            if now.starting(&self.times) {
                return Ok(());
            }
            now.started = Some(Instant::now());
            now.exe.clone().ok_or(Why::NoGopeed)
        };
        let started = exe.and_then(|exe| match self.gopeed.open(&exe) {
            Ok(_) | Err(OpenNo::Busy) => Ok(false),
            Err(OpenNo::Another) => Err(Why::NoGopeed),
            Err(OpenNo::Failed) => Err(Why::NoAnswer),
            Err(OpenNo::NotThere) if !self.gopeed.is_there(&exe) => Err(Why::NoGopeed),
            // Started once more it would only bring its window up.
            Err(OpenNo::NotThere) if self.gopeed.runs(&exe) => Err(Why::DoorClosed),
            Err(OpenNo::NotThere) => self.gopeed.start(&exe).map(|_| true),
        });
        let mut now = lock(self);
        if now.turn == turn {
            if started == Ok(true) {
                now.board.set(DownloadsAre::NotRunning, true);
                now.place = None;
            } else {
                now.started = None;
            }
        }
        drop(now);
        self.news.notify_all();
        self.hurry();
        started.map(|_| ())
    }

    // Links and torrents that are looked at.

    fn look(
        self: &Arc<Self>,
        phone: Fingerprint,
        connection: u64,
        turn: u64,
        link: Option<&str>,
        torrent: Option<&str>,
    ) -> Result<DownloadsAnswer, Why> {
        let question = || Question { what: "look", link, torrent, ..Default::default() };
        let look = self.talk(turn, |line| gopeed::look(line, question(), self.times.act))?;
        let mut now = lock(self);
        if now.turn == turn {
            now.looks.insert(look.clone(), Look { phone, connection, ready: None });
            return Ok(DownloadsAnswer::Look { look });
        }
        let exe = now.exe.clone();
        drop(now);
        // Switched off in the middle.
        if let Some(exe) = exe {
            self.stop_looks(exe, vec![look]);
        }
        Err(Why::Off)
    }

    /// What a look of this connection has found, once it is ready.
    fn my_look(&self, phone: Fingerprint, connection: u64, id: &str) -> Result<Option<Ready>, Why> {
        let now = lock(self);
        let look = now.looks.get(id).filter(|l| (l.phone, l.connection) == (phone, connection));
        look.map(|l| l.ready.clone()).ok_or(Why::NoSuchLook)
    }

    #[allow(clippy::too_many_arguments)]
    fn look_result(
        &self,
        phone: Fingerprint,
        connection: u64,
        turn: u64,
        id: &str,
        page: u32,
        secs: u32,
        gone: &dyn Fn() -> bool,
    ) -> Result<DownloadsAnswer, Why> {
        let secs = secs.min(tether_link::downloads::MAX_DOWNLOADS_WAIT_SECS);
        let until = Instant::now() + Duration::from_secs(u64::from(secs));
        self.my_look(phone, connection, id)?;
        loop {
            let found = self.talk(turn, |line| gopeed::look_result(line, id, page, self.times.act));
            if found.as_ref().is_err_and(|why| *why == Why::NoSuchLook) {
                lock(self).looks.remove(id);
            }
            match found? {
                Looked::Failed(why) => return Ok(DownloadsAnswer::LookFailed { why }),
                Looked::Ready(found, theirs) => {
                    if let Some(look) = lock(self).looks.get_mut(id) {
                        let (count, folders) = (found.count, found.folders.iter().map(|f| f.n).collect());
                        // What has changed meanwhile has other files behind the numbers.
                        let before = look.ready.take().filter(|r| r.count == count);
                        let mut files = before.map(|r| r.files).unwrap_or_default();
                        if !theirs.is_empty() {
                            files.insert(page.max(1), theirs);
                        }
                        look.ready = Some(Ready { count, folders, files });
                    }
                    return Ok(DownloadsAnswer::Ready(found));
                }
                Looked::Looking => {}
            }
            let next = Instant::now() + self.times.look;
            let mut now = lock(self);
            loop {
                let left = next.min(until).saturating_duration_since(Instant::now());
                if now.turn != turn || now.closed {
                    return Err(Why::Closing);
                }
                if left.is_zero() {
                    break;
                }
                now = self.news.wait_timeout(now, left).unwrap_or_else(|p| p.into_inner()).0;
            }
            drop(now);
            if Instant::now() >= until || gone() {
                return Ok(DownloadsAnswer::Looking);
            }
        }
    }

    /// Give looks up that nobody wants any more. Not on the thread that says so: it may take a
    /// moment. What cannot be told, the download manager forgets by itself after two minutes.
    fn stop_looks(self: &Arc<Self>, exe: PathBuf, looks: Vec<String>) {
        if looks.is_empty() {
            return;
        }
        let shared = self.clone();
        let stop = move || {
            // Without a turn it is one connection more for a moment.
            let _turn = shared.turn();
            let Ok(mut line) = shared.open(&exe) else { return };
            for look in looks.iter().filter(|l| is_download_id(l)) {
                let question = Question { what: "look-stop", look: Some(look), ..Default::default() };
                if !matches!(gopeed::done(&mut line, question, shared.times.list), Ok(()) | Err(No::Why(_))) {
                    return;
                }
            }
        };
        let _ = std::thread::Builder::new().name("downloads-stop".into()).spawn(stop);
    }
}
