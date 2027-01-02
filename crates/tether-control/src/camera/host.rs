//! The camera as Windows has it: the switch on this PC, the part that Windows loads, when the
//! camera is made and taken away, and the second process of each app that opens it.
//!
//! Nothing of it runs while the switch is off. While it is on, one thread sleeps until something
//! changes; a second process is there only while an app has the camera open.

use std::io;
use std::sync::{Arc, Condvar, Mutex, OnceLock, TryLockError, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use tether_frames::{Ask, Offer, Size, FAST};
use tether_link::camera::CameraKept;
use tether_link::PairedPhone;

use super::{lock, CameraHooks, CameraRoom, Feed, Page};

const MISSING: &str = "The camera part is missing. Turn the switch off and on again.";
const NOT_ALLOWED: &str = "Windows did not get permission, so nothing was changed.";
const NOT_ADDED: &str = "The camera part could not be put in place.";
const NOT_UPDATED: &str = "The camera part could not be updated. The camera goes on as before.";
const NOT_REMOVED: &str = "The camera part could not be removed.";
const ONE_FILE: &str = "The camera is gone. One unused file stays until the apps that used the camera are closed.";
const IN_USE: &str = "An app still uses the camera. Close it first.";
const BUSY: &str = "Windows is still asking about the camera.";
const ASK_FIRST: &str = "The camera part is not in place yet.";

/// Putting the camera part in place, or taking it away, did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupNo {
    /// The person, or this PC, said no.
    Refused,
    Failed,
}

/// The camera part that is in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    None,
    /// One from an older Tether. It goes on working, with 30 pictures a second.
    Old,
    Now,
}

/// Windows and the app around it.
pub trait Place: Send + Sync + Sized + 'static {
    /// The camera, as the PC's apps see it. Dropping it takes it away.
    type Camera: Send;

    /// Quick.
    fn part(&self) -> Part;
    /// These two wait for the person, and need their yes before. `add` puts the newest one in
    /// place; if it fails, an older one is there as before.
    fn add(&self) -> Result<(), SetupNo>;
    /// `true`: a file stays that is still in use.
    fn remove(&self) -> Result<bool, SetupNo>;
    /// Slow. Apps are offered what `offer` says; `fast` only with a part that knows it. Each that
    /// opens the camera goes to [`Host::used`]. The error is a sentence for the person.
    fn make(&self, offer: Offer, host: &Arc<Host<Self>>) -> Result<Self::Camera, String>;
    /// A graphics card decodes the largest video. Slow.
    fn card(&self) -> bool;
    /// The switch, to be there again the next time. The error is a sentence for the person.
    fn keep_switch(&self, on: bool) -> Result<(), String>;
    fn keep(&self, kept: &CameraKept);
    /// The pages show something else now.
    fn changed(&self);
}

/// Of the second process of an app: it needs a picture that stands on its own.
pub type Asks = Box<dyn Fn() + Send>;
/// It has ended, after so long. `true`: as it should, because the app let go.
pub type Ended = Box<dyn FnOnce(bool, Duration) + Send>;

/// The camera view of `docs/camera-page.md`.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    possible: bool,
    pub on: bool,
    installed: bool,
    busy: Option<&'static str>,
    problem: Option<String>,
    note: Option<&'static str>,
    reopen: bool,
    /// 60 pictures a second are chosen, and the camera part is one that cannot.
    update: bool,
    #[serde(flatten)]
    pub page: Page,
}

#[derive(Clone)]
pub struct Times {
    /// So long nothing may change before the camera is made anew: the person may still be
    /// choosing, and an app that has just let go often takes it again.
    pub settle: Duration,
    /// After Windows would not make it, it is tried again so much later. After the last one only
    /// when a page is opened.
    pub again: [Duration; 2],
    /// How long removing waits for an app to let go.
    pub let_go: Duration,
    /// A second process that falls over sooner than this has a fault,
    pub short: Duration,
    /// and after three of them in a row there is none for so long.
    pub rest: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            settle: Duration::from_secs(2),
            again: [Duration::from_secs(10), Duration::from_secs(60)],
            let_go: Duration::from_secs(5),
            short: Duration::from_secs(2),
            rest: Duration::from_secs(5),
        }
    }
}

const FAULTS: u32 = 3;

pub struct Host<P: Place> {
    pub room: Arc<CameraRoom>,
    place: P,
    times: Times,
    state: Mutex<State>,
    changed: Condvar,
    /// One at a time is put in place or taken away.
    setup: Mutex<()>,
}

#[derive(Default)]
struct State {
    on: bool,
    busy: Option<&'static str>,
    problem: Option<String>,
    note: Option<&'static str>,
    /// The camera is there, and offers this.
    made: Option<Offer>,
    /// Its thread is there.
    runs: bool,
    /// Counts what the thread has to look at.
    news: u64,
    card: Option<bool>,
    tries: usize,
    /// Windows would not make it: then.
    tried: Option<Instant>,
    ending: bool,
    faults: u32,
    rest_until: Option<Instant>,
}

