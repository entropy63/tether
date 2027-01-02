//! The phone's video into a file, as it comes: nothing is decoded and nothing encoded.
//!
//! [`Film::picture`] only puts a picture into a queue, so that a disk that is slow, or stands still, never
//! holds up the video of a call. A thread of its own writes: [`Tape`] has the rules for that. The sound comes
//! the same way, and nothing that happens to it ends a recording.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::lock;
use super::mp4::{self, Kind, Left, Mp4, Sample};
use super::photo::{publish, stamp};
use super::sound::{Heard, Microphone, NoSound, Source, Voice, PHONE_LATE, PICTURE_LATE, RATE};

/// Bytes that wait for the disk at most.
const WAITING: usize = 8 << 20;
/// While pictures are left out, the phone is asked for one to go on from this often.
const ASK_AGAIN: Duration = Duration::from_secs(1);
/// With less than this left on the disk the recording is ended.
pub(super) const LEAST: u64 = 500_000_000;
/// Of a file that may not be larger than so much, this stays free for its end.
const SPARE: u64 = 390_000_000;
/// The phone was turned and is held like that for so long, in microseconds.
const TURNED: u64 = 1_000_000;
/// Sound comes some 47 times a second. Without any for so long there is none now.
const QUIET: Duration = Duration::from_secs(2);
/// Frames that wait for the first picture at most: some seconds.
const EARLY: usize = 200;
/// A file that is not finished.
const PART: &str = ".part.mp4";

/// What a recording does when the phone is turned while it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turned {
    /// The next file, upright as the first.
    #[default]
    New,
    /// It goes on, and lies on its side.
    Same,
}

/// How much fits on a disk.
#[derive(Clone, Copy, Debug)]
pub struct Space {
    pub free: u64,
    /// The largest file, if that is less than any film.
    pub most: Option<u64>,
}

/// A file that grows.
pub trait Reel: Send {
    fn add(&mut self, data: &[u8]) -> io::Result<()>;
    /// What was added is on the disk, also if the power fails now.
    fn sync(&mut self) -> io::Result<()>;
    /// A few bytes near the front.
    fn patch(&mut self, at: u64, data: &[u8]) -> io::Result<()>;
    /// What is behind this goes.
    fn cut(&mut self, length: u64) -> io::Result<()>;
}

impl Reel for File {
    fn add(&mut self, data: &[u8]) -> io::Result<()> {
        self.write_all(data)
    }
    fn sync(&mut self) -> io::Result<()> {
        self.sync_data()
    }
    fn patch(&mut self, at: u64, data: &[u8]) -> io::Result<()> {
        self.seek(SeekFrom::Start(at))?;
        self.write_all(data)
    }
    fn cut(&mut self, length: u64) -> io::Result<()> {
        self.set_len(length)?;
        self.seek(SeekFrom::End(0)).map(drop)
    }
}

/// The disk and the PC under a recording.
pub trait Studio: Send + Sync {
    /// `None`: not known, and then nothing is said about it.
    fn space(&self, folder: &Path) -> Option<Space>;
    /// The clock on the wall: "2027-01-02 21.40.07".
    fn time(&self) -> String {
        stamp()
    }
    /// Until this is dropped the PC does not go to sleep by itself; its screens may. `sleeps` is called, from any
    /// thread, when it does so all the same, and may take a moment. Called and dropped on the thread that writes.
    fn awake(&self, sleeps: Box<dyn Fn() + Send + Sync>) -> Box<dyn std::any::Any>;
    /// A new file. Never one that is there.
    fn create(&self, path: &Path) -> io::Result<Box<dyn Reel>> {
        Ok(Box::new(OpenOptions::new().write(true).create_new(true).open(path)?))
    }
}

/// Why a recording ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The person ended it, the camera was turned off, or the PC sleeps.
    Asked,
    /// No picture came for a minute.
    Alone,
    DiskFull,
    /// It could not be written.
    Failed,
}

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Over {
    pub why: Why,
    /// In the order they were made.
    pub files: Vec<PathBuf>,
    pub length: Duration,
}

/// How things stand, for the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    /// When it began, in milliseconds since 1970.
    pub since: u64,
    /// No picture is in it yet.
    pub waits: bool,
    pub parts: u32,
    /// Sound comes now.
    pub sound: bool,
    /// It does not, for this reason.
    pub silent: Option<NoSound>,
}

/// What is to be recorded, and how.
pub(super) struct Order {
    pub folder: PathBuf,
    pub turned: Turned,
    /// How the phone is held when it begins.
    pub turn: u8,
    pub sound: Source,
}

pub(super) struct Hooks {
    /// The phone is to send a picture that stands on its own. From the thread that writes.
    pub key: Box<dyn Fn() + Send>,
    /// [`Film::now`] is another.
    pub changed: Box<dyn Fn() + Send>,
    /// Once, and last: all files have their names.
    pub over: Box<dyn FnOnce(Over) + Send>,
}

enum Event {
    Picture {
        link: u64,
        key: bool,
        data: Vec<u8>,
        time: Option<u64>,
        came: Instant,
    },
    Look(u8),
    /// The connection is over.
    Cut,
    Sound(Frame),
    /// Something for the pages has changed.
    News,
}

/// Of sound, and when it was heard.
enum Frame {
    /// By the phone's clock, in microseconds.
    Phone(u64, Vec<u8>),
    Pc(Heard),
}

impl Frame {
    fn data(&self) -> &[u8] {
        match self {
            Frame::Phone(_, data) | Frame::Pc(Heard { data, .. }) => data,
        }
    }
}

impl Event {
    /// Of what has to fit into the queue.
    fn bytes(&self) -> usize {
        match self {
            Event::Picture { data, .. } => data.len(),
            Event::Sound(frame) => frame.data().len(),
            _ => 0,
        }
    }
}

#[derive(Default)]
struct Line {
    all: VecDeque<Event>,
    bytes: usize,
    /// Pictures were left out; the next one must stand on its own. When that was asked for.
    lost: Option<Option<Instant>>,
    end: Option<Why>,
    over: bool,
    /// When sound came the last time, and since when there is none for a reason.
    heard: Option<Instant>,
    silent: Option<NoSound>,
}

/// A recording that runs. Dropping it does not end it.
pub(super) struct Film {
    line: Mutex<Line>,
    changed: Condvar,
    now: Mutex<Now>,
    pub sound: Source,
    /// The PC's, until the recording is ended. Never locked together with the line.
    microphone: Mutex<Option<Box<dyn Microphone>>>,
}

fn unix() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

impl Film {
    pub fn start(order: Order, studio: Arc<dyn Studio>, hooks: Hooks) -> io::Result<Arc<Self>> {
        let film = Arc::new(Self {
            line: Mutex::default(),
            changed: Condvar::new(),
            now: Mutex::new(Now {
                since: unix().as_millis() as u64,
                waits: true,
                parts: 0,
                sound: false,
                silent: None,
            }),
            sound: order.sound,
            microphone: Mutex::new(None),
        });
        let run = film.clone();
        std::thread::Builder::new().name("camera-film".into()).spawn(move || run.run(order, &*studio, hooks))?;
        Ok(film)
    }

