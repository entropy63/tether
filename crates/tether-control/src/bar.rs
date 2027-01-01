//! The bar that says that a device is viewing this screen: when it is there. One thread makes
//! and closes its window and nobody else does, so there are never two, and never one that
//! nobody can close. It goes by what is in Windows and not by what was asked for: a wish that
//! got lost on the way is asked for again.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The window itself. All but [`BarWindow::shows`] is called by the one thread only.
pub trait BarWindow: Send + Sync + 'static {
    /// It is visible now. Asked for every picture, so it must not wait for anything.
    fn shows(&self) -> bool;
    /// Nothing of it is there, nor of an earlier one.
    fn gone(&self) -> bool;
    /// Make it, or show it again. Back when that is done, or did not work.
    fn open(&self);
    /// Its place and its words, and no other one beside it.
    fn look(&self);
    /// Close all there is. May be back before that is done.
    fn close(&self);
}

#[derive(Clone, Copy)]
pub struct Timing {
    /// Kept so long after the last viewing. A phone that asks for another size ends one and
    /// begins the next: the bar stays for that.
    pub linger: Duration,
    /// How long one wish is tried again.
    pub tries: Duration,
    /// Between two tries.
    pub pause: Duration,
    /// A viewing that has had no bar for so long is over.
    pub patience: Duration,
    /// Before a bar that did not close in all those tries is closed once more.
    pub later: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            linger: Duration::from_millis(500),
            tries: Duration::from_secs(4),
            pause: Duration::from_millis(40),
            patience: Duration::from_secs(6),
            later: Duration::from_secs(10),
        }
    }
}

#[derive(Default)]
struct State {
    viewings: usize,
    /// There is something to say about the monitors.
    noted: bool,
    /// The person at the PC has stopped it: not kept any longer.
    stopped: bool,
    /// Counts what was wished for.
    turn: u64,
}

impl State {
    fn wanted(&self) -> bool {
        self.viewings > 0 || self.noted
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn wish(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state();
        change(&mut state);
        state.turn += 1;
        self.changed.notify_all();
    }

    /// Until something is wished for after `turn`, or for `time`. True: something was.
    fn wait(&self, turn: u64, time: Duration) -> bool {
        let until = self.changed.wait_timeout_while(self.state(), time, |s| s.turn == turn);
        until.unwrap_or_else(|p| p.into_inner()).0.turn != turn
    }
}

/// Holds the bar. It costs nothing while nothing is wished for: its thread sleeps.
pub struct Bar<W: BarWindow> {
    shared: Arc<Shared>,
    window: Arc<W>,
    timing: Timing,
}

impl<W: BarWindow> Bar<W> {
    pub fn new(window: W, timing: Timing) -> std::io::Result<Self> {
        let shared = Arc::new(Shared { state: Mutex::default(), changed: Condvar::new() });
        let window = Arc::new(window);
        let (for_thread, its_window) = (shared.clone(), window.clone());
        std::thread::Builder::new()
            .name("screen-bar".into())
            .spawn(move || keep(&for_thread, its_window.as_ref(), timing))?;
        Ok(Self { shared, window, timing })
    }

    /// Someone views from now until this is dropped.
    pub fn view(&self) -> Viewing<W> {
        self.shared.wish(|s| {
            s.viewings += 1;
            s.stopped = false;
        });
        Viewing { shared: self.shared.clone(), window: self.window.clone(), timing: self.timing, bare: None }
    }

    pub fn viewed(&self) -> bool {
        self.shared.state().viewings > 0
    }

    /// What it says has changed; `noted`: it is needed for that also while nobody views.
    pub fn note(&self, noted: bool) {
        self.shared.wish(|s| s.noted = noted);
    }

    /// The person at the PC has stopped the viewings.
    pub fn stopped(&self) {
        self.shared.wish(|s| s.stopped = true);
    }
}

/// Whether a picture may go out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Up,
    /// Not yet, or not for the moment.
    Waiting,
    /// It cannot be shown: no sign, no sharing.
    Never,
}

pub struct Viewing<W: BarWindow> {
    shared: Arc<Shared>,
    window: Arc<W>,
    timing: Timing,
    /// Since when there is no bar.
    bare: Option<Instant>,
}