/// What the room tells goes on to the thread here and to the pages.
struct Hooks<P: Place>(Arc<OnceLock<Weak<Host<P>>>>);

impl<P: Place> Hooks<P> {
    fn host(&self) -> Option<Arc<Host<P>>> {
        self.0.get()?.upgrade()
    }
}

impl<P: Place> CameraHooks for Hooks<P> {
    fn keep(&self, kept: &CameraKept) {
        if let Some(host) = self.host() {
            host.place.keep(kept);
        }
    }

    fn changed(&self) {
        if let Some(host) = self.host() {
            host.news();
            host.place.changed();
        }
    }
}

impl<P: Place> Host<P> {
    /// `kept`: what [`Place::keep`] got the last time. Off until [`Host::start`].
    pub fn new(kept: CameraKept, place: P, times: Times) -> io::Result<Arc<Self>> {
        let known = Arc::new(OnceLock::new());
        let host = Arc::new(Self {
            room: CameraRoom::new(kept, Hooks(known.clone()))?,
            place,
            times,
            state: Mutex::default(),
            changed: Condvar::new(),
            setup: Mutex::new(()),
        });
        let _ = known.set(Arc::downgrade(&host));
        Ok(host)
    }

    /// The switch as it was the last time.
    pub fn start(self: &Arc<Self>, on: bool) {
        lock(&self.state).on = on;
        self.room.allow(on && self.place.part() != Part::None);
        self.news();
        self.run();
    }

    pub fn view(&self, paired: &[PairedPhone]) -> View {
        let part = self.place.part();
        let installed = part != Part::None;
        let quality = self.room.quality();
        let mut state = lock(&self.state);
        let card = state.card.unwrap_or(false);
        // Someone is looking: perhaps Windows' settings are others now.
        if state.problem.is_some() && state.tried.is_some_and(|last| last.elapsed() > self.times.again[0]) {
            (state.tried, state.tries) = (None, 0);
            state.news += 1;
            self.changed.notify_all();
        }
        let missing = state.on && !installed && state.busy.is_none();
        let (on, busy, note, made) = (state.on, state.busy, state.note, state.made);
        let problem = if missing { Some(MISSING.into()) } else { state.problem.clone().filter(|_| on) };
        drop(state);
        let page = self.room.page(paired, card);
        let fast = self.room.rate() >= FAST as u8;
        let more = |made: Offer| Size::most(quality, card) > made.most || (fast && part == Part::Now && !made.fast);
        let reopen = page.using && made.is_some_and(more);
        let update = on && fast && part == Part::Old;
        View { possible: true, on, installed, busy, problem, note, reopen, update, page }
    }

    /// The switch. `install`: the person has read what will happen and said yes.
    pub fn switch(self: &Arc<Self>, on: bool, install: bool) -> Result<(), String> {
        let _one = self.one()?;
        lock(&self.state).note = None;
        if on && self.place.part() == Part::None {
            if !install {
                return Err(ASK_FIRST.into());
            }
            self.while_busy("installing", || self.place.add()).map_err(|no| match no {
                SetupNo::Refused => NOT_ALLOWED,
                SetupNo::Failed => NOT_ADDED,
            })?;
        }
        self.turn(on)
    }

    /// This Tether's camera part in the place of an older one. The person pressed for it: nothing
    /// else ever leads to Windows' question. An app that has the camera open keeps it.
    pub fn update(&self) -> Result<(), String> {
        let _one = self.one()?;
        lock(&self.state).note = None;
        if self.place.part() == Part::Old {
            self.while_busy("installing", || self.place.add()).map_err(|no| match no {
                SetupNo::Refused => NOT_ALLOWED,
                SetupNo::Failed => NOT_UPDATED,
            })?;
            self.news();
        }
        Ok(())
    }

    fn turn(self: &Arc<Self>, on: bool) -> Result<(), String> {
        self.place.keep_switch(on)?;
        {
            let mut state = lock(&self.state);
            (state.on, state.problem, state.tried, state.tries) = (on, None, None, 0);
        }
        self.room.allow(on);
        self.news();
        self.run();
        self.place.changed();
        Ok(())
    }

    /// Off, and the camera part away. The person has said yes to it.
    pub fn remove(self: &Arc<Self>) -> Result<(), String> {
        let _one = self.one()?;
        lock(&self.state).note = None;
        if lock(&self.state).on {
            self.turn(false)?;
        }
        if !self.gone(self.times.let_go) {
            return Err(IN_USE.into());
        }
        let stays = self.while_busy("removing", || self.place.remove()).map_err(|no| match no {
            SetupNo::Refused => NOT_ALLOWED,
            SetupNo::Failed => NOT_REMOVED,
        })?;
        lock(&self.state).note = stays.then_some(ONE_FILE);
        self.place.changed();
        Ok(())
    }

    fn one(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        match self.setup.try_lock() {
            Ok(one) => Ok(one),
            Err(TryLockError::Poisoned(one)) => Ok(one.into_inner()),
            Err(TryLockError::WouldBlock) => Err(BUSY.into()),
        }
    }