    /// Never waits for the disk. `link`: of the connection. `time`: when it was taken, in microseconds of the
    /// phone's clock. `true`: pictures were left out, and the phone is to send one that stands on its own.
    pub fn picture(&self, link: u64, key: bool, data: Vec<u8>, time: Option<u64>, came: Instant) -> bool {
        let mut line = lock(&self.line);
        if line.end.is_some() {
            return false;
        }
        let fits = line.bytes + data.len() <= WAITING;
        if fits && (key || line.lost.is_none()) {
            line.lost = None;
            line.bytes += data.len();
            line.all.push_back(Event::Picture { link, key, data, time, came });
            self.changed.notify_all();
            return false;
        }
        let asked = line.lost.flatten();
        // Before there is room again it would be for nothing.
        let again = asked.is_none_or(|at| came.saturating_duration_since(at) >= ASK_AGAIN);
        let ask = again && line.bytes <= WAITING / 2;
        line.lost = Some(if ask { Some(came) } else { asked });
        ask
    }

    /// `time`: as of a picture. Nothing in it: from then on there is none.
    pub fn phone_sound(&self, time: u64, data: Vec<u8>) {
        if self.sound == Source::Phone {
            let some = (!data.is_empty()).then_some(Frame::Phone(time, data));
            self.sound(some.ok_or(NoSound::PhoneTaken));
        }
    }

    /// From the PC's microphone.
    pub fn pc_sound(&self, heard: Result<Heard, NoSound>) {
        self.sound(heard.map(Frame::Pc));
    }

    fn sound(&self, frame: Result<Frame, NoSound>) {
        let mut line = lock(&self.line);
        if line.end.is_some() {
            return;
        }
        match frame {
            Ok(frame) => {
                (line.heard, line.silent) = (Some(Instant::now()), None);
                let event = Event::Sound(frame);
                // No room: silence is put there.
                if line.bytes + event.bytes() > WAITING {
                    return;
                }
                line.bytes += event.bytes();
                line.all.push_back(event);
            }
            Err(why) => {
                // It may be said again and again.
                if line.heard.take().is_none() && line.silent == Some(why) {
                    return;
                }
                line.silent = Some(why);
                line.all.push_back(Event::News);
            }
        }
        self.changed.notify_all();
    }

    /// It listens from now on, and no longer than until the end.
    pub fn listens(&self, microphone: Box<dyn Microphone>) {
        *lock(&self.microphone) = Some(microphone);
        if lock(&self.line).end.is_some() {
            self.deaf();
        }
    }

    fn deaf(&self) {
        let closes = lock(&self.microphone).take();
        drop(closes);
    }

    pub fn look(&self, turn: u8) {
        self.put(Event::Look(turn));
    }

    pub fn cut(&self) {
        self.put(Event::Cut);
    }

    fn put(&self, event: Event) {
        lock(&self.line).all.push_back(event);
        self.changed.notify_all();
    }

    /// What is in the queue is written, and then the file is ended.
    pub fn end(&self, why: Why) {
        lock(&self.line).end.get_or_insert(why);
        self.changed.notify_all();
        self.deaf();
    }

    /// Until all is written, or for so long. `false`: it goes on; what is there is mended the next time.
    pub fn wait(&self, patience: Duration) -> bool {
        let goes_on = |line: &mut Line| !line.over;
        let waited = self.changed.wait_timeout_while(lock(&self.line), patience, goes_on);
        waited.unwrap_or_else(|p| p.into_inner()).0.over
    }

    pub fn now(&self) -> Now {
        *lock(&self.now)
    }

    fn next(&self) -> Result<Event, Why> {
        let mut line = lock(&self.line);
        loop {
            if let Some(event) = line.all.pop_front() {
                return Ok(event);
            }
            if let Some(why) = line.end {
                return Err(why);
            }
            // Sound that has stopped says nothing, but the pages do.
            let Some(heard) = line.heard else {
                line = self.changed.wait(line).unwrap_or_else(|p| p.into_inner());
                continue;
            };
            if heard.elapsed() >= QUIET {
                let why = if self.sound == Source::Pc { NoSound::PcFailed } else { NoSound::PhoneTaken };
                (line.heard, line.silent) = (None, Some(why));
                return Ok(Event::News);
            }
            line = self.changed.wait_timeout(line, QUIET).unwrap_or_else(|p| p.into_inner()).0;
        }
    }

    /// What the pages are to know of the sound.
    fn hears(&self) -> (bool, Option<NoSound>) {
        let line = lock(&self.line);
        (line.heard.is_some_and(|at| at.elapsed() < QUIET), line.silent)
    }

    fn run(self: Arc<Self>, order: Order, studio: &dyn Studio, hooks: Hooks) {
        // While the PC goes to sleep there are about two seconds.
        let film = Arc::downgrade(&self);
        let awake = studio.awake(Box::new(move || {
            if let Some(film) = film.upgrade() {
                film.end(Why::Asked);
                film.wait(Duration::from_millis(1500));
            }
        }));
        let mut tape = Tape::new(order, studio);
        let (mut parts, mut hears) = (0, (false, None));
        let mut why = loop {
            let event = match self.next() {
                Ok(event) => event,
                Err(why) => break why,
            };
            let bytes = event.bytes();
            let done = tape.takes(event);
            // Only now: what is being written is in memory too.
            lock(&self.line).bytes -= bytes;
            match done {
                Ok(true) => (hooks.key)(),
                Ok(false) => {}
                Err(why) => {
                    log::warn!("camera: the recording ends: {why:?}");
                    break why;
                }
            }
            if let Some(samples) = tape.shift.take() {
                if let Some(microphone) = &*lock(&self.microphone) {
                    microphone.shift(samples);
                }
            }
            let sound = self.hears();
            if (tape.parts, sound) != (parts, hears) {
                let mut now = lock(&self.now);
                if parts == 0 && tape.parts > 0 {
                    (now.since, now.waits) = (unix().as_millis() as u64, false);
                }
                (parts, hears) = (tape.parts, sound);
                (now.parts, now.sound, now.silent) = (parts, hears.0, hears.1);
                drop(now);
                (hooks.changed)();
            }
        };
        // Also if it was not asked to end.
        self.deaf();
        let good = tape.ends();
        if !good && why != Why::DiskFull {
            why = Why::Failed;
        }
        {
            let mut line = lock(&self.line);
            (line.end, line.bytes) = (Some(why), 0);
            line.all.clear();
        }
        let length = Duration::from_micros(tape.length * 100 / 9);
        log::info!("camera: recorded {} s in {} files", length.as_secs(), tape.files.len());
        (hooks.over)(Over { why, files: tape.files, length });
        lock(&self.line).over = true;
        self.changed.notify_all();
        // Last, since it may wait for `sleeps`, which waits for the line above.
        drop(awake);
    }
}

/// When each picture is shown, in microseconds since the first one.
#[derive(Default)]
struct Clock {
    begun: Option<Instant>,
    link: Option<u64>,
    last: u64,
    /// The phone's own clock, if it tells it: what is to be added.
    ahead: i128,
    /// It does not: how far apart its pictures come.
    step: f64,
    came: f64,
    /// So much later by the PC's clock than by the phone's a picture is here, at the least.
    way: Option<i64>,
}

impl Clock {
    /// Its clock and the time of arrival are never so far apart, in microseconds: it began anew.
    const ODD: i128 = 2_000_000;
    /// A picture that comes so much later or earlier than the others would say: a pause, and no Wi-Fi.
    const PAUSE: f64 = 250_000.0;
    /// One microsecond in so many.
    const APART: i64 = 5000;

