//! Tether's own side: who is watching, the trial, and when the monitor goes back.
//! Nothing runs here and no second process is there unless a monitor has a phone's shape or
//! is not back yet.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, TryLockError, Weak};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use tether_link::screen::{ListedSize, ScreenSizes, ShapeNow, MAX_SIZES};

use super::hold::{
    alike, as_they_stood, chosen_since, find, has_others, insist, is_ours, is_right, left_over, put_back, rest,
    standing, take_away, Display, Filled, Held, Left, Look, Order, Outcome, Placed, Said, Size, Sizes, Spent, Word,
};
use super::place::{plan_for, with_size};
use super::{Layout, Mode, Monitor, Wish};
use crate::saved::write_whole;

/// Times, so tests need not wait for them.
#[derive(Clone)]
pub struct Options {
    /// The monitor goes back this long after nobody watches it in full screen any more: a
    /// new quality, or the phone being turned, starts another viewing by then.
    pub linger: Duration,
    /// A shape that is new to a monitor goes back after this unless it is kept.
    pub trial: Duration,
    /// The longest the second process may take for one thing. Adding a size is slow.
    pub answer: Duration,
    /// Between two tries to put a monitor back.
    pub retry: Duration,
    /// What could not be put back is tried again after this, then after twice as long, a few times.
    pub again: Duration,
    /// Between two sizes that phones ask for, so that none can switch a monitor without end.
    pub pause: Duration,
    /// The longest single wait for one of the above.
    pub step: Duration,
    pub clock: Arc<dyn Fn() -> Instant + Send + Sync>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            linger: Duration::from_secs(3),
            trial: Duration::from_secs(15),
            answer: Duration::from_secs(12),
            retry: Duration::from_secs(1),
            again: Duration::from_secs(30),
            pause: Duration::from_secs(2),
            step: Duration::from_secs(60),
            clock: Arc::new(Instant::now),
        }
    }
}

/// So many sizes does Tether add for one monitor at most.
const MOST: usize = 4;
/// A process that was told to end, or was ended, is not waited for longer than this.
const END: Duration = Duration::from_secs(2);
/// Closing Tether waits no longer than this for whatever is being done, and once more for the
/// monitor to be back. After that the second process goes on alone.
const CLOSING: Duration = Duration::from_secs(1);
/// So many later tries, each after twice as long as the one before. Each may blink the screen.
const LATER: u32 = 5;

/// A note of a monitor that is not there is kept for so long after its viewing began.
const LONG_AWAY: Duration = Duration::from_secs(30 * 24 * 3600);

/// The least a phone can ask for.
const LEAST: (i32, i32) = (1024, 720);

/// What the person at the PC is to see of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// Every monitor is as it was.
    Own,
    /// One has a phone's shape.
    Shaped,
    /// One has this size, which a phone asked for.
    Sized(i32, i32),
    /// It is not back as it was, though it should be.
    Stuck,
}

/// Something of a monitor that Windows did not put back, for the person at the PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    pub what: Left,
    /// The monitor's name, when there are more than one.
    pub monitor: Option<String>,
}

impl Leftover {
    /// For the bar at the PC and for Tether's window.
    pub fn sentence(&self) -> String {
        let on = match &self.monitor {
            Some(name) => format!(" on the screen \u{201c}{name}\u{201d}"),
            None => " on this screen".into(),
        };
        let kept = match self.what {
            Left::Main => match &self.monitor {
                Some(name) => format!("Windows kept \u{201c}{name}\u{201d} as the main screen."),
                None => "Windows kept another main screen.".into(),
            },
            Left::Rate(hertz) => format!("Windows kept {hertz} Hz{on}."),
            Left::Hdr(is) => {
                let on = on.replacen("on", "for", 1);
                format!("HDR is still {}{on}.", if is { "on" } else { "off" })
            }
            Left::Scale(percent) => format!("Windows kept a display scale of {percent}%{on}."),
            Left::Scaling => format!("Windows fits the picture in another way{on}."),
        };
        format!("{kept} You can change it in Windows\u{2019} display settings.")
    }
}

/// A size as Tether has used it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct Used {
    #[serde(flatten)]
    size: Size,
    /// The person said that the monitor looks right with it.
    kept: bool,
    /// Tether put it in the driver's list, and so may take it out again.
    added: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct File {
    /// Written before anything is changed and cleared once it is all back.
    held: Option<Held>,
    /// Of monitors that were not there when they were to go back: for when they are.
    away: Vec<Held>,
    /// The one used last comes last.
    sizes: Vec<Used>,
}

impl File {
    fn forget(&mut self, size: &Size) {
        self.sizes.retain(|u| u.size != *size);
    }
    fn used(&mut self, size: &Size, kept: bool, added: bool) {
        self.forget(size);
        self.sizes.push(Used { size: size.clone(), kept, added });
    }
    fn wait_for(&mut self, held: Held) {
        self.away.retain(|h| h.key != held.key);
        self.away.push(held);
    }
    /// Its size, if nobody has kept it and it could not go before.
    fn unkept(&self, left: &Held) -> Option<Size> {
        left.size().filter(|s| self.sizes.iter().any(|u| u.size == *s && u.added && !u.kept))
    }
    /// What has to go so that another size for that monitor is not one too many.
    fn room_for(&self, size: &Size) -> Vec<Size> {
        let one_too_many = |u: &&Used| u.added && u.size.key == size.key && u.size != *size;
        let mine: Vec<Size> = self.sizes.iter().filter(one_too_many).map(|u| u.size.clone()).collect();
        let over = (mine.len() + 1).saturating_sub(MOST);
        mine.into_iter().take(over).collect()
    }
}