    fn while_busy<T>(&self, what: &'static str, does: impl FnOnce() -> T) -> T {
        lock(&self.state).busy = Some(what);
        self.place.changed();
        let done = does();
        lock(&self.state).busy = None;
        self.place.changed();
        done
    }

    /// The camera is taken away by now, or within this time. The switch is off.
    fn gone(&self, within: Duration) -> bool {
        let state = lock(&self.state);
        let there = |state: &mut State| state.runs;
        !self.changed.wait_timeout_while(state, within, there).unwrap_or_else(|p| p.into_inner()).0.runs
    }

    /// Tether ends.
    pub fn stop(&self) {
        lock(&self.state).ending = true;
        self.news();
        self.gone(Duration::from_secs(3));
        self.room.stop();
    }

    /// An app has opened the camera. `start`: its second process. Given up if too many fell over
    /// just now; the camera part has words of its own, and asks again.
    pub fn used<F: Feed + 'static>(
        self: &Arc<Self>,
        takes: impl Into<Ask>,
        start: impl FnOnce(Asks, Ended) -> io::Result<F>,
    ) {
        if lock(&self.state).rest_until.is_some_and(|until| Instant::now() < until) {
            return;
        }
        let takes = takes.into();
        log::info!("camera: an app asks, {}x{}, {} a second", takes.size.width(), takes.size.height(), takes.fps);
        let app = Arc::new(Mutex::new(App::Comes));
        let (room, goes) = (self.room.clone(), (self.clone(), app.clone()));
        let ended = move |well: bool, lived: Duration| {
            let (host, app) = goes;
            let was = std::mem::replace(&mut *lock(&app), App::Gone);
            if let App::Is(app) = was {
                host.room.close(app);
            }
            host.ended(well, lived);
        };
        // So that one that ends at once waits here for its number.
        let mut now = lock(&app);
        match start(Box::new(move || room.want_key()), Box::new(ended)) {
            Ok(feed) => *now = App::Is(self.room.open(takes, Arc::new(feed))),
            Err(e) => {
                drop(now);
                log::warn!("camera: no second process, {}", e.kind());
                self.ended(false, Duration::ZERO);
            }
        }
    }

    fn ended(&self, well: bool, lived: Duration) {
        let mut state = lock(&self.state);
        if well || lived >= self.times.short {
            state.faults = 0;
            return;
        }
        state.faults += 1;
        if state.faults >= FAULTS {
            log::warn!("camera: the second process falls over again and again");
            state.faults = 0;
            state.rest_until = Some(Instant::now() + self.times.rest);
        }
    }

    fn news(&self) {
        lock(&self.state).news += 1;
        self.changed.notify_all();
    }

    /// The thread is there as long as the switch is on or the camera is.
    fn run(self: &Arc<Self>) {
        let mut state = lock(&self.state);
        if state.runs || !state.on {
            return;
        }
        let host = self.clone();
        let made = std::thread::Builder::new().name("camera-host".into()).spawn(move || host.work());
        state.runs = made.is_ok();
        if made.is_err() {
            state.problem = Some("Windows could not make the camera.".into());
        }
    }

    fn work(self: Arc<Self>) {
        let mut camera: Option<P::Camera> = None;
        // Since when nothing has changed that would need another camera.
        let mut calm: Option<(Option<Offer>, Instant)> = None;
        loop {
            let (news, on, ending, made) = {
                let state = lock(&self.state);
                (state.news, state.on && !state.ending, state.ending, state.made)
            };
            self.ask_card(on);
            let using = self.room.using() && !ending;
            let part = self.place.part();
            let wish = (on && part != Part::None).then(|| self.offer(part));
            let now = Instant::now();
            let due = if wish == made {
                calm = None;
                None
            } else if using && made.is_some() {
                // Nobody takes the camera away from an app.
                calm = None;
                None
            } else if made.is_none() {
                // Not there yet: at once, unless Windows would not just now.
                let state = lock(&self.state);
                match state.tried {
                    None => Some(now),
                    Some(last) => self.times.again.get(state.tries.wrapping_sub(1)).map(|wait| last + *wait),
                }
            } else if wish.is_none() {
                Some(now)
            } else {
                let (of, since) = calm.unwrap_or((wish, now));
                let since = if of == wish { since } else { now };
                calm = Some((wish, since));
                Some(since + self.times.settle)
            };
            if due.is_some_and(|due| due <= now) {
                // The old one first: Windows would show two.
                drop(camera.take());
                lock(&self.state).made = None;
                calm = None;
                if let Some(offer) = wish {
                    camera = self.make(offer);
                }
                continue;
            }
            let mut state = lock(&self.state);
            if state.news != news {
                continue;
            }
            if (!state.on || state.ending) && state.made.is_none() {
                state.runs = false;
                self.changed.notify_all();
                return;
            }
            let wait = due.map(|due| due.saturating_duration_since(now));
            drop(match wait {
                None => self.changed.wait(state).unwrap_or_else(|p| p.into_inner()),
                Some(wait) => self.changed.wait_timeout(state, wait).unwrap_or_else(|p| p.into_inner()).0,
            });
        }
    }

    fn make(self: &Arc<Self>, offer: Offer) -> Option<P::Camera> {
        let begun = Instant::now();
        let made = self.place.make(offer, self);
        let mut state = lock(&self.state);
        let camera = match made {
            Ok(camera) => {
                let (lines, rate) = (offer.most.height(), if offer.fast { " and 60 a second" } else { "" });
                log::info!("camera: made, up to {lines} lines{rate}, in {} ms", begun.elapsed().as_millis());
                (state.made, state.problem, state.tried, state.tries) = (Some(offer), None, None, 0);
                Some(camera)
            }
            Err(why) => {
                state.problem = Some(why);
                state.tried = Some(Instant::now());
                state.tries += 1;
                None
            }
        };
        drop(state);
        self.place.changed();
        camera
    }

    /// An older part is asked for nothing that it does not know.
    fn offer(&self, part: Part) -> Offer {
        let most = Size::most(self.room.quality(), lock(&self.state).card.unwrap_or(false));
        Offer { most, fast: part == Part::Now && self.room.rate() >= FAST as u8 }
    }

    /// Once, and only if a device has a lens that would need the card.
    fn ask_card(&self, on: bool) {
        if on && lock(&self.state).card.is_none() && self.room.largest() > Size::P1440.height() as u16 {
            let card = self.place.card();
            log::info!("camera: the graphics card {} 4K", if card { "decodes" } else { "does not decode" });
            lock(&self.state).card = Some(card);
            self.place.changed();
        }
    }
}

