//! Reading the PC's Start menu, keeping what was read for a while, and opening an app.
//!
//! Windows' shell runs other companies' code for its entries, and one of them can hang.
//! So everything it is asked is asked on a thread of its own that is given up on when
//! one entry takes too long; another thread goes on with the next one.
//!
//! What was read lives only in memory and goes a few minutes after a phone last asked.
//! Nothing here runs while no phone asks, except one sleeping thread that clears it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_link::types::{AppIcon, AppList};
use tether_link::CommandError;

use crate::apps;
use crate::machine::AppShell;

/// Threads that may be at work or stuck at once. More are not started: a shell that
/// hangs again and again must not fill the PC with them.
const MAX_WORKERS: usize = 6;

/// How long things may take. A phone waits 8 seconds for an answer.
#[derive(Clone, Copy, Debug)]
pub struct AppTimes {
    /// A list read this lately is not read again.
    pub fresh: Duration,
    /// The list and the icons are dropped when no phone has asked for this long.
    pub keep: Duration,
    /// An entry that takes longer is passed over.
    pub entry: Duration,
    /// The longest for the whole list, for one message of icons and for opening an app.
    pub list: Duration,
    pub icons: Duration,
    pub open: Duration,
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
        }
    }
}

/// Makes the PC's shell, on the thread that then uses it.
pub type Shell = Arc<dyn Fn() -> Option<Box<dyn AppShell>> + Send + Sync>;

struct Reading {
    /// `None`: known to be out of date.
    at: Option<Instant>,
    list: AppList,
    /// What Windows calls the app behind each id.
    keys: HashMap<String, String>,
}

struct Drawn {
    /// Of the app when it was drawn.
    stamp: u32,
    /// `None`: it has no picture.
    png: Option<Vec<u8>>,
}

#[derive(Default)]
struct Kept {
    reading: Option<Reading>,
    /// By id.
    icons: HashMap<String, Drawn>,
    /// Entries that hung while the list was read: passed over while this is kept.
    stuck: HashSet<String>,
    asked: Option<Instant>,
    /// The thread that clears this is there.
    clearing: bool,
}

#[derive(Default)]
pub struct StartMenu {
    kept: Arc<Mutex<Kept>>,
    /// Held while the list is read, and while icons are drawn: one of each at a time.
    reading: Mutex<()>,
    drawing: Mutex<()>,
    workers: Arc<AtomicUsize>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Counts a thread for as long as it runs.
struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What is asked about each entry.
type Job<T> = fn(&mut dyn AppShell, &str) -> T;

enum Said<T> {
    /// The entries, when the shell was asked for them.
    Keys(Vec<String>),
    /// The answer for the next one.
    Did(T),
}

struct Work<T> {
    /// In order; `None` for an entry that hung.
    done: Vec<(String, Option<T>)>,
    /// The time was enough for all of them.
    all: bool,
}

impl StartMenu {
    /// The list, or `Some(None)` when it is still `seen`. `None`: Windows does not tell.
    pub fn list(&self, shell: &Shell, times: &AppTimes, seen: u64) -> Option<Option<AppList>> {
        self.asked(times.keep);
        self.read(shell, times, times.fresh)?;
        let kept = lock(&self.kept);
        let list = &kept.reading.as_ref()?.list;
        Some((list.rev != seen).then(|| list.clone()))
    }

