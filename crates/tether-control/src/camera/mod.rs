//! The phone as the PC's camera: who is called, what the apps see, and what the person set.
//! [`Desk`] holds the rules; here are the locks, the one thread that waits for times, and the
//! words for the pages (`docs/camera-page.md`). No picture is logged, and none is kept but what the person
//! records ([`record`]).

mod desk;
mod host;
mod mp4;
mod page;
mod photo;
mod rate;
mod record;
mod sound;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(doc)]
use tether_frames::Offer;
use tether_frames::{Ask, Say, Size, Words};
use tether_link::camera::{
    CameraCall, CameraInfo, CameraKept, CameraNo, CameraPhones, CameraReady, CameraSink, CameraView, LensId, NoCamera,
    Packet, Stands, Told, AUTO, FIRST_RATE, WANT_KEY,
};
use tether_link::{Fingerprint, PairedPhone};

use desk::{Desk, Film};
pub use host::{
    Asks, Chosen, Ended, Folder, Host, Keep, Last, Part as CameraPart, Place, SetupNo, Shot, Times, View, Wishes,
};
pub use page::{Controls, Lens, Page, Paired, Part, Record, Zoom};
pub use photo::{NoPhoto, Saved};
pub use record::{Over, Reel, Space, Studio, Turned, Why};
pub use sound::{Heard, Hears, Microphone, NoSound, Source, FRAME, PHONE_LATE, PICTURE_LATE, RATE};

/// One app that has the camera open, or the preview of the pages. None of these may wait for long.
pub trait Feed: Send + Sync {
    /// Quarter turns to the right until the pictures that follow are upright.
    fn look(&self, turn: u8);
    fn picture(&self, key: bool, data: &[u8]);
    /// Words in place of the video, or the video.
    fn show(&self, say: Option<Say>);
    /// For the popup: what the app gets, as a small JPEG, newer than number `after`; 0: the words
    /// that stand there, or the next picture of the video. May wait a second for it. Nothing is made
    /// before it is asked for.
    fn preview(&self, _after: u32) -> Option<(u32, Vec<u8>)> {
        None
    }
    /// How many lines the video has that comes, whatever the app takes. 0: not known yet.
    fn lines(&self) -> u16 {
        0
    }
}

/// What the app does when something changes. Never called with a lock held; may be called from
/// any thread, and must not wait for long.
pub trait CameraHooks: Send + Sync {
    /// To be there again the next time Tether runs.
    fn keep(&self, kept: &CameraKept);
    /// The pages show something else now, and not only another zoom or place.
    fn changed(&self);
}

pub struct CameraRoom {
    shared: Arc<Shared>,
}

struct Shared {
    desk: Mutex<Desk>,
    /// The desk may have something to do, or to tell.
    changed: Condvar,
    feeds: Mutex<Feeds>,
    /// The recording that runs, and its number. Locked before the desk, never while that is.
    film: Mutex<Option<(u64, Arc<record::Film>)>>,
    /// The phone is to send a picture that stands on its own.
    key: AtomicBool,
    hooks: Box<dyn CameraHooks>,
    /// Wakes the waits of the phones.
    nudge: Mutex<Option<Box<dyn Fn() + Send>>>,
    closed: AtomicBool,
    turns: AtomicU64,
    photos: photo::Photos,
}

/// Apart from the desk, and never locked together with it: a picture may take a moment.
struct Feeds {
    all: Vec<Seat>,
    say: Option<Say>,
    turn: u8,
}

struct Seat {
    id: u64,
    /// An app's, and not the preview alone.
    app: bool,
    feed: Arc<dyn Feed>,
}

impl Feeds {
    fn sits(&mut self, id: u64, app: bool, feed: Arc<dyn Feed>) {
        feed.look(self.turn);
        feed.show(self.say);
        self.all.push(Seat { id, app, feed });
    }

