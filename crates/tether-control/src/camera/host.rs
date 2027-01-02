//! The camera as Windows has it: the switch on this PC, the part that Windows loads, when the
//! camera is made and taken away, and the second process of each app that opens it.
//!
//! Nothing of it runs while the switch is off. While it is on, one thread sleeps until something
//! changes; a second process is there only while an app has the camera open.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, TryLockError, Weak};
use std::time::{Duration, Instant, SystemTime};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Serialize;
use tether_frames::{Ask, Offer, Size, FAST};
use tether_link::camera::CameraKept;
use tether_link::PairedPhone;

use super::record::{self, Over, Studio, Turned, Why};
use super::sound::{Hears, Microphone, NoSound, Source};
use super::{lock, CameraHooks, CameraRoom, Feed, NoPhoto, Page, Saved};

const MISSING: &str = "The camera part is missing. Turn the switch off and on again.";
const NOT_ALLOWED: &str = "Windows did not get permission, so nothing was changed.";
const NOT_ADDED: &str = "The camera part could not be put in place.";
const NOT_UPDATED: &str = "The camera part could not be updated. The camera goes on as before.";
const NOT_REMOVED: &str = "The camera part could not be removed.";
const ONE_FILE: &str = "The camera is gone. One unused file stays until the apps that used the camera are closed.";
const IN_USE: &str = "An app still uses the camera. Close it first.";
const BUSY: &str = "Windows is still asking about the camera.";
const DISK_FULL: &str = "The disk is almost full, so nothing can be recorded.";
const NO_FOLDER: &str = "The folder for recordings cannot be written to. Choose another one in Settings.";
const GONE: &str = "This file is not there any more.";
const SWITCH_FIRST: &str = "Turn on the webcam in Settings first.";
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
    /// A second process for the preview alone. It ends by itself soon after nobody has asked it for a
    /// picture any more.
    fn watch(&self, asks: Asks, ended: Ended) -> io::Result<Arc<dyn Feed>>;
    /// What the person chose for photos and recordings.
    fn wishes(&self) -> Wishes;
    /// The disk and the clock under a recording.
    fn studio(&self) -> Arc<dyn Studio>;
    /// Opens the PC's microphone, on a thread of its own: nothing here waits for it. It is closed when what
    /// is given is dropped. What goes wrong is told to `hears`, and it goes on trying.
    fn microphone(&self, hears: Hears) -> Box<dyn Microphone>;
    /// Which one that would be, as far as Windows says so without opening it. Asked for only while the PC's is
    /// chosen, and seldom.
    fn chosen_microphone(&self) -> Chosen;
}

/// The microphone that is chosen in Windows.
#[derive(Clone, Debug, Default)]
pub struct Chosen {
    /// As Windows calls it. `None`: there is none.
    pub name: Option<String>,
    /// Why it would give nothing.
    pub no: Option<NoSound>,
}

/// Where photos and recordings go, and how a recording is made.
#[derive(Clone, Debug, Default)]
pub struct Wishes {
    pub photos: Folder,
    pub videos: Folder,
    pub turned: Turned,
    pub sound: Source,
}

#[derive(Clone, Debug, Default)]
pub struct Folder {
    /// `None`: the usual one.
    pub chosen: Option<PathBuf>,
    /// It is made when something goes in.
    pub usual: PathBuf,
}

impl Folder {
    /// The chosen one is not there now, as on a disk that was taken out.
    fn gone(&self) -> bool {
        self.chosen.as_ref().is_some_and(|folder| !folder.is_dir())
    }

    /// Where things go now.
    pub fn now(&self) -> &Path {
        self.chosen.as_ref().filter(|folder| folder.is_dir()).unwrap_or(&self.usual)
    }

    /// The usual one by its last two names, "Pictures\Tether"; a chosen one in full.
    fn text(&self) -> String {
        if let Some(chosen) = &self.chosen {
            return chosen.display().to_string();
        }
        let names: Vec<_> = self.usual.iter().collect();
        names[names.len().saturating_sub(2)..].iter().collect::<PathBuf>().display().to_string()
    }
}

/// What the camera gives to be kept.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Shot {
    Photo,
    Video,
}

/// The last thing that was saved.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Last {
    /// For [`Host::path`]: a page never gets a path that it may send back.
    pub id: u64,
    pub kind: Shot,
    /// A small picture, as a `data:` address.
    pub thumb: Option<String>,
}

