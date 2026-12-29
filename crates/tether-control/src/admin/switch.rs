//! The switch "Let the phone control administrator windows".
//!
//! Off until the person turns it on at the PC, and turning it on does not count while a
//! phone has just used this PC: Windows cannot tell a phone's click from a real one. Off
//! works always and at once. Nothing but the page on the PC reaches it: not a phone, not
//! Claude, and no flag of the program.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;

use super::{AdminInput, Link};

/// What the page says about it.
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdminSays {
    #[default]
    Off,
    /// Windows may be asking the person.
    Starting,
    On,
    /// It was on before Tether was started, and Windows would ask to have it on again.
    Restarted,
    /// The person said no to Windows' question.
    Refused,
    Failed,
    /// The helper ended without being told to.
    Ended,
    /// Tether itself runs as administrator: then phones have no mouse and keyboard at all.
    Admin,
}

/// The rights Tether itself has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Normal,
    /// Somebody chose "Run as administrator" for it.
    Admin,
    /// Windows has no such distinction here: phones reach every window without a helper.
    Enough,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartNo {
    /// The person said no to Windows' question.
    Refused,
    Failed,
}

pub struct Started {
    pub link: Box<dyn Link>,
    /// Returns once the helper has ended.
    pub ended: Box<dyn FnOnce() + Send>,
}

/// How a helper is started.
pub trait Starter: Send + Sync + 'static {
    fn own(&self) -> Own;
    /// Windows would start it without asking anybody.
    fn silent(&self) -> bool;
    /// Start one, and wait until it is ready. Waits for the person if Windows asks.
    fn start(&self) -> Result<Started, StartNo>;
}

/// What the app does for it.
pub trait Around: Send + Sync + 'static {
    /// Let go of all that phones hold, do this, and take their input again. Only for a helper
    /// that has to do with input.
    fn swap(&self, change: &mut dyn FnMut()) {
        change();
    }
    /// Remember whether it is to be on. `false`: that could not be saved.
    fn keep(&self, on: bool) -> bool;
    /// It is not as it was.
    fn changed(&self);
}

#[derive(Default)]
struct State {
    says: AdminSays,
    /// Goes up with every change, so that what an older start brings is not taken.
    turn: u64,
}

struct Inner {
    input: AdminInput,
    starter: Box<dyn Starter>,
    around: Box<dyn Around>,
    state: Mutex<State>,
    /// Held while the choice is saved: the last one stays.
    saving: Mutex<()>,
}