impl<W: BarWindow> Viewing<W> {
    /// Waits up to `wait` for the bar to be visible.
    pub fn sign(&mut self, wait: Duration) -> Sign {
        if self.up() {
            return Sign::Up;
        }
        let bare = *self.bare.get_or_insert_with(|| {
            // Whatever took it away: it is needed.
            self.shared.wish(|_| ());
            Instant::now()
        });
        if bare.elapsed() > self.timing.patience {
            return Sign::Never;
        }
        std::thread::sleep(wait);
        if self.up() {
            Sign::Up
        } else {
            Sign::Waiting
        }
    }

    /// Whether it is visible now.
    pub fn up(&mut self) -> bool {
        let up = self.window.shows();
        if up {
            self.bare = None;
        }
        up
    }
}

impl<W: BarWindow> Drop for Viewing<W> {
    fn drop(&mut self) {
        self.shared.wish(|s| s.viewings -= 1);
    }
}

fn keep(shared: &Shared, window: &impl BarWindow, timing: Timing) {
    let mut done = 0;
    // One is there that would not close.
    let mut stuck = false;
    loop {
        if stuck {
            shared.wait(done, timing.later);
        }
        let (wanted, stopped) = {
            let asleep = shared.changed.wait_while(shared.state(), |s| s.turn == done && !stuck);
            let state = asleep.unwrap_or_else(|p| p.into_inner());
            done = state.turn;
            (state.wanted(), state.stopped)
        };
        if wanted {
            let open = || {
                if !window.shows() {
                    window.open();
                }
                window.shows()
            };
            stuck = false;
            // Given up as soon as nobody needs it.
            if tries(timing, open, || !shared.state().wanted()) {
                window.look();
            } else if shared.state().wanted() {
                log::error!("screen: the bar cannot be shown, so nothing is");
            }
        } else {
            if !stopped && !stuck && !window.gone() && shared.wait(done, timing.linger) {
                continue;
            }
            let close = || {
                if !window.gone() {
                    window.close();
                }
                window.gone()
            };
            // To its end, whatever is wished for meanwhile: what is closing is no bar any more.
            let closed = tries(timing, close, || false);
            if !closed && !stuck {
                log::error!("screen: the bar does not close");
            }
            stuck = !closed;
        }
    }
}

