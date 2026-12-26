//! Reading the PC's Start menu, keeping what was read for a while, and opening an app.
//!
//! Windows' shell runs other companies' code for its entries, and one of them can hang.
//! So everything it is asked is asked on a thread of its own that is given up on when
//! one entry takes too long; another thread goes on with the next one. An entry is left
//! alone for as long as such a thread is still at it, so it never costs a second one.
//!
//! What was read lives only in memory and goes a few minutes after a phone last asked.
//! Nothing here runs while no phone asks, except one sleeping thread that clears it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_link::types::{AppIcon, AppList};
use tether_link::CommandError;

use crate::apps;
use crate::machine::AppShell;

/// Threads that may be at work or stuck at once. More are not started: a shell that
/// hangs again and again must not fill the PC with them.
const MAX_WORKERS: usize = 6;
/// The same for opening apps, which works also when reading the Start menu does not.
const MAX_OPENING: usize = 6;

/// How long things may take. A phone waits 8 seconds for an answer.
#[derive(Clone, Copy, Debug)]
pub struct AppTimes {
    /// A list read this lately is not read again.
    pub fresh: Duration,
    /// The list and the icons are dropped when no phone has asked for this long.
    pub keep: Duration,
    /// An entry that takes longer is passed over.
    pub entry: Duration,
    /// The longest for reading the list, for one message of icons and for an app to start.
    pub list: Duration,
    pub icons: Duration,
    pub open: Duration,
    /// The longest for the answer with the list, and for opening an app: also with waiting
    /// for another reading and with reading the list first.
    pub whole: Duration,
    /// How long a start that Windows has not answered counts as one that may still come.
    pub pending: Duration,
}

impl Default for AppTimes {
    fn default() -> Self {
        Self {
            fresh: Duration::from_secs(5),
            keep: Duration::from_secs(5 * 60),
            entry: Duration::from_secs(2),
            list: Duration::from_secs(4),
            icons: Duration::from_secs(3),
            open: Duration::from_secs(3),
            whole: Duration::from_secs(6),
            pending: Duration::from_secs(2 * 60),
        }
    }
}

/// Makes the PC's shell, on the thread that then uses it.
pub type Shell = Arc<dyn Fn() -> Option<Box<dyn AppShell>> + Send + Sync>;

struct Reading {
    /// When it was read, or last kept because a new one was cut short. `None`: the next
    /// one who asks has it read again.
    at: Option<Instant>,
    /// It is all of the list, not only the part that was read in time.
    whole: bool,
    /// Nothing cut the last reading short: what is not here is not on the PC, but for the
    /// entries that hang.
    sure: bool,
    list: AppList,
    /// What Windows calls the app behind each id.
    keys: HashMap<String, String>,
}

impl Reading {
    /// Whether it tells about this app: that it is there, or that it is not.
    fn knows(&self, id: &str) -> bool {
        self.whole || self.keys.contains_key(id)
    }
}

struct Drawn {
    /// Of the app when it was drawn.
    stamp: u32,
    /// `None`: it has no picture.
    png: Option<Vec<u8>>,
    /// It only took too long, and may be tried once more.
    again: bool,
}

#[derive(Default)]
struct Kept {
    reading: Option<Reading>,
    /// By id.
    icons: HashMap<String, Drawn>,
    asked: Option<Instant>,
    /// The thread that clears this is there.
    clearing: bool,
}

/// What a thread is at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    /// Getting the shell, or its entries.
    Shell,
    Read,
    Icon,
    Open,
}

struct Thread {
    opening: bool,
    what: What,
    /// The entry; empty for the shell.
    key: String,
    since: Instant,
    /// It took too long: nobody waits for it any more.
    left: bool,
}

/// The threads that ask the shell, by number, from their start to their end. Kept for as
/// long as Tether runs, unlike what they found out.
#[derive(Default)]
struct Crew {
    threads: Mutex<(u64, HashMap<u64, Thread>)>,
    ended: Condvar,
}