    fn shows(&mut self, link: u64, came: Instant, time: Option<u64>) -> u64 {
        let Some(begun) = self.begun else {
            (self.begun, self.link, self.step) = (Some(came), Some(link), 33_333.0);
            self.ahead = -i128::from(time.unwrap_or(0));
            self.way = time.map(|time| -(time as i64));
            return 0;
        };
        let real = came.saturating_duration_since(begun).as_micros() as u64;
        let fresh = self.link.replace(link) != Some(link);
        let since = real.saturating_sub(self.came as u64) as i64;
        let apart = real as f64 - std::mem::replace(&mut self.came, real as f64);
        let at = match time {
            Some(time) => {
                let took = (i128::from(real) - i128::from(time)) as i64;
                let time = i128::from(time);
                if (time + self.ahead - i128::from(real)).abs() > Self::ODD {
                    (self.ahead, self.way) = (i128::from(real) - time, None);
                }
                // The shortest way counts. It may become longer only as slowly as two clocks can go apart.
                self.way = Some(self.way.map_or(took, |way| took.min(way + since / Self::APART)));
                (time + self.ahead).max(0) as u64
            }
            None => {
                // Where it would be if all came evenly, and a tenth of the way to where it is.
                let even = self.last as f64 + self.step;
                let off = real as f64 - even;
                if fresh || off.abs() > Self::PAUSE {
                    real
                } else {
                    self.step = (self.step + (apart - self.step) / 16.0).clamp(5_000.0, 200_000.0);
                    (even + off / 10.0) as u64
                }
            }
        };
        self.last = at.max(self.last + 1000);
        self.last
    }

    /// Where sound belongs by the same times; before the first picture it is less than 0. `None`: nobody knows.
    fn heard(&self, frame: &Frame) -> Option<i64> {
        let ahead = self.ahead as i64;
        match frame {
            Frame::Phone(time, _) => self.way.map(|_| *time as i64 + ahead - PHONE_LATE * 1_000_000 / RATE as i64),
            Frame::Pc(heard) => {
                let begun = self.begun?;
                let real = match heard.at.checked_duration_since(begun) {
                    Some(after) => after.as_micros() as i64,
                    None => -(begun.duration_since(heard.at).as_micros() as i64),
                };
                // Without the phone's clock a picture is shown when it came.
                Some(self.way.map_or(real, |way| real - way + ahead) + PICTURE_LATE)
            }
        }
    }
}

/// The file that is written now.
struct Part {
    file: Box<dyn Reel>,
    mp4: Mp4,
    path: PathBuf,
    kind: Kind,
    turn: u8,
    /// Its first picture's time.
    zero: u64,
    /// Not written yet: how long the last one stands is known with the next.
    held: Vec<Sample>,
    /// `None`: no sound is wanted.
    voice: Option<Voice>,
}

/// The rules of a recording, on the thread that may wait for the disk.
struct Tape<'a> {
    folder: PathBuf,
    /// Without an end: the first file has just this name.
    name: String,
    turned: Turned,
    sound: Source,
    /// What came before the first picture.
    early: VecDeque<Frame>,
    /// What the microphone was asked for last, and what it is to be asked for now.
    shifts: i64,
    shift: Option<i64>,
    studio: &'a dyn Studio,
    clock: Clock,
    turn: u8,
    /// Since this picture it is held otherwise than the file says.
    turns: Option<u64>,
    /// The next picture must stand on its own.
    fresh: bool,
    part: Option<Part>,
    /// The sound that belongs into the next file.
    voice: Option<Voice>,
    /// The file is nearly as large as a file may be here.
    large: bool,
    /// One was asked for, and has not come.
    asked: bool,
    pub parts: u32,
    pub files: Vec<PathBuf>,
    /// Of all files that are ended.
    pub length: u64,
}

fn ticks(micros: u64) -> u64 {
    micros * 9 / 100
}

impl<'a> Tape<'a> {
    fn new(order: Order, studio: &'a dyn Studio) -> Self {
        Self {
            folder: order.folder,
            name: format!("Recording {}", studio.time()),
            turned: order.turned,
            sound: order.sound,
            early: VecDeque::new(),
            shifts: 0,
            shift: None,
            studio,
            clock: Clock::default(),
            turn: order.turn,
            turns: None,
            fresh: true,
            part: None,
            voice: None,
            large: false,
            asked: false,
            parts: 0,
            files: Vec::new(),
            length: 0,
        }
    }

    /// `true`: the phone is to send a picture that stands on its own.
    fn takes(&mut self, event: Event) -> Result<bool, Why> {
        match event {
            Event::Look(turn) => {
                (self.turn, self.turns) = (turn, None);
                Ok(false)
            }
            Event::Cut => {
                self.fresh = true;
                // The break may be long, and the power may fail: all that is there goes to the disk.
                if let Some(part) = &mut self.part {
                    let last = part.held.last().map_or(0, |s| s.time);
                    let before = part.held.iter().rev().nth(1).map_or(last.saturating_sub(3_000), |s| s.time);
                    part.writes(last + (last - before).clamp(900, 18_000)).map_err(failed)?;
                }
                Ok(false)
            }
            Event::Sound(frame) => {
                self.hears(frame);
                Ok(false)
            }
            Event::News => Ok(false),
            Event::Picture { link, key, data, time, came } => {
                if self.fresh && !key {
                    return Ok(false);
                }
                let at = self.clock.shows(link, came, time);
                self.picture(key, &data, at)
            }
        }
    }

    fn hears(&mut self, frame: Frame) {
        /// Less is not to be heard, nor seen.
        const NEAR: i64 = 96;
        let Some(part) = &mut self.part else {
            self.early.push_back(frame);
            if self.early.len() > EARLY {
                self.early.pop_front();
            }
            return;
        };
        let (Some(at), Some(voice)) = (self.clock.heard(&frame), &mut part.voice) else { return };
        let at = (at - part.zero as i64) * RATE as i64 / 1_000_000;
        match frame {
            Frame::Phone(_, data) => {
                voice.takes(at, data, false);
            }
            Frame::Pc(heard) => {
                let off = voice.takes(at, heard.data, true);
                // The next step only when this one has been heard: what is on its way knows nothing of it.
                if off.abs() > NEAR && heard.shifted == self.shifts {
                    self.shifts += off.signum() * NEAR;
                    self.shift = Some(self.shifts);
                }
            }
        }
    }

    fn picture(&mut self, key: bool, data: &[u8], at: u64) -> Result<bool, Why> {
        self.fresh = false;
        let kind = if key { Kind::of(data) } else { None };
        let mut next = self.large;
        if let Some(part) = &self.part {
            if self.turned == Turned::New && self.turn != part.turn {
                next |= at - *self.turns.get_or_insert(at) >= TURNED;
            }
            let other = kind.as_ref().is_some_and(|kind| *kind != part.kind);
            if other || (key && next) {
                self.finish(Some(at))?;
                next = false;
            }
        }
        if self.part.is_none() {
            let Some(kind) = kind else {
                // Nothing that a file could begin with.
                self.fresh = true;
                return Ok(!std::mem::replace(&mut self.asked, true));
            };
            self.begins(kind, at)?;
        }
        if key {
            self.asked = false;
        }
        let Some(part) = &mut self.part else { return Ok(false) };
        // Never before what is written already, also after a break.
        let least = part.held.last().map_or(part.mp4.time(), |last| last.time + 1);
        let time = ticks(at - part.zero).max(least);
        if part.held.first().is_some_and(|first| key || time >= first.time + mp4::SECOND) {
            part.writes(time).map_err(failed)?;
            let space = self.studio.space(&self.folder);
            if space.is_some_and(|space| space.free < LEAST) {
                return Err(Why::DiskFull);
            }
            let most = space.and_then(|space| space.most);
            self.large = most.is_some_and(|most| part.mp4.length() > most.saturating_sub(SPARE));
        }
        part.held.push(Sample { time, key, data: mp4::picture(data) });
        Ok(next && !std::mem::replace(&mut self.asked, true))
    }