    /// What the pages show: what the app that came last gets, or else the preview alone.
    fn seen(&self) -> Option<&Arc<dyn Feed>> {
        let app = self.all.iter().rev().find(|seat| seat.app);
        app.or(self.all.last()).map(|seat| &seat.feed)
    }
}

const AT_FIRST: Option<Say> = Some(Say { words: Words::Starting, tablet: false });

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|p| p.into_inner())
}

/// Everything that the thread tells of when it has changed.
#[derive(PartialEq)]
struct Seen {
    say: Option<Say>,
    call: Option<u64>,
    allowed: bool,
    who: (bool, bool),
    film: Film,
    user: Option<Fingerprint>,
    turn: u8,
    stands: Vec<(Fingerprint, Stands)>,
    kept: CameraKept,
}

impl Seen {
    fn now(desk: &Desk, now: Instant) -> Self {
        Self {
            say: desk.shown(now),
            call: desk.standing(),
            allowed: desk.allowed(),
            who: (desk.hand(), desk.app()),
            film: desk.film(),
            user: desk.user(),
            turn: desk.turn,
            stands: desk.phones.all(now).0,
            kept: desk.phones.kept().clone(),
        }
    }
}

impl CameraRoom {
    /// `kept`: what [`CameraHooks::keep`] got the last time. Off until [`CameraRoom::allow`].
    pub fn new(kept: CameraKept, hooks: impl CameraHooks + 'static) -> std::io::Result<Arc<Self>> {
        let shared = Arc::new(Shared {
            desk: Mutex::new(Desk::new(kept)),
            changed: Condvar::new(),
            feeds: Mutex::new(Feeds { all: Vec::new(), say: AT_FIRST, turn: 0 }),
            film: Mutex::new(None),
            key: AtomicBool::new(false),
            hooks: Box::new(hooks),
            nudge: Mutex::new(None),
            closed: AtomicBool::new(false),
            turns: AtomicU64::new(0),
            photos: photo::Photos::default(),
        });
        let run = shared.clone();
        std::thread::Builder::new().name("control-camera".into()).spawn(move || run.run())?;
        Ok(Arc::new(Self { shared }))
    }

    /// `nudge`: the phones that wait are to look again.
    pub(crate) fn on_call(&self, nudge: impl Fn() + Send + 'static) {
        *lock(&self.shared.nudge) = Some(Box::new(nudge));
    }

    fn change<T>(&self, what: impl FnOnce(&mut Desk, Instant) -> T) -> T {
        self.shared.change(what)
    }

    /// The switch on this PC.
    pub fn allow(&self, on: bool) {
        self.change(|desk, now| desk.allow(on, now));
    }

    pub fn allowed(&self) -> bool {
        lock(&self.shared.desk).allowed()
    }

    /// An app has opened the camera and takes these pictures; a [`Size`] alone is one with 30 a
    /// second. The number for [`CameraRoom::close`].
    pub fn open(&self, takes: impl Into<Ask>, feed: Arc<dyn Feed>) -> u64 {
        let app = self.change(|desk, now| desk.app_opens(takes, now));
        lock(&self.shared.feeds).sits(app, true, feed);
        self.want_key();
        app
    }

    /// The preview alone, for nobody but the pages. It counts as no user of the camera. The number for
    /// [`CameraRoom::close`].
    pub(crate) fn watch(&self, feed: Arc<dyn Feed>) -> u64 {
        let id = lock(&self.shared.desk).number();
        lock(&self.shared.feeds).sits(id, false, feed);
        self.want_key();
        id
    }

    /// It has let go.
    pub fn close(&self, app: u64) {
        lock(&self.shared.feeds).all.retain(|seat| seat.id != app);
        self.change(|desk, now| desk.app_closes(app, now));
    }

    /// Somebody has the camera on: an app or the person.
    pub fn using(&self) -> bool {
        lock(&self.shared.desk).using()
    }

    /// An app has it open.
    pub fn app(&self) -> bool {
        lock(&self.shared.desk).app()
    }