enum App {
    Comes,
    Is(u64),
    Gone,
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

    use tether_frames::Say;
    use tether_link::camera::{CameraPhones, CameraReady, CameraSink, Lens, LensId, LensKind, Packet, Rate};
    use tether_link::Fingerprint;

    use super::*;

    const PHONE: Fingerprint = Fingerprint([1; 32]);

    #[derive(Default)]
    struct Pc {
        installed: AtomicBool,
        /// What is installed is of an older Tether.
        old: AtomicBool,
        /// Putting one in place does not work.
        breaks: AtomicBool,
        /// How often Windows would have asked.
        questions: AtomicU32,
        refuses: AtomicBool,
        stays: AtomicBool,
        /// Windows lets no app use the camera.
        forbids: AtomicBool,
        no_disk: AtomicBool,
        /// What someone does while Windows asks.
        asks: Mutex<Option<Box<dyn Fn() + Send>>>,
        kept_on: AtomicBool,
        kept: AtomicU32,
        cards: AtomicU32,
        tries: AtomicU32,
        /// Every camera that was made, by its most lines and the most pictures a second, and how
        /// many are there.
        made: Mutex<Vec<i32>>,
        rates: Mutex<Vec<bool>>,
        there: Arc<AtomicU32>,
    }

    struct Camera(Arc<AtomicU32>);

    impl Drop for Camera {
        fn drop(&mut self) {
            self.0.fetch_sub(1, SeqCst);
        }
    }

    impl Place for Arc<Pc> {
        type Camera = Camera;

        fn part(&self) -> Part {
            match (self.installed.load(SeqCst), self.old.load(SeqCst)) {
                (false, _) => Part::None,
                (true, true) => Part::Old,
                (true, false) => Part::Now,
            }
        }

        fn add(&self) -> Result<(), SetupNo> {
            self.questions.fetch_add(1, SeqCst);
            if let Some(meanwhile) = lock(&self.asks).take() {
                meanwhile();
            }
            if self.refuses.load(SeqCst) {
                return Err(SetupNo::Refused);
            }
            if self.breaks.load(SeqCst) {
                return Err(SetupNo::Failed);
            }
            self.old.store(false, SeqCst);
            self.installed.store(true, SeqCst);
            Ok(())
        }

        fn remove(&self) -> Result<bool, SetupNo> {
            assert_eq!(self.there.load(SeqCst), 0, "taken away first");
            self.installed.store(false, SeqCst);
            Ok(self.stays.load(SeqCst))
        }

        fn make(&self, offer: Offer, _host: &Arc<Host<Self>>) -> Result<Camera, String> {
            self.tries.fetch_add(1, SeqCst);
            if self.forbids.load(SeqCst) {
                return Err("No.".into());
            }
            assert_eq!(self.there.fetch_add(1, SeqCst), 0, "never two");
            assert!(!offer.fast || self.part() == Part::Now, "an older part does not know it");
            lock(&self.rates).push(offer.fast);
            lock(&self.made).push(offer.most.height() as i32);
            Ok(Camera(self.there.clone()))
        }

        fn card(&self) -> bool {
            self.cards.fetch_add(1, SeqCst);
            true
        }

        fn keep_switch(&self, on: bool) -> Result<(), String> {
            if self.no_disk.load(SeqCst) {
                return Err("Full.".into());
            }
            self.kept_on.store(on, SeqCst);
            Ok(())
        }

        fn keep(&self, _kept: &CameraKept) {
            self.kept.fetch_add(1, SeqCst);
        }

        fn changed(&self) {}
    }

    struct Nothing;

