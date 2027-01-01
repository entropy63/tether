//! The switch "Show the processor's temperature on the phone", and when the reader runs.
//!
//! Like the one for administrator windows ([`crate::admin::AdminSwitch`]) it is off until the
//! person turns it on at the PC, which does not count while a phone has just used this PC, and
//! nothing but the page on the PC reaches it.
//!
//! On, one thread sleeps until somebody looks at the stats. Where Windows starts the reader
//! without asking anybody, it is started then, and ended when nobody has looked for a while.
//! Where Windows asks, it is started when the switch is pressed, and stays: Windows never asks
//! out of the blue. The stats themselves take the last value, or none, and never wait.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::{DriverIs, Link, Place, StartNo, Started, Starter, NONE, READ};
use crate::admin::Around;

#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// Between two readings.
    pub every: Duration,
    /// Nobody has looked for so long: the reader ends.
    pub idle: Duration,
    /// An older value is none.
    pub fresh: Duration,
    /// Before a reader that ended by itself, or a driver that was not there, is tried again.
    pub again: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            every: Duration::from_secs(2),
            idle: Duration::from_secs(30),
            fresh: Duration::from_secs(5),
            again: Duration::from_secs(30),
        }
    }
}

/// After so many answers without a temperature, the page says so.
const EMPTY_AFTER: u32 = 3;