#[derive(Clone)]
pub struct AdminSwitch(Arc<Inner>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl AdminSwitch {
    /// `input` is the one of the machine that the phones' input goes to.
    pub fn new(input: AdminInput, starter: impl Starter, around: impl Around) -> Self {
        let (starter, around) = (Box::new(starter), Box::new(around));
        Self(Arc::new(Inner { input, starter, around, state: Mutex::default(), saving: Mutex::default() }))
    }

    /// `None`: there is nothing to turn on here.
    pub fn says(&self) -> Option<AdminSays> {
        match self.0.starter.own() {
            Own::Enough => None,
            Own::Admin => Some(AdminSays::Admin),
            Own::Normal => {
                let says = lock(&self.0.state).says;
                // It stopped answering, and its end is not noticed yet.
                let lost = says == AdminSays::On && !self.0.input.on();
                Some(if lost { AdminSays::Ended } else { says })
            }
        }
    }

    /// Tether has just been started, and this is what the person had chosen. May take a
    /// moment, but never asks anybody.
    pub fn at_start(&self, chosen: bool) {
        if !chosen || self.0.starter.own() != Own::Normal {
            return;
        }
        if self.0.starter.silent() {
            self.begin();
        } else {
            lock(&self.0.state).says = AdminSays::Restarted;
            self.0.around.changed();
        }
    }

    /// The person turned it on at the PC. `wait` is for how long that does not count yet.
    /// Waits for Windows' question. `false`: it is on, but only until Tether ends, as the
    /// choice could not be saved.
    pub fn turn_on(&self, wait: Duration) -> bool {
        if !wait.is_zero() || self.0.starter.own() != Own::Normal {
            return true;
        }
        self.begin().is_none_or(|turn| self.keep(turn, true))
    }

    /// `false`: it is off, but may come back with the next start, as that could not be saved.
    pub fn turn_off(&self) -> bool {
        let turn = self.next(AdminSays::Off);
        // What is held is let go by the one who pressed it, and only then is that one gone.
        self.0.around.swap(&mut || self.0.input.set(None));
        let kept = self.keep(turn, false);
        self.0.around.changed();
        kept
    }

    /// Tether ends, and the helper with it. The choice stays.
    pub fn stop(&self) {
        self.next(AdminSays::Off);
        self.0.input.set(None);
    }

    fn next(&self, says: AdminSays) -> u64 {
        let mut state = lock(&self.0.state);
        state.turn += 1;
        state.says = says;
        state.turn
    }

    /// Unless something else was chosen meanwhile.
    fn keep(&self, turn: u64, on: bool) -> bool {
        let _one = lock(&self.0.saving);
        let last = lock(&self.0.state).turn == turn;
        !last || self.0.around.keep(on)
    }

    /// The turn in which it is on now; `None` if it is not.
    fn begin(&self) -> Option<u64> {
        let turn = {
            let mut state = lock(&self.0.state);
            let there = match state.says {
                AdminSays::Starting => true,
                // One that no longer answers is as good as gone.
                AdminSays::On => self.0.input.on(),
                _ => false,
            };
            if there {
                return None;
            }
            state.turn += 1;
            state.says = AdminSays::Starting;
            state.turn
        };
        self.0.around.changed();
        let started = self.0.starter.start();
        let on = match started {
            Ok(Started { link, ended }) => {
                let mut link = Some(link);
                self.0.around.swap(&mut || {
                    let mut state = lock(&self.0.state);
                    // Turned off meanwhile: then it is dropped below, and the helper ends.
                    if state.turn == turn {
                        state.says = AdminSays::On;
                        self.0.input.set(link.take());
                    }
                });
                let on = link.is_none();
                if on {
                    log::info!("admin: phones reach administrator windows now");
                    self.watch(turn, ended);
                }
                on
            }
            Err(no) => {
                log::info!("admin: the helper was not started: {no:?}");
                let says = if no == StartNo::Refused { AdminSays::Refused } else { AdminSays::Failed };
                {
                    let mut state = lock(&self.0.state);
                    if state.turn == turn {
                        state.says = says;
                    }
                }
                if no == StartNo::Refused {
                    self.keep(turn, false);
                }
                false
            }
        };
        self.0.around.changed();
        on.then_some(turn)
    }

    /// Notice when the helper ends by itself. One thread that sleeps until then.
    fn watch(&self, turn: u64, ended: Box<dyn FnOnce() + Send>) {
        let switch = self.clone();
        let waits = std::thread::Builder::new().name("admin-wait".into()).stack_size(128 * 1024).spawn(move || {
            ended();
            {
                let mut state = lock(&switch.0.state);
                if state.turn != turn {
                    return;
                }
                state.turn += 1;
                state.says = AdminSays::Ended;
                switch.0.input.set(None);
            }
            log::warn!("admin: the helper ended by itself");
            // It has let go of everything; what phones hold is forgotten here too.
            switch.0.around.swap(&mut || {});
            switch.0.around.changed();
        });
        if waits.is_err() {
            log::warn!("admin: nobody watches the helper");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Act;
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{channel, Sender};
    use tether_link::types::MouseButton;
    use tether_link::CommandError;

    const NOW: Duration = Duration::ZERO;
    const CLICK: Act = Act::Click(MouseButton::Left);

    /// A pretend Windows, helper and app in one.
    struct World {
        own: Mutex<Own>,
        silent: AtomicBool,
        no: Mutex<Option<StartNo>>,
        /// Windows' question is open.
        asks: AtomicBool,
        starts: AtomicUsize,
        /// Ends the helper that runs, as if it had crashed.
        crash: Mutex<Option<Sender<()>>>,
        /// Helpers that have a link now, and how often one was told something.
        links: AtomicUsize,
        told: AtomicUsize,
        /// It still has its link, and no longer answers.
        deaf: AtomicBool,
        kept: Mutex<Vec<bool>>,
        disk_full: AtomicBool,
        changes: AtomicUsize,
        /// Each time that phones let go of everything: whether the helper was there.
        swaps: Mutex<Vec<bool>>,
        input: AdminInput,
    }

    #[derive(Clone)]
    struct Of(Arc<World>);

    struct Told(Arc<World>);

    impl Link for Told {
        fn ask(&mut self, _: &[u8]) -> Option<u8> {
            self.0.told.fetch_add(1, Ordering::SeqCst);
            (!self.0.deaf.load(Ordering::SeqCst)).then_some(1)
        }
    }

    impl Drop for Told {
        fn drop(&mut self) {
            self.0.links.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl Starter for Of {
        fn own(&self) -> Own {
            *lock(&self.0.own)
        }
        fn silent(&self) -> bool {
            self.0.silent.load(Ordering::SeqCst)
        }
        fn start(&self) -> Result<Started, StartNo> {
            self.0.starts.fetch_add(1, Ordering::SeqCst);
            while self.0.asks.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            if let Some(no) = *lock(&self.0.no) {
                return Err(no);
            }
            self.0.links.fetch_add(1, Ordering::SeqCst);
            let (crash, crashed) = channel();
            *lock(&self.0.crash) = Some(crash);
            let ended = Box::new(move || {
                let _ = crashed.recv();
            });
            Ok(Started { link: Box::new(Told(self.0.clone())), ended })
        }
    }

    impl Around for Of {
        fn swap(&self, change: &mut dyn FnMut()) {
            lock(&self.0.swaps).push(self.0.input.on());
            change();
        }
        fn keep(&self, on: bool) -> bool {
            let full = self.0.disk_full.load(Ordering::SeqCst);
            if !full {
                lock(&self.0.kept).push(on);
            }
            !full
        }
        fn changed(&self) {
            self.0.changes.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn world() -> (Arc<World>, AdminSwitch) {
        let world = Arc::new(World {
            own: Mutex::new(Own::Normal),
            silent: AtomicBool::new(true),
            no: Mutex::new(None),
            asks: AtomicBool::new(false),
            starts: AtomicUsize::new(0),
            crash: Mutex::new(None),
            links: AtomicUsize::new(0),
            told: AtomicUsize::new(0),
            deaf: AtomicBool::new(false),
            kept: Mutex::default(),
            disk_full: AtomicBool::new(false),
            changes: AtomicUsize::new(0),
            swaps: Mutex::default(),
            input: AdminInput::default(),
        });
        let switch = AdminSwitch::new(world.input.clone(), Of(world.clone()), Of(world.clone()));
        (world, switch)
    }

    fn until(what: impl Fn() -> bool) {
        let start = std::time::Instant::now();
        while !what() {
            assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    impl World {
        fn starts(&self) -> usize {
            self.starts.load(Ordering::SeqCst)
        }
        /// Whether a click goes to the helper; `None`: nowhere.
        fn click(&self) -> Option<bool> {
            let before = self.told.load(Ordering::SeqCst);
            let mut normal = false;
            let done = self.input.act(CLICK, |_| {
                normal = true;
                Ok(())
            });
            assert!(!(normal && self.told.load(Ordering::SeqCst) > before), "clicked twice");
            done.ok().map(|()| !normal)
        }
    }

    #[test]
    fn it_is_off_and_turning_it_on_and_off_moves_all_the_input() {
        let (world, switch) = world();
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::Off), Some(false)));
        assert!(switch.turn_on(NOW));
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::On), Some(true)));
        // Once is enough.
        assert!(switch.turn_on(NOW));
        assert_eq!(world.starts(), 1);
        assert!(switch.turn_off());
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::Off), Some(false)));
        assert_eq!(world.links.load(Ordering::SeqCst), 0, "the helper's pipe is closed");
        assert_eq!(*lock(&world.kept), [true, false]);
        // What phones held was let go by the one that had pressed it, both times.
        assert_eq!(*lock(&world.swaps), [false, true]);
        assert!(switch.turn_on(NOW));
        assert_eq!((switch.says(), world.starts()), (Some(AdminSays::On), 2));
    }

    #[test]
    fn it_cannot_be_turned_on_while_a_phone_has_just_used_the_pc_but_off_always_works() {
        let (world, switch) = world();
        switch.turn_on(Duration::from_millis(1));
        assert_eq!((switch.says(), world.starts()), (Some(AdminSays::Off), 0));
        assert!(lock(&world.kept).is_empty());
        switch.turn_on(NOW);
        assert_eq!(switch.says(), Some(AdminSays::On));
        // Nobody asks how long ago a phone did something.
        switch.turn_off();
        assert_eq!(switch.says(), Some(AdminSays::Off));
    }

    #[test]
    fn a_no_to_windows_question_leaves_it_off_and_forgets_the_choice() {
        let (world, switch) = world();
        *lock(&world.no) = Some(StartNo::Refused);
        switch.turn_on(NOW);
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::Refused), Some(false)));
        assert_eq!(*lock(&world.kept), [false]);
        *lock(&world.no) = Some(StartNo::Failed);
        switch.turn_on(NOW);
        assert_eq!(switch.says(), Some(AdminSays::Failed));
        assert_eq!(*lock(&world.kept), [false], "never kept as on");
        *lock(&world.no) = None;
        switch.turn_on(NOW);
        assert_eq!(switch.says(), Some(AdminSays::On));
    }

    #[test]
    fn after_a_restart_it_comes_back_only_if_windows_asks_nobody() {
        let (asking, switch) = world();
        switch.at_start(false);
        assert_eq!((switch.says(), asking.starts()), (Some(AdminSays::Off), 0));
        asking.silent.store(false, Ordering::SeqCst);
        switch.at_start(true);
        assert_eq!((switch.says(), asking.starts()), (Some(AdminSays::Restarted), 0));
        assert!(lock(&asking.kept).is_empty(), "the choice stays");
        // By hand Windows may ask.
        switch.turn_on(NOW);
        assert_eq!(switch.says(), Some(AdminSays::On));

        let (silent, switch) = world();
        switch.at_start(true);
        assert_eq!((switch.says(), silent.click()), (Some(AdminSays::On), Some(true)));
        assert!(lock(&silent.kept).is_empty());
    }

    #[test]
    fn when_the_helper_ends_by_itself_input_goes_the_normal_way() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        lock(&world.crash).take();
        until(|| lock(&world.swaps).len() == 2);
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::Ended), Some(false)));
        assert_eq!(*lock(&world.kept), [true], "the person did not turn it off");
        switch.turn_on(NOW);
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::On), Some(true)));
    }

    #[test]
    fn one_that_no_longer_answers_costs_one_click_and_is_never_clicked_twice() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        world.deaf.store(true, Ordering::SeqCst);
        assert_eq!(world.click(), None);
        assert_eq!(world.click(), Some(false));
        assert_eq!((switch.says(), world.links.load(Ordering::SeqCst)), (Some(AdminSays::Ended), 0));
        world.deaf.store(false, Ordering::SeqCst);
        // Turned on again before the end of the old one is noticed: that is not the new one's.
        let old = lock(&world.crash).take();
        switch.turn_on(NOW);
        drop(old);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::On), Some(true)));
    }

    #[test]
    fn turned_off_while_windows_asks_it_stays_off_whatever_the_answer() {
        for no in [None, Some(StartNo::Refused), Some(StartNo::Failed)] {
            let (world, switch) = world();
            world.asks.store(true, Ordering::SeqCst);
            *lock(&world.no) = no;
            let other = switch.clone();
            let on = std::thread::spawn(move || other.turn_on(NOW));
            until(|| world.starts() == 1);
            assert_eq!((switch.says(), world.click()), (Some(AdminSays::Starting), Some(false)));
            // Pressed again meanwhile, there is no second question.
            switch.turn_on(NOW);
            assert_eq!(world.starts(), 1);
            switch.turn_off();
            world.asks.store(false, Ordering::SeqCst);
            on.join().unwrap();
            assert_eq!((switch.says(), world.click()), (Some(AdminSays::Off), Some(false)), "{no:?}");
            assert_eq!(world.links.load(Ordering::SeqCst), 0);
            assert_eq!(*lock(&world.kept), [false]);
        }
    }

    #[test]
    fn with_other_rights_of_tether_nothing_is_started() {
        for (own, says) in [(Own::Admin, Some(AdminSays::Admin)), (Own::Enough, None)] {
            let (world, switch) = world();
            *lock(&world.own) = own;
            switch.at_start(true);
            switch.turn_on(NOW);
            assert_eq!((switch.says(), world.starts()), (says, 0));
            assert!(lock(&world.kept).is_empty(), "the choice stays");
        }
    }

    #[test]
    fn a_choice_that_cannot_be_saved_is_said() {
        let (world, switch) = world();
        world.disk_full.store(true, Ordering::SeqCst);
        assert!(!switch.turn_on(NOW));
        assert_eq!(switch.says(), Some(AdminSays::On));
        assert!(!switch.turn_off());
        assert_eq!((switch.says(), world.click()), (Some(AdminSays::Off), Some(false)));
    }

    #[test]
    fn with_tether_the_helper_ends_and_the_choice_stays() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        switch.stop();
        assert_eq!(world.links.load(Ordering::SeqCst), 0);
        assert_eq!(*lock(&world.kept), [true]);
    }

    #[test]
    fn an_act_that_is_no_message_is_done_nowhere() {
        let (world, switch) = world();
        switch.turn_on(NOW);
        let done = world.input.act(Act::Text("\u{1b}".into()), |_| panic!("not here either"));
        assert_eq!(done, Err(CommandError::Invalid));
        assert_eq!(world.click(), Some(true), "and the helper goes on");
    }

    #[test]
    fn the_page_is_told_in_these_words() {
        use AdminSays::*;
        let all = [Off, Starting, On, Restarted, Refused, Failed, Ended, Admin];
        assert_eq!(
            serde_json::to_string(&all).unwrap(),
            r#"["off","starting","on","restarted","refused","failed","ended","admin"]"#
        );
    }
}