    impl Feed for Nothing {
        fn look(&self, _: u8) {}
        fn picture(&self, _: bool, _: &[u8]) {}
        fn show(&self, _: Option<Say>) {}
    }

    const QUICK: Times = Times {
        settle: Duration::from_millis(40),
        again: [Duration::from_millis(30), Duration::from_millis(60)],
        let_go: Duration::from_millis(200),
        short: Duration::from_secs(2),
        rest: Duration::from_millis(150),
    };

    fn kept(sizes: &[u16], rates: Vec<Rate>) -> CameraKept {
        let mut phones = CameraPhones::new(CameraKept::default());
        let lens = Lens {
            id: LensId::new("0").unwrap(),
            front: false,
            kind: LensKind::Main,
            zoom: 100,
            least: 100,
            most: 800,
            moves: true,
            sizes: sizes.into(),
            rates,
        };
        let ready = CameraReady { on: true, seen: 0, tablet: false, lenses: vec![lens] };
        phones.comes(PHONE, Some(&ready));
        phones.kept().clone()
    }

    fn host(installed: bool, sizes: &[u16]) -> (Arc<Pc>, Arc<Host<Arc<Pc>>>) {
        host_of(installed, kept(sizes, Vec::new()))
    }

    /// The lens gives 60 as well.
    fn fast_host(installed: bool, sizes: &[u16]) -> (Arc<Pc>, Arc<Host<Arc<Pc>>>) {
        host_of(installed, kept(sizes, [(30, 2160), (60, 1080)].map(|(fps, most)| Rate { fps, most }).into()))
    }

    fn host_of(installed: bool, kept: CameraKept) -> (Arc<Pc>, Arc<Host<Arc<Pc>>>) {
        let pc = Arc::new(Pc::default());
        pc.installed.store(installed, SeqCst);
        let host = Host::new(kept, pc.clone(), QUICK).unwrap();
        (pc, host)
    }