    fn begins(&mut self, kind: Kind, zero: u64) -> Result<(), Why> {
        self.parts += 1;
        let name = match self.parts {
            1 => self.name.clone(),
            n => format!("{} part {n}", self.name),
        };
        let (path, mut file) = create(self.studio, &self.folder, &name).map_err(failed)?;
        let sound = self.sound != Source::None;
        let (mp4, head) = Mp4::new(&kind, self.turn, unix().as_secs(), sound);
        file.add(&head).map_err(failed)?;
        (self.large, self.turns) = (false, None);
        let voice = sound.then(|| self.voice.take().unwrap_or_default());
        self.part = Some(Part { file, mp4, path, kind, turn: self.turn, zero, held: Vec::new(), voice });
        for frame in std::mem::take(&mut self.early) {
            self.hears(frame);
        }
        Ok(())
    }

    /// The file gets its end and its name. `until`: when the picture comes that is not in it any more.
    fn finish(&mut self, until: Option<u64>) -> Result<(), Why> {
        let Some(mut part) = self.part.take() else { return Ok(()) };
        let last = part.held.last().map_or(0, |s| s.time);
        let next = until.map(|at| ticks(at - part.zero));
        let until = next.unwrap_or(last + mp4::SECOND / 30);
        // What does not go in any more is left out, and the file still ended.
        let wrote = part.writes(until);
        self.voice = next.and_then(|next| Some(part.voice.as_mut()?.next(next)));
        let path = part.ends().map_err(failed)?;
        if let Some((path, length)) = path {
            self.files.push(path);
            self.length += length;
        }
        wrote.map_err(failed)
    }

    /// `false`: not all of it went well.
    fn ends(&mut self) -> bool {
        self.finish(None).is_ok()
    }
}

fn failed(error: io::Error) -> Why {
    log::warn!("camera: the recording cannot be written: {}", error.kind());
    if matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::FileTooLarge) {
        Why::DiskFull
    } else {
        Why::Failed
    }
}

impl Part {
    fn writes(&mut self, until: u64) -> io::Result<()> {
        let samples = std::mem::take(&mut self.held);
        let (sound, sound_until) = self.voice.as_mut().map(|voice| voice.until(until)).unwrap_or_default();
        if samples.is_empty() && sound.is_empty() {
            return Ok(());
        }
        let piece = self.mp4.piece(&samples, until, &sound, sound_until);
        if let Err(e) = self.file.add(&piece.bytes).and_then(|()| self.file.sync()) {
            self.file.cut(self.mp4.length())?;
            return Err(e);
        }
        self.mp4.adds(&piece);
        Ok(())
    }

    /// Its path and how long it plays; `None`: nothing was in it, and it is gone.
    fn ends(mut self) -> io::Result<Option<(PathBuf, u64)>> {
        if self.mp4.time() == 0 {
            drop(self.file);
            fs::remove_file(&self.path)?;
            return Ok(None);
        }
        self.file.add(&self.mp4.end())?;
        self.file.sync()?;
        let (at, bytes) = self.mp4.patch();
        self.file.patch(at, &bytes)?;
        self.file.sync()?;
        drop(self.file);
        Ok(Some((named(&self.path)?, self.mp4.time())))
    }
}