    /// The person turns it on or off. `most`: what this PC can show.
    pub fn by_hand(&self, on: bool, most: Size) {
        self.change(|desk, now| desk.by_hand(on, most, now));
    }

    /// Somebody looks at the preview. `true`: it needs a [`CameraRoom::watch`], since there is no feed to
    /// take it from.
    pub(crate) fn looks(&self) -> bool {
        // Nobody has to wake for it: the time is looked at when it is up.
        let using = {
            let mut desk = lock(&self.shared.desk);
            desk.looks(Instant::now());
            desk.using()
        };
        using && lock(&self.shared.feeds).all.is_empty()
    }

    /// Why there is nothing to photograph or record: a sentence for the person.
    pub fn cannot(&self) -> Option<String> {
        lock(&self.shared.desk).cannot(Instant::now())
    }

    /// A decoder can go on only from a picture that stands on its own.
    pub fn want_key(&self) {
        self.shared.key.store(true, Ordering::SeqCst);
    }

    /// As [`Feed::preview`], of the app that came last. `None` at once if there is none.
    pub fn preview(&self, after: u32) -> Option<(u32, Vec<u8>)> {
        if !self.using() {
            return None;
        }
        let feed = lock(&self.shared.feeds).seen()?.clone();
        feed.preview(after)
    }

    /// How many pictures of the video came in a second, and its lines (0: not known). `None`: there is no
    /// video to be seen now.
    pub fn coming(&self) -> Option<(u16, u16)> {
        let rate = lock(&self.shared.desk).rate(Instant::now())?;
        Some((rate, lock(&self.shared.feeds).seen().map_or(0, |feed| feed.lines())))
    }

    /// The quality the person chose for the lens in use, whatever the app takes: for
    /// [`Size::most`].
    pub fn quality(&self) -> u16 {
        let desk = lock(&self.shared.desk);
        let device = desk.phones.chosen().and_then(|phone| desk.phones.device(phone));
        let chosen = device.and_then(|device| device.height(device.lens()?));
        chosen.unwrap_or(tether_link::camera::FIRST_HEIGHT)
    }

    /// The pictures a second the person chose for the lens in use, whatever the app takes: one of
    /// [`tether_link::camera::RATES`]. "Auto" is up to 30, so it counts as that.
    pub fn rate(&self) -> u8 {
        let desk = lock(&self.shared.desk);
        let device = desk.phones.chosen().and_then(|phone| desk.phones.device(phone));
        let chosen = device.and_then(|device| device.rate(device.lens()?));
        chosen.filter(|rate| *rate != AUTO).unwrap_or(FIRST_RATE)
    }

    /// The most lines that any lens of a known device gives; 0: none is known.
    pub fn largest(&self) -> u16 {
        let desk = lock(&self.shared.desk);
        let lenses = desk.phones.kept().devices.iter().flat_map(|d| &d.lenses);
        lenses.flat_map(|lens| &lens.sizes).copied().max().unwrap_or(0)
    }

    /// For the pages. `card`: as in [`Size::most`].
    pub fn page(&self, paired: &[PairedPhone], card: bool) -> Page {
        let record = lock(&self.shared.film).as_ref().map(|(_, film)| film.now());
        let record = record.map(|now| {
            let record::Now { since, waits, parts, sound, .. } = now;
            Record { since, waits, parts, sound }
        });
        Page::of(&lock(&self.shared.desk), paired, card, record, Instant::now())
    }