impl Crew {
    /// Room for one more; `None` when there are too many.
    fn place(self: &Arc<Self>, opening: bool) -> Option<Place> {
        let mut threads = lock(&self.threads);
        let (number, all) = &mut *threads;
        if all.values().filter(|t| t.opening == opening).count() >= if opening { MAX_OPENING } else { MAX_WORKERS } {
            log::warn!("control: the Start menu hangs; not asked again");
            return None;
        }
        *number += 1;
        let new = Thread { opening, what: What::Shell, key: String::new(), since: Instant::now(), left: false };
        all.insert(*number, new);
        Some(Place { crew: self.clone(), number: *number })
    }

    /// Wait no longer for this thread.
    fn leave(&self, number: u64) {
        if let Some(thread) = lock(&self.threads).1.get_mut(&number) {
            thread.left = true;
        }
    }

    /// The entries that threads which were left are still at. One that was left before its
    /// entry had `entry` for itself is given that time first, but not past `end`.
    fn stuck(&self, what: What, entry: Duration, end: Instant) -> HashSet<String> {
        let mut threads = lock(&self.threads);
        loop {
            let stuck = || threads.1.values().filter(|t| t.left && t.what == what);
            let more = stuck().map(|t| entry.saturating_sub(t.since.elapsed())).max().unwrap_or_default();
            let more = more.min(end.saturating_duration_since(Instant::now()));
            if more.is_zero() {
                return stuck().map(|t| t.key.clone()).collect();
            }
            threads = self.ended.wait_timeout(threads, more).unwrap_or_else(|p| p.into_inner()).0;
        }
    }
}

/// Held by a thread for as long as it runs.
struct Place {
    crew: Arc<Crew>,
    number: u64,
}

impl Place {
    /// Say what comes next. `false`: nobody waits for it, and it is not to be done. Only
    /// opening is, since that was decided before this.
    fn at(&self, what: What, key: &str) -> bool {
        lock(&self.crew.threads).1.get_mut(&self.number).is_some_and(|thread| {
            if thread.left && what != What::Open {
                return false;
            }
            (thread.what, thread.key, thread.since) = (what, key.into(), Instant::now());
            !thread.left
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        lock(&self.crew.threads).1.remove(&self.number);
        self.crew.ended.notify_all();
    }
}

/// One at a time, and waiting for that no longer than there is time.
#[derive(Default)]
struct Turn {
    taken: Mutex<bool>,
    free: Condvar,
}

struct Mine<'a>(&'a Turn);

impl Turn {
    fn wait(&self, end: Instant) -> Option<Mine<'_>> {
        let left = end.saturating_duration_since(Instant::now());
        let taken = self.free.wait_timeout_while(lock(&self.taken), left, |taken| *taken);
        let mut taken = taken.unwrap_or_else(|p| p.into_inner()).0;
        if *taken {
            return None;
        }
        *taken = true;
        Some(Mine(self))
    }
}

impl Drop for Mine<'_> {
    fn drop(&mut self) {
        *lock(&self.0.taken) = false;
        self.0.free.notify_one();
    }
}

#[derive(Default)]
pub struct StartMenu {
    kept: Arc<Mutex<Kept>>,
    crew: Arc<Crew>,
    /// Held while the list is read, and while icons are drawn: one of each at a time.
    reading: Turn,
    drawing: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// What is asked about each entry.
type Job<T> = fn(&mut dyn AppShell, &str) -> T;

enum Said<T> {
    /// The entries, when the shell was asked for them.
    Keys(Vec<String>),
    /// The answer for the next one.
    Did(T),
}

/// What to ask about.
enum Of {
    /// Each entry the shell has, but for these.
    AllBut(HashSet<String>),
    These(Vec<String>),
}

struct Work<T> {
    /// In order; `None` for an entry that hung.
    done: Vec<(String, Option<T>)>,
    /// The time was enough for all of them.
    all: bool,
}

impl StartMenu {
    /// The list, or `Some(None)` when it is still `seen`. `None`: Windows does not tell.
    /// Only part of it when there was no time for more and there never was, and only for a
    /// phone that has none; another one is read when the phone asks again.
    pub fn list(&self, shell: &Shell, times: &AppTimes, seen: u64) -> Option<Option<AppList>> {
        self.asked(times.keep);
        self.read(shell, times, false, Instant::now() + times.whole);
        let kept = lock(&self.kept);
        let Reading { list, whole, .. } = kept.reading.as_ref()?;
        // What the phone has is likely more than a part.
        let better = *whole || seen == 0;
        Some((better && list.rev != seen).then(|| list.clone()))
    }