/// What the page says about it.
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HeatSays {
    #[default]
    Off,
    /// Windows may be asking the person.
    Starting,
    On,
    /// On, and the driver gives no temperature.
    Empty,
    /// It was on before Tether was started, and Windows would ask to have it on again.
    Restarted,
    /// The person said no to Windows' question.
    Refused,
    Failed,
    /// The reader ended without being told to, and Windows would ask to have it back.
    Ended,
    /// Not on this processor.
    Processor,
    /// The driver is not installed, or not all of it.
    Missing,
    /// The driver is installed and does not run.
    Stopped,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeatView {
    pub says: HeatSays,
    /// Where the switch stands. Without the driver it may still be on.
    pub on: bool,
}

#[derive(Default)]
struct State {
    says: HeatSays,
    /// Goes up with every press, so that what an older one brings is not taken.
    turn: u64,
    /// When somebody last looked at the stats.
    looked: Option<Instant>,
    value: Option<(u8, Instant)>,
}

impl State {
    fn on(&self) -> bool {
        matches!(self.says, HeatSays::On | HeatSays::Empty)
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Somebody looked, or the switch was pressed.
    wake: Condvar,
    times: Times,
}

impl Shared {
    /// Never held for longer than it takes to read or set a value.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Where the stats look. All clones are the same one. Without a switch there is never a value.
#[derive(Clone, Default)]
pub struct CpuHeat(Arc<Shared>);

impl CpuHeat {
    pub fn with(times: Times) -> Self {
        Self(Arc::new(Shared { times, ..Shared::default() }))
    }

    /// The last value, if it is not old, in whole degrees. Never waits. That somebody looks is
    /// what has the next one read.
    pub fn look(&self) -> Option<i16> {
        let mut state = self.0.state();
        if !state.on() {
            return None;
        }
        state.looked = Some(Instant::now());
        self.0.wake.notify_one();
        state.value.filter(|(_, at)| at.elapsed() <= self.0.times.fresh).map(|(degrees, _)| degrees.into())
    }
}

struct Inner {
    heat: CpuHeat,
    starter: Box<dyn Starter>,
    place: Arc<dyn Place>,
    around: Box<dyn Around>,
    /// Held while the choice is saved: the last one stays.
    saving: Mutex<()>,
}

#[derive(Clone)]
pub struct HeatSwitch(Arc<Inner>);

impl HeatSwitch {
    /// `heat` is the one of the machine whose stats are read.
    pub fn new(heat: CpuHeat, starter: impl Starter, place: Arc<dyn Place>, around: impl Around) -> Self {
        let (starter, around) = (Box::new(starter), Box::new(around));
        Self(Arc::new(Inner { heat, starter, place, around, saving: Mutex::default() }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.heat.0.state()
    }

    pub fn view(&self) -> HeatView {
        let (says, on) = {
            let state = self.state();
            (state.says, state.on() || state.says == HeatSays::Starting)
        };
        let says = if !self.0.place.processor() {
            HeatSays::Processor
        } else {
            match self.0.place.driver() {
                DriverIs::Ready => says,
                DriverIs::Stopped => HeatSays::Stopped,
                DriverIs::Partial | DriverIs::Missing => HeatSays::Missing,
            }
        };
        HeatView { says, on }
    }

    /// Tether has just been started, and this is what the person had chosen. Starts no reader
    /// and asks nobody.
    pub fn at_start(&self, chosen: bool) {
        if !chosen || !self.0.place.processor() {
            return;
        }
        if self.0.starter.silent() {
            let turn = self.next(HeatSays::On);
            self.watch(turn, None);
        } else {
            self.next(HeatSays::Restarted);
        }
        self.0.around.changed();
    }

    /// The person turned it on at the PC. `wait` is for how long that does not count yet.
    /// Waits for Windows' question. `false`: it is on, but only until Tether ends, as the
    /// choice could not be saved.
    pub fn turn_on(&self, wait: Duration) -> bool {
        if !wait.is_zero() || !self.0.place.processor() || self.0.place.driver() != DriverIs::Ready {
            return true;
        }
        let turn = {
            let mut state = self.state();
            if state.on() || state.says == HeatSays::Starting {
                return true;
            }
            state.says = HeatSays::Starting;
            state.turn += 1;
            state.turn
        };
        self.0.around.changed();
        // Also where it could wait for the first look: what does not work is known here.
        let kept = match self.0.starter.start() {
            Ok(Started { link, .. }) => {
                // Turned off meanwhile: then the link is dropped, and the reader ends.
                !self.becomes(turn, HeatSays::On) || {
                    log::info!("heat: the reader runs");
                    self.watch(turn, Some(link));
                    self.keep(turn, true)
                }
            }
            Err(no) => {
                log::info!("heat: the reader was not started: {no:?}");
                let refused = no == StartNo::Refused;
                if self.becomes(turn, if refused { HeatSays::Refused } else { HeatSays::Failed }) && refused {
                    self.keep(turn, false);
                }
                true
            }
        };
        self.0.around.changed();
        kept
    }

    /// `false`: it is off, but may come back with the next start, as that could not be saved.
    pub fn turn_off(&self) -> bool {
        let turn = self.next(HeatSays::Off);
        let kept = self.keep(turn, false);
        self.0.around.changed();
        kept
    }

    /// Tether ends, and the reader with it. The choice stays.
    pub fn stop(&self) {
        self.next(HeatSays::Off);
    }

    fn next(&self, says: HeatSays) -> u64 {
        let turn = {
            let mut state = self.state();
            *state = State { says, turn: state.turn + 1, ..State::default() };
            state.turn
        };
        // Whoever keeps a reader for an older turn lets go of it.
        self.0.heat.0.wake.notify_all();
        turn
    }

    /// Unless something else was chosen meanwhile. `false`: it was.
    fn becomes(&self, turn: u64, says: HeatSays) -> bool {
        let mut state = self.state();
        if state.turn != turn {
            return false;
        }
        *state = State { says, turn, looked: state.looked, value: None };
        true
    }

    fn keep(&self, turn: u64, on: bool) -> bool {
        let _one = self.0.saving.lock().unwrap_or_else(|p| p.into_inner());
        let last = self.state().turn == turn;
        !last || self.0.around.keep(on)
    }

    /// One thread while the switch is on. It sleeps until somebody looks.
    fn watch(&self, turn: u64, link: Option<Box<dyn Link>>) {
        let switch = self.clone();
        let work = move || {
            if let Some(end) = switch.serve(turn, link) {
                log::warn!("heat: no more readings: {end:?}");
                if switch.becomes(turn, end) {
                    switch.0.around.changed();
                }
            }
        };
        if std::thread::Builder::new().name("heat".into()).stack_size(256 * 1024).spawn(work).is_err() {
            self.becomes(turn, HeatSays::Failed);
        }
    }

    /// Until the switch is pressed (`None`), or it cannot go on.
    fn serve(&self, turn: u64, mut link: Option<Box<dyn Link>>) -> Option<HeatSays> {
        let (shared, inner) = (&*self.0.heat.0, &*self.0);
        let times = shared.times;
        let ends_idle = inner.starter.silent();
        let mut quiet_since = Instant::now();
        let mut read: Option<Instant> = None;
        let mut not_before = quiet_since;
        let mut answered = false;
        let mut empty = 0;
        loop {
            // Somebody has looked since the last reading, and that one is long enough ago.
            let mut state = shared.state();
            loop {
                if state.turn != turn {
                    return None;
                }
                let now = Instant::now();
                quiet_since = quiet_since.max(state.looked.unwrap_or(quiet_since));
                let wanted = state.looked.is_some_and(|l| read.is_none_or(|r| l > r));
                let until = if wanted {
                    let at = read.map_or(not_before, |r| not_before.max(r + times.every));
                    if now >= at {
                        break;
                    }
                    Some(at)
                } else {
                    (ends_idle && link.is_some()).then_some(quiet_since + times.idle)
                };
                let left = until.map(|at| at.saturating_duration_since(now));
                state = match left {
                    Some(Duration::ZERO) => {
                        drop(state);
                        log::info!("heat: nobody looks, the reader ends");
                        link = None;
                        let mut state = shared.state();
                        if state.turn == turn {
                            state.value = None;
                        }
                        state
                    }
                    Some(left) => shared.wake.wait_timeout(state, left).unwrap_or_else(|p| p.into_inner()).0,
                    None => shared.wake.wait(state).unwrap_or_else(|p| p.into_inner()),
                };
            }
            drop(state);

            let now = Instant::now();
            read = Some(now);
            if link.is_none() {
                if inner.place.driver() != DriverIs::Ready {
                    not_before = now + times.again;
                    continue;
                }
                // Windows was set to ask since.
                if !inner.starter.silent() {
                    return Some(HeatSays::Restarted);
                }
                match inner.starter.start() {
                    Ok(started) => link = Some(started.link),
                    Err(_) => return Some(HeatSays::Failed),
                }
                answered = false;
            }
            let answer = link.as_mut().and_then(|l| l.ask(READ));
            let value = answer.filter(|a| *a != NONE);
            empty = if answer == Some(NONE) { empty + 1 } else { 0 };
            let says = if empty >= EMPTY_AFTER { HeatSays::Empty } else { HeatSays::On };
            let changed = {
                let mut state = shared.state();
                if state.turn != turn {
                    return None;
                }
                state.value = value.map(|v| (v, Instant::now()));
                // One without an answer does not say that it is well again.
                let changed = (value.is_some() || says == HeatSays::Empty) && state.says != says;
                if changed {
                    state.says = says;
                }
                changed
            };
            if changed {
                inner.around.changed();
            }
            if answer.is_some() {
                answered = true;
                continue;
            }
            link = None;
            if !answered {
                return Some(HeatSays::Failed);
            }
            if !ends_idle {
                return Some(HeatSays::Ended);
            }
            log::warn!("heat: the reader ended by itself");
            not_before = Instant::now() + times.again;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::Own;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering::SeqCst};

    const NOW: Duration = Duration::ZERO;
    const MS: Duration = Duration::from_millis(1);

    /// A pretend Windows, reader, driver and app in one.
    struct World {
        silent: AtomicBool,
        no: Mutex<Option<StartNo>>,
        asks: AtomicBool,
        starts: AtomicUsize,
        /// Readers that run now, and how often one was asked.
        links: AtomicUsize,
        reads: AtomicUsize,
        /// What the reader says; 255: it is gone.
        says: AtomicU8,
        /// For how many milliseconds it thinks.
        slow: AtomicU64,
        zen: AtomicBool,
        driver: Mutex<DriverIs>,
        kept: Mutex<Vec<bool>>,
        disk_full: AtomicBool,
        changes: AtomicUsize,
        heat: CpuHeat,
    }

    #[derive(Clone)]
    struct Of(Arc<World>);
    struct Reader(Arc<World>);

    impl Link for Reader {
        fn ask(&mut self, message: &[u8]) -> Option<u8> {
            assert_eq!(message, b"read", "nothing else is ever said");
            self.0.reads.fetch_add(1, SeqCst);
            std::thread::sleep(Duration::from_millis(self.0.slow.load(SeqCst)));
            Some(self.0.says.load(SeqCst)).filter(|s| *s != 255)
        }
    }
    impl Drop for Reader {
        fn drop(&mut self) {
            self.0.links.fetch_sub(1, SeqCst);
        }
    }
    impl Starter for Of {
        fn own(&self) -> Own {
            Own::Normal
        }
        fn silent(&self) -> bool {
            self.0.silent.load(SeqCst)
        }
        fn start(&self) -> Result<Started, StartNo> {
            self.0.starts.fetch_add(1, SeqCst);
            while self.0.asks.load(SeqCst) {
                std::thread::sleep(MS);
            }
            if let Some(no) = *self.0.no.lock().unwrap() {
                return Err(no);
            }
            self.0.links.fetch_add(1, SeqCst);
            Ok(Started { link: Box::new(Reader(self.0.clone())), ended: Box::new(|| {}) })
        }
    }
    impl Place for Of {
        fn processor(&self) -> bool {
            self.0.zen.load(SeqCst)
        }
        fn driver(&self) -> DriverIs {
            *self.0.driver.lock().unwrap()
        }
    }
    impl Around for Of {
        fn keep(&self, on: bool) -> bool {
            let full = self.0.disk_full.load(SeqCst);
            if !full {
                self.0.kept.lock().unwrap().push(on);
            }
            !full
        }
        fn changed(&self) {
            self.0.changes.fetch_add(1, SeqCst);
        }
    }

    const TIMES: Times = Times {
        every: Duration::from_millis(40),
        idle: Duration::from_millis(150),
        fresh: Duration::from_millis(120),
        again: Duration::from_millis(200),
    };

    fn world_with(times: Times) -> (Arc<World>, HeatSwitch) {
        let world = Arc::new(World {
            silent: AtomicBool::new(true),
            no: Mutex::new(None),
            asks: AtomicBool::new(false),
            starts: AtomicUsize::new(0),
            links: AtomicUsize::new(0),
            reads: AtomicUsize::new(0),
            says: AtomicU8::new(70),
            slow: AtomicU64::new(0),
            zen: AtomicBool::new(true),
            driver: Mutex::new(DriverIs::Ready),
            kept: Mutex::default(),
            disk_full: AtomicBool::new(false),
            changes: AtomicUsize::new(0),
            heat: CpuHeat::with(times),
        });
        let of = || Of(world.clone());
        let switch = HeatSwitch::new(world.heat.clone(), of(), Arc::new(of()), of());
        (world, switch)
    }

    fn world() -> (Arc<World>, HeatSwitch) {
        world_with(TIMES)
    }

    fn until(what: impl Fn() -> bool) {
        let start = Instant::now();
        while !what() {
            assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
            std::thread::sleep(MS);
        }
    }

    impl World {
        fn starts(&self) -> usize {
            self.starts.load(SeqCst)
        }
        fn links(&self) -> usize {
            self.links.load(SeqCst)
        }
        fn kept(&self) -> Vec<bool> {
            self.kept.lock().unwrap().clone()
        }
        /// Look again and again, as a phone does, until it is this.
        fn sees(&self, value: Option<i16>) {
            until(|| self.heat.look() == value);
        }
    }

    fn view(says: HeatSays, on: bool) -> HeatView {
        HeatView { says, on }
    }

    #[test]
    fn off_nobody_is_started_however_much_somebody_looks() {
        let (world, switch) = world();
        switch.at_start(false);
        for _ in 0..50 {
            assert_eq!(world.heat.look(), None);
        }
        std::thread::sleep(50 * MS);
        assert_eq!((switch.view(), world.starts()), (view(HeatSays::Off, false), 0));
        assert_eq!(CpuHeat::default().look(), None, "nor without a switch");
    }

    #[test]
    fn on_it_is_shown_and_off_it_is_gone_at_once() {
        let (world, switch) = world();
        assert!(switch.turn_on(NOW));
        assert_eq!((switch.view(), world.starts()), (view(HeatSays::On, true), 1));
        assert_eq!(world.heat.look(), None, "the first look has it read, and does not wait");
        world.sees(Some(70));
        assert!(switch.turn_on(NOW), "once is enough");
        assert_eq!(world.starts(), 1);
        assert!(switch.turn_off());
        assert_eq!((switch.view(), world.heat.look()), (view(HeatSays::Off, false), None));
        until(|| world.links() == 0);
        assert_eq!(world.kept(), [true, false]);
    }

    #[test]
    fn it_reads_no_more_often_than_it_may_and_not_at_all_when_nobody_looks() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        let start = Instant::now();
        while start.elapsed() < 400 * MS {
            world.heat.look();
            std::thread::sleep(MS);
        }
        let reads = world.reads.load(SeqCst);
        let most = start.elapsed().as_millis() / TIMES.every.as_millis() + 1;
        assert!((3..=most as usize).contains(&reads), "{reads} of {most}");
        std::thread::sleep(60 * MS);
        let after = world.reads.load(SeqCst);
        std::thread::sleep(60 * MS);
        assert_eq!(world.reads.load(SeqCst), after);
    }

    #[test]
    fn where_windows_asks_nobody_the_reader_runs_only_while_somebody_looks() {
        let (world, switch) = world();
        switch.at_start(true);
        std::thread::sleep(30 * MS);
        assert_eq!((switch.view(), world.starts()), (view(HeatSays::On, true), 0), "nobody has looked yet");
        world.sees(Some(70));
        assert_eq!((world.starts(), world.links()), (1, 1));
        until(|| world.links() == 0);
        assert_eq!(switch.view(), view(HeatSays::On, true));
        assert_eq!(world.heat.look(), None, "an old value is none");
        world.sees(Some(70));
        assert_eq!(world.starts(), 2);
        // Turned on by hand, it ends as well if nobody ever looks.
        switch.turn_off();
        until(|| world.links() == 0);
        switch.turn_on(NOW);
        assert_eq!(world.links(), 1);
        until(|| world.links() == 0);
        assert_eq!(switch.view(), view(HeatSays::On, true));
    }

    #[test]
    fn where_windows_asks_the_reader_starts_at_the_press_and_stays() {
        let (world, switch) = world();
        world.silent.store(false, SeqCst);
        switch.at_start(true);
        assert_eq!((switch.view(), world.starts()), (view(HeatSays::Restarted, false), 0));
        assert!(world.heat.look().is_none() && world.kept().is_empty(), "the choice stays");
        switch.turn_on(NOW);
        std::thread::sleep(TIMES.idle * 2);
        assert_eq!((world.starts(), world.links()), (1, 1));
        world.sees(Some(70));
        // It ends by itself: Windows is not asked again out of the blue.
        world.says.store(255, SeqCst);
        world.sees(None);
        until(|| switch.view() == view(HeatSays::Ended, false));
        assert_eq!((world.starts(), world.links(), world.kept()), (1, 0, vec![true]));
        world.says.store(60, SeqCst);
        switch.turn_on(NOW);
        world.sees(Some(60));
    }

    #[test]
    fn windows_set_to_ask_since_is_not_made_to_ask() {
        let (world, switch) = world();
        switch.at_start(true);
        world.silent.store(false, SeqCst);
        world.heat.look();
        until(|| switch.view() == view(HeatSays::Restarted, false));
        assert_eq!(world.starts(), 0);
    }

    #[test]
    fn a_reader_that_dies_is_none_at_once_and_comes_back_after_a_while() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        world.sees(Some(70));
        world.says.store(255, SeqCst);
        until(|| world.links() == 0);
        assert_eq!(world.heat.look(), None);
        let died = Instant::now();
        world.says.store(61, SeqCst);
        world.sees(Some(61));
        assert!(died.elapsed() >= TIMES.again - 20 * MS, "{:?}", died.elapsed());
        assert_eq!((world.starts(), switch.view()), (2, view(HeatSays::On, true)));
    }

    #[test]
    fn one_that_never_answers_is_not_started_again_and_again() {
        let (world, switch) = world();
        world.says.store(255, SeqCst);
        switch.at_start(true);
        world.heat.look();
        until(|| switch.view() == view(HeatSays::Failed, false));
        for _ in 0..50 {
            assert_eq!(world.heat.look(), None);
            std::thread::sleep(MS);
        }
        assert_eq!((world.starts(), world.links()), (1, 0));
        // Nor one that cannot be started at all.
        let (world, switch) = self::world();
        *world.no.lock().unwrap() = Some(StartNo::Failed);
        switch.at_start(true);
        world.heat.look();
        until(|| switch.view() == view(HeatSays::Failed, false));
        assert_eq!(world.starts(), 1);
        assert!(world.kept().is_empty(), "the person did not turn it off");
    }

    #[test]
    fn nobody_waits_for_a_slow_reader() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        world.sees(Some(70));
        world.slow.store(600, SeqCst);
        let reads = world.reads.load(SeqCst);
        until(|| {
            world.heat.look();
            world.reads.load(SeqCst) > reads
        });
        let start = Instant::now();
        while world.heat.look().is_some() {
            std::thread::sleep(MS);
        }
        assert!(start.elapsed() < 400 * MS, "an old value is not shown for long");
        let start = Instant::now();
        for _ in 0..1000 {
            world.heat.look();
        }
        assert!(start.elapsed() < 100 * MS, "{:?}", start.elapsed());
        let start = Instant::now();
        switch.turn_off();
        assert!(start.elapsed() < 100 * MS);
        until(|| world.links() == 0);
        assert_eq!(world.heat.look(), None, "what it says later is not taken");
    }

    #[test]
    fn a_driver_that_gives_nothing_is_said_and_forgotten_when_it_does() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        world.says.store(NONE, SeqCst);
        until(|| world.heat.look().is_some() || switch.view() == view(HeatSays::Empty, true));
        assert_eq!((world.heat.look(), world.links()), (None, 1));
        world.says.store(55, SeqCst);
        world.sees(Some(55));
        assert_eq!(switch.view(), view(HeatSays::On, true));
    }

    #[test]
    fn it_cannot_be_turned_on_while_a_phone_has_just_used_the_pc_but_off_always_works() {
        let (world, switch) = world();
        assert!(switch.turn_on(MS));
        assert_eq!((switch.view(), world.starts()), (view(HeatSays::Off, false), 0));
        assert!(world.kept().is_empty());
        switch.turn_on(NOW);
        switch.turn_off();
        assert_eq!(switch.view(), view(HeatSays::Off, false));
    }

    #[test]
    fn a_no_to_windows_question_leaves_it_off_and_forgets_the_choice() {
        let (world, switch) = world();
        *world.no.lock().unwrap() = Some(StartNo::Refused);
        switch.turn_on(NOW);
        assert_eq!((switch.view(), world.kept()), (view(HeatSays::Refused, false), vec![false]));
        *world.no.lock().unwrap() = Some(StartNo::Failed);
        switch.turn_on(NOW);
        assert_eq!((switch.view(), world.kept()), (view(HeatSays::Failed, false), vec![false]));
        *world.no.lock().unwrap() = None;
        switch.turn_on(NOW);
        assert_eq!(switch.view(), view(HeatSays::On, true));
    }

    #[test]
    fn turned_off_while_windows_asks_it_stays_off_whatever_the_answer() {
        for no in [None, Some(StartNo::Refused), Some(StartNo::Failed)] {
            let (world, switch) = world();
            world.asks.store(true, SeqCst);
            *world.no.lock().unwrap() = no;
            let other = switch.clone();
            let on = std::thread::spawn(move || other.turn_on(NOW));
            until(|| world.starts() == 1);
            assert_eq!((switch.view(), world.heat.look()), (view(HeatSays::Starting, true), None));
            switch.turn_on(NOW);
            assert_eq!(world.starts(), 1, "there is no second question");
            switch.turn_off();
            world.asks.store(false, SeqCst);
            on.join().unwrap();
            assert_eq!((switch.view(), world.links()), (view(HeatSays::Off, false), 0), "{no:?}");
            assert_eq!(world.kept(), [false]);
        }
    }

    #[test]
    fn without_the_driver_or_the_processor_nothing_is_started() {
        for (driver, says) in [
            (DriverIs::Missing, HeatSays::Missing),
            (DriverIs::Partial, HeatSays::Missing),
            (DriverIs::Stopped, HeatSays::Stopped),
        ] {
            let (world, switch) = world();
            *world.driver.lock().unwrap() = driver;
            switch.turn_on(NOW);
            assert_eq!((switch.view(), world.starts()), (view(says, false), 0));
            // Chosen earlier, it stays chosen, can be turned off, and works once the driver is back.
            switch.at_start(true);
            world.heat.look();
            std::thread::sleep(30 * MS);
            assert_eq!((switch.view(), world.starts()), (view(says, true), 0));
            *world.driver.lock().unwrap() = DriverIs::Ready;
            world.sees(Some(70));
            *world.driver.lock().unwrap() = driver;
            switch.turn_off();
            assert_eq!(switch.view(), view(says, false));
        }
        let (world, switch) = world();
        world.zen.store(false, SeqCst);
        switch.at_start(true);
        switch.turn_on(NOW);
        world.heat.look();
        assert_eq!((switch.view(), world.starts()), (view(HeatSays::Processor, false), 0));
        assert!(world.kept().is_empty());
    }

    #[test]
    fn a_choice_that_cannot_be_saved_is_said() {
        let (world, switch) = world();
        world.disk_full.store(true, SeqCst);
        assert!(!switch.turn_on(NOW));
        assert_eq!(switch.view(), view(HeatSays::On, true));
        assert!(!switch.turn_off());
        assert_eq!(switch.view(), view(HeatSays::Off, false));
    }

    #[test]
    fn with_tether_the_reader_ends_and_the_choice_stays() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        switch.stop();
        until(|| world.links() == 0);
        assert_eq!(world.kept(), [true]);
    }

    #[test]
    fn the_page_is_told_in_these_words() {
        use HeatSays::*;
        let all = [Off, Starting, On, Empty, Restarted, Refused, Failed, Ended, Processor, Missing, Stopped];
        assert_eq!(
            serde_json::to_string(&all).unwrap(),
            r#"["off","starting","on","empty","restarted","refused","failed","ended","processor","missing","stopped"]"#
        );
        assert_eq!(serde_json::to_string(&view(On, true)).unwrap(), r#"{"says":"on","on":true}"#);
    }

    #[test]
    fn the_times_are_those_that_were_promised() {
        let times = Times::default();
        assert_eq!((times.every.as_secs(), times.idle.as_secs(), times.fresh.as_secs()), (2, 30, 5));
    }
}