    /// The video goes into a file from now on. With nobody using the camera it is turned on by hand.
    /// `microphone` opens the PC's, if the sound is to come from there. `over`: once, when all is written.
    /// `false`: one runs already.
    fn record(
        &self,
        order: record::Order,
        microphone: impl FnOnce(Hears) -> Box<dyn Microphone>,
        studio: Arc<dyn Studio>,
        most: Size,
        over: impl FnOnce(Over) + Send + 'static,
    ) -> std::io::Result<bool> {
        let shared = &self.shared;
        let mut slot = lock(&shared.film);
        let (number, turn) = {
            let mut desk = lock(&shared.desk);
            if desk.film() == Film::Runs {
                return Ok(false);
            }
            (desk.number(), desk.turn)
        };
        let weak = || Arc::downgrade(shared);
        let (key, changed, ended) = (weak(), weak(), weak());
        let hooks = record::Hooks {
            key: Box::new(move || {
                if let Some(shared) = key.upgrade() {
                    shared.key.store(true, Ordering::SeqCst);
                }
            }),
            changed: Box::new(move || {
                if let Some(shared) = changed.upgrade() {
                    shared.hooks.changed();
                }
            }),
            over: Box::new(move |what| {
                let shared = ended.upgrade();
                // By itself: nobody has taken it out of there.
                let own = shared.as_ref().is_some_and(|s| lock(&s.film).take_if(|(n, _)| *n == number).is_some());
                if let Some(shared) = shared.as_ref().filter(|_| own) {
                    shared.change(|desk, now| desk.records(false, Size::P720, now));
                }
                over(what);
                if let Some(shared) = shared {
                    shared.hooks.changed();
                }
            }),
        };
        let source = order.sound;
        let film = record::Film::start(record::Order { turn, ..order }, studio, hooks)?;
        *slot = Some((number, film.clone()));
        {
            let mut desk = lock(&shared.desk);
            desk.sound = source == Source::Phone;
            desk.records(true, most, Instant::now());
        }
        drop(slot);
        if source == Source::Pc {
            let hears = Arc::downgrade(&film);
            film.listens(microphone(Box::new(move |heard| {
                if let Some(film) = hears.upgrade() {
                    film.pc_sound(heard);
                }
            })));
        }
        shared.changed.notify_all();
        self.want_key();
        Ok(true)
    }

    /// Ends the recording, and waits for so long until it is written.
    pub(crate) fn stop_record(&self, patience: Duration) {
        let film = lock(&self.shared.film).as_ref().map(|(_, film)| film.clone());
        self.change(|desk, now| desk.records(false, Size::P720, now));
        if let Some(film) = film {
            film.wait(patience);
        }
    }

    /// Since when it is recorded, in milliseconds since 1970: for the icon beside the clock.
    pub fn recording(&self) -> Option<u64> {
        self.shared.film().map(|film| film.now().since)
    }

    /// Of the recording that runs: from where its sound comes, and why there is none now.
    fn hears(&self) -> Option<(Source, Option<NoSound>)> {
        self.shared.film().map(|film| (film.sound, film.now().silent))
    }

    /// Why the chosen phone would give no sound.
    fn no_phone_sound(&self) -> Option<NoSound> {
        let desk = lock(&self.shared.desk);
        let can = desk.phones.can(desk.phones.chosen()?)?;
        match (can.sound, can.mute) {
            (true, _) => None,
            (_, true) => Some(NoSound::PhoneOff),
            _ => Some(NoSound::OldPhone),
        }
    }

    fn records(&self) -> bool {
        lock(&self.shared.desk).film() == Film::Runs
    }

    /// How often the thread has woken, for a test.
    #[doc(hidden)]
    pub fn turns(&self) -> u64 {
        self.shared.turns.load(Ordering::Relaxed)
    }

    /// Tether ends.
    pub fn stop(&self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        let film = lock(&self.shared.film).as_ref().map(|(_, film)| film.clone());
        self.change(|desk, now| desk.allow(false, now));
        // What a disk does not take in time is mended the next time Tether runs.
        if let Some(film) = film {
            film.wait(Duration::from_secs(3));
        }
    }

    // What the person does on the pages. `phone`: the chosen one they saw; if another one is
    // chosen by now, nothing happens. While it is recorded the device, the quality and the rate stay.