    /// The icons of these ids, in this order, as far as the time goes and the list is known:
    /// the phone can have more of it than was read here. `None` also when that ends before
    /// the first.
    pub fn icons(&self, shell: &Shell, times: &AppTimes, mut ids: &[String]) -> Option<Vec<AppIcon>> {
        self.asked(times.keep);
        let _one = lock(&self.drawing);
        let began = Instant::now();
        let Some(first) = ids.first() else { return Some(Vec::new()) };
        // However old the list is: the phone has these ids from it.
        if !lock(&self.kept).reading.as_ref().is_some_and(|r| r.knows(first)) {
            self.read(shell, times, false, began + times.list);
        }
        // Leaves one entry its time.
        let stuck = self.crew.stuck(What::Icon, times.entry, began + times.whole.saturating_sub(times.entry));
        // Id, stamp, and whether it may be tried again.
        let mut wanted: Vec<(String, u32, bool)> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        {
            let mut kept = lock(&self.kept);
            let Kept { reading, icons, .. } = &mut *kept;
            let reading = reading.as_ref().filter(|r| r.knows(first))?;
            ids = &ids[..ids.iter().position(|id| !reading.knows(id)).unwrap_or(ids.len())];
            for id in ids {
                let Some(app) = reading.list.apps.iter().find(|a| a.id == *id) else { continue };
                let Some(key) = reading.keys.get(id).filter(|key| !keys.contains(key)) else { continue };
                let drawn = icons.get(id).filter(|d| d.stamp == app.stamp);
                if stuck.contains(key) {
                    if drawn.is_none() {
                        icons.insert(id.clone(), Drawn { stamp: app.stamp, png: None, again: true });
                    }
                } else if drawn.is_none_or(|d| d.again) {
                    keys.push(key.clone());
                    wanted.push((id.clone(), app.stamp, drawn.is_none()));
                }
            }
        }
        if !keys.is_empty() {
            let end = (Instant::now() + times.icons).min(began + times.whole);
            let drawn = self.work(shell, Of::These(keys), |shell, key| shell.icon(key), times.entry, end)?;
            let mut kept = lock(&self.kept);
            for ((id, stamp, again), (_, png)) in wanted.into_iter().zip(drawn.done) {
                let again = again && png.is_none();
                kept.icons.insert(id, Drawn { stamp, png: png.flatten(), again });
            }
        }
        let kept = lock(&self.kept);
        let apps = kept.reading.as_ref().map_or(&[][..], |r| &r.list.apps);
        let mut out = Vec::new();
        for id in ids {
            let app = apps.iter().find(|a| a.id == *id);
            match app.map(|app| kept.icons.get(id).filter(|d| d.stamp == app.stamp)) {
                Some(Some(drawn)) => out.push(AppIcon::new(id, drawn.png.as_deref())),
                // Not drawn in time: the phone asks for the rest.
                Some(None) if !out.is_empty() => break,
                _ => out.push(AppIcon::new(id, None)),
            }
        }
        Some(out)
    }