/// A sentence for each that cannot be done now: its button is off.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cannot {
    pub photo: Option<String>,
    pub record: Option<String>,
    /// For this one a recording goes on, without sound.
    pub sound: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Keep {
    /// To be read by the person, and nothing else.
    photos: String,
    videos: String,
    /// What happens when the phone is turned during a recording: "new" or "same".
    turned: &'static str,
    /// From where the sound of a recording comes: "phone", "pc" or "none".
    sound: &'static str,
    /// With "pc": the name of the microphone that is chosen in Windows.
    mic: Option<String>,
    /// Of "photos" and "videos" those whose chosen folder is not there. They go to the usual one meanwhile.
    gone: Vec<&'static str>,
}

impl Keep {
    fn of(wishes: &Wishes, mic: Option<String>) -> Self {
        let both = [("photos", &wishes.photos), ("videos", &wishes.videos)];
        Self {
            photos: wishes.photos.text(),
            videos: wishes.videos.text(),
            turned: if wishes.turned == Turned::New { "new" } else { "same" },
            sound: wishes.sound.name(),
            mic,
            gone: both.into_iter().filter(|(_, folder)| folder.gone()).map(|(name, _)| name).collect(),
        }
    }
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
    note: Option<String>,
    reopen: bool,
    /// 60 pictures a second are chosen, and the camera part is one that cannot.
    update: bool,
    saved: Option<Last>,
    cannot: Cannot,
    keep: Keep,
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
    /// What Windows said of its microphone counts for so long.
    pub heard_of: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            settle: Duration::from_secs(2),
            again: [Duration::from_secs(10), Duration::from_secs(60)],
            let_go: Duration::from_secs(5),
            short: Duration::from_secs(2),
            rest: Duration::from_secs(5),
            heard_of: Duration::from_secs(3),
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
    /// One second process for the preview alone is enough, however many pages ask.
    watching: Mutex<()>,
    /// What Windows said of its microphone, and when.
    microphone: Mutex<Option<(Instant, Chosen)>>,
}