    fn set<T>(&self, phone: Fingerprint, what: impl FnOnce(&mut CameraPhones) -> T) {
        self.change(|desk, now| {
            if desk.phones.chosen() == Some(phone) {
                desk.changing(now, |desk| what(&mut desk.phones));
            }
        });
    }

    /// The caller has looked that it is paired.
    pub fn choose(&self, phone: Fingerprint) {
        if self.records() {
            return;
        }
        self.change(|desk, now| desk.choose(now, |phones| phones.pick(phone)));
    }

    pub fn use_side(&self, phone: Fingerprint, front: bool) {
        self.set(phone, |phones| phones.use_side(phone, front));
    }

    pub fn use_lens(&self, phone: Fingerprint, lens: LensId) {
        self.set(phone, |phones| phones.use_lens(phone, lens));
    }

    pub fn use_height(&self, phone: Fingerprint, height: u16) {
        if self.records() {
            return;
        }
        self.set(phone, |phones| {
            if let Some(lens) = phones.device(phone).and_then(|d| d.lens()).map(|l| l.id) {
                phones.use_height(phone, lens, height);
            }
        });
    }

    /// As [`CameraRoom::rate`], or 0 for "Auto". Too large pictures for that become smaller, and a larger quality
    /// later on brings 30 back: `CameraPhones` sees to both.
    pub fn use_rate(&self, phone: Fingerprint, rate: u8) {
        if self.records() {
            return;
        }
        self.set(phone, |phones| {
            if let Some(lens) = phones.device(phone).and_then(|d| d.lens()).map(|l| l.id) {
                phones.use_rate(phone, lens, rate);
            }
        });
    }

    pub fn use_auto(&self, phone: Fingerprint, on: bool) {
        self.set(phone, |phones| phones.use_auto(phone, on));
    }

    /// Another zoom or place: it changes too often to wake anybody for it. The connection asks
    /// for it by itself.
    fn look(&self, phone: Fingerprint, what: impl FnOnce(&mut Desk)) {
        let mut desk = lock(&self.shared.desk);
        if desk.using() && desk.phones.chosen() == Some(phone) {
            what(&mut desk);
        }
    }

    /// `total`: as the person sees it, in hundredths.
    pub fn zoom(&self, phone: Fingerprint, total: u16) {
        self.look(phone, |desk| {
            let lens = desk.phones.device(phone).and_then(|d| d.lens());
            let zoom = lens.map(|lens| lens.zoom_for(total));
            if let (Some(zoom), Some(view)) = (zoom, desk.phones.view(phone)) {
                desk.phones.look(phone, view.zoomed(zoom));
            }
        });
    }

    /// See "Dragging" in `docs/camera-page.md`.
    pub fn drag(&self, phone: Fingerprint, right: f64, down: f64, begin: bool) {
        self.look(phone, |desk| desk.drag(phone, right, down, begin));
    }

    pub fn middle(&self, phone: Fingerprint) {
        self.look(phone, |desk| {
            if let Some(view) = desk.phones.view(phone) {
                desk.phones.look(phone, CameraView { x: 0, y: 0, ..view });
            }
        });
    }

    // What the phones say: see `Handler`.

    /// A wait of `phone` begins. It ends when this is dropped.
    pub(crate) fn waits(&self, phone: Fingerprint, ready: Option<&CameraReady>) -> Waits {
        self.change(|desk, now| desk.comes(phone, ready, now));
        Waits { shared: self.shared.clone(), phone }
    }

    pub(crate) fn news(&self, phone: Fingerprint, ready: &CameraReady) -> Option<CameraCall> {
        lock(&self.shared.desk).news(phone, ready)
    }

    /// Whether a call stands: then it matters soon whether a phone that waits is still there.
    pub(crate) fn calls(&self) -> bool {
        lock(&self.shared.desk).standing().is_some()
    }