/// `step` until it is done. False: it was not in [`Timing::tries`], or `enough` came first.
fn tries(timing: Timing, step: impl Fn() -> bool, enough: impl Fn() -> bool) -> bool {
    let begun = Instant::now();
    loop {
        if step() {
            return true;
        }
        if enough() || begun.elapsed() > timing.tries {
            return false;
        }
        std::thread::sleep(timing.pause);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

    const QUICK: Timing = Timing {
        linger: Duration::from_millis(60),
        tries: Duration::from_millis(200),
        pause: Duration::from_millis(5),
        patience: Duration::from_millis(400),
        later: Duration::from_millis(100),
    };

    /// Windows that take their time, and that do not always do as they are told.
    #[derive(Default)]
    struct Pretend {
        there: Mutex<Vec<u32>>,
        made: AtomicU32,
        most: AtomicU32,
        looks: AtomicU32,
        closes: AtomicU32,
        /// So many calls do nothing.
        opens_lost: AtomicU32,
        closes_lost: AtomicU32,
    }

    fn lost(count: &AtomicU32) -> bool {
        count.try_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok()
    }

    impl BarWindow for Arc<Pretend> {
        fn shows(&self) -> bool {
            !self.there.lock().unwrap().is_empty()
        }
        fn gone(&self) -> bool {
            !self.shows()
        }
        fn open(&self) {
            std::thread::sleep(Duration::from_millis(20));
            if lost(&self.opens_lost) {
                return;
            }
            let mut there = self.there.lock().unwrap();
            there.push(self.made.fetch_add(1, SeqCst));
            self.most.fetch_max(there.len() as u32, SeqCst);
        }
        fn look(&self) {
            self.looks.fetch_add(1, SeqCst);
        }
        fn close(&self) {
            self.closes.fetch_add(1, SeqCst);
            if !lost(&self.closes_lost) {
                self.there.lock().unwrap().clear();
            }
        }
    }

    fn bar() -> (Bar<Arc<Pretend>>, Arc<Pretend>) {
        let window = Arc::new(Pretend::default());
        (Bar::new(window.clone(), QUICK).unwrap(), window)
    }

    /// Whether it comes to that in time.
    fn soon(what: impl Fn() -> bool) -> bool {
        let begun = Instant::now();
        while !what() {
            if begun.elapsed() > Duration::from_secs(3) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    }

    fn wait_for(viewing: &mut Viewing<Arc<Pretend>>) -> Sign {
        loop {
            match viewing.sign(Duration::from_millis(4)) {
                Sign::Waiting => {}
                sign => return sign,
            }
        }
    }

    #[test]
    fn it_is_there_for_as_long_as_someone_views() {
        let (bar, window) = bar();
        assert!(!bar.viewed() && window.gone());
        let mut first = bar.view();
        assert_eq!(wait_for(&mut first), Sign::Up);
        let second = bar.view();
        drop(first);
        std::thread::sleep(QUICK.linger * 3);
        assert!(window.shows() && bar.viewed(), "the second still views");
        drop(second);
        assert!(!bar.viewed());
        assert!(soon(|| window.gone()));
        assert_eq!(window.made.load(SeqCst), 1);
    }

    #[test]
    fn viewings_shorter_than_it_takes_to_open_leave_none_behind() {
        let (bar, window) = bar();
        for round in 0..60 {
            drop(bar.view());
            std::thread::sleep(Duration::from_millis(round % 7));
            let mut again = bar.view();
            if round % 3 == 0 {
                assert_eq!(wait_for(&mut again), Sign::Up);
            }
            drop(again);
            if round % 4 == 0 {
                std::thread::sleep(QUICK.linger * 2);
            }
        }
        std::thread::sleep(QUICK.linger * 2);
        assert!(soon(|| window.gone()));
        assert_eq!(window.most.load(SeqCst), 1, "never two");
    }

    #[test]
    fn one_that_ends_and_begins_again_keeps_it() {
        let (bar, window) = bar();
        let mut viewing = bar.view();
        wait_for(&mut viewing);
        for _ in 0..5 {
            drop(viewing);
            viewing = bar.view();
            assert_eq!(viewing.sign(Duration::ZERO), Sign::Up);
        }
        assert_eq!((window.made.load(SeqCst), window.closes.load(SeqCst)), (1, 0));
    }

    #[test]
    fn what_was_lost_is_asked_for_again() {
        let (bar, window) = bar();
        window.opens_lost.store(3, SeqCst);
        window.closes_lost.store(3, SeqCst);
        let mut viewing = bar.view();
        assert_eq!(wait_for(&mut viewing), Sign::Up);
        drop(viewing);
        assert!(soon(|| window.gone()));
        assert_eq!(window.closes.load(SeqCst), 4);
    }

    /// Longer than it is tried at once, and with nobody who views or looks.
    #[test]
    fn one_that_does_not_close_is_closed_later() {
        let (bar, window) = bar();
        wait_for(&mut bar.view());
        window.closes_lost.store(60, SeqCst);
        assert!(soon(|| window.gone()));
        let closes = window.closes.load(SeqCst);
        std::thread::sleep(QUICK.later * 3);
        assert_eq!(window.closes.load(SeqCst), closes, "then it sleeps again");
    }

    #[test]
    fn one_left_over_from_before_goes_too() {
        let (bar, window) = bar();
        window.there.lock().unwrap().push(99);
        bar.note(false);
        assert!(soon(|| window.gone()));
    }

    #[test]
    fn without_it_there_is_no_viewing() {
        let (bar, window) = bar();
        window.opens_lost.store(u32::MAX, SeqCst);
        let mut viewing = bar.view();
        assert_eq!(viewing.sign(Duration::from_millis(1)), Sign::Waiting);
        assert_eq!(wait_for(&mut viewing), Sign::Never);
    }

    #[test]
    fn taken_away_while_someone_views_it_comes_back() {
        let (bar, window) = bar();
        let mut viewing = bar.view();
        wait_for(&mut viewing);
        window.there.lock().unwrap().clear();
        assert!(!viewing.up());
        assert_eq!(wait_for(&mut viewing), Sign::Up);
        assert_eq!(window.made.load(SeqCst), 2);
    }

    #[test]
    fn a_note_about_the_monitors_keeps_it_and_stop_takes_it_away_at_once() {
        let (bar, window) = bar();
        let mut viewing = bar.view();
        wait_for(&mut viewing);
        bar.note(true);
        drop(viewing);
        std::thread::sleep(QUICK.linger * 3);
        assert!(window.shows());
        bar.note(false);
        assert!(soon(|| window.gone()));

        let slow = Timing { linger: Duration::from_secs(60), ..QUICK };
        let window = Arc::new(Pretend::default());
        let bar = Bar::new(window.clone(), slow).unwrap();
        let mut viewing = bar.view();
        wait_for(&mut viewing);
        bar.stopped();
        drop(viewing);
        assert!(soon(|| window.gone()));
    }
}