    /// `may` is asked once more right before the start, which can be seconds from now.
    pub fn open(
        &self,
        shell: &Shell,
        times: &AppTimes,
        id: &str,
        may: impl Fn() -> bool + Send + 'static,
    ) -> Result<(), CommandError> {
        let end = Instant::now() + times.whole;
        self.asked(times.keep);
        let find = || lock(&self.kept).reading.as_ref().and_then(|r| r.keys.get(id).cloned());
        let key = match find() {
            Some(key) => key,
            None => {
                // It may have been installed since.
                self.read(shell, times, true, end);
                find().ok_or_else(|| self.missing(id))?
            }
        };
        let pending = |t: &&Thread| t.left && t.what == What::Open && t.key == key;
        if let Some(last) = lock(&self.crew.threads).1.values().find(pending) {
            // Windows still has its question from the last time on the screen, or it hangs.
            return if last.since.elapsed() < times.pending { Ok(()) } else { Err(CommandError::Failed) };
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(CommandError::Failed);
        }
        // Whoever is first sets it: the start, or the end of the time for it.
        let decided = Arc::new(AtomicBool::new(false));
        let mine = decided.clone();
        let (say, said) = mpsc::channel();
        let run = move |shell: &mut dyn AppShell, place: &Place| {
            let result = if !may() {
                Err(CommandError::Unavailable)
            } else if mine.swap(true, Ordering::SeqCst) {
                return;
            } else {
                place.at(What::Open, &key);
                shell.open(&key)
            };
            let _ = say.send(result);
        };
        let number = self.spawn(shell, true, run).ok_or(CommandError::Failed)?;
        match said.recv_timeout(times.open.min(left)) {
            Ok(Err(CommandError::Invalid)) => {
                // Gone since the list was read: the next one says so.
                if let Some(reading) = &mut lock(&self.kept).reading {
                    reading.at = None;
                }
                Err(CommandError::Invalid)
            }
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) if decided.swap(true, Ordering::SeqCst) => {
                // Windows is asking the person something, or the app is slow to start.
                self.crew.leave(number);
                Ok(())
            }
            // Not tried, and now it will not be.
            Err(_) => Err(CommandError::Failed),
        }
    }

    /// What to say of an id that is not in the list: `Invalid` only when the app is not on
    /// the PC, since a phone then takes it for removed.
    fn missing(&self, id: &str) -> CommandError {
        let sure = lock(&self.kept).reading.as_ref().is_some_and(|r| r.sure);
        let hangs =
            || self.crew.stuck(What::Read, Duration::ZERO, Instant::now()).iter().any(|key| apps::id_of(key) == id);
        if sure && !hangs() {
            CommandError::Invalid
        } else {
            CommandError::Failed
        }
    }

    /// Read the list, unless that was done just now; `sure`: and nothing cut it short. The
    /// last one stays when Windows does not answer in time.
    fn read(&self, shell: &Shell, times: &AppTimes, sure: bool, end: Instant) {
        let there = || {
            let kept = lock(&self.kept);
            let reading = kept.reading.as_ref().filter(|r| r.sure || !sure);
            reading.and_then(|r| r.at).is_some_and(|at| at.elapsed() < times.fresh)
        };
        if there() {
            return;
        }
        let Some(_one) = self.reading.wait(end) else { return };
        // Another phone, or another connection, may have had it read meanwhile.
        if there() {
            return;
        }
        let hangs = !self.crew.stuck(What::Shell, times.entry, end).is_empty();
        let of = Of::AllBut(self.crew.stuck(What::Read, times.entry, end));
        let work = if !hangs && Instant::now() < end {
            let end = end.min(Instant::now() + times.list);
            self.work(shell, of, |shell, key| shell.read(key), times.entry, end)
        } else {
            None
        };
        let work = work.filter(|w| !w.done.is_empty());
        let all = work.as_ref().is_some_and(|w| w.all);
        if !all {
            log::warn!("control: the Start menu could not be read whole");
        }
        let new = work.map(|w| {
            let entries: Vec<_> = w.done.into_iter().filter_map(|(_, app)| app.flatten()).collect();
            apps::list(&entries)
        });
        let mut kept = lock(&self.kept);
        match (new, &mut kept.reading) {
            // The whole list is good for a while also when a new one is not to be had.
            (_, Some(old)) if !all && old.whole => (old.at, old.sure) = (Some(Instant::now()), false),
            (Some((list, _)), Some(old)) if !all && old.list.apps.len() >= list.apps.len() => {}
            // Part of the list has its own `rev`, so a phone that has it gets the next one.
            (Some((list, keys)), old) => {
                *old = Some(Reading { at: all.then(Instant::now), whole: all, sure: all, list, keys });
            }
            (None, _) => {}
        }
    }