    /// The icons of these ids, in this order, as far as the time goes.
    pub fn icons(&self, shell: &Shell, times: &AppTimes, ids: &[String]) -> Option<Vec<AppIcon>> {
        self.asked(times.keep);
        let _one = lock(&self.drawing);
        // However old the list is: the phone has these ids from it.
        self.read(shell, times, times.keep)?;
        let mut wanted: Vec<(String, u32)> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        {
            let kept = lock(&self.kept);
            let reading = kept.reading.as_ref()?;
            for id in ids {
                let Some(app) = reading.list.apps.iter().find(|a| a.id == *id) else { continue };
                let there = kept.icons.get(id).is_some_and(|d| d.stamp == app.stamp);
                if let Some(key) = reading.keys.get(id).filter(|key| !there && !keys.contains(key)) {
                    keys.push(key.clone());
                    wanted.push((id.clone(), app.stamp));
                }
            }
        }
        if !keys.is_empty() {
            let drawn = self.work(shell, Some(keys), |shell, key| shell.icon(key), times.entry, times.icons)?;
            let mut kept = lock(&self.kept);
            for ((id, stamp), (_, png)) in wanted.into_iter().zip(drawn.done) {
                kept.icons.insert(id, Drawn { stamp, png: png.flatten() });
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

    pub fn open(&self, shell: &Shell, times: &AppTimes, id: &str) -> Result<(), CommandError> {
        self.asked(times.keep);
        let find = |oldest| -> Result<Option<String>, CommandError> {
            self.read(shell, times, oldest).ok_or(CommandError::Failed)?;
            Ok(lock(&self.kept).reading.as_ref().and_then(|r| r.keys.get(id).cloned()))
        };
        let key = match find(times.keep)? {
            Some(key) => key,
            // It may have been installed since.
            None => find(times.fresh)?.ok_or(CommandError::Invalid)?,
        };
        let (say, said) = mpsc::channel();
        self.spawn(shell, move |shell| {
            let _ = say.send(shell.open(&key));
        })?;
        match said.recv_timeout(times.open) {
            Ok(Err(CommandError::Invalid)) => {
                // Gone since the list was read: the next one says so.
                if let Some(reading) = &mut lock(&self.kept).reading {
                    reading.at = None;
                }
                Err(CommandError::Invalid)
            }
            Ok(result) => result,
            // Windows is asking the person something, or the app is slow to start.
            Err(RecvTimeoutError::Timeout) => Ok(()),
            Err(RecvTimeoutError::Disconnected) => Err(CommandError::Failed),
        }
    }

    /// Have a list that is not older than `oldest`, or the last one if Windows does not
    /// answer now.
    fn read(&self, shell: &Shell, times: &AppTimes, oldest: Duration) -> Option<()> {
        let there = |oldest: Duration| {
            let kept = lock(&self.kept);
            kept.reading.as_ref().and_then(|r| r.at).is_some_and(|at| at.elapsed() < oldest)
        };
        if there(oldest) {
            return Some(());
        }
        let _one = lock(&self.reading);
        // Another phone, or another connection, may have had it read meanwhile.
        if there(oldest) {
            return Some(());
        }
        let work = self.work(shell, None, |shell, key| shell.read(key), times.entry, times.list);
        let mut kept = lock(&self.kept);
        match work.filter(|w| !w.done.is_empty()) {
            // Part of the list is only better than none.
            Some(work) if work.all || kept.reading.is_none() => {
                let entries: Vec<_> = work.done.into_iter().filter_map(|(_, app)| app.flatten()).collect();
                let (list, keys) = apps::list(&entries);
                kept.reading = Some(Reading { at: Some(Instant::now()), list, keys });
            }
            _ => {
                log::warn!("control: the Start menu could not be read whole");
                kept.reading.as_mut()?.at = Some(Instant::now());
            }
        }
        Some(())
    }

    /// Do `job` for each of `keys`, or for each entry the shell has. `None`: the shell
    /// said nothing at all.
    fn work<T: Send + 'static>(
        &self,
        shell: &Shell,
        mut keys: Option<Vec<String>>,
        job: Job<T>,
        entry: Duration,
        limit: Duration,
    ) -> Option<Work<T>> {
        let end = Instant::now() + limit;
        let left = || end.saturating_duration_since(Instant::now());
        let listing = keys.is_none();
        let mut done: Vec<(String, Option<T>)> = Vec::new();
        loop {
            let rest = keys.as_ref().map(|k| k[done.len()..].to_vec());
            let said = self.worker(shell, rest, job)?;
            if keys.is_none() {
                let Ok(Said::Keys(all)) = said.recv_timeout(left()) else { return None };
                keys = Some(all);
            }
            let all = keys.as_ref()?;
            loop {
                let Some(key) = all.get(done.len()) else { return Some(Work { done, all: true }) };
                match said.recv_timeout(entry.min(left())) {
                    Ok(Said::Did(answer)) => done.push((key.clone(), Some(answer))),
                    Err(RecvTimeoutError::Timeout) if !left().is_zero() => {
                        log::warn!("control: an entry of the Start menu hangs; passed over");
                        if listing {
                            lock(&self.kept).stuck.insert(key.clone());
                        }
                        done.push((key.clone(), None));
                        break;
                    }
                    // Out of time, or the shell is gone.
                    _ => return Some(Work { done, all: false }),
                }
            }
        }
    }

    /// A thread that does `job` for each entry, until nobody listens any more.
    fn worker<T: Send + 'static>(
        &self,
        shell: &Shell,
        keys: Option<Vec<String>>,
        job: Job<T>,
    ) -> Option<Receiver<Said<T>>> {
        let stuck = lock(&self.kept).stuck.clone();
        let (say, said) = mpsc::channel();
        let run = move |shell: &mut dyn AppShell| {
            let keys = match keys {
                Some(keys) => keys,
                None => {
                    let mut keys = shell.keys();
                    keys.retain(|key| !stuck.contains(key));
                    if say.send(Said::Keys(keys.clone())).is_err() {
                        return;
                    }
                    keys
                }
            };
            for key in keys {
                if say.send(Said::Did(job(shell, &key))).is_err() {
                    return;
                }
            }
        };
        self.spawn(shell, run).ok()?;
        Some(said)
    }

    fn spawn(&self, shell: &Shell, run: impl FnOnce(&mut dyn AppShell) + Send + 'static) -> Result<(), CommandError> {
        if self.workers.fetch_add(1, Ordering::SeqCst) >= MAX_WORKERS {
            self.workers.fetch_sub(1, Ordering::SeqCst);
            log::warn!("control: the Start menu hangs; not asked again");
            return Err(CommandError::Failed);
        }
        let counted = Counted(self.workers.clone());
        let shell = shell.clone();
        let started = std::thread::Builder::new().name("control-apps".into()).spawn(move || {
            let _counted = counted;
            if let Some(mut shell) = shell() {
                run(shell.as_mut());
            }
        });
        started.map(|_| ()).map_err(|_| CommandError::Failed)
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
        (kept.reading.is_some() || !kept.icons.is_empty(), self.workers.load(Ordering::SeqCst))
    }
}