    pub(crate) fn take(&self, phone: Fingerprint, call: u64) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
        let (link, info) = self.change(|desk, now| desk.opens(phone, call, now))?;
        log::info!("camera: a device answers, {} lines", info.height);
        // What it sends first stands on its own anyway.
        self.shared.key.store(false, Ordering::SeqCst);
        let (shared, told) = (self.shared.clone(), Told::new(info));
        Ok((info, Box::new(Line { shared, phone, link, told, begun: Instant::now(), pictures: 0, time: None })))
    }

    pub(crate) fn says_no(&self, phone: Fingerprint, call: u64, why: CameraNo) {
        log::info!("camera: the device says {why:?}");
        self.change(|desk, _| desk.says_no(phone, call, why));
    }

    /// The person chose that on the phone, which need not be the chosen one.
    pub(crate) fn side(&self, phone: Fingerprint, front: bool) {
        self.change(|desk, now| desk.changing(now, |desk| desk.phones.use_side(phone, front)));
    }

    pub(crate) fn chosen_for(&self, phone: Fingerprint) -> Option<Fingerprint> {
        lock(&self.shared.desk).phones.chosen_for(phone)
    }

    pub(crate) fn front(&self, phone: Fingerprint) -> Option<bool> {
        lock(&self.shared.desk).phones.front(phone)
    }

    pub(crate) fn forget(&self, phone: Fingerprint) {
        self.change(|desk, now| desk.forget(phone, now));
    }
}

impl Drop for CameraRoom {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Shared {
    fn change<T>(&self, what: impl FnOnce(&mut Desk, Instant) -> T) -> T {
        let done = what(&mut lock(&self.desk), Instant::now());
        self.changed.notify_all();
        self.ends_film();
        done
    }

    /// The recording ends with what the desk says, whatever it was that ended it.
    fn ends_film(&self) {
        let mut slot = lock(&self.film);
        let film = lock(&self.desk).film();
        if film != Film::Runs {
            if let Some((_, ended)) = slot.take() {
                ended.end(if film == Film::Alone { Why::Alone } else { Why::Asked });
            }
        }
    }

    fn film(&self) -> Option<Arc<record::Film>> {
        lock(&self.film).as_ref().map(|(_, film)| film.clone())
    }