    /// Do `job` for each. `None`: the shell said nothing at all.
    fn work<T: Send + 'static>(
        &self,
        shell: &Shell,
        of: Of,
        job: Job<T>,
        entry: Duration,
        end: Instant,
    ) -> Option<Work<T>> {
        let left = || end.saturating_duration_since(Instant::now());
        let mut done: Vec<(String, Option<T>)> = Vec::new();
        let (mut keys, but) = match of {
            Of::AllBut(but) => (None, but),
            Of::These(keys) => (Some(keys), HashSet::new()),
        };
        let what = if keys.is_some() { What::Icon } else { What::Read };
        let mut next = keys.clone().map_or(Of::AllBut(but), Of::These);
        loop {
            let Some((number, said)) = self.worker(shell, what, next, job) else {
                return (!done.is_empty()).then_some(Work { done, all: false });
            };
            if keys.is_none() {
                let Ok(Said::Keys(all)) = said.recv_timeout(left()) else {
                    self.crew.leave(number);
                    return None;
                };
                keys = Some(all);
            }
            let all = keys.as_ref()?;
            loop {
                let Some(key) = all.get(done.len()) else { return Some(Work { done, all: true }) };
                match said.recv_timeout(entry.min(left())) {
                    Ok(Said::Did(answer)) => done.push((key.clone(), Some(answer))),
                    Err(RecvTimeoutError::Timeout) if !left().is_zero() => {
                        log::warn!("control: an entry of the Start menu hangs; passed over");
                        self.crew.leave(number);
                        done.push((key.clone(), None));
                        break;
                    }
                    // Out of time, or the shell is gone.
                    _ => {
                        self.crew.leave(number);
                        return Some(Work { done, all: false });
                    }
                }
            }
            next = Of::These(all[done.len()..].to_vec());
        }
    }

    /// A thread that does `job` for each entry, until nobody waits for it any more.
    fn worker<T: Send + 'static>(
        &self,
        shell: &Shell,
        what: What,
        of: Of,
        job: Job<T>,
    ) -> Option<(u64, Receiver<Said<T>>)> {
        let (say, said) = mpsc::channel();
        let run = move |shell: &mut dyn AppShell, place: &Place| {
            let keys = match of {
                Of::These(keys) => keys,
                Of::AllBut(but) => {
                    let mut keys = shell.keys();
                    keys.retain(|key| !but.contains(key));
                    if say.send(Said::Keys(keys.clone())).is_err() {
                        return;
                    }
                    keys
                }
            };
            for key in keys {
                if !place.at(what, &key) || say.send(Said::Did(job(shell, &key))).is_err() {
                    return;
                }
            }
        };
        Some((self.spawn(shell, false, run)?, said))
    }

    /// The number of the thread; `None` when none can be started.
    fn spawn(
        &self,
        shell: &Shell,
        opening: bool,
        run: impl FnOnce(&mut dyn AppShell, &Place) + Send + 'static,
    ) -> Option<u64> {
        let place = self.crew.place(opening)?;
        let number = place.number;
        let shell = shell.clone();
        let started = std::thread::Builder::new().name("control-apps".into()).spawn(move || {
            // To the very end: letting go of the shell can hang too.
            let place = place;
            if let Some(mut shell) = shell() {
                run(shell.as_mut(), &place);
            }
        });
        started.ok().map(|_| number)
    }

    /// Note that a phone asked, and see to it that all is dropped `keep` after the last time.
    fn asked(&self, keep: Duration) {
        let mut kept = lock(&self.kept);
        kept.asked = Some(Instant::now());
        if std::mem::replace(&mut kept.clearing, true) {
            return;
        }
        let shared = self.kept.clone();
        let started = std::thread::Builder::new().name("control-apps-keep".into()).spawn(move || loop {
            let left = {
                let mut kept = lock(&shared);
                let left = kept.asked.map_or(Duration::ZERO, |at| keep.saturating_sub(at.elapsed()));
                if left.is_zero() {
                    *kept = Kept::default();
                    return;
                }
                left
            };
            std::thread::sleep(left);
        });
        kept.clearing = started.is_ok();
    }

    /// Whether anything is kept, and how many threads are at work or stuck (for tests).
    pub fn holds(&self) -> (bool, usize) {
        let kept = lock(&self.kept);
        (kept.reading.is_some() || !kept.icons.is_empty(), lock(&self.crew.threads).1.len())
    }
}