    fn until(what: impl Fn() -> bool) {
        let begun = Instant::now();
        while !what() {
            assert!(begun.elapsed() < Duration::from_secs(10), "in vain");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn made(pc: &Pc) -> Vec<i32> {
        lock(&pc.made).clone()
    }

    fn use_it(host: &Arc<Host<Arc<Pc>>>) -> Ended {
        let mut given = None;
        host.used(Size::P720, |_, ended| {
            given = Some(ended);
            Ok(Nothing)
        });
        given.expect("it was started")
    }

    #[test]
    fn nothing_is_put_in_place_without_a_yes() {
        let (pc, host) = host(false, &[720]);
        assert_eq!(host.switch(true, false), Err(ASK_FIRST.into()));
        pc.refuses.store(true, SeqCst);
        assert_eq!(host.switch(true, true), Err(NOT_ALLOWED.into()));
        let view = host.view(&[]);
        assert!(!view.on && !view.installed && view.busy.is_none() && !host.room.allowed());
        assert!(!pc.kept_on.load(SeqCst) && made(&pc).is_empty());

        pc.refuses.store(false, SeqCst);
        assert_eq!(host.switch(true, true), Ok(()));
        until(|| made(&pc) == [720]);
        assert!(host.view(&[]).on && pc.kept_on.load(SeqCst) && host.room.allowed());
        // In place already: nobody is asked.
        host.switch(false, false).unwrap();
        until(|| pc.there.load(SeqCst) == 0);
        pc.refuses.store(true, SeqCst);
        host.switch(true, false).unwrap();
        until(|| made(&pc) == [720, 720]);
    }

    #[test]
    fn what_cannot_be_kept_is_not_done() {
        let (pc, host) = host(true, &[720]);
        pc.no_disk.store(true, SeqCst);
        assert_eq!(host.switch(true, false), Err("Full.".into()));
        assert!(!host.view(&[]).on && !host.room.allowed());
    }

    #[test]
    fn off_it_has_no_thread_and_an_app_is_not_cut_off() {
        let (pc, host) = host(true, &[720]);
        host.start(false);
        assert!(!lock(&host.state).runs);
        host.switch(true, false).unwrap();
        until(|| pc.there.load(SeqCst) == 1);
        let ended = use_it(&host);
        host.switch(false, false).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(pc.there.load(SeqCst), 1);
        // It is not taken from under an app either.
        assert_eq!(host.remove(), Err(IN_USE.into()));
        assert!(pc.installed.load(SeqCst));
        ended(true, Duration::from_secs(9));
        until(|| !lock(&host.state).runs && pc.there.load(SeqCst) == 0);
        pc.stays.store(true, SeqCst);
        assert_eq!(host.remove(), Ok(()));
        let view = host.view(&[]);
        assert_eq!((view.installed, view.note), (false, Some(ONE_FILE)));
    }

    fn choose_rate(host: &Arc<Host<Arc<Pc>>>, rate: u8) {
        host.room.use_rate(PHONE, rate);
    }

    fn rates(pc: &Pc) -> Vec<bool> {
        lock(&pc.rates).clone()
    }

    /// Made anew as for a higher quality: not under an app, and not while the person still chooses.
    #[test]
    fn sixty_is_offered_while_it_is_chosen() {
        let (pc, host) = fast_host(true, &[720]);
        host.start(true);
        until(|| rates(&pc) == [false]);
        let ended = use_it(&host);
        choose_rate(&host, 60);
        assert!(host.view(&[]).reopen && !host.view(&[]).update);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(rates(&pc), [false]);
        ended(true, Duration::from_secs(9));
        until(|| rates(&pc) == [false, true]);
        assert!(!host.view(&[]).reopen);
        choose_rate(&host, 30);
        until(|| rates(&pc) == [false, true, false]);
        assert_eq!(pc.questions.load(SeqCst), 0);
    }

    /// With the part of 0.19.0 all goes on at 30, and only a press leads to Windows' question.
    #[test]
    fn an_older_part_goes_on_until_the_person_updates_it() {
        let (pc, host) = fast_host(true, &[720, 1080]);
        pc.old.store(true, SeqCst);
        host.start(true);
        until(|| rates(&pc) == [false]);
        assert!(!host.view(&[]).update, "nothing of 60 was chosen");
        choose_rate(&host, 60);
        host.switch(false, false).unwrap();
        assert!(!host.view(&[]).update, "nothing to be said while it is off");
        until(|| pc.there.load(SeqCst) == 0);
        host.switch(true, false).unwrap();
        until(|| rates(&pc) == [false, false]);
        host.room.use_height(PHONE, 1080);
        until(|| made(&pc) == [720, 720, 1080]);
        let view = host.view(&[]);
        assert!(view.update && view.installed && view.problem.is_none() && !view.reopen);
        assert_eq!((rates(&pc), pc.questions.load(SeqCst)), (vec![false; 3], 0));

        // Said no, and then it does not work: both change nothing.
        pc.refuses.store(true, SeqCst);
        assert_eq!(host.update(), Err(NOT_ALLOWED.into()));
        pc.refuses.store(false, SeqCst);
        pc.breaks.store(true, SeqCst);
        assert_eq!(host.update(), Err(NOT_UPDATED.into()));
        pc.breaks.store(false, SeqCst);
        assert!(host.view(&[]).update && host.view(&[]).busy.is_none() && pc.there.load(SeqCst) == 1);

        // Yes, while an app has the camera: it keeps it, and the next time there is 60.
        let ended = use_it(&host);
        assert_eq!(host.update(), Ok(()));
        let view = host.view(&[]);
        assert!(!view.update && view.reopen);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(rates(&pc), [false; 3]);
        ended(true, Duration::from_secs(9));
        until(|| rates(&pc) == [false, false, false, true]);
        // Once.
        assert_eq!((host.update(), pc.questions.load(SeqCst)), (Ok(()), 3));
    }

    /// A PC that never had a part gets the newest one with the one question it has anyway.
    #[test]
    fn a_new_pc_is_asked_once() {
        let (pc, host) = fast_host(false, &[720]);
        choose_rate(&host, 60);
        host.switch(true, true).unwrap();
        until(|| rates(&pc) == [true]);
        assert!(!host.view(&[]).update);
        assert_eq!(pc.questions.load(SeqCst), 1);
    }

    /// Microsoft's page wants all settings before the camera starts, so it is made anew.
    #[test]
    fn a_higher_quality_waits_for_the_app_and_then_for_calm() {
        let (pc, host) = host(true, &[720, 1080, 2160]);
        host.start(true);
        until(|| made(&pc) == [720]);
        let ended = use_it(&host);
        assert!(!host.view(&[]).reopen);
        host.room.use_height(PHONE, 1080);
        until(|| host.view(&[]).reopen || host.room.quality() != 1080);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(made(&pc), [720]);
        host.room.use_height(PHONE, 2160);
        ended(true, Duration::from_secs(9));
        until(|| made(&pc) == [720, 2160]);
        assert!(!host.view(&[]).reopen);
        assert_eq!(pc.cards.load(SeqCst), 1);
        assert!(pc.kept.load(SeqCst) > 0);
    }

    #[test]
    fn the_card_is_not_asked_for_nothing() {
        let (pc, host) = host(true, &[720, 1440]);
        host.start(true);
        until(|| made(&pc) == [720]);
        assert_eq!(pc.cards.load(SeqCst), 0);
    }

    #[test]
    fn what_windows_forbids_is_said_and_tried_again() {
        let (pc, host) = host(true, &[720]);
        pc.forbids.store(true, SeqCst);
        host.start(true);
        until(|| pc.tries.load(SeqCst) == 3);
        // Not for ever.
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(pc.tries.load(SeqCst), 3);
        // Someone looks at the page.
        assert_eq!(host.view(&[]).problem.as_deref(), Some("No."));
        until(|| pc.tries.load(SeqCst) >= 4);
        pc.forbids.store(false, SeqCst);
        until(|| host.view(&[]).problem.is_none());
        assert_eq!(pc.there.load(SeqCst), 1);
    }

    #[test]
    fn a_part_that_is_gone_is_said() {
        let (pc, host) = host(false, &[720]);
        host.start(true);
        let view = host.view(&[]);
        assert_eq!((view.on, view.installed, view.problem.as_deref()), (true, false, Some(MISSING)));
        assert!(!host.room.allowed() && made(&pc).is_empty());
        host.switch(false, false).unwrap();
        host.switch(true, true).unwrap();
        until(|| made(&pc) == [720]);
        assert!(host.view(&[]).problem.is_none() && host.room.allowed());
    }

    #[test]
    fn a_second_process_that_falls_over_is_not_started_for_ever() {
        let (_pc, host) = host(true, &[720]);
        host.start(true);
        for _ in 0..3 {
            use_it(&host)(false, Duration::from_millis(5));
            assert!(!host.room.using());
        }
        host.used(Size::P720, |_, _| -> io::Result<Nothing> { panic!("it rests") });
        std::thread::sleep(Duration::from_millis(160));
        // Apps that only look for a moment are no fault.
        for _ in 0..5 {
            use_it(&host)(true, Duration::from_millis(5));
        }
        let last = use_it(&host);
        assert!(host.room.using());
        last(true, Duration::from_millis(5));
    }

    #[test]
    fn one_that_ends_at_once_is_let_go() {
        let (_pc, host) = host(true, &[720]);
        host.start(true);
        host.used(Size::P720, |_, ended| {
            std::thread::spawn(move || ended(false, Duration::ZERO));
            Ok(Nothing)
        });
        until(|| !host.room.using());
    }

    #[test]
    fn it_goes_with_tether() {
        let (pc, host) = host(true, &[720]);
        host.start(true);
        until(|| pc.there.load(SeqCst) == 1);
        let _ended = use_it(&host);
        host.stop();
        assert_eq!(pc.there.load(SeqCst), 0);
    }

    /// It sleeps until something happens.
    #[test]
    fn while_it_is_on_nothing_runs() {
        let (pc, host) = host(true, &[720]);
        host.start(true);
        until(|| made(&pc) == [720]);
        std::thread::sleep(Duration::from_millis(50));
        let (news, turns) = (lock(&host.state).news, host.room.turns());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!((lock(&host.state).news, host.room.turns()), (news, turns));
    }

    /// What the real host says in every state that the person can see, in one file. The pages are
    /// tried with just that file (`app/ui-test/camera.js`), so they cannot drift from what is said
    /// here. After a change on purpose: once with TETHER_WRITE_ANSWERS=1.
    #[test]
    fn the_pages_are_tried_with_what_is_really_said() {
        const TABLET: Fingerprint = Fingerprint([2; 32]);
        let named = |phone, name: &str| PairedPhone {
            fingerprint: phone,
            name: name.into(),
            paired_at: 0,
            own: None,
            added_by: None,
        };
        let one = [named(PHONE, "My phone")];
        let two = [named(PHONE, "My phone"), named(TABLET, "My tablet")];
        let lens = |id: &str, front, kind, zoom, sizes: &[u16]| {
            let (least, most) = if kind == LensKind::Auto { (60, 3000) } else { (100, 800) };
            let moves = kind != LensKind::Auto;
            let mut rates: Vec<_> = [15, 24, 30].map(|fps| Rate { fps, most: 2160 }).into();
            // No device of the owner's can do it, but one may.
            rates.extend((kind == LensKind::Main).then_some(Rate { fps: 60, most: 1080 }));
            Lens { id: LensId::new(id).unwrap(), front, kind, zoom, least, most, moves, sizes: sizes.into(), rates }
        };
        let phone = CameraReady {
            on: true,
            seen: 0,
            tablet: false,
            lenses: vec![
                lens("0", false, LensKind::Main, 100, &[360, 540, 720, 1080, 1440, 2160]),
                lens("2", false, LensKind::Wide, 60, &[360, 540, 720, 1080]),
                lens("3", false, LensKind::Tele, 300, &[360, 540, 720, 1080]),
                lens("a", false, LensKind::Auto, 100, &[360, 540, 720, 1080]),
                lens("1", true, LensKind::Front, 100, &[360, 540, 720, 1080]),
            ],
        };
        let mut middle_only = lens("0", false, LensKind::Main, 100, &[360, 540, 720]);
        (middle_only.moves, middle_only.most) = (false, 400);
        middle_only.rates.retain(|rate| [15, 30].contains(&rate.fps));
        let tablet = CameraReady { on: true, seen: 0, tablet: true, lenses: vec![middle_only] };
        let off = |ready: &CameraReady| CameraReady { on: false, ..ready.clone() };
        let said = Arc::new(Mutex::new(Vec::new()));
        let keep = |said: &Mutex<Vec<(String, View)>>, name: &str, view: View| lock(said).push((name.into(), view));
        let say = |name: &str, view| keep(&said, name, view);

        say("this PC cannot", View::default());
        let pc = Arc::new(Pc::default());
        let host = Host::new(CameraKept::default(), pc.clone(), QUICK).unwrap();
        say("off, as it is at first", host.view(&two));
        let (asked, told) = (Arc::downgrade(&host), said.clone());
        *lock(&pc.asks) = Some(Box::new(move || {
            keep(&told, "Windows asks", asked.upgrade().unwrap().view(&[]));
        }));
        host.switch(true, true).unwrap();
        until(|| pc.there.load(SeqCst) == 1);
        say("on, none is paired", host.view(&[]));
        say("on, one is paired and not there", host.view(&one));
        let waits = host.room.waits(PHONE, Some(&off(&phone)));
        say("its own switch is off", host.view(&one));
        let waits = (host.room.waits(PHONE, Some(&phone)), drop(waits)).0;
        say("one, ready", host.view(&one));
        let other = host.room.waits(TABLET, Some(&off(&tablet)));
        say("two, one is off", host.view(&two));

        let ended = use_it(&host);
        say("an app opens it", host.view(&two));
        let call = || host.room.news(PHONE, &phone).filter(|call| call.call != 0);
        until(|| call().is_some());
        let (_, mut line) = host.room.take(PHONE, call().unwrap().call).unwrap();
        assert!(line.take(Packet::Look { turn: 0, front: true, warm: 0 }));
        // A new picture before each, or a slow PC would say that it stands still.
        let live = |line: &mut dyn CameraSink, name: &str| {
            assert!(line.take(Packet::Picture { key: true, data: vec![1] }));
            let view = host.view(&two);
            assert_eq!(view.page.sees, None, "{name}");
            say(name, view);
        };
        live(&mut *line, "in use, the front camera");
        host.room.use_side(PHONE, false);
        live(&mut *line, "in use, all of the picture");
        host.room.zoom(PHONE, 240);
        host.room.drag(PHONE, 0.5, 0.25, true);
        live(&mut *line, "zoomed in and moved");
        assert!(line.take(Packet::Look { turn: 1, front: false, warm: 0 }));
        live(&mut *line, "held upright");
        host.room.use_auto(PHONE, true);
        host.room.zoom(PHONE, 420);
        live(&mut *line, "it switches the lens by itself");
        host.room.use_auto(PHONE, false);
        host.room.use_lens(PHONE, LensId::new("0").unwrap());
        host.room.use_height(PHONE, 2160);
        until(|| host.view(&two).reopen && lock(&host.state).card == Some(true));
        live(&mut *line, "a higher quality during a call");
        host.room.use_rate(PHONE, 60);
        live(&mut *line, "60 pictures a second");
        assert_eq!((host.room.rate(), host.room.quality()), (60, 1080));
        host.room.use_height(PHONE, 2160);
        host.room.use_rate(PHONE, 0);
        drop(line);
        until(|| host.view(&two).page.sees.is_some());
        say("the Wi-Fi dropped", host.view(&two));
        ended(true, Duration::from_secs(9));

        let other = (host.room.waits(TABLET, Some(&tablet)), drop(other)).0;
        say("the tablet was switched on last", host.view(&two));
        let ended = use_it(&host);
        say("the tablet is in use", host.view(&two));
        ended(true, Duration::from_secs(9));
        host.switch(false, false).unwrap();
        say("switched off again", host.view(&two));
        pc.stays.store(true, SeqCst);
        host.remove().unwrap();
        say("removed, one file stays", host.view(&two));
        drop((waits, other));

        // The chosen one has not come since Tether started, or it is an older app by now.
        let (pc, host) = self::host(true, &[360, 720]);
        host.start(true);
        until(|| pc.there.load(SeqCst) == 1);
        let _other = host.room.waits(TABLET, Some(&tablet));
        say("the chosen one is away", host.view(&two));
        let _waits = host.room.waits(PHONE, None);
        say("the chosen one is an older Tether", host.view(&two));
        let (pc, host) = self::host(true, &[720]);
        pc.forbids.store(true, SeqCst);
        host.start(true);
        until(|| host.view(&one).problem.is_some());
        say("Windows forbids it", host.view(&one));
        let (_pc, host) = self::host(false, &[720]);
        host.start(true);
        say("the camera part is gone", host.view(&one));

        let all: Vec<_> = lock(&said).iter().map(|(name, v)| serde_json::json!({ "name": name, "view": v })).collect();
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/ui-test/camera-answers.json");
        if std::env::var_os("TETHER_WRITE_ANSWERS").is_some() {
            let lines: Vec<_> = all.iter().map(|one| format!("  {one}")).collect();
            std::fs::write(file, format!("[\n{}\n]\n", lines.join(",\n"))).unwrap();
        }
        let tried: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(tried.len(), all.len());
        tried.iter().zip(&all).for_each(|(tried, now)| assert_eq!(tried, now));
    }

    #[test]
    fn the_page_gets_one_flat_view() {
        let (_pc, host) = host(true, &[720]);
        let json = serde_json::to_value(host.view(&[])).unwrap();
        let mut names: Vec<_> = json.as_object().unwrap().keys().map(String::as_str).collect();
        names.sort_unstable();
        let all = ["busy", "chosen", "controls", "devices", "installed", "note", "on", "possible", "problem"];
        assert_eq!(names, [&all[..], &["reopen", "sees", "update", "using"]].concat());
        assert_eq!(serde_json::to_value(View::default()).unwrap()["possible"], false);
    }
}