    /// The one thread: sleeps until something is asked or a time is up.
    fn run(&self) {
        let mut desk = lock(&self.desk);
        let mut seen = Seen::now(&desk, Instant::now());
        while !self.closed.load(Ordering::SeqCst) {
            let now = Instant::now();
            desk.tick(now, SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64));
            let new = Seen::now(&desk, now);
            if new != seen {
                drop(desk);
                self.tell(&seen, &new);
                seen = new;
                // It may have moved meanwhile.
                desk = lock(&self.desk);
                continue;
            }
            desk = match desk.next(now) {
                None => self.changed.wait(desk).unwrap_or_else(|p| p.into_inner()),
                Some(at) => {
                    let left = at.saturating_duration_since(now);
                    self.changed.wait_timeout(desk, left).unwrap_or_else(|p| p.into_inner()).0
                }
            };
            self.turns.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn tell(&self, old: &Seen, new: &Seen) {
        if new.film != Film::Runs {
            self.ends_film();
        }
        // The phones first: an app is waiting.
        if new.call != old.call || new.kept.chosen != old.kept.chosen {
            if let Some(nudge) = &*lock(&self.nudge) {
                nudge();
            }
        }
        if new.say != old.say {
            match new.say {
                Some(say) if new.who != (false, false) => log::info!("camera: {:?}", say.words),
                None => log::info!("camera: live"),
                _ => {}
            }
            let mut feeds = lock(&self.feeds);
            feeds.say = new.say;
            feeds.all.iter().for_each(|seat| seat.feed.show(new.say));
        }
        if new.kept != old.kept {
            self.hooks.keep(&new.kept);
        }
        self.hooks.changed();
    }
}

/// A wait of a phone that goes on.
pub(crate) struct Waits {
    shared: Arc<Shared>,
    phone: Fingerprint,
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.shared.change(|desk, now| desk.phones.goes(self.phone, now));
    }
}

/// The connection that carries the video.
struct Line {
    shared: Arc<Shared>,
    phone: Fingerprint,
    link: u64,
    told: Told,
    begun: Instant,
    pictures: u64,
    /// When the next picture was taken, by the phone's clock in microseconds.
    time: Option<u64>,
}

impl CameraSink for Line {
    fn take(&mut self, packet: Packet) -> bool {
        match packet {
            Packet::Picture { key, data } => {
                let (now, time) = (Instant::now(), self.time.take());
                let (counts, other) = {
                    let mut desk = lock(&self.shared.desk);
                    let before = desk.shown(now);
                    (desk.picture(self.link, now), desk.shown(now) != before)
                };
                // While it goes on as it is, nobody has to wake for a picture.
                if other {
                    self.shared.changed.notify_all();
                }
                if counts {
                    self.pictures += 1;
                    lock(&self.shared.feeds).all.iter().for_each(|seat| seat.feed.picture(key, &data));
                    // Into memory, and no further: a slow disk is not to be felt here.
                    if self.shared.film().is_some_and(|film| film.picture(self.link, key, data, time, now)) {
                        self.shared.key.store(true, Ordering::SeqCst);
                    }
                }
                counts
            }
            Packet::Look { turn, .. } => {
                let counts = self.shared.change(|desk, _| {
                    let counts = desk.counts(self.link);
                    if counts {
                        desk.turn = turn;
                    }
                    counts
                });
                if counts {
                    let mut feeds = lock(&self.shared.feeds);
                    feeds.turn = turn;
                    feeds.all.iter().for_each(|seat| seat.feed.look(turn));
                    drop(feeds);
                    if let Some(film) = self.shared.film() {
                        film.look(turn);
                    }
                }
                counts
            }
            Packet::Beat => true,
            // Of the picture that comes next, if it does.
            Packet::Time(time) => {
                self.time = Some(time);
                lock(&self.shared.desk).counts(self.link)
            }
            Packet::Sound { time, data } => {
                let counts = lock(&self.shared.desk).counts(self.link);
                if let Some(film) = self.shared.film().filter(|_| counts) {
                    film.phone_sound(time, data);
                }
                counts
            }
            Packet::NoPhoto { photo, why } => {
                self.shared.photos.no(self.phone, photo, why);
                true
            }
            Packet::End(why) => {
                log::info!("camera: the device ends it: {why:?}");
                self.shared.change(|desk, _| desk.ended(self.link, why));
                false
            }
        }
    }

    fn say(&mut self) -> Option<Vec<u8>> {
        let (call, info) = {
            let desk = lock(&self.shared.desk);
            desk.wanted_of(self.phone).filter(|_| desk.counts(self.link))?
        };
        let mut says = self.told.say(info, Instant::now());
        if self.shared.key.swap(false, Ordering::SeqCst) {
            says.push(WANT_KEY);
        }
        if let Some(ask) = self.shared.photos.say(self.phone, call) {
            lock(&self.shared.desk).photo(Instant::now());
            says.extend(ask.to_bytes());
        }
        Some(says)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        log::info!("camera: over after {} s, {} pictures", self.begun.elapsed().as_secs(), self.pictures);
        let counted = self.shared.change(|desk, now| {
            let counted = desk.counts(self.link);
            desk.closed(self.link, now);
            counted
        });
        if let Some(film) = self.shared.film().filter(|_| counted) {
            film.cut();
        }
    }
}

/// How often a wait looks while a call stands.
pub(crate) const LOOK: Duration = Duration::from_millis(200);

/// For [`CameraRoom::on_call`]: does nothing once `what` is gone.
pub(crate) fn while_there<T: Send + Sync + 'static>(what: &Arc<T>, act: fn(&T)) -> impl Fn() + Send + 'static {
    let what: Weak<T> = Arc::downgrade(what);
    move || {
        if let Some(what) = what.upgrade() {
            act(&what);
        }
    }
}