/// What is noted. Without it a monitor would stay as it is, so a file that another program has for
/// itself just then, such as a virus scanner, is waited for.
fn read_note(path: &Path) -> Option<File> {
    for _ in 0..30 {
        match std::fs::read(path) {
            Ok(note) => return serde_json::from_slice(&note).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    log::warn!("shape: the note cannot be read");
    None
}

/// Out of the note goes what is put back, unless it is about something else by now. For the
/// second process, when Tether is gone.
pub(super) fn strike(path: &Path, held: &Held, outcome: Outcome) {
    if let Some(mut file) =
        read_note(path).filter(|f| outcome.is_over() && f.held.as_ref().is_some_and(|h| h.mark == held.mark))
    {
        file.held = None;
        if outcome == Outcome::Away {
            file.wait_for(held.clone());
        }
        let _ = write_whole(path, &file);
    }
}

/// The second process.
struct Guard {
    child: Child,
    orders: Option<ChildStdin>,
    words: Receiver<Word>,
}

impl Guard {
    fn tell(&mut self, order: &Order) -> bool {
        let Ok(line) = serde_json::to_string(order) else { return false };
        self.orders
            .as_mut()
            .is_some_and(|o| o.write_all(format!("{line}\n").as_bytes()).and_then(|()| o.flush()).is_ok())
    }

    /// `kill`: it does not answer. Never waits long: a process can hang in the driver so
    /// that not even Windows ends it at once.
    fn end(mut self, kill: bool) {
        self.orders = None;
        if kill {
            let _ = self.child.kill();
        }
        let until = Instant::now() + END;
        while Instant::now() < until {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = self.child.kill();
        std::thread::spawn(move || self.child.wait());
    }
}

/// The windows and the looks once Windows was done with them.
type Settled = Arc<Mutex<(Vec<Placed>, Vec<Look>)>>;

struct Hold {
    id: u64,
    held: Held,
    guard: Guard,
    settled: Settled,
    watching: u32,
    trial: Option<Instant>,
    back_at: Option<Instant>,
    /// It is to go back, and the second process sees to that as soon as it can.
    leaving: bool,
    /// Why it cannot yet: another program has changed the monitor for a while. In the words for
    /// the gamepad; see [`for_phone`].
    passing: Option<ShapeNow>,
    /// Its size goes from the driver's list as well: nobody has kept it.
    forget: bool,
}

#[derive(Default)]
struct State {
    hold: Option<Hold>,
    file: File,
    last: u64,
    /// Someone is waiting for the times of the hold.
    timed: bool,
    /// A thread of Tether's own puts a monitor back or takes a size away; whether the
    /// monitor is back already.
    here: Option<bool>,
    /// Something could not be put back. It is tried again now and then, and when a person asks.
    left: Option<Held>,
    /// When a phone last had a size of Windows' set, and how many viewings asked for anything.
    sized_at: Option<Instant>,
    asks: u64,
    /// The last of them that was a person at the PC, who wants the screen back.
    asked_back: u64,
    /// A thread waits for the next of those tries.
    waiting: bool,
    /// Back, but for this, a rate or a scaling that Windows keeps to.
    but: Option<(Held, Left)>,
}

struct Inner {
    display: Arc<dyn Display>,
    launch: Box<dyn Fn() -> std::io::Result<Command> + Send + Sync>,
    told: Box<dyn Fn(Told) + Send + Sync>,
    options: Options,
    path: PathBuf,
    state: Mutex<State>,
    changed: Condvar,
    threads: AtomicUsize,
    /// The file has sizes that Tether added, or notes of monitors that were not there.
    added: AtomicBool,
    away: AtomicBool,
    /// A person wants the monitor back now, or leaves it as it is, while a thread of Tether's own
    /// tries.
    asked: AtomicBool,
    enough: AtomicBool,
    /// What the person is to be told beside [`Told`]. Has a lock of its own, for whoever is
    /// just being told.
    leftover: Mutex<Option<Leftover>>,
    /// The name of the monitor that has the size a phone set, when there are more than one.
    set_on: Mutex<Option<String>>,
    /// Which viewing has a monitor in another shape or size, and where that one is. With a lock of
    /// its own, for whoever must not wait.
    viewing: Mutex<Option<(u64, (i32, i32))>>,
    /// The monitors that take no sizes, and from which version of the driver.
    never: Mutex<HashSet<(String, u64)>>,
}

/// The one thing in Tether that changes a monitor's shape.
#[derive(Clone)]
pub struct Shaper(Arc<Inner>);

/// One viewing in full screen; the monitor goes back some time after the last one ended.
pub struct Lease {
    inner: Arc<Inner>,
    id: u64,
    /// Its phone tells a game from a program without borders.
    over: bool,
}

/// A phone that does not ask from the gamepad knows one word for both, and an older one would not
/// understand the other.
fn for_phone(now: ShapeNow, over: bool) -> ShapeNow {
    match now {
        ShapeNow::Owned if !over => ShapeNow::Busy,
        now => now,
    }
}

/// Two screens that show the same have one size together, and a turned one has its sides the
/// other way round: both stay as they are.
fn one_and_upright(all: &Layout, mine: &Monitor) -> Result<(), ShapeNow> {
    /// As Windows numbers it. The pretend screens do not tell.
    const UPRIGHT: i32 = 1;
    if all.iter().filter(|m| (m.x, m.y) == (mine.x, mine.y)).count() > 1 {
        return Err(ShapeNow::Duplicated);
    }
    if mine.rotation > UPRIGHT {
        Err(ShapeNow::Turned)
    } else {
        Ok(())
    }
}

/// Tells one viewing from another, and how long ago it began.
fn mark() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64)
}

fn log_put_back(outcome: Outcome) {
    match outcome {
        Outcome::Back => log::info!("shape: the monitor has its own shape again"),
        Outcome::Theirs => log::info!("shape: the monitor was changed at the PC and stays so"),
        Outcome::Away => log::info!("shape: the monitor is not there; its scale and HDR wait for it"),
        Outcome::Passing => log::info!("shape: another program has the monitor for a while"),
        Outcome::Failed => log::warn!("shape: Windows would not put the monitor back; trying again"),
        Outcome::Off => log::warn!("shape: not everything of the screens could be put back"),
    }
}

impl Shaper {
    /// `launch` gives the command that runs [`super::guard`]; `told` hears how the monitors
    /// are. One still held from before, when Tether and its second process both ended, is
    /// put back now.
    pub fn new(
        display: Arc<dyn Display>,
        launch: impl Fn() -> std::io::Result<Command> + Send + Sync + 'static,
        told: impl Fn(Told) + Send + Sync + 'static,
        path: PathBuf,
        options: Options,
    ) -> Self {
        let mut file = read_note(&path).unwrap_or_default();
        file.away.iter_mut().for_each(|h| h.old = true);
        let (left, added, away) = (file.held.clone(), file.sizes.iter().any(|u| u.added), !file.away.is_empty());
        let inner = Arc::new(Inner {
            display,
            launch: Box::new(launch),
            told: Box::new(told),
            options,
            path,
            state: Mutex::new(State { file, ..State::default() }),
            changed: Condvar::new(),
            threads: AtomicUsize::new(0),
            added: AtomicBool::new(added),
            away: AtomicBool::new(away),
            asked: AtomicBool::new(false),
            enough: AtomicBool::new(false),
            leftover: Mutex::default(),
            set_on: Mutex::default(),
            viewing: Mutex::default(),
            never: Mutex::default(),
        });
        if let Some(mut held) = left {
            (held.old, held.spent) = (true, Spent::default());
            // Ended while the size was being added: that goes as well.
            let size = held.size().filter(|_| held.adding && !held.on && !held.begun);
            inner.rescue(&mut inner.state(), held, size);
        }
        inner.settle(&mut inner.state());
        Self(inner)
    }

    /// Whether any monitor here could take a phone's shape. Asks Windows only.
    pub fn possible(&self) -> bool {
        self.0.display.now().is_some_and(|all| all.iter().any(|m| m.able && !self.0.never_takes(&m.key)))
    }

    /// The sizes that Windows lists for the monitor whose corner is at `at`. Only looks.
    pub fn sizes(&self, at: (i32, i32)) -> ScreenSizes {
        // A driver that is learning a size can take longer than the phone waits.
        let Some(state) = self.0.state_within(Duration::from_secs(2)) else {
            return ScreenSizes { sizes: Vec::new(), why: Some(ShapeNow::Failed) };
        };
        let sizes = self.0.sizes(&state, at);
        ScreenSizes { why: sizes.as_ref().err().copied(), sizes: sizes.unwrap_or_default() }
    }

    /// Have the monitor whose corner is at `at` take the shape of the phone, or a size that
    /// Windows lists for it, for as long as the lease is there. `None`: nothing had to be
    /// changed, or could be.
    pub fn want(&self, at: (i32, i32), wish: impl Into<Wish>) -> (ShapeNow, Option<Lease>) {
        self.ask(at, wish, None)
    }

    /// The same with what [`tether_link::screen::ScreenAsk::over`] says, which counts for a shape
    /// only.
    pub fn ask(&self, at: (i32, i32), wish: impl Into<Wish>, over: Option<bool>) -> (ShapeNow, Option<Lease>) {
        let wish = wish.into();
        let over = over.filter(|_| matches!(wish, Wish::Phone(_)));
        let mut state = self.0.state();
        state.asks += 1;
        let mine = state.asks;
        // Not if it is there already: full screen and back, or a new quality.
        let has = |s: &State| {
            let hold = s.hold.as_ref().filter(|h| !h.leaving && self.viewing(at) == Some(h.held.mark));
            hold.is_some_and(|h| matches!(wish, Wish::Size(size) if h.held.is_of(size)))
        };
        let options = &self.0.options;
        let last = state.sized_at.filter(|_| matches!(wish, Wish::Size(_)) && !has(&state));
        if let Some(until) = last.map(|at| at + options.pause) {
            self.0.changed.notify_all();
            loop {
                let rest = until.saturating_duration_since((options.clock)());
                if rest.is_zero() {
                    break;
                }
                let wait = self.0.changed.wait_timeout(state, rest.min(options.step));
                state = wait.unwrap_or_else(|p| p.into_inner()).0;
                if state.asks != mine {
                    // Another one has been chosen since, or none is wanted any more.
                    let back = state.asked_back == state.asks;
                    return (if back { ShapeNow::Waiting } else { ShapeNow::Overtaken }, None);
                }
            }
        }
        // One that is just going back is out of the way in a moment.
        let leaving = |s: &mut State| s.hold.as_ref().is_some_and(|h| h.leaving && h.passing.is_none());
        if leaving(&mut state) {
            let most = self.0.options.retry * 2;
            state = self.0.changed.wait_timeout_while(state, most, leaving).unwrap_or_else(|p| p.into_inner()).0;
        }
        if state.asked_back > mine {
            // An older phone that asks for its shape does not know the other word.
            return (if matches!(wish, Wish::Size(_)) { ShapeNow::Waiting } else { ShapeNow::Failed }, None);
        }
        match self.0.want(&mut state, at, wish, over) {
            Ok(id) => {
                let now = state.hold.as_ref().map_or(ShapeNow::Failed, Hold::shape);
                (now, id.map(|id| Lease { inner: self.0.clone(), id, over: over.is_some() }))
            }
            Err(now) => (for_phone(now, over.is_some()), None),
        }
    }

    /// The answer to the trial. False: there is none.
    pub fn keep(&self, keep: bool) -> bool {
        let mut state = self.0.state();
        let state = &mut *state;
        let Some(hold) = state.hold.as_mut().filter(|h| h.trial.is_some()) else { return false };
        if !keep {
            self.0.back(state, true);
            return true;
        }
        (hold.trial, hold.held.trial) = (None, false);
        hold.guard.tell(&Order::Kept);
        if let Some(noted) = &mut state.file.held {
            noted.trial = false;
        }
        let size = hold.held.size();
        if let Some(used) = state.file.sizes.iter_mut().find(|u| Some(&u.size) == size.as_ref()) {
            used.kept = true;
        }
        self.0.save(&state.file);
        true
    }

    /// Someone at the PC wants the monitor back now, whatever another program is doing.
    pub fn back(&self) {
        let mut state = self.0.state();
        self.0.wants_none(&mut state);
        self.0.back(&mut state, true);
    }

    /// The viewing that has given the monitor whose corner is at `at` another shape or size, for
    /// as long as it has that.
    pub fn viewing(&self, at: (i32, i32)) -> Option<u64> {
        self.0.viewing().filter(|v| v.1 == at).map(|v| v.0)
    }

    /// A phone is about to set this scale for the monitor it has: it is for that size, and goes
    /// with it. False: that size is over, and the scale is not to be set.
    pub fn scaled(&self, at: (i32, i32), percent: u16) -> bool {
        let own = |hold: &Hold| {
            let of = |all: &[Look]| all.iter().find(|l| l.key == hold.held.key).and_then(|l| l.percent);
            let settled = of(&hold.settled.lock().unwrap_or_else(|p| p.into_inner()).1)?;
            // One that was chosen at the PC before comes back with the monitor's own size.
            of(&self.0.display.looks()).filter(|is| *is != settled && Some(*is) != hold.held.from_phone)
        };
        self.0.scaled(at, Some(percent), own)
    }

    /// The scale that the monitor's own size had there was changed by a phone, and nobody has kept
    /// that: this one comes back with the size. False: it is over, and has not.
    pub fn unkept(&self, at: (i32, i32), percent: u16) -> bool {
        self.0.scaled(at, None, |_| Some(percent))
    }

    /// `set` gives the monitor whose corner is at `at` this scale back, which a phone had tried and
    /// nobody has kept. Not in the middle of another one's going back, which would bring back what
    /// was tried. False: not now.
    pub fn beside(&self, at: (i32, i32), percent: u16, set: &dyn Fn() -> bool) -> bool {
        let Some(mut state) = self.0.state_within(Duration::from_secs(2)) else { return false };
        if state.here == Some(false) || !set() {
            return false;
        }
        let state = &mut *state;
        if state.hold.is_none() {
            let Some(left) = &mut state.left else { return true };
            let key = self.0.display.now().and_then(|all| all.into_iter().find(|m| (m.x, m.y) == at)).map(|m| m.key);
            if let Some(key) = key {
                left.beside(&key, percent);
                state.file.held.clone_from(&state.left);
                self.0.save(&state.file);
            }
            return true;
        }
        let Some(hold) = &mut state.hold else { return true };
        let key = self.0.display.now().and_then(|all| all.into_iter().find(|m| (m.x, m.y) == at)).map(|m| m.key);
        let Some(key) = key.filter(|key| *key != hold.held.key) else { return true };
        hold.held.beside(&key, percent);
        if let Some(noted) = &mut state.file.held {
            noted.beside(&key, percent);
        }
        hold.guard.tell(&Order::Beside { key, percent });
        self.0.save(&state.file);
        true
    }

    /// The person wants what could not be put back to stay as it is, also while it is still tried.
    pub fn leave_it(&self) {
        let mut state = self.0.state();
        if state.hold.as_ref().is_some_and(|h| h.leaving) {
            return self.0.let_go(&mut state);
        }
        if state.here == Some(false) {
            self.0.enough.store(true, Ordering::SeqCst);
            self.0.changed.notify_all();
            return self.0.tell(&state);
        }
        let (left, but) = (state.left.take(), state.but.take());
        if left.is_some() {
            state.file.held = None;
            self.0.save(&state.file);
            self.0.changed.notify_all();
        }
        if left.is_some() || but.is_some() {
            self.0.tell(&state);
        }
    }

    /// What of the monitors is not as it was, though Tether has done what it can.
    pub fn leftover(&self) -> Option<Leftover> {
        self.0.leftover.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Whether a monitor is to get its scale and HDR once it is there again: then
    /// [`Self::look_again`] is to hear of it.
    pub fn waits(&self) -> bool {
        self.0.away.load(Ordering::SeqCst)
    }

    /// Whether a game owns the screen now. Asks Windows only, and waits for nobody.
    pub fn is_owned(&self) -> bool {
        self.0.display.full_screen() == Filled::Owned
    }

    /// Which monitor has the size a phone set, if there are more than one.
    pub fn set_on(&self) -> Option<String> {
        self.0.set_on.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Windows says that the screens changed: what was left over may be right by now, and a
    /// monitor there again. Does nothing if neither is waited for.
    pub fn look_again(&self) {
        if self.leftover().is_none() && !self.waits() {
            return;
        }
        let mut state = self.0.state();
        self.0.settle(&mut state);
        let right = |held: &Option<Held>| held.as_ref().is_some_and(|h| is_right(&*self.0.display, h));
        if right(&state.left) {
            if let Some(held) = state.left.take() {
                self.0.over(&mut state, Outcome::Back, None, held);
            }
        } else {
            // Neither as before nor as Windows had left it: someone has chosen that.
            let is = |held: &Held| left_over(&*self.0.display, held).map(|(what, _)| what);
            state.but.take_if(|(held, what)| is(held) != Some(*what));
            self.0.tell(&state);
        }
    }

    /// The PC is about to sleep, restart or shut down: the monitor goes back, unless another
    /// program has it for a while. Whoever calls this does not wait for ever.
    pub fn before_power(&self) {
        let mut state = self.0.state();
        self.0.wants_none(&mut state);
        self.0.back(&mut state, false);
    }

    /// Tether is being closed: the monitor goes back at once. If another program has it for a
    /// while, the second process stays for as long, and what Tether itself was still trying is
    /// left to one as well. While the driver is adding a size this does not wait for it: the
    /// second process undoes that when Tether is gone.
    pub fn close(&self) {
        let Some(mut state) = self.0.state_within(CLOSING) else { return };
        self.0.wants_none(&mut state);
        self.0.back_within(&mut state, false, CLOSING, true);
        let held = state.file.held.clone().filter(|_| state.here == Some(false));
        // Only now, and not for nothing: Windows may be shutting down.
        if let Some(held) = held {
            if let Ok(mut guard) = self.0.start(None, Arc::default()) {
                guard.tell(&Order::Finish { held: Box::new(held), note: self.0.path.clone() });
            }
        }
    }

    /// Whether there is anything for [`Self::forget`]: sizes that Tether has added, or notes of
    /// monitors that are away. Never waits, not even while a size is being added.
    pub fn has_sizes(&self) -> bool {
        self.0.added.load(Ordering::SeqCst) || self.waits()
    }

    /// "Forget phone shapes": the next phone is on trial again, and what was added to the
    /// driver's list goes, and what waits for monitors that are away. False: some of it is still
    /// there.
    pub fn forget(&self) -> bool {
        let mut state = self.0.state();
        self.0.wants_none(&mut state);
        self.0.back(&mut state, true);
        // One that is there again gets what it had, if that can be now.
        self.0.settle(&mut state);
        // One that is there and has to wait would stay as the phone left it, and nothing would say so.
        if let Some(there) = self.0.display.now() {
            self.0.drop_notes(&mut state, |h| find(&there, &h.key).is_none());
        }
        if state.hold.is_some() || state.here.is_some() || state.left.is_some() {
            // One of them may be in use.
            return false;
        }
        let added: Vec<Size> = state.file.sizes.iter().filter(|u| u.added).map(|u| u.size.clone()).collect();
        let left = if added.is_empty() { Vec::new() } else { self.0.remove(added) };
        state.file.sizes.retain_mut(|used| {
            used.kept = false;
            left.contains(&used.size)
        });
        self.0.save(&state.file);
        left.is_empty() && state.file.away.is_empty()
    }

    /// Whether a monitor has a phone's shape now, and how many threads see to it (for tests).
    #[doc(hidden)]
    pub fn runs(&self) -> (bool, usize) {
        (self.0.state().hold.is_some(), self.0.threads.load(Ordering::SeqCst))
    }

    /// How many viewings and people have asked for anything so far, and whether anything is still
    /// tried again now and then (for tests).
    #[doc(hidden)]
    pub fn asks(&self) -> (u64, bool) {
        let state = self.0.state();
        (state.asks, state.waiting)
    }
}

impl Hold {
    fn told(&self) -> Told {
        let size = self.held.size().filter(|_| self.held.listed);
        size.map_or(Told::Shaped, |s| Told::Sized(s.width, s.height))
    }

    fn shape(&self) -> ShapeNow {
        if self.trial.is_some() {
            ShapeNow::Trial
        } else {
            ShapeNow::Matched
        }
    }
}

impl Lease {
    /// What to tell the phone now: `None` once the monitor went back.
    pub fn shape(&self) -> Option<ShapeNow> {
        let state = self.inner.state();
        let hold = state.hold.as_ref().filter(|h| h.id == self.id)?;
        if hold.leaving {
            hold.passing.map(|why| for_phone(why, self.over))
        } else {
            Some(hold.shape())
        }
    }

    /// The whole seconds left to keep a shape that is on trial.
    pub fn trial_left(&self) -> Option<u8> {
        let state = self.inner.state();
        let until = state.hold.as_ref().filter(|h| h.id == self.id)?.trial?;
        let left = until.saturating_duration_since((self.inner.options.clock)());
        Some(left.as_secs().min(u8::MAX.into()) as u8)
    }

    /// The picture changed its size: someone at the PC has changed the monitor, or another
    /// program has for a while. Either way it is over; the second process finds out which.
    pub fn look(&self) {
        let mut state = self.inner.state();
        let Some(hold) = state.hold.as_ref().filter(|h| h.id == self.id) else { return };
        // What Windows does not tell is not taken for a change.
        if self.inner.display.now().is_none_or(|now| is_ours(&now, &hold.held)) {
            return;
        }
        self.inner.back(&mut state, false);
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = self.inner.state();
        let Some(hold) = state.hold.as_mut().filter(|h| h.id == self.id) else { return };
        hold.watching = hold.watching.saturating_sub(1);
        if hold.watching == 0 && !hold.leaving {
            hold.back_at = Some((self.inner.options.clock)() + self.inner.options.linger);
            self.inner.time(&mut state);
        }
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `None`: whoever has it needs longer.
    fn state_within(&self, most: Duration) -> Option<MutexGuard<'_, State>> {
        let until = Instant::now() + most;
        loop {
            match self.state.try_lock() {
                Ok(state) => return Some(state),
                Err(TryLockError::Poisoned(state)) => return Some(state.into_inner()),
                Err(TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(TryLockError::WouldBlock) => return None,
            }
        }
    }

    fn viewing(&self) -> MutexGuard<'_, Option<(u64, (i32, i32))>> {
        self.viewing.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save(&self, file: &File) -> bool {
        self.added.store(file.sizes.iter().any(|u| u.added), Ordering::SeqCst);
        self.away.store(!file.away.is_empty(), Ordering::SeqCst);
        // Another program may have the old one just then.
        let mut tries = (1..=5).rev().map(|left| (left, write_whole(&self.path, file)));
        tries.any(|(left, saved)| match saved {
            Ok(()) => true,
            Err(e) => {
                log::warn!("shape: not saved: {}", e.kind());
                std::thread::sleep(Duration::from_millis(if left > 1 { 50 } else { 0 }));
                false
            }
        })
    }

    /// It takes no sizes, and will not until there is another driver.
    fn is_never(&self, key: &str) {
        let driver = self.display.driver();
        self.never.lock().unwrap_or_else(|p| p.into_inner()).insert((key.to_string(), driver));
    }

    fn never_takes(&self, key: &str) -> bool {
        let never = self.never.lock().unwrap_or_else(|p| p.into_inner());
        !never.is_empty() && never.contains(&(key.to_string(), self.display.driver()))
    }

    /// Have the person at the PC see how it is.
    fn tell(&self, state: &State) {
        let but = state
            .left
            .as_ref()
            .or(state.but.as_ref().map(|(held, _)| held))
            .and_then(|held| left_over(&*self.display, held));
        let several = || self.display.now().is_some_and(|all| all.len() > 1);
        let name = |key: &str| self.display.name(key).filter(|name| !name.is_empty() && several());
        let but = but.map(|(what, key)| Leftover { what, monitor: name(&key) });
        let sized = state.hold.as_ref().filter(|h| h.held.listed).and_then(|h| name(&h.held.key));
        *self.set_on.lock().unwrap_or_else(|p| p.into_inner()) = sized;
        *self.leftover.lock().unwrap_or_else(|p| p.into_inner()) = but;
        let held = state.hold.as_ref().map(|h| &h.held).or(state.file.held.as_ref());
        *self.viewing() = held.and_then(|held| {
            // Where there is only a note, the size may be over already.
            let now = self.display.now().filter(|now| state.hold.is_some() || is_ours(now, held))?;
            find(&now, &held.key).map(|m| (held.mark, (m.x, m.y)))
        });
        let game = |h: &Hold| matches!(h.passing, Some(ShapeNow::Busy | ShapeNow::Owned));
        (self.told)(match &state.hold {
            // Nothing is put in front of a game.
            Some(hold) if !hold.leaving || game(hold) => hold.told(),
            Some(_) => Told::Stuck,
            None if state.left.is_some() => Told::Stuck,
            None if state.here == Some(false) && !self.enough.load(Ordering::SeqCst) => Told::Stuck,
            None => Told::Own,
        });
    }

    /// What has the screen for itself now, as the gamepad hears it.
    fn filled_by(&self) -> Option<ShapeNow> {
        match self.display.full_screen() {
            Filled::No => None,
            Filled::Window => Some(ShapeNow::Busy),
            Filled::Owned => Some(ShapeNow::Owned),
        }
    }

    /// See [`Held::scale`]; `own` is asked with the state in hand.
    fn scaled(&self, at: (i32, i32), percent: Option<u16>, own: impl FnOnce(&Hold) -> Option<u16>) -> bool {
        let Some((mark, _)) = self.viewing().filter(|v| v.1 == at) else { return false };
        let Some(mut state) = self.state_within(Duration::from_secs(2)) else { return false };
        let state = &mut *state;
        let has = |held: &Held| held.mark == mark && self.display.now().is_some_and(|now| is_ours(&now, held));
        // Without the second process Tether is putting it back itself, and takes no more for it.
        let Some(hold) = state.hold.as_mut().filter(|h| has(&h.held)) else { return false };
        let own = own(hold);
        hold.held.scale(percent, own);
        hold.guard.tell(&Order::Scaled { percent, own });
        if let Some(noted) = &mut state.file.held {
            noted.scale(percent, own);
        }
        self.save(&state.file);
        true
    }

    /// A person at the PC wants the screen back, and so none of the sizes that still wait.
    fn wants_none(&self, state: &mut State) {
        state.asks += 1;
        state.asked_back = state.asks;
        self.changed.notify_all();
    }

    /// Those of the monitors that are away.
    fn drop_notes(&self, state: &mut State, which: impl Fn(&Held) -> bool) {
        if state.file.away.iter().any(&which) {
            state.file.away.retain(|h| !which(h));
            self.save(&state.file);
            // Nobody has to listen for them any more.
            self.tell(state);
        }
    }

    fn sizes(&self, state: &State, at: (i32, i32)) -> Result<Vec<ListedSize>, ShapeNow> {
        let now = self.display.now().ok_or(ShapeNow::Failed)?;
        let mine = now.iter().find(|m| (m.x, m.y) == at).ok_or(ShapeNow::Failed)?;
        one_and_upright(&now, mine)?;
        let held = state.hold.as_ref().map(|h| &h.held).filter(|h| h.key == mine.key);
        // While a phone has given it another size: the one it goes back to.
        let was = held.and_then(|h| find(&h.before, &h.key)).unwrap_or(mine);
        let saved = self.display.saved().filter(|s| held.is_none_or(|h| !is_ours(s, h)));
        let saved = saved.as_ref().and_then(|s| find(s, &mine.key)).unwrap_or(was);
        let own = self.display.own_size(&mine.key);
        let listed = |m: Mode| {
            let is = (m.width, m.height);
            ListedSize {
                width: m.width as u32,
                height: m.height as u32,
                rate: m.rate,
                saved: is == (saved.width, saved.height),
                own: Some(is) == own,
            }
        };
        let mut all: Vec<ListedSize> = self.offered(state, was).into_iter().map(listed).collect();
        let keeps = |s: &ListedSize| s.saved || s.own || (s.width, s.height) == (mine.width as u32, mine.height as u32);
        while all.len() > MAX_SIZES {
            let Some(least) = all.iter().rposition(|s| !keeps(s)) else { break };
            all.remove(least);
        }
        Ok(all)
    }

    /// The sizes that Windows lists for a monitor and a phone may ask for, the biggest first,
    /// each with its highest rate that is not above the one in use. Those that Tether has added
    /// for the phones' shapes are none of them, nor is one that needs another signal: that could
    /// leave the monitor black, and the bar with the way back on it.
    fn offered(&self, state: &State, was: &Monitor) -> Vec<Mode> {
        let ours = |m: &Mode| {
            let size = Size { key: was.key.clone(), width: m.width, height: m.height };
            state.file.sizes.iter().any(|u| u.added && u.size == size)
        };
        let mut all = self.display.modes(&was.key);
        all.retain(|m| m.width >= LEAST.0 && m.height >= LEAST.1);
        all.retain(|m| was.fits((m.width, m.height)) && m.rate <= was.rate.div_ceil(1000) && !ours(m));
        all.sort_by_key(|m| std::cmp::Reverse((i64::from(m.width) * i64::from(m.height), m.width, m.rate)));
        all.dedup_by_key(|m| (m.width, m.height));
        all
    }

    /// The screens as they are to be for a size that Windows lists: it is asked whether it
    /// would take them.
    fn sized(&self, state: &State, before: &Layout, key: &str, size: (i32, i32)) -> Result<Layout, ShapeNow> {
        let mine = find(before, key).ok_or(ShapeNow::Failed)?;
        one_and_upright(before, mine)?;
        if size == (mine.width, mine.height) {
            return Ok(before.clone());
        }
        let offered = self.offered(state, mine).iter().any(|m| (m.width, m.height) == size);
        with_size(before, key, size).filter(|to| offered && self.display.takes(to)).ok_or(ShapeNow::Failed)
    }

    fn want(
        self: &Arc<Self>,
        state: &mut State,
        at: (i32, i32),
        wish: Wish,
        over: Option<bool>,
    ) -> Result<Option<u64>, ShapeNow> {
        let failed = |why: &str| {
            log::warn!("shape: the monitor keeps its own: {why}");
            ShapeNow::Failed
        };
        let now = self.display.now().ok_or_else(|| failed("Windows does not tell the screens"))?;
        let key =
            now.iter().find(|m| (m.x, m.y) == at).map(|m| m.key.clone()).ok_or_else(|| failed("no such monitor"))?;
        let tapped = over == Some(true);
        if let Some(hold) = state.hold.as_mut().filter(|h| tapped && h.passing.is_some()) {
            // The preview's, which waits for what fills the screen. Only a game is still waited for.
            (hold.held.over, hold.leaving, hold.passing) = (true, false, None);
            self.back(state, false);
        }
        if let Some(hold) = state.hold.as_mut().filter(|h| !h.leaving) {
            let held = &hold.held;
            let same = held.key == key
                && match wish {
                    Wish::Phone(phone) => {
                        !held.listed && plan_for(&held.before, &key, &phone).as_ref() == Some(&held.ours)
                    }
                    Wish::Size(size) => held.is_of(size),
                };
            if same && is_ours(&now, &hold.held) {
                hold.watching += 1;
                hold.back_at = None;
                hold.held.over = over.is_some();
                return Ok(Some(hold.id));
            }
            // The latest viewing decides.
            hold.held.over |= tapped;
            self.back(state, false);
        }
        if state.hold.is_none() {
            if let Some(why) = self.filled_by().filter(|why| *why == ShapeNow::Owned || !tapped) {
                log::info!("shape: something is in full screen, so the monitor keeps its own");
                return Err(why);
            }
        }
        if let Some(mut left) = state.left.take() {
            if has_others(&*self.display, &left) {
                log::info!("shape: another program has the screens for a while, so the monitor keeps its own");
                state.left = Some(left);
                return Err(ShapeNow::Borrowed);
            }
            left.spent = Spent::default();
            self.rescue(state, left, None);
        }
        self.settle(state);
        if state.hold.is_some() || state.here.is_some() || state.left.is_some() {
            // It may be a game by now, or a game no more.
            let why = state.hold.as_ref().and_then(|h| h.passing).map(|why| self.filled_by().unwrap_or(why));
            let not_yet = failed("another one is not back yet");
            // An older phone that asks for its shape does not know the word.
            return Err(why.unwrap_or(if matches!(wish, Wish::Size(_)) { ShapeNow::Waiting } else { not_yet }));
        }
        if matches!(wish, Wish::Phone(_)) && self.never_takes(&key) {
            return Err(failed("the driver adds no sizes for it"));
        }
        let before = self.display.now().ok_or_else(|| failed("Windows does not tell the screens"))?;
        // What another program has set for a while is not to come back once that is over.
        let Some(stored) = self.display.saved().filter(|saved| alike(saved, &before)) else {
            log::info!("shape: the screens are not as Windows has saved them, so the monitor keeps its own");
            return Err(ShapeNow::Borrowed);
        };
        let ours = match wish {
            Wish::Phone(phone) => plan_for(&before, &key, &phone).ok_or_else(|| failed("it cannot"))?,
            Wish::Size(size) => self
                .sized(state, &before, &key, (size.width as i32, size.height as i32))
                .inspect_err(|why| log::warn!("shape: the monitor keeps its own size: {why:?}"))?,
        };
        if ours == before {
            return Err(ShapeNow::Matched);
        }
        let mut held = Held { key, before, stored, ours, looks: self.display.looks(), mark: mark(), ..Held::default() };
        held.over = over.is_some();
        let size = held.size().ok_or_else(|| failed("no such monitor"))?;
        held.listed = matches!(wish, Wish::Size(_));
        if held.listed {
            state.sized_at = Some((self.options.clock)());
        }

        let listed = held.listed || self.display.takes(&held.ours);
        let known = state.file.sizes.iter().find(|u| u.size == size);
        // One of Windows' own sizes needs no trial, and nothing of it is remembered.
        let kept = held.listed || (listed && known.is_some_and(|u| u.kept));
        held.trial = !kept;
        held.added = !held.listed && (!listed || known.is_some_and(|u| u.added));
        held.adding = !listed;
        let room = if listed { Vec::new() } else { state.file.room_for(&size) };
        state.last += 1;
        let id = state.last;
        let settled = Settled::default();
        let mut guard = self.start(Some(id), settled.clone()).map_err(|e| failed(&e.kind().to_string()))?;
        let note = self.path.clone();
        guard.tell(&Order::Hold { held: Box::new(held.clone()), add: !listed, room: room.clone(), note });
        if !listed {
            match guard.words.recv_timeout(self.options.answer) {
                Ok(Word::Adding) => {}
                // Nothing was touched, so there is nothing to put back.
                other => {
                    if let Ok(Word::No { never: true, .. }) = other {
                        self.is_never(&held.key);
                    }
                    let why = said(&other);
                    guard.end(other.is_err());
                    return Err(failed(&why));
                }
            }
            // Noted before it is done: what is not noted would never be removed, and never
            // be put back.
            state.file.used(&size, false, true);
            state.file.held = Some(held.clone());
            if !self.save(&state.file) {
                state.file.forget(&size);
                state.file.held = None;
                guard.end(false);
                return Err(failed("nothing can be saved"));
            }
            guard.tell(&Order::Go);
        }
        match guard.words.recv_timeout(self.options.answer) {
            Ok(Word::Ready { windows }) => held.windows = windows,
            other => return Err(failed(&self.undone(state, guard, held, other))),
        }
        for gone in &room {
            state.file.forget(gone);
        }
        state.file.held = Some(held.clone());
        if !self.save(&state.file) {
            guard.end(true);
            let size = held.size().filter(|_| held.adding);
            self.rescue(state, held, size);
            return Err(failed("nothing can be saved"));
        }
        guard.tell(&Order::Go);
        match guard.words.recv_timeout(self.options.answer) {
            Ok(Word::On) => held.on = true,
            other => return Err(failed(&self.undone(state, guard, held, other))),
        }
        if !held.listed {
            state.file.used(&size, kept, held.added);
        }
        state.file.held = Some(held.clone());
        self.save(&state.file);
        let trial = (!kept).then(|| (self.options.clock)() + self.options.trial);
        let (leaving, passing, forget) = (false, None, false);
        state.hold =
            Some(Hold { id, held, guard, settled, watching: 1, trial, back_at: None, leaving, passing, forget });
        self.time(state);
        log::info!("shape: the monitor has what the phone asked for, {}x{}", size.width, size.height);
        self.tell(state);
        Ok(Some(id))
    }

    /// The second process did not get there. It has put everything back, or it hangs and
    /// that is done here. Says why.
    fn undone(
        self: &Arc<Self>,
        state: &mut State,
        guard: Guard,
        held: Held,
        word: Result<Word, RecvTimeoutError>,
    ) -> String {
        let why = said(&word);
        let size = held.size().filter(|_| held.adding);
        if let Ok(Word::No { outcome, left, never, .. }) = word {
            if never {
                self.is_never(&held.key);
            }
            guard.end(false);
            self.over(state, outcome, size.map(|s| (s, left)), held);
        } else {
            guard.end(true);
            self.rescue(state, held, size);
        }
        why
    }

    /// The second process, with a thread that hears what it says and that it ended.
    fn start(self: &Arc<Self>, id: Option<u64>, settled: Settled) -> std::io::Result<Guard> {
        let mut command = (self.launch)()?;
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn()?;
        let (orders, out) = (child.stdin.take(), child.stdout.take());
        let (sender, words) = channel();
        let inner = Arc::downgrade(self);
        self.threads.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            for line in out.into_iter().flat_map(|out| BufReader::new(out).lines()) {
                let Ok(line) = line else { break };
                match serde_json::from_str(&line) {
                    Ok(Word::Settled { windows, looks }) => {
                        *settled.lock().unwrap_or_else(|p| p.into_inner()) = (windows, looks);
                        if let Some((id, inner)) = id.zip(Weak::upgrade(&inner)) {
                            inner.note_settled(id);
                        }
                    }
                    Ok(word) => {
                        let _ = sender.send(word);
                    }
                    // Not said by Tether: a library may print too.
                    Err(_) => {}
                }
            }
            drop(sender);
            if let Some(inner) = Weak::upgrade(&inner) {
                if let Some(id) = id {
                    inner.died(id);
                }
                inner.threads.fetch_sub(1, Ordering::SeqCst);
            }
        });
        Ok(Guard { child, orders, words })
    }

    /// Write down how everything came to rest, for the next start. By a thread of its own: this
    /// one is needed by whoever has the state meanwhile.
    fn note_settled(self: &Arc<Self>, id: u64) {
        let inner = self.clone();
        self.threads.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let mut state = inner.state();
            let hold = state.hold.as_ref().filter(|h| h.id == id && !h.leaving);
            if let Some(mut held) = hold.map(|h| h.held.clone()) {
                let settled = hold.map(|h| h.settled.lock().unwrap_or_else(|p| p.into_inner()).clone());
                (held.settled, held.settled_looks) = settled.unwrap_or_default();
                state.file.held = Some(held);
                inner.save(&state.file);
            }
            drop(state);
            inner.threads.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// The second process ended. If it has not put the monitor back, that is done here.
    fn died(self: &Arc<Self>, id: u64) {
        let mut state = self.state();
        if state.hold.as_ref().is_none_or(|h| h.id != id) {
            return;
        }
        let Some(hold) = state.hold.take() else { return };
        match hold.guard.words.try_iter().last() {
            Some(word @ Word::Back { .. }) => self.went_back(&mut state, hold, word),
            _ => {
                log::warn!("shape: the second process ended by itself");
                self.without_guard(&mut state, hold, true);
            }
        }
    }

    /// The second process says that it is done.
    fn went_back(self: &Arc<Self>, state: &mut State, hold: Hold, word: Word) {
        let Word::Back { outcome, left, held } = word else { return };
        let size = held.size().filter(|_| hold.forget);
        hold.guard.end(false);
        self.over(state, outcome, size.map(|s| (s, left)), *held);
    }

    /// The second process is `gone`, or does not answer. One that may still do something is
    /// ended first.
    fn without_guard(self: &Arc<Self>, state: &mut State, mut hold: Hold, gone: bool) {
        let gone = if gone {
            Some(hold.guard)
        } else {
            hold.guard.end(true);
            None
        };
        (hold.held.settled, hold.held.settled_looks) = hold.settled.lock().unwrap_or_else(|p| p.into_inner()).clone();
        hold.held.borrowed |= hold.passing.is_some();
        let size = hold.held.size().filter(|_| hold.forget);
        self.rescue(state, hold.held, size);
        if let Some(guard) = gone {
            guard.end(true);
        }
    }

    /// Without the second process: everything back, and then `size` out of the driver's
    /// list. What cannot be done at once is left to a thread.
    fn rescue(self: &Arc<Self>, state: &mut State, mut held: Held, size: Option<Size>) {
        let (retry, asked) = (self.options.retry, self.asked.swap(false, Ordering::SeqCst));
        self.enough.store(false, Ordering::SeqCst);
        let first = put_back(&*self.display, &mut held, asked, rest(retry));
        if first.is_over() && size.is_none() {
            return self.over(state, first, None, held);
        }
        log_put_back(first);
        state.file.held = Some(held.clone());
        self.save(&state.file);
        state.here = Some(first.is_over());
        self.tell(state);
        let inner = self.clone();
        self.threads.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let wait = |wait: Duration| {
                let nothing =
                    |_: &mut State| ![&inner.asked, &inner.enough].iter().any(|said| said.load(Ordering::SeqCst));
                drop(inner.changed.wait_timeout_while(inner.state(), wait, nothing));
                match (inner.enough.load(Ordering::SeqCst), inner.asked.swap(false, Ordering::SeqCst)) {
                    (true, _) => Said::Leave,
                    (_, true) => Said::Back,
                    _ => Said::Nothing,
                }
            };
            let mut outcome = first;
            if !outcome.is_over() {
                outcome = match wait(retry) {
                    Said::Leave => Outcome::Theirs,
                    said => {
                        if said == Said::Back {
                            held.spent = Spent::default();
                        }
                        insist(&*inner.display, &mut held, retry, asked || said == Said::Back, |_, rest, _| wait(rest))
                    }
                };
            }
            let mut state = inner.state();
            let enough = || inner.enough.load(Ordering::SeqCst);
            // Pressed during the last try.
            while !outcome.is_over() && !enough() && inner.asked.swap(false, Ordering::SeqCst) {
                drop(state);
                held.spent = Spent::default();
                outcome = insist(&*inner.display, &mut held, retry, true, |_, rest, _| wait(rest));
                state = inner.state();
            }
            let mut size = size.map(|size| (size, true));
            // Not while it may be in use.
            if let Some((size, left)) = size.as_mut().filter(|_| outcome.is_over() && !enough()) {
                // It would be asked of the driver for long: not while anyone waits for the state.
                drop(state);
                *left = !inner.remove(vec![size.clone()]).is_empty();
                state = inner.state();
            }
            state.here = None;
            inner.over(&mut state, outcome, size, held);
            drop(state);
            inner.threads.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// A monitor that was away is there again: it gets what it had, under the same rules as what
    /// is found at the next start. Not beside another one that is held, nor under a game.
    fn settle(self: &Arc<Self>, state: &mut State) {
        let long = LONG_AWAY.as_nanos() as u64;
        self.drop_notes(state, |h| mark().saturating_sub(h.mark) > long);
        let there = self.returned(state);
        if let Some(i) = there.iter().copied().find(|i| !has_others(&*self.display, &state.file.away[*i])) {
            let mut held = state.file.away.remove(i);
            held.spent = Spent::default();
            self.rescue(state, held, None);
        } else if !there.is_empty() {
            // Windows does not say when that ends.
            self.later(state);
        }
    }

    /// Which of the notes are of a monitor that is there again, unless something else comes first.
    fn returned(&self, state: &State) -> Vec<usize> {
        if state.file.away.is_empty() || state.hold.is_some() || state.here.is_some() || state.left.is_some() {
            return Vec::new();
        }
        let now = self.display.now().unwrap_or_default();
        let there = |(i, h): (usize, &Held)| find(&now, &h.key).map(|_| i);
        state.file.away.iter().enumerate().filter_map(there).collect()
    }

    /// The second process is still at it, and is to leave everything as it is.
    fn let_go(self: &Arc<Self>, state: &mut State) {
        let Some(mut hold) = state.hold.take() else { return };
        hold.guard.tell(&Order::Leave);
        let until = Instant::now() + self.options.answer;
        loop {
            match hold.guard.words.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(word @ Word::Back { .. }) => return self.went_back(state, hold, word),
                Ok(_) => {}
                Err(_) => {
                    let size = hold.held.size().filter(|_| hold.forget);
                    hold.guard.end(true);
                    return self.over(state, Outcome::Theirs, size.map(|s| (s, true)), hold.held);
                }
            }
        }
    }

    /// The monitor goes back. `asked`: a person wants that now. Otherwise another program
    /// that has it for a while keeps it that long.
    fn back(self: &Arc<Self>, state: &mut State, asked: bool) {
        self.back_within(state, asked, self.options.answer, false);
    }

    /// `closing`: a second process that takes longer than `most` goes on by itself.
    fn back_within(self: &Arc<Self>, state: &mut State, asked: bool, most: Duration, closing: bool) {
        let Some(hold) = &mut state.hold else {
            if asked && state.here.is_some() {
                self.asked.store(true, Ordering::SeqCst);
                self.changed.notify_all();
            } else if let Some(mut left) = state.left.take_if(|_| asked) {
                self.asked.store(true, Ordering::SeqCst);
                left.spent = Spent::default();
                let size = state.file.unkept(&left);
                self.rescue(state, left, size);
            }
            return;
        };
        if hold.leaving && !asked {
            return;
        }
        // Tether's own, and nobody has said that it looks right.
        hold.forget |= hold.trial.is_some() && hold.held.added;
        (hold.trial, hold.back_at) = (None, None);
        hold.guard.tell(&Order::Back { asked, forget: hold.forget, over: hold.held.over });
        match hold.guard.words.recv_timeout(most) {
            // It has heard, and sees to it when Tether is gone.
            Err(RecvTimeoutError::Timeout) if closing => hold.leaving = true,
            Ok(Word::Waiting { passing }) => {
                hold.leaving = true;
                hold.passing = passing.then(|| self.filled_by().unwrap_or(ShapeNow::Borrowed));
                log_put_back(if passing { Outcome::Passing } else { Outcome::Failed });
                self.tell(state);
            }
            word => {
                let Some(hold) = state.hold.take() else { return };
                match word {
                    Ok(word @ Word::Back { .. }) => self.went_back(state, hold, word),
                    _ => self.without_guard(state, hold, false),
                }
            }
        }
    }

    /// Nothing is held any more. `size`: one that was to go from the driver's list, and
    /// whether it is still there.
    fn over(self: &Arc<Self>, state: &mut State, outcome: Outcome, size: Option<(Size, bool)>, mut held: Held) {
        log_put_back(outcome);
        // Whoever has asked for it meanwhile has not asked for the next one.
        self.asked.store(false, Ordering::SeqCst);
        (held.old, held.over) = (true, false);
        if let Some((size, false)) = size {
            state.file.forget(&size);
        }
        // Windows keeps to something, and what it kept to before may still be so.
        let is = |held: &Held| left_over(&*self.display, held).map(|(what, _)| what);
        state.but.take_if(|(held, what)| is(held) != Some(*what));
        if let Some(what) = is(&held).filter(|_| outcome == Outcome::Back) {
            state.but = Some((held.clone(), what));
        }
        // Kept, on the disk too, for the person or the next start to try again.
        state.left = None;
        match outcome {
            Outcome::Away => state.file.wait_for(held),
            _ if !outcome.is_over() => state.left = Some(held),
            _ => {}
        }
        state.file.held.clone_from(&state.left);
        self.save(&state.file);
        self.tell(state);
        self.changed.notify_all();
        if state.left.is_some() {
            self.later(state);
        }
        // One that was away while another was held.
        if outcome != Outcome::Away {
            self.settle(state);
        }
    }

    /// Have [`Self::again`] see to what cannot be done now.
    fn later(self: &Arc<Self>, state: &mut State) {
        if !std::mem::replace(&mut state.waiting, true) {
            let (inner, at) = (self.clone(), (self.options.clock)() + self.options.again);
            // Not counted: it sleeps, and does next to nothing.
            std::thread::spawn(move || inner.again(at));
        }
    }

    /// A few times, and less and less often, one more try to put back what is left, or what a
    /// monitor that is there again is to get. A monitor or a driver may only have needed longer,
    /// and another program may have ended. After that it is only said, and tried when a person
    /// asks or Tether starts.
    fn again(self: &Arc<Self>, mut at: Instant) {
        let mut state = self.state();
        let mut wait = self.options.again;
        for _ in 0..LATER {
            // Windows is asked nothing until it is time.
            while state.left.is_some() || !state.file.away.is_empty() {
                let rest = at.saturating_duration_since((self.options.clock)());
                if rest.is_zero() {
                    break;
                }
                let rest = rest.min(self.options.step);
                state = self.changed.wait_timeout(state, rest).unwrap_or_else(|p| p.into_inner()).0;
            }
            if state.left.is_none() && self.returned(&state).is_empty() {
                break;
            }
            if let Some(mut held) = state.left.take() {
                held.spent = Spent::but_one();
                let outcome = put_back(&*self.display, &mut held, false, rest(self.options.retry));
                match state.file.unkept(&held).filter(|_| outcome.is_over()) {
                    Some(size) => self.rescue(&mut state, held, Some(size)),
                    None => self.over(&mut state, outcome, None, held),
                }
            } else {
                self.settle(&mut state);
            }
            wait *= 2;
            at = (self.options.clock)() + wait;
        }
        state.waiting = false;
    }

    /// Have the times of the hold looked after, by a thread that is there only as long as
    /// there is one to wait for.
    fn time(self: &Arc<Self>, state: &mut State) {
        self.changed.notify_all();
        let due = |h: &Hold| h.trial.is_some() || h.back_at.is_some();
        if state.timed || !state.hold.as_ref().is_some_and(due) {
            return;
        }
        state.timed = true;
        let inner = self.clone();
        self.threads.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let mut state = inner.state();
            while let Some(at) = state.hold.as_ref().and_then(|h| h.trial.into_iter().chain(h.back_at).min()) {
                let left = at.saturating_duration_since((inner.options.clock)());
                if left.is_zero() {
                    inner.back(&mut state, false);
                    break;
                }
                let wait = left.min(inner.options.step);
                state = inner.changed.wait_timeout(state, wait).unwrap_or_else(|p| p.into_inner()).0;
            }
            state.timed = false;
            inner.threads.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Those of the sizes that could not be taken off the driver's list.
    fn remove(self: &Arc<Self>, sizes: Vec<Size>) -> Vec<Size> {
        let as_before = standing(&*self.display);
        let Ok(mut guard) = self.start(None, Arc::default()) else { return sizes };
        guard.tell(&Order::Forget { sizes: sizes.clone() });
        let word = guard.words.recv_timeout(self.options.answer);
        guard.end(word.is_err());
        if let Ok(Word::Forgotten { left }) = word {
            return left;
        }
        // It hangs in the driver, which may have changed the screens before.
        if let Some(held) = as_before {
            as_they_stood(&*self.display, held, rest(self.options.retry));
        }
        sizes
    }
}

/// Tether is being uninstalled: everything back, and what it added to the driver's list out
/// of it. Without a note there is nothing to do, and nothing is asked of the driver. `late`:
/// nothing new may be begun, since this process is ended soon.
pub fn leave(display: &dyn Display, sizes: &dyn Sizes, path: &Path, late: &dyn Fn() -> bool) {
    const REST: Duration = Duration::from_millis(250);
    let Some(mut file) = read_note(path) else { return };
    if let Some(held) = &mut file.held {
        (held.old, held.spent) = (true, Spent::default());
        // What was set since stays, also when nobody can tell who did.
        let mut again = || chosen_since(display, held).is_some() || put_back(display, held, true, REST).is_over();
        if again() || (!late() && again()) {
            file.held = None;
        }
        let _ = write_whole(path, &file);
    }
    // Nobody will be there to wait any longer. What is not there now keeps what Windows gives it.
    if !file.away.is_empty() && !late() {
        for mut held in std::mem::take(&mut file.away) {
            held.old = true;
            put_back(display, &mut held, false, REST);
        }
        let _ = write_whole(path, &file);
    }
    let added: Vec<Size> = file.sizes.iter().filter(|u| u.added).map(|u| u.size.clone()).collect();
    // One by one, and each with a look at the screens after it. Not while one may be in use.
    for size in added {
        if file.held.is_some() || late() {
            break;
        }
        if take_away(display, sizes, vec![size.clone()], REST).is_empty() {
            file.forget(&size);
            let _ = write_whole(path, &file);
        }
    }
}

fn said(word: &Result<Word, RecvTimeoutError>) -> String {
    match word {
        Ok(Word::No { why, .. }) => why.clone(),
        _ => "the second process gave no answer".into(),
    }
}