/// A path in `folder` that nothing has yet: "name.part.mp4", "name (2).part.mp4" and so on.
fn free(folder: &Path, name: &str) -> io::Result<PathBuf> {
    let more = (2..1000).map(|n| format!("{name} ({n}){PART}"));
    for file in [format!("{name}{PART}")].into_iter().chain(more) {
        let path = folder.join(file);
        if !path.try_exists()? {
            return Ok(path);
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn create(studio: &dyn Studio, folder: &Path, name: &str) -> io::Result<(PathBuf, Box<dyn Reel>)> {
    let mut tries = 0;
    loop {
        let path = free(folder, name)?;
        match studio.create(&path) {
            Ok(file) => return Ok((path, file)),
            // Another program was faster.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && tries < 10 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

/// A file that is ended gets its name for good.
fn named(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_suffix(PART));
    let (folder, name) = path.parent().zip(name).ok_or(io::ErrorKind::InvalidInput)?;
    publish(path, folder, name, "mp4")
}

/// Ends what a crash or a power cut has left behind in `folder`, if it is from before `began`. How many.
pub(super) fn mend(folder: &Path, began: SystemTime) -> usize {
    let Ok(all) = fs::read_dir(folder) else { return 0 };
    let ours = |name: &str| name.starts_with("Recording ") && name.ends_with(PART);
    let old = all.flatten().filter(|one| {
        let before = one.metadata().and_then(|m| m.modified()).is_ok_and(|at| at < began);
        before && one.file_name().to_str().is_some_and(ours)
    });
    old.filter(|one| match mend_one(&one.path()) {
        Ok(mended) => mended,
        Err(e) => {
            log::warn!("camera: a recording that was cut off cannot be mended: {}", e.kind());
            false
        }
    })
    .count()
}

fn mend_one(path: &Path) -> io::Result<bool> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    match mp4::left(&mut io::BufReader::new(&file))? {
        Left::Whole => {}
        Left::Grew(mp4) => {
            file.cut(mp4.length())?;
            file.add(&mp4.end())?;
            file.sync()?;
            let (at, bytes) = mp4.patch();
            file.patch(at, &bytes)?;
            file.sync()?;
        }
        Left::Odd => return Err(io::ErrorKind::InvalidData.into()),
        Left::Nothing => {
            drop(file);
            // Nothing that anybody could ever see is in it.
            fs::remove_file(path)?;
            return Ok(false);
        }
    }
    drop(file);
    named(path).map(|_| true)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst};
    use std::sync::mpsc::{channel, Receiver};

    use super::super::mp4::tests::{frame, play, play_sound, Found};
    use super::*;

    const NAME: &str = "Recording 2027-01-02 21.40.07";

    /// A PC whose disk does what a test wants.
    #[derive(Default)]
    struct Pc {
        /// Nothing gets through while it stands still.
        still: Mutex<bool>,
        goes: Condvar,
        /// So many bytes more, and then it is full.
        room: Mutex<Option<usize>>,
        space: Mutex<Option<Space>>,
        syncs: AtomicUsize,
        sleeps: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
        awake: AtomicBool,
    }

    struct Slow(Arc<Pc>, File);

    impl Slow {
        fn waits(&self) {
            drop(self.0.goes.wait_while(lock(&self.0.still), |still| *still).unwrap());
        }
    }

    impl Reel for Slow {
        fn add(&mut self, data: &[u8]) -> io::Result<()> {
            self.waits();
            if let Some(room) = &mut *lock(&self.0.room) {
                // As a real one: a part of it goes in.
                let fits = data.len().min(*room);
                *room -= fits;
                self.1.write_all(&data[..fits])?;
                return if fits < data.len() { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) };
            }
            self.1.write_all(data)
        }
        fn sync(&mut self) -> io::Result<()> {
            self.waits();
            self.0.syncs.fetch_add(1, SeqCst);
            Ok(())
        }
        fn patch(&mut self, at: u64, data: &[u8]) -> io::Result<()> {
            Reel::patch(&mut self.1, at, data)
        }
        fn cut(&mut self, length: u64) -> io::Result<()> {
            if let Some(room) = &mut *lock(&self.0.room) {
                *room += (self.1.metadata()?.len() - length) as usize;
            }
            self.1.cut(length)
        }
    }

    struct Awake(Arc<Pc>);

    impl Drop for Awake {
        fn drop(&mut self) {
            self.0.awake.store(false, SeqCst);
        }
    }

    struct Shop(Arc<Pc>);

    impl Studio for Shop {
        fn space(&self, _: &Path) -> Option<Space> {
            *lock(&self.0.space)
        }
        fn time(&self) -> String {
            "2027-01-02 21.40.07".into()
        }
        fn awake(&self, sleeps: Box<dyn Fn() + Send + Sync>) -> Box<dyn std::any::Any> {
            *lock(&self.0.sleeps) = Some(sleeps);
            self.0.awake.store(true, SeqCst);
            Box::new(Awake(self.0.clone()))
        }
        fn create(&self, path: &Path) -> io::Result<Box<dyn Reel>> {
            let file = OpenOptions::new().write(true).create_new(true).open(path)?;
            Ok(Box::new(Slow(self.0.clone(), file)))
        }
    }

    struct Rig {
        folder: tempfile::TempDir,
        pc: Arc<Pc>,
        film: Arc<Film>,
        keys: Arc<AtomicU32>,
        over: Receiver<Over>,
        begun: Instant,
    }

    fn rig(turned: Turned) -> Rig {
        rig_in(tempfile::tempdir().unwrap(), Arc::default(), turned)
    }

    fn rig_in(folder: tempfile::TempDir, pc: Arc<Pc>, turned: Turned) -> Rig {
        rig_with(folder, pc, turned, Source::None)
    }

    fn rig_with(folder: tempfile::TempDir, pc: Arc<Pc>, turned: Turned, sound: Source) -> Rig {
        let (keys, (tell, over)) = (Arc::new(AtomicU32::new(0)), channel());
        let count = keys.clone();
        let hooks = Hooks {
            key: Box::new(move || {
                count.fetch_add(1, SeqCst);
            }),
            changed: Box::new(|| {}),
            over: Box::new(move |over| tell.send(over).unwrap()),
        };
        let order = Order { folder: folder.path().into(), turned, turn: 0, sound };
        let film = Film::start(order, Arc::new(Shop(pc.clone())), hooks).unwrap();
        Rig { folder, pc, film, keys, over, begun: Instant::now() }
    }

    impl Rig {
        fn comes(&self, ms: u64, key: bool, lines: u32) -> bool {
            let came = self.begun + Duration::from_millis(ms);
            self.film.picture(1, key, frame(key, lines, ms as u32), None, came)
        }

        /// 30 a second in this time. The first one stands on its own.
        fn plays(&self, ms: std::ops::Range<u64>) {
            for (i, ms) in ms.step_by(33).enumerate() {
                assert!(!self.comes(ms, i == 0, 720));
            }
        }

        fn ends(&self) -> Over {
            self.film.end(Why::Asked);
            assert!(self.film.wait(Duration::from_secs(10)));
            self.over.try_recv().unwrap()
        }

        fn names(&self) -> Vec<String> {
            let all = fs::read_dir(self.folder.path()).unwrap();
            let mut all: Vec<_> = all.map(|one| one.unwrap().file_name().into_string().unwrap()).collect();
            all.sort();
            all
        }

        fn sees(&self, name: &str) -> (bool, Vec<Found>) {
            let (shown, found) = play(&fs::read(self.folder.path().join(format!("{name}.mp4"))).unwrap());
            (shown[0] == 0, found)
        }
    }

    fn until(what: impl Fn() -> bool) {
        let begun = Instant::now();
        while !what() {
            assert!(begun.elapsed() < Duration::from_secs(10), "in vain");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn what_comes_is_in_the_file_as_it_came() {
        let rig = rig(Turned::New);
        // Nothing that a film could begin with.
        rig.comes(0, false, 720);
        assert!(rig.film.now().waits);
        rig.plays(10..3_000);
        until(|| !rig.film.now().waits);
        assert_eq!(rig.names(), [format!("{NAME}.part.mp4")]);
        let over = rig.ends();
        assert_eq!((over.why, over.files), (Why::Asked, vec![rig.folder.path().join(format!("{NAME}.mp4"))]));
        assert!((2950..3050).contains(&over.length.as_millis()), "{:?}", over.length);
        assert_eq!(rig.names(), [format!("{NAME}.mp4")]);
        let (_, found) = rig.sees(NAME);
        let sent: Vec<_> = (10..3_000).step_by(33).collect();
        assert_eq!(found.len(), sent.len());
        for (i, (found, ms)) in found.iter().zip(sent).enumerate() {
            assert_eq!(found.data, mp4::picture(&frame(i == 0, 720, ms as u32)));
            assert!(found.length.abs_diff(2970) < 60, "{}", found.length);
        }
        // More after the end is nothing, and the PC may sleep again.
        assert!(!rig.comes(4_000, true, 720));
        until(|| !rig.pc.awake.load(SeqCst));
    }

    #[test]
    fn nothing_is_written_over_and_nothing_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        for name in [NAME, &format!("{NAME} (2)")] {
            fs::write(folder.path().join(format!("{name}.mp4")), "somebody's").unwrap();
        }
        let rig = rig_in(folder, Arc::default(), Turned::New);
        rig.plays(0..100);
        rig.ends();
        assert_eq!(rig.names(), [" (2)", " (3)", ""].map(|n| format!("{NAME}{n}.mp4")));
        assert_eq!(fs::read(rig.folder.path().join(format!("{NAME}.mp4"))).unwrap(), b"somebody's");
        assert_eq!(rig.sees(&format!("{NAME} (3)")).1.len(), 4);
        // Ended before a picture came.
        let rig = self::rig(Turned::New);
        let over = rig.ends();
        assert_eq!((over.files.len(), over.length, rig.names().len()), (0, Duration::ZERO, 0));
    }

    #[test]
    fn a_turn_is_a_new_file_or_not() {
        let held = |turned| {
            let rig = rig(turned);
            rig.plays(0..500);
            // Turned only for a moment.
            rig.film.look(1);
            rig.comes(600, false, 720);
            rig.comes(1_500, false, 720);
            rig.film.look(0);
            for ms in [1_650, 2_700] {
                rig.comes(ms, false, 720);
            }
            // And now for good: it goes on until a picture comes that a file can begin with.
            rig.film.look(3);
            for ms in [2_800, 3_700, 3_810, 3_850] {
                rig.comes(ms, false, 720);
            }
            until(|| lock(&rig.film.line).all.is_empty());
            std::thread::sleep(Duration::from_millis(30));
            let asked = rig.keys.load(SeqCst);
            rig.comes(3_900, true, 720);
            rig.comes(3_950, false, 720);
            until(|| rig.film.now().parts == if turned == Turned::New { 2 } else { 1 });
            rig.ends();
            (asked, rig)
        };
        let (asked, rig) = held(Turned::New);
        assert_eq!(asked, 1, "asked for once");
        assert_eq!(rig.names(), [format!("{NAME} part 2.mp4"), format!("{NAME}.mp4")]);
        let ((_, first), (upright, second)) = (rig.sees(NAME), rig.sees(&format!("{NAME} part 2")));
        assert_eq!((first.len(), second.len(), second[0].time, upright), (16 + 8, 2, 0, true));
        // Its last picture stands until the next file begins: nothing is missing between them.
        let length: u64 = first.iter().map(|f| u64::from(f.length)).sum();
        assert!(length.abs_diff(3_900 * 90) < 100 * 90, "{length}");
        let (asked, rig) = held(Turned::Same);
        assert_eq!((asked, rig.names().len()), (0, 1));
        let (upright, all) = rig.sees(NAME);
        assert_eq!((upright, all.len()), (false, 26));
    }

    #[test]
    fn another_size_is_another_file() {
        let rig = rig(Turned::Same);
        rig.plays(0..300);
        // A new lens: the encoder began anew, and says the same.
        rig.plays(330..600);
        for lines in [1080, 720] {
            rig.comes(u64::from(lines), true, lines);
        }
        let over = rig.ends();
        assert_eq!(over.files.len(), 3);
        assert_eq!(rig.sees(NAME).1.len(), 10 + 9);
        assert_eq!(rig.sees(&format!("{NAME} part 2")).1.len(), 1);
    }

    #[test]
    fn a_break_is_a_picture_that_stands_still() {
        let rig = rig(Turned::New);
        rig.plays(0..990);
        rig.film.cut();
        // All of it is on the disk while the phone is away.
        until(|| rig.pc.syncs.load(SeqCst) > 0);
        let part = rig.folder.path().join(format!("{NAME}.part.mp4"));
        let Left::Grew(there) = mp4::left(&mut File::open(part).unwrap()).unwrap() else { panic!() };
        assert!((980..1030).contains(&(there.time() / 90)), "{}", there.time());
        // Another connection. One that leans on what never came is left out.
        let came = |ms, key| {
            rig.film.picture(2, key, frame(key, 720, ms as u32), None, rig.begun + Duration::from_millis(ms));
        };
        came(40_000, false);
        came(41_000, true);
        came(41_033, false);
        rig.ends();
        let (_, found) = rig.sees(NAME);
        assert_eq!(found.len(), 30 + 2);
        assert!(found[29].length.abs_diff(40_000 * 90) < 100 * 90, "{}", found[29].length);
        assert!(found[30].time.abs_diff(41_000 * 90) < 90);
    }

    /// The point of the queue: the connection of a call goes on, whatever the disk does.
    #[test]
    fn a_disk_that_stands_still_holds_up_nobody() {
        let rig = rig(Turned::New);
        rig.plays(0..500);
        until(|| lock(&rig.film.line).all.is_empty());
        *lock(&rig.pc.still) = true;
        let large = |key| [frame(key, 720, 1), vec![0x77; 400_000]].concat();
        let (mut longest, mut asked) = (Duration::ZERO, 0);
        for i in 0..300u64 {
            let came = rig.begun + Duration::from_millis(500 + i * 33);
            let data = large(i % 90 == 0);
            let begun = Instant::now();
            asked += u32::from(rig.film.picture(1, i % 90 == 0, data, None, came));
            longest = longest.max(begun.elapsed());
            assert!(lock(&rig.film.line).bytes <= WAITING);
        }
        assert!(longest < Duration::from_millis(50), "{longest:?}");
        assert_eq!(asked, 0, "there is no room for it yet");
        let waits = Instant::now();
        assert!(!rig.film.wait(Duration::from_millis(50)) && waits.elapsed() < Duration::from_secs(1));
        // It goes again: one is asked for, and with that the film goes on.
        *lock(&rig.pc.still) = false;
        rig.pc.goes.notify_all();
        until(|| lock(&rig.film.line).bytes == 0);
        assert!(rig.comes(10_500, false, 720));
        assert!(!rig.comes(10_533, false, 720), "not with every picture");
        assert!(rig.comes(11_600, false, 720));
        rig.comes(11_700, true, 720);
        rig.comes(11_733, false, 720);
        rig.ends();
        let (_, found) = rig.sees(NAME);
        let [.., before, key, _] = &found[..] else { panic!() };
        assert!(before.length > 90_000 && key.key, "the last one stands until then");
        // Some of it: what fits into the queue, which was whole.
        assert!((16 + 15..16 + 40).contains(&found.len()), "{}", found.len());
    }

    #[test]
    fn a_disk_that_is_nearly_full_ends_it_in_time() {
        let rig = rig(Turned::New);
        *lock(&rig.pc.space) = Some(Space { free: LEAST, most: None });
        rig.plays(0..2_500);
        until(|| lock(&rig.film.line).all.is_empty());
        *lock(&rig.pc.space) = Some(Space { free: LEAST - 1, most: None });
        rig.plays(2_500..4_000);
        let over = rig.over.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((over.why, rig.names()), (Why::DiskFull, vec![format!("{NAME}.mp4")]));
        assert!((2400..2600).contains(&over.length.as_millis()), "{:?}", over.length);
        rig.sees(NAME);
    }

    /// Nobody had said that it was nearly full.
    #[test]
    fn a_disk_that_is_full_leaves_a_good_film() {
        let rig = rig(Turned::New);
        *lock(&rig.pc.room) = Some(8_000);
        rig.plays(0..5_000);
        let over = rig.over.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(over.why, Why::DiskFull);
        let (_, found) = rig.sees(NAME);
        assert!((30..60).contains(&found.len()), "{}", found.len());
    }

    #[test]
    fn a_disk_for_small_files_gets_several() {
        let rig = rig(Turned::New);
        *lock(&rig.pc.space) = Some(Space { free: 1 << 40, most: Some(SPARE + 9_000) });
        rig.plays(0..3_000);
        until(|| rig.keys.load(SeqCst) == 1);
        rig.plays(3_003..4_000);
        assert_eq!(rig.ends().files.len(), 2);
        assert_eq!(rig.sees(NAME).1.len() + rig.sees(&format!("{NAME} part 2")).1.len(), 91 + 31);
    }

    #[test]
    fn the_pc_going_to_sleep_ends_it_first() {
        let rig = rig(Turned::New);
        rig.plays(0..1_500);
        until(|| lock(&rig.pc.sleeps).is_some());
        lock(&rig.pc.sleeps).take().unwrap()();
        assert_eq!(rig.over.try_recv().unwrap().why, Why::Asked, "it is done when Windows goes on");
        assert_eq!(rig.sees(NAME).1.len(), 46);
    }

    #[test]
    fn what_a_crash_left_is_mended() {
        let rig = rig(Turned::New);
        rig.plays(0..3_500);
        until(|| lock(&rig.film.line).all.is_empty());
        std::thread::sleep(Duration::from_millis(50));
        let there = fs::read(rig.folder.path().join(format!("{NAME}.part.mp4"))).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let put = |name: &str, data: &[u8]| fs::write(folder.path().join(name), data).unwrap();
        put("Recording a.part.mp4", &there);
        put("Recording b.part.mp4", &there[..there.len() - 1]);
        put("Recording b.mp4", b"somebody's");
        put("Recording c.part.mp4", b"");
        put("Recording d.part.mp4", b"none of ours");
        put("Holiday.part.mp4", &there);
        assert_eq!(mend(folder.path(), SystemTime::UNIX_EPOCH), 0, "one that is written just now");
        assert_eq!(mend(folder.path(), SystemTime::now() + Duration::from_secs(5)), 2);
        let mut names: Vec<_> = fs::read_dir(folder.path()).unwrap().map(|f| f.unwrap().file_name()).collect();
        names.sort();
        let left =
            ["Holiday.part.mp4", "Recording a.mp4", "Recording b (2).mp4", "Recording b.mp4", "Recording d.part.mp4"];
        assert_eq!(names, left);
        let many = |name: &str| play(&fs::read(folder.path().join(name)).unwrap()).1.len();
        assert_eq!((many("Recording a.mp4"), many("Recording b (2).mp4")), (93, 62));
        assert_eq!(mend(&folder.path().join("not there"), SystemTime::now()), 0);
    }

    #[test]
    fn the_times_are_even_though_wifi_is_not() {
        let start = Instant::now();
        let at = |us: u64| start + Duration::from_micros(us);
        // Of the phone's own clock: just as it says, whenever they come.
        let mut clock = Clock::default();
        for i in 0..1000u64 {
            let taken = 77_000_000 + i * 16_667;
            let shown = clock.shows(1, at(i * 16_667 + i * 7919 % 60_000), Some(taken));
            assert!(i == 0 || shown.abs_diff(i * 16_667) <= 1000, "{i} {shown}");
        }
        // It was away, and its clock began anew with it.
        let back = clock.shows(2, at(40_000_000), Some(5_000));
        assert_eq!(back, 40_000_000);
        assert_eq!(clock.shows(2, at(40_090_000), Some(38_000)), 40_033_000);
        // Without one: evenly, never back, and never far from when they came.
        for rate in [15u64, 30, 60] {
            let mut clock = Clock::default();
            let (mut last, step) = (0, 1_000_000 / rate);
            for i in 0..rate * 20 {
                // Two at once, and some late.
                let came = i / 2 * 2 * step + if i % 7 == 0 { step / 2 } else { 0 };
                let shown = clock.shows(1, at(came), None);
                assert!(i == 0 || shown > last);
                if i > rate * 4 {
                    assert!((shown - last).abs_diff(step) < step / 3, "{rate}: {} at {i}", shown - last);
                    assert!(shown.abs_diff(came) < 2 * step, "{rate}: {shown} {came}");
                }
                last = shown;
            }
        }
    }

    struct Quick(tempfile::TempDir);

    impl Studio for Quick {
        fn space(&self, _: &Path) -> Option<Space> {
            None
        }
        fn time(&self) -> String {
            "x".into()
        }
        fn awake(&self, _: Box<dyn Fn() + Send + Sync>) -> Box<dyn std::any::Any> {
            Box::new(())
        }
        fn create(&self, path: &Path) -> io::Result<Box<dyn Reel>> {
            Ok(Box::new(Slow(Arc::default(), OpenOptions::new().write(true).create_new(true).open(path)?)))
        }
    }

    /// Of the phone's clock when the first picture was taken.
    const PHONE: u64 = 50_000_000;

    /// A frame of sound that says by itself when it was heard, in microseconds.
    fn sound(at: i64) -> Vec<u8> {
        [&at.to_be_bytes()[..], &[7; 300]].concat()
    }

    /// When each was heard, and where it lies in the film, both in microseconds.
    fn heard(path: &Path) -> Vec<(i64, i64)> {
        let all = play_sound(&fs::read(path).unwrap()).unwrap();
        // One after the other, with nothing between them.
        assert!(all.windows(2).all(|two| two[0].time + u64::from(two[0].length) == two[1].time));
        let real = all.iter().filter(|one| one.data.len() > 8);
        let when = |data: &[u8]| i64::from_be_bytes(data[..8].try_into().unwrap());
        real.map(|one| (when(&one.data), (one.time * 1_000_000 / RATE) as i64)).collect()
    }

    #[test]
    fn the_phones_sound_lies_beside_its_pictures() {
        let rig = rig_with(tempfile::tempdir().unwrap(), Arc::default(), Turned::New, Source::Phone);
        let late = PHONE_LATE * 1_000_000 / RATE as i64;
        // So that what is in a frame was heard at `at`, by the time of the film.
        let sounds = |from: i64, to: i64| {
            (from..to)
                .step_by(21_333)
                .for_each(|at| rig.film.phone_sound((PHONE as i64 + at + late) as u64, sound(at)));
        };
        let plays = |link, ms: std::ops::Range<u64>| {
            for (i, ms) in ms.step_by(33).enumerate() {
                // Wi-Fi: some come late.
                let came = rig.begun + Duration::from_millis(ms + ms % 50);
                rig.film.picture(link, i % 30 == 0, frame(i % 30 == 0, 720, ms as u32), Some(PHONE + ms * 1000), came);
            }
        };
        // It is here before the pictures, and not without a gap.
        sounds(-500_000, 1_000_000);
        plays(1, 0..1500);
        sounds(1_400_000, 2_600_000);
        plays(1, 1500..2500);
        // Nothing for three seconds, and then a new connection.
        rig.film.cut();
        sounds(5_300_000, 7_000_000);
        plays(2, 5500..7000);
        // The phone is turned: another file, in which the sound goes on.
        rig.film.look(1);
        sounds(7_000_000, 10_000_000);
        plays(2, 7000..10_000);
        let over = rig.ends();
        assert_eq!(over.files.len(), 2);
        let (first, second) = (heard(&over.files[0]), heard(&over.files[1]));
        // The first one has no other that could make room for it.
        assert!((first[0].0 - first[0].1).abs() < 11_000, "{:?}", first[0]);
        assert!(first[1..].iter().all(|(at, lies)| (at - lies).abs() <= 2_100), "{first:?}");
        let gaps: Vec<_> = first.windows(2).filter(|two| two[1].0 - two[0].0 > 30_000).map(|two| two[1].0).collect();
        assert_eq!(gaps, [1_400_000, 5_300_000]);
        // Each frame is in one of them, and none is in both.
        let all: Vec<_> = first.iter().chain(&second).map(|(at, _)| *at).collect();
        assert!(all.windows(2).all(|two| two[0] < two[1]));
        assert!(second.windows(2).all(|two| two[1].0 - two[0].0 < 22_000));
        assert!(second[0].0 - first.last().unwrap().0 < 22_000);
        let begins = second[0].0 - second[0].1;
        assert!(second.iter().all(|(at, lies)| (at - begins - lies).abs() <= 4_200), "{begins} {second:?}");
        let pictures = play(&fs::read(&over.files[0]).unwrap()).1;
        let ends = pictures.last().map(|last| (last.time + u64::from(last.length)) as i64 * 100 / 9).unwrap();
        assert!((begins - ends).abs() <= 2_100, "{begins} {ends}");
    }

    struct Listens(Arc<Mutex<Option<i64>>>);

    impl Microphone for Listens {
        fn shift(&self, samples: i64) {
            *lock(&self.0) = Some(samples);
        }
    }

    impl Drop for Listens {
        fn drop(&mut self) {
            *lock(&self.0) = None;
        }
    }

    #[test]
    fn without_sound_the_recording_goes_on() {
        let waits = |rig: &Rig, sound, silent| {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let now = rig.film.now();
                if (now.sound, now.silent) == (sound, silent) {
                    return;
                }
                assert!(Instant::now() < until, "{now:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let rig = rig_with(tempfile::tempdir().unwrap(), Arc::default(), Turned::New, Source::Pc);
        let open = Arc::new(Mutex::new(Some(0)));
        rig.film.listens(Box::new(Listens(open.clone())));
        // There is none, then there is, it is pulled out, and it says nothing at all any more.
        rig.film.pc_sound(Err(NoSound::PcNone));
        waits(&rig, false, Some(NoSound::PcNone));
        rig.plays(0..500);
        let one = |ms: u64| {
            let at = rig.begun + Duration::from_millis(ms);
            rig.film.pc_sound(Ok(Heard { at, shifted: 0, data: sound(ms as i64 * 1000) }));
        };
        one(300);
        waits(&rig, true, None);
        rig.film.pc_sound(Err(NoSound::PcFailed));
        waits(&rig, false, Some(NoSound::PcFailed));
        one(500);
        waits(&rig, true, None);
        waits(&rig, false, Some(NoSound::PcFailed));
        rig.plays(500..900);
        // The phone's is not wanted here.
        rig.film.phone_sound(PHONE, sound(0));
        assert!(lock(&open).is_some());
        let over = rig.ends();
        assert!(lock(&open).is_none(), "it still listens");
        assert_eq!((over.why, play(&fs::read(&over.files[0]).unwrap()).1.len()), (Why::Asked, 16 + 13));
        assert_eq!(heard(&over.files[0]).len(), 2);
        // Too late: it is closed at once.
        let late = Arc::new(Mutex::new(Some(0)));
        rig.film.listens(Box::new(Listens(late.clone())));
        assert!(lock(&late).is_none());
        // No sound ever: a film as without any.
        let rig = rig_with(tempfile::tempdir().unwrap(), Arc::default(), Turned::New, Source::Phone);
        rig.film.phone_sound(PHONE, Vec::new());
        waits(&rig, false, Some(NoSound::PhoneTaken));
        rig.plays(0..3000);
        let over = rig.ends();
        assert_eq!(play_sound(&fs::read(&over.files[0]).unwrap()), None);
        // And it goes when the recording ends for another reason than being asked.
        let rig = rig_with(tempfile::tempdir().unwrap(), Arc::default(), Turned::New, Source::Pc);
        let open = Arc::new(Mutex::new(Some(0)));
        rig.film.listens(Box::new(Listens(open.clone())));
        *lock(&rig.pc.room) = Some(0);
        rig.plays(0..100);
        assert!(rig.film.wait(Duration::from_secs(5)));
        assert!(lock(&open).is_none());
    }

    /// An hour in fast motion. The phone's clock, the PC's and that of its microphone do not go alike.
    #[test]
    fn after_an_hour_the_pcs_sound_is_still_beside_the_pictures() {
        const HOUR: i64 = 3600 * 1_000_000;
        // In millionths of each other.
        for (phone, microphone) in [(50, 50), (-50, -50), (50, -50), (0, 50)] {
            let quick = Quick(tempfile::tempdir().unwrap());
            let folder = quick.0.path().into();
            let mut tape = Tape::new(Order { folder, turned: Turned::New, turn: 0, sound: Source::Pc }, &quick);
            // A second before, so that there is a time before the first picture.
            let start = Instant::now() + Duration::from_secs(1);
            let at = |us: i64| {
                if us < 0 {
                    start - Duration::from_micros(-us as u64)
                } else {
                    start + Duration::from_micros(us as u64)
                }
            };
            let by_phone = |real: i64| real + real * phone / 1_000_000;
            let (key, other) = (frame(true, 720, 0), frame(false, 720, 0));
            // What the microphone has heard so far, in samples, and what was put in of silence.
            let (mut samples, mut shifted, mut asked, mut steps) = (0i64, 0i64, VecDeque::from([0; 5]), 0);
            for i in 0..HOUR / 33_333 {
                let taken = i * 33_333;
                let came = taken + PICTURE_LATE + i * 7919 % 40_000;
                loop {
                    let real = samples * 1_000_000 / RATE as i64;
                    let real = real + real * microphone / 1_000_000 - 50_000;
                    // It is here 60 ms later.
                    if real + 60_000 > came {
                        break;
                    }
                    // Some frames are on their way when it is asked.
                    let wanted = asked.pop_front().unwrap();
                    samples += 1024 - (wanted - shifted);
                    shifted = wanted;
                    let data = sound(by_phone(real));
                    tape.takes(Event::Sound(Frame::Pc(Heard { at: at(real), shifted, data }))).unwrap();
                    steps += i32::from(tape.shift.is_some());
                    asked.push_back(tape.shift.take().unwrap_or(asked.back().copied().unwrap_or(shifted)));
                }
                let (key, data) = if i % 300 == 0 { (true, &key) } else { (false, &other) };
                let time = Some(PHONE + by_phone(taken) as u64);
                tape.takes(Event::Picture { link: 1, key, data: data.clone(), time, came: at(came) }).unwrap();
            }
            assert!(tape.ends());
            let all = heard(&tape.files[0]);
            let off = all.iter().map(|(at, lies)| (at - lies).abs()).max().unwrap();
            println!("{phone} {microphone}: {off} us at most, {steps} steps, {} frames", all.len());
            assert!(off < 30_000, "{off}");
            let later = all.iter().filter(|(at, _)| *at > 10_000_000).map(|(at, lies)| (at - lies).abs()).max();
            assert!(later.unwrap() < 12_000, "{later:?}");
            // None was left out for it.
            assert!(all.len() as i64 > HOUR / 21_334 - 10);
        }
    }

    /// An hour at 60 a second in fast motion. What is kept of it is the tables alone.
    #[test]
    fn an_hour_is_no_burden() {
        let quick = Quick(tempfile::tempdir().unwrap());
        let order = Order { folder: quick.0.path().into(), turned: Turned::New, turn: 0, sound: Source::None };
        let mut tape = Tape::new(order, &quick);
        let start = Instant::now();
        let many = 60 * 3600u64;
        let (key, other) = (frame(true, 720, 0), frame(false, 720, 0));
        for i in 0..many {
            let (key, data) = if i % 600 == 0 { (true, &key) } else { (false, &other) };
            let came = start + Duration::from_micros(i * 50_000 / 3);
            tape.takes(Event::Picture { link: 1, key, data: data.clone(), time: Some(i * 50_000 / 3), came }).unwrap();
            assert!(tape.part.as_ref().unwrap().held.len() <= 61);
        }
        assert!(tape.part.as_ref().unwrap().mp4.end().len() < 4_000_000);
        assert!(tape.ends());
        println!("an hour in {:?}", start.elapsed());
        let found = play(&fs::read(&tape.files[0]).unwrap()).1;
        assert_eq!(found.len() as u64, many);
        assert!(found.last().unwrap().time.abs_diff(3600 * 90_000) < 4_000);
    }
}