#[derive(Default)]
struct State {
    on: bool,
    busy: Option<&'static str>,
    problem: Option<String>,
    note: Option<String>,
    saved: Option<Last>,
    /// Of what was saved since Tether runs, the newest last.
    paths: Vec<(u64, PathBuf)>,
    count: u64,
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
            watching: Mutex::new(()),
            microphone: Mutex::default(),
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
        self.mends();
    }

    /// What a crash or a power cut has left of a recording becomes a file that plays.
    fn mends(&self) {
        let (videos, began) = (self.place.wishes().videos, SystemTime::now());
        let mend = move || {
            let mended: usize =
                [videos.chosen, Some(videos.usual)].iter().flatten().map(|f| record::mend(f, began)).sum();
            if mended > 0 {
                log::info!("camera: {mended} recordings that were cut off are mended");
            }
        };
        // Not now: the next time.
        let _ = std::thread::Builder::new().name("camera-mend".into()).spawn(mend);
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
        let (on, busy, note, made) = (state.on, state.busy, state.note.clone(), state.made);
        let saved = state.saved.clone();
        let problem = if missing { Some(MISSING.into()) } else { state.problem.clone().filter(|_| on) };
        drop(state);
        let page = self.room.page(paired, card);
        let fast = self.room.rate() >= FAST as u8;
        let more = |made: Offer| Size::most(quality, card) > made.most || (fast && part == Part::Now && !made.fast);
        let reopen = page.app && made.is_some_and(more);
        let update = on && fast && part == Part::Old;
        let cannot = self.room.cannot();
        // That does not pass by itself, so it is said first.
        let old = self.room.can_photo() == Some(false);
        let photo = if old { Some(NoPhoto::OldPhone.to_string()) } else { cannot.clone() };
        let wishes = self.place.wishes();
        let Chosen { name, no } = if wishes.sound == Source::Pc { self.microphone() } else { Chosen::default() };
        let sound = self.no_sound(&page, wishes.sound, no).map(|no| no.to_string());
        let cannot = Cannot { photo, record: cannot, sound };
        let keep = Keep::of(&wishes, name);
        View { possible: true, on, installed, busy, problem, note, reopen, update, saved, cannot, keep, page }
    }

    fn microphone(&self) -> Chosen {
        let mut known = lock(&self.microphone);
        match &*known {
            Some((at, chosen)) if at.elapsed() < self.times.heard_of => chosen.clone(),
            _ => known.insert((Instant::now(), self.place.chosen_microphone())).1.clone(),
        }
    }

    /// Of the recording that runs, or of the next one. `pc`: what Windows says of its microphone.
    fn no_sound(&self, page: &Page, chosen: Source, pc: Option<NoSound>) -> Option<NoSound> {
        let runs = self.room.hears().filter(|_| page.record.is_some());
        match runs.map_or(chosen, |(source, _)| source) {
            Source::None => None,
            Source::Phone => {
                // While the phone is away the page says just that.
                let waits = page.record.is_some_and(|record| record.waits);
                let now = runs.and_then(|(_, why)| why).filter(|_| !waits);
                self.room.no_phone_sound().or(now)
            }
            Source::Pc => match runs {
                Some((_, why)) => why,
                None => pc,
            },
        }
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
        lock(&self.state).note = stays.then(|| ONE_FILE.into());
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

    fn rests(&self) -> bool {
        lock(&self.state).rest_until.is_some_and(|until| Instant::now() < until)
    }

    /// An app has opened the camera. `start`: its second process. Given up if too many fell over
    /// just now; the camera part has words of its own, and asks again.
    pub fn used<F: Feed + 'static>(
        self: &Arc<Self>,
        takes: impl Into<Ask>,
        start: impl FnOnce(Asks, Ended) -> io::Result<F>,
    ) {
        if self.rests() {
            return;
        }
        let takes = takes.into();
        log::info!("camera: an app asks, {}x{}, {} a second", takes.size.width(), takes.size.height(), takes.fps);
        self.runs(|asks, ended| Ok(Arc::new(start(asks, ended)?) as _), |room, feed| room.open(takes, feed));
    }

    /// A second process, from its start to its end.
    fn runs(
        self: &Arc<Self>,
        start: impl FnOnce(Asks, Ended) -> io::Result<Arc<dyn Feed>>,
        sits: impl FnOnce(&CameraRoom, Arc<dyn Feed>) -> u64,
    ) {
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
            Ok(feed) => *now = App::Is(sits(&self.room, feed)),
            Err(e) => {
                drop(now);
                log::warn!("camera: no second process, {}", e.kind());
                self.ended(false, Duration::ZERO);
            }
        }
    }

    /// What this PC can show.
    fn most(&self) -> Size {
        Size::most(u16::MAX, lock(&self.state).card.unwrap_or(false))
    }

    /// The person turns the camera on or off, whether an app uses it or not.
    pub fn by_hand(&self, on: bool) -> Result<(), String> {
        if on && !self.room.allowed() {
            return Err(SWITCH_FIRST.into());
        }
        lock(&self.state).note = None;
        self.room.by_hand(on, self.most());
        Ok(())
    }

    /// Records the camera's video into a file, or ends that.
    pub fn record(self: &Arc<Self>, on: bool) -> Result<(), String> {
        /// So that what is saved is in the answer already, if the disk is not slow.
        const SAVES: Duration = Duration::from_secs(2);
        if !on {
            self.room.stop_record(SAVES);
            return Ok(());
        }
        if !self.room.allowed() {
            return Err(SWITCH_FIRST.into());
        }
        let (wishes, studio) = (self.place.wishes(), self.place.studio());
        let folder = wishes.videos.now().to_path_buf();
        let cannot = |e: io::Error| {
            log::warn!("camera: nothing can be recorded: {}", e.kind());
            NO_FOLDER.to_string()
        };
        std::fs::create_dir_all(&folder).map_err(cannot)?;
        if studio.space(&folder).is_some_and(|space| space.free < record::LEAST) {
            return Err(DISK_FULL.into());
        }
        lock(&self.state).note = None;
        let host = Arc::downgrade(self);
        let over = move |over| {
            if let Some(host) = host.upgrade() {
                host.recorded(over);
            }
        };
        let order = record::Order { folder, turned: wishes.turned, turn: 0, sound: wishes.sound };
        let microphone = |hears| self.place.microphone(hears);
        self.room.record(order, microphone, studio, self.most(), over).map_err(cannot)?;
        Ok(())
    }

    /// Takes a photo and keeps it. Blocks for some seconds, 80 at most.
    pub fn photo(&self) -> Result<(), String> {
        if !self.room.allowed() {
            return Err(SWITCH_FIRST.into());
        }
        let wishes = self.place.wishes();
        let Saved { path, thumb } = self.room.photo(wishes.photos.now()).map_err(|no| no.to_string())?;
        let thumb = thumb.map(|jpeg| format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)));
        self.keeps(Shot::Photo, path, thumb);
        Ok(())
    }

    fn recorded(&self, over: Over) {
        let why = match over.why {
            Why::Asked => None,
            Why::Alone => Some("No picture came from the phone for a minute, so the recording was ended."),
            Why::DiskFull => Some("The disk is almost full, so the recording was ended."),
            Why::Failed => Some("The recording could not be written to the disk, so it was ended."),
        };
        let length = match over.files.is_empty() {
            true => "Nothing is saved.".into(),
            false => format!("{} is saved.", clock(over.length)),
        };
        if let Some(why) = why {
            lock(&self.state).note = Some(format!("{why} {length}"));
        }
        over.files.into_iter().for_each(|file| self.keeps(Shot::Video, file, None));
    }

    /// Something was saved, and the pages show it. `thumb`: see [`Last`].
    fn keeps(&self, kind: Shot, path: PathBuf, thumb: Option<String>) {
        /// Nobody asks for an older one.
        const PATHS: usize = 20;
        {
            let mut state = lock(&self.state);
            state.count += 1;
            let id = state.count;
            state.saved = Some(Last { id, kind, thumb });
            state.paths.push((id, path));
            if state.paths.len() > PATHS {
                state.paths.remove(0);
            }
        }
        self.place.changed();
    }

    pub fn wishes(&self) -> Wishes {
        self.place.wishes()
    }

    /// Of something that was saved since Tether runs. The error is a sentence for the person.
    pub fn path(&self, id: u64) -> Result<PathBuf, String> {
        let path = lock(&self.state).paths.iter().find(|(n, _)| *n == id).map(|(_, path)| path.clone());
        path.filter(|path| path.is_file()).ok_or(GONE.into())
    }

    /// As [`CameraRoom::preview`], for the pages. With no app there it has a second process of its own, and
    /// that only while somebody asks here.
    pub fn preview(self: &Arc<Self>, after: u32) -> Option<(u32, Vec<u8>)> {
        if self.room.looks() {
            let _one = lock(&self.watching);
            if self.room.looks() && !self.rests() {
                self.runs(|asks, ended| self.place.watch(asks, ended), |room, feed| room.watch(feed));
            }
        }
        self.room.preview(after)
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
            let app = self.room.app() && !ending;
            let part = self.place.part();
            let wish = (on && part != Part::None).then(|| self.offer(part));
            let now = Instant::now();
            let due = if wish == made {
                calm = None;
                None
            } else if app && made.is_some() {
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

/// "41:07", "1:02:03".
fn clock(length: Duration) -> String {
    let all = length.as_secs();
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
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
    use tether_link::camera::{CameraPhones, CameraReady, CameraSink, Can, Lens, LensId, LensKind, Packet, Rate};
    use tether_link::Fingerprint;

    use super::super::mp4::tests::{frame, play_sound};
    use super::super::sound::Heard;
    use super::super::Space;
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
        wishes: Mutex<Wishes>,
        full: Arc<AtomicBool>,
        /// While its microphone listens.
        hears: Mutex<Option<Hears>>,
        microphone: Mutex<Chosen>,
        /// How often Windows was asked for it.
        looked: AtomicU32,
        /// How the second processes for the preview alone are ended.
        watches: Mutex<Vec<Ended>>,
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

        fn watch(&self, _asks: Asks, ended: Ended) -> io::Result<Arc<dyn Feed>> {
            lock(&self.watches).push(ended);
            Ok(Arc::new(Watch))
        }

        fn wishes(&self) -> Wishes {
            lock(&self.wishes).clone()
        }

        fn studio(&self) -> Arc<dyn Studio> {
            Arc::new(Shop(self.full.clone()))
        }

        fn microphone(&self, hears: Hears) -> Box<dyn Microphone> {
            assert!(lock(&self.hears).replace(hears).is_none(), "never two");
            Box::new(Listens(self.clone()))
        }

        fn chosen_microphone(&self) -> Chosen {
            self.looked.fetch_add(1, SeqCst);
            lock(&self.microphone).clone()
        }
    }

    struct Listens(Arc<Pc>);

    impl Microphone for Listens {
        fn shift(&self, _: i64) {}
    }

    impl Drop for Listens {
        fn drop(&mut self) {
            *lock(&self.0.hears) = None;
        }
    }

    struct Shop(Arc<AtomicBool>);

    impl Studio for Shop {
        fn space(&self, _: &Path) -> Option<Space> {
            Some(Space { free: if self.0.load(SeqCst) { 1000 } else { 1 << 40 }, most: None })
        }
        fn time(&self) -> String {
            "2027-01-02 21.40.07".into()
        }
        fn awake(&self, _: Box<dyn Fn() + Send + Sync>) -> Box<dyn std::any::Any> {
            Box::new(())
        }
    }

    struct Watch;

    impl Feed for Watch {
        fn look(&self, _: u8) {}
        fn picture(&self, _: bool, _: &[u8]) {}
        fn show(&self, _: Option<Say>) {}
        fn preview(&self, after: u32) -> Option<(u32, Vec<u8>)> {
            Some((after + 1, vec![b'w']))
        }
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
        heard_of: Duration::from_millis(300),
    };

    fn kept(sizes: &[u16], rates: Vec<Rate>) -> CameraKept {
        let mut phones = CameraPhones::new(CameraKept::default());
        let mut ready = ready(sizes, Can::default());
        ready.lenses[0].rates = rates;
        phones.comes(PHONE, Some(&ready));
        phones.kept().clone()
    }

    fn ready(sizes: &[u16], can: Can) -> CameraReady {
        let lens = Lens {
            id: LensId::new("0").unwrap(),
            front: false,
            kind: LensKind::Main,
            zoom: 100,
            least: 100,
            most: 800,
            moves: true,
            sizes: sizes.into(),
            rates: Vec::new(),
        };
        CameraReady { on: true, lenses: vec![lens], can, ..CameraReady::default() }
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
        assert_eq!((view.installed, view.note), (false, Some(ONE_FILE.into())));
    }

    fn choose_rate(host: &Arc<Host<Arc<Pc>>>, rate: u8) {
        host.room.use_rate(PHONE, rate);
    }

    fn rates(pc: &Pc) -> Vec<bool> {
        lock(&pc.rates).clone()
    }

    #[test]
    fn the_usual_folder_is_named_shortly() {
        let usual = Path::new("home").join("Pictures").join("Tether");
        let folder = |chosen: Option<PathBuf>| Folder { chosen, usual: usual.clone() }.text();
        assert_eq!(Path::new(&folder(None)), Path::new("Pictures").join("Tether"));
        let chosen = Path::new("disk").join("My films").join("of phones");
        assert_eq!(Path::new(&folder(Some(chosen.clone()))), chosen);
        assert_eq!(Folder::default().text(), "");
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

    #[test]
    fn by_hand_there_is_a_second_process_only_while_somebody_looks() {
        let (pc, host) = host(true, &[720]);
        host.start(false);
        assert_eq!(host.by_hand(true), Err(SWITCH_FIRST.into()));
        host.switch(true, false).unwrap();
        assert_eq!(host.preview(0), None);
        host.by_hand(true).unwrap();
        let page = host.view(&[]).page;
        assert_eq!((page.using, page.hand, page.app), (true, true, false));
        assert!(lock(&pc.watches).is_empty(), "nobody has looked yet");
        // Two pages ask at once: one is enough.
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert_eq!(host.preview(4), Some((5, vec![b'w']))));
            }
        });
        assert_eq!(lock(&pc.watches).len(), 1);
        // Nobody looked any more, and it has gone by itself. Then somebody does.
        lock(&pc.watches).remove(0)(true, Duration::from_millis(5));
        assert!(host.room.using() && host.room.preview(0).is_none());
        assert!(host.preview(0).is_some() && lock(&pc.watches).len() == 1);
        // An app gets one of its own, and that is then what the pages see.
        let ended = use_it(&host);
        assert_eq!(host.preview(0), None, "this one gives none");
        ended(true, Duration::from_secs(9));
        assert!(host.preview(0).is_some());
        host.by_hand(false).unwrap();
        assert!(!host.room.using() && host.preview(0).is_none());
        lock(&pc.watches).remove(0)(true, Duration::from_millis(5));
        // One that falls over again and again rests, as one of an app.
        host.by_hand(true).unwrap();
        for _ in 0..3 {
            host.preview(0);
            lock(&pc.watches).remove(0)(false, Duration::ZERO);
        }
        assert!(host.preview(0).is_none() && lock(&pc.watches).is_empty());
    }

    fn told(lens: bool) -> CameraReady {
        let lenses = if lens {
            CameraPhones::new(kept(&[720], Vec::new())).device(PHONE).unwrap().lenses.clone()
        } else {
            vec![]
        };
        CameraReady { on: true, lenses, ..CameraReady::default() }
    }

    /// The phone answers, and its video goes on.
    fn line(host: &Arc<Host<Arc<Pc>>>) -> Box<dyn CameraSink> {
        let ready = told(true);
        let call = || host.room.news(PHONE, &ready).filter(|call| call.call != 0);
        until(|| call().is_some());
        host.room.take(PHONE, call().unwrap().call).unwrap().1
    }

    #[test]
    fn record_gives_a_file_in_the_folder_of_the_person() {
        let usual = tempfile::tempdir().unwrap();
        let (pc, host) = host(true, &[720, 1080]);
        let chosen = usual.path().join("chosen");
        *lock(&pc.wishes) = Wishes {
            videos: Folder { chosen: Some(chosen.clone()), usual: usual.path().join("Tether") },
            turned: Turned::Same,
            ..Wishes::default()
        };
        assert_eq!((host.record(true), host.photo()), (Err(SWITCH_FIRST.into()), Err(SWITCH_FIRST.into())));
        host.start(true);
        let _waits = host.room.waits(PHONE, Some(&told(true)));
        let json = |host: &Host<_>| serde_json::to_value(host.view(&[])).unwrap();
        let videos = chosen.display().to_string();
        let keep = serde_json::json!({ "photos": "", "videos": videos, "turned": "same", "sound": "phone", "mic": null, "gone": ["videos"] });
        assert_eq!(json(&host)["keep"], keep);
        // This phone's Tether can take no photos and send no sound, and that is said at once.
        let old = NoPhoto::OldPhone.to_string();
        let sound = NoSound::OldPhone.to_string();
        assert_eq!(json(&host)["cannot"], serde_json::json!({ "photo": old, "record": null, "sound": sound }));
        assert_eq!(host.photo(), Err(old));
        pc.full.store(true, SeqCst);
        assert_eq!(host.record(true), Err(DISK_FULL.into()));
        assert!(!host.room.using());
        pc.full.store(false, SeqCst);

        // It turns the camera on, and waits for the first picture.
        host.record(true).unwrap();
        host.record(true).unwrap();
        let view = json(&host);
        assert_eq!(
            (&view["hand"], &view["record"]["waits"], &view["record"]["parts"]),
            (&true.into(), &true.into(), &0.into())
        );
        let mut line = line(&host);
        let plays = |line: &mut dyn CameraSink, many: u32| {
            (0..many).for_each(|i| assert!(line.take(Packet::Picture { key: i == 0, data: frame(i == 0, 720, i) })));
        };
        plays(&mut *line, 30);
        until(|| json(&host)["record"]["parts"] == 1);
        let view = json(&host);
        assert_eq!(host.room.recording(), view["record"]["since"].as_u64());
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64;
        assert!(now - view["record"]["since"].as_u64().unwrap() < 10_000 && view["record"]["waits"] == false);
        // What would need another file stays as it is.
        host.room.use_height(PHONE, 1080);
        host.room.use_rate(PHONE, 60);
        assert_eq!((host.room.quality(), host.room.rate()), (720, 30));
        host.record(false).unwrap();
        // The camera stays on, and the file is in the answer.
        let view = json(&host);
        let saved = serde_json::json!({ "id": 1, "kind": "video", "thumb": null });
        assert_eq!((&view["saved"], &view["record"], &view["hand"]), (&saved, &serde_json::Value::Null, &true.into()));
        let file = usual.path().join("Tether").join("Recording 2027-01-02 21.40.07.mp4");
        assert_eq!((host.path(1), host.path(2)), (Ok(file.clone()), Err(GONE.into())));
        assert!(view["note"].is_null());
        std::fs::remove_file(file).unwrap();
        assert_eq!(host.path(1), Err(GONE.into()));

        // Into the chosen folder, once it is there. Full in the middle: said, and zooming does not take it away.
        std::fs::create_dir(&chosen).unwrap();
        assert_eq!(json(&host)["keep"]["gone"], serde_json::json!([]));
        host.record(true).unwrap();
        pc.full.store(true, SeqCst);
        plays(&mut *line, 3);
        plays(&mut *line, 2);
        until(|| json(&host)["saved"]["id"] == 2);
        host.room.zoom(PHONE, 200);
        let note = "The disk is almost full, so the recording was ended. 00:00 is saved.";
        assert_eq!((json(&host)["note"].as_str(), &json(&host)["record"]), (Some(note), &serde_json::Value::Null));
        assert!(host.path(2).unwrap().starts_with(&chosen) && host.room.using());
        pc.full.store(false, SeqCst);

        // Turned off, or Tether ends: it is ended well first.
        host.record(true).unwrap();
        assert!(json(&host)["note"].is_null());
        plays(&mut *line, 5);
        host.by_hand(false).unwrap();
        until(|| json(&host)["saved"]["id"] == 3);
        assert!(!host.room.using());
        host.record(true).unwrap();
        let mut line = self::line(&host);
        plays(&mut *line, 5);
        host.stop();
        let files =
            |folder: &Path| std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name()).collect::<Vec<_>>();
        assert_eq!(files(&chosen).len(), 3);
        assert!(files(&chosen).iter().all(|name| !name.to_str().unwrap().contains("part")));
    }

    /// What is said of the sound: what was chosen, why there is none, and whether it comes.
    #[test]
    fn a_recording_has_the_sound_that_was_chosen() {
        let usual = tempfile::tempdir().unwrap();
        let (pc, host) = host(true, &[720]);
        let wants = |sound| {
            let videos = Folder { chosen: None, usual: usual.path().into() };
            *lock(&pc.wishes) = Wishes { videos, sound, ..Wishes::default() };
        };
        let says = |sound: &str, no: Option<NoSound>, comes: Option<bool>| {
            let view = serde_json::to_value(host.view(&[])).unwrap();
            let comes = comes.map_or(serde_json::Value::Null, Into::into);
            (&view["keep"]["sound"], &view["cannot"]["sound"], &view["record"]["sound"])
                == (&sound.into(), &no.map(|no| no.to_string()).into(), &comes)
        };
        // What the phone is asked for now.
        let asks = || lock(&host.room.shared.desk).wanted_of(PHONE);
        wants(Source::Phone);
        host.start(true);
        // Its switch is off: that is said, and it is not asked.
        let mute = Can { times: true, mute: true, ..Can::default() };
        let waits = host.room.waits(PHONE, Some(&ready(&[720], mute)));
        assert!(says("phone", Some(NoSound::PhoneOff), None));
        host.record(true).unwrap();
        until(|| asks().is_some());
        assert!(!asks().unwrap().1.sound);
        // It is turned on while the recording waits.
        let can = Can { sound: true, mute: false, ..mute };
        let _waits = (host.room.waits(PHONE, Some(&ready(&[720], can))), drop(waits)).0;
        assert!(says("phone", None, Some(false)));
        let (info, mut line) = host.room.take(PHONE, asks().unwrap().0).unwrap();
        assert!(info.sound);
        let plays = |line: &mut dyn CameraSink, sound: &[u8]| {
            for i in 0..30u32 {
                let time = 9_000_000 + u64::from(i) * 33_333;
                assert!(line.take(Packet::Sound { time: time + 42_667, data: sound.to_vec() }));
                assert!(line.take(Packet::Time(time)));
                assert!(line.take(Packet::Picture { key: i == 0, data: frame(i == 0, 720, i) }));
            }
        };
        plays(&mut *line, &[7; 300]);
        until(|| says("phone", None, Some(true)));
        // A call takes the microphone, and gives it back.
        line.take(Packet::Sound { time: 10_000_000, data: Vec::new() });
        until(|| says("phone", Some(NoSound::PhoneTaken), Some(false)));
        plays(&mut *line, &[7; 300]);
        until(|| says("phone", None, Some(true)));
        // Another choice is for the next one.
        wants(Source::Pc);
        assert!(says("pc", None, Some(true)) && lock(&pc.hears).is_none());
        host.record(false).unwrap();
        // The camera stays on, but the phone need not listen any more.
        assert!(host.room.using() && !asks().unwrap().1.sound);

        *lock(&pc.microphone) = Chosen { name: Some("Headset Microphone".into()), no: Some(NoSound::PcOff) };
        until(|| says("pc", Some(NoSound::PcOff), None));
        let mic = || serde_json::to_value(host.view(&[])).unwrap()["keep"]["mic"].clone();
        assert_eq!(mic(), "Headset Microphone");
        // Windows is asked now and then, and not for every page.
        let (begun, before) = (Instant::now(), pc.looked.load(SeqCst));
        (0..50).for_each(|_| assert_eq!(mic(), "Headset Microphone"));
        assert!(pc.looked.load(SeqCst) - before <= 1 + (begun.elapsed().as_millis() / 300) as u32);
        *lock(&pc.microphone) = Chosen::default();
        until(|| mic().is_null() && says("pc", None, None));
        host.record(true).unwrap();
        assert!(!asks().unwrap().1.sound);
        let hears = |heard| lock(&pc.hears).as_ref().unwrap()(heard);
        hears(Err(NoSound::PcTaken));
        until(|| says("pc", Some(NoSound::PcTaken), Some(false)));
        plays(&mut *line, &[]);
        hears(Ok(Heard { at: Instant::now() - Duration::from_millis(500), shifted: 0, data: vec![7; 300] }));
        until(|| says("pc", None, Some(true)));
        host.record(false).unwrap();
        assert!(lock(&pc.hears).is_none());

        // None wanted: nothing listens, and nothing is said of it.
        wants(Source::None);
        *lock(&pc.microphone) = Chosen { name: None, no: Some(NoSound::PcNone) };
        std::thread::sleep(QUICK.heard_of);
        let before = pc.looked.load(SeqCst);
        host.record(true).unwrap();
        plays(&mut *line, &[7; 300]);
        assert!(says("none", None, Some(false)) && lock(&pc.hears).is_none());
        assert_eq!(pc.looked.load(SeqCst), before);
        assert!(!asks().unwrap().1.sound);
        host.record(false).unwrap();
        let mut films: Vec<_> = std::fs::read_dir(usual.path()).unwrap().map(|e| e.unwrap().path()).collect();
        films.sort();
        let sound = |path: &PathBuf| play_sound(&std::fs::read(path).unwrap()).is_some();
        assert_eq!(films.iter().filter(|path| sound(path)).count(), 2);
    }

    #[test]
    fn a_length_is_read_as_a_clock() {
        let said = [0, 9, 2_467, 3_723, 36_000].map(|s| clock(Duration::from_secs(s)));
        assert_eq!(said, ["00:00", "00:09", "41:07", "1:02:03", "10:00:00"]);
    }

    /// Windows' camera is not in use then, so it may be made anew for a higher quality.
    #[test]
    fn by_hand_the_camera_of_windows_is_free() {
        let (pc, host) = host(true, &[720, 1080]);
        host.start(true);
        until(|| made(&pc) == [720]);
        host.by_hand(true).unwrap();
        host.room.use_height(PHONE, 1080);
        assert!(!host.view(&[]).reopen);
        until(|| made(&pc) == [720, 1080]);
        assert!(host.room.using());
        host.switch(false, false).unwrap();
        assert!(!host.room.using());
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
        let can = Can { photo: true, times: true, ..Can::default() };
        let phone = CameraReady {
            on: true,
            lenses: vec![
                lens("0", false, LensKind::Main, 100, &[360, 540, 720, 1080, 1440, 2160]),
                lens("2", false, LensKind::Wide, 60, &[360, 540, 720, 1080]),
                lens("3", false, LensKind::Tele, 300, &[360, 540, 720, 1080]),
                lens("a", false, LensKind::Auto, 100, &[360, 540, 720, 1080]),
                lens("1", true, LensKind::Front, 100, &[360, 540, 720, 1080]),
            ],
            can,
            ..CameraReady::default()
        };
        let mut middle_only = lens("0", false, LensKind::Main, 100, &[360, 540, 720]);
        (middle_only.moves, middle_only.most) = (false, 400);
        middle_only.rates.retain(|rate| [15, 30].contains(&rate.fps));
        let tablet = CameraReady { on: true, tablet: true, lenses: vec![middle_only], can, ..CameraReady::default() };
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
        host.by_hand(true).unwrap();
        say("turned on by hand", host.view(&two));
        host.by_hand(false).unwrap();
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
        let all = ["app", "busy", "cannot", "chosen", "controls", "devices", "hand", "installed", "keep", "note", "on"];
        let rest = ["possible", "problem", "record", "reopen", "saved", "sees", "update", "using"];
        assert_eq!(names, [&all[..], &rest].concat());
        assert_eq!(serde_json::to_value(View::default()).unwrap()["possible"], false);
    }
}
