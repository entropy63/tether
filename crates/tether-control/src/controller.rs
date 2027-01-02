//! The rules behind every command.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use tether_link::camera::{CameraInfo, CameraNo, CameraSink, NoCamera};
use tether_link::downloads::{DownloadsAnswer, DownloadsAsk, DownloadsCard, DownloadsNow};
use tether_link::pad::{PadReply, PadSeat, PadState};
use tether_link::photo::PhotoSink;
use tether_link::screen::{PhoneShape, ScreenAsk, ScreenNo, ScreenSizes, ScreenSource};
use tether_link::server::{FileWork, Paired, WaitAsk, Woken};
use tether_link::song::{Picture, Song, SongNow};
use tether_link::types::{
    AppIcon, AppList, Battery, Blocked, InputEvent, MediaAction, Mixer, PadAsk, PadNo, PhoneMedia, ScaleUndo,
    ScreenScale, Stats, TimerState, TvScreen,
};
use tether_link::{Command, CommandError, Fingerprint, Handler, Projection, State, TimerAction, WakeTarget};

use crate::camera::{self, CameraRoom};
use crate::downloads::{DownloadTimes, Downloads};
use crate::input::Input;
use crate::lights::{self, LightsSetting};
use crate::machine::Machine;
use crate::mixer;
use crate::net;
use crate::pad::Seats;
use crate::phone_media::{Media, PhoneSound};
use crate::phone_song::PhoneSongs;
use crate::ring::{Calls, Look};
use crate::saved::{Saved, SavedFile};
use crate::song::{Players, SongTimes, Songs};
use crate::start_menu::{AppTimes, Shell, StartMenu};
use crate::stats;
use crate::timer::{Check, Timer};

#[path = "tv.rs"]
mod tv;

/// What only the app knows.
pub trait Hooks: Send + Sync + 'static {
    /// Whether the PC's playing of phone sound is paused; `None` when no phone is
    /// chosen for that.
    fn phone_audio_paused(&self) -> Option<bool>;
    fn set_phone_audio_paused(&self, paused: bool) -> Result<(), CommandError>;
    /// Ask the person at the PC whether this phone may pair; blocks until answered.
    /// `name` is the phone's own word for itself. No default: silence is "no".
    fn approve_pairing(&self, name: &str) -> bool;
    /// The same. `becomes` is the name it gets here where another device has `name`.
    fn approve_pairing_as(&self, name: &str, _becomes: Option<&str>) -> bool {
        self.approve_pairing(name)
    }
    /// Whether phones may use the mouse and keyboard at all. The app says no when
    /// someone ran it as administrator, so a phone never types into admin windows.
    fn input_allowed(&self) -> bool {
        true
    }
    /// Answer a clipboard sync message from this paired phone (see `tether-sync`).
    /// `None`: this app does not sync.
    fn sync(&self, _phone: Fingerprint, _body: Value) -> Option<Value> {
        None
    }
    /// Whether this app gives and takes files on a connection of their own.
    fn has_files(&self) -> bool {
        false
    }
    /// Such a connection, for files from this paired phone (`up`) or to it.
    fn files(&self, _phone: Fingerprint, _up: bool) -> Option<FileWork> {
        None
    }
    /// Whether phones may watch the screen now; `None` when this app cannot show it.
    fn screen_allowed(&self) -> Option<bool> {
        None
    }
    /// Start showing the screen. Refuses by itself when not allowed.
    fn screen(&self, _ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        Err(ScreenNo::Unavailable)
    }
    /// The same, for one that asks which phone it is.
    fn screen_for(&self, _phone: Fingerprint, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        self.screen(ask)
    }
    /// Whether a monitor may take the phone's shape; `None` when this PC cannot do that.
    fn match_shape(&self) -> Option<bool> {
        None
    }
    /// Whether this PC takes the shape of a tablet that stands as well.
    fn match_upright(&self) -> bool {
        false
    }
    /// Whether a screen may be given another size while a phone watches it; `None` when this
    /// PC cannot do that.
    fn pc_size(&self) -> Option<bool> {
        None
    }
    /// The sizes that screen can be given.
    fn screen_sizes(&self, _screen: Option<u32>) -> Option<ScreenSizes> {
        None
    }
    /// The viewing that has given the screen with its corner at `at` another shape or size. It does
    /// not wait for anything.
    fn viewing(&self, _at: (i32, i32)) -> Option<u64> {
        None
    }
    /// A phone sets this scale on the screen that such a viewing has. False: that size is over by
    /// now, and the scale is not to be set.
    fn scaled(&self, _at: (i32, i32), _percent: u16) -> bool {
        false
    }
    /// This scale comes back with the screen's own size: another one that a phone had set there
    /// was not kept. False as above.
    fn unkept(&self, _at: (i32, i32), _percent: u16) -> bool {
        false
    }
    /// `set` gives the screen with its corner at `at`, which no viewing has, this scale back. If
    /// another screen has a size for a while, or is just going back, neither spoils the other.
    /// False: it could not be done now.
    fn beside(&self, _at: (i32, i32), _percent: u16, set: &dyn Fn() -> bool) -> bool {
        set()
    }
    /// The PC is about to sleep, restart or shut down because someone asked Tether for it: what a
    /// screen has for a while only goes back first. May take a few seconds.
    fn before_power(&self) {}
    /// The answer to the trial of a shape. `Invalid`: none is on trial.
    fn keep_shape(&self, _keep: bool) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    /// A phone wanted to be the gamepad and could not.
    fn pad_refused(&self, _why: PadNo) {}
    /// A phone paired, connected or left.
    fn phones_changed(&self) {}
    /// What [`Controller::phone_sound`] says has changed.
    fn phone_sound_changed(&self) {}
    /// A timer was set, replaced or cancelled, or it ran out.
    fn timer_changed(&self) {}
}

/// Times, so tests need not wait for them.
#[derive(Clone)]
pub struct Options {
    /// Sleep, restart and shut down wait this long, so the answer reaches the phone.
    pub power_delay: Duration,
    /// The longest that sleep, restart and shut down wait for the screens to go back.
    pub power_wait: Duration,
    /// A timer found later than this after its time is dropped, not run.
    pub too_late: Duration,
    /// The longest single wait of a running timer, so sleep is noticed.
    pub timer_step: Duration,
    /// A held mouse button is let go when its phone says nothing for this long.
    pub input_silence: Duration,
    /// How long a call for a phone ("Find my phone") waits to be picked up.
    pub ring_valid: Duration,
    /// How long [`Controller::ring`] waits to hear that the phone picked up.
    pub pickup_wait: Duration,
    /// How long a phone that collected its media actions still counts as there.
    pub media_linger: Duration,
    /// A media action not collected in this time is dropped.
    pub action_valid: Duration,
    /// How long TV mode waits for its sound output to appear, and how often it looks.
    pub tv_sound_wait: Duration,
    pub tv_sound_step: Duration,
    /// How often the mixer is read while a phone waits for it to change.
    pub mixer_look: Duration,
    /// A display scale set from a phone goes back after this unless it is kept.
    pub scale_keep: Duration,
    /// How long after a phone's last word its gamepad stays plugged in when the link was
    /// lost, so that a short gap does not pause the game.
    pub pad_grace: Duration,
    /// "Allow" for a new device does not count for this long after a phone has used the PC.
    pub allow_after: Duration,
    /// Reading the Start menu and opening apps.
    pub apps: AppTimes,
    /// Listening to the PC's players.
    pub song: SongTimes,
    /// Asking the download manager.
    pub downloads: DownloadTimes,
    pub clock: Arc<dyn Fn() -> SystemTime + Send + Sync>,
    /// A phone as this PC's camera. `None`: this PC cannot do that.
    pub camera: Option<Arc<CameraRoom>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            power_delay: Duration::from_millis(800),
            power_wait: Duration::from_secs(4),
            too_late: Duration::from_secs(60),
            timer_step: Duration::from_secs(10),
            input_silence: Duration::from_secs(3),
            ring_valid: Duration::from_secs(60),
            pickup_wait: Duration::from_secs(3),
            media_linger: Duration::from_secs(5),
            action_valid: Duration::from_secs(5),
            tv_sound_wait: Duration::from_secs(10),
            tv_sound_step: Duration::from_millis(500),
            scale_keep: Duration::from_secs(15),
            mixer_look: Duration::from_millis(500),
            pad_grace: Duration::from_secs(10),
            allow_after: Duration::from_secs(30),
            apps: AppTimes::default(),
            song: SongTimes::default(),
            downloads: DownloadTimes::default(),
            clock: Arc::new(SystemTime::now),
            camera: None,
        }
    }
}

/// How often a wait looks whether the phone's sound was paused.
const AUDIO_LOOK: Duration = Duration::from_millis(500);

#[derive(Default)]
struct Slot {
    /// Bumped by every new or cancelled timer, so an older waiter leaves.
    generation: u64,
    timer: Option<Timer>,
    /// The phone that set it. `None`: it was set on this PC.
    by: Option<Fingerprint>,
}

/// So often, and with such a pause, is a scale put back that could not be at its time.
const UNSCALES: u32 = 60;
const UNSCALE_AGAIN: Duration = Duration::from_millis(500);

/// A display scale that is not kept yet.
struct Undo {
    /// The screen's corner then.
    at: (i32, i32),
    /// What it was before the phone touched it.
    percent: u16,
    until: Instant,
    /// The viewing that had the screen in another size then. It takes the scale with it. `None`: it
    /// was the screen's own size.
    viewing: Option<u64>,
}

struct Inner<M> {
    machine: M,
    hooks: Box<dyn Hooks>,
    options: Options,
    file: SavedFile,
    /// Held while a command or a reading runs, so two phones cannot interleave.
    saved: Mutex<Saved>,
    slot: Mutex<Slot>,
    slot_changed: Condvar,
    /// By [`Inner::key_of`]: another size of one screen moves the corners of others.
    scales: Mutex<HashMap<String, Undo>>,
    /// How often a scale was kept.
    keeps: AtomicU64,
    /// Apart from `saved`, so input never waits for a reading of the state.
    input: Input,
    calls: Arc<Calls>,
    media: Media,
    phone_songs: PhoneSongs,
    /// Each phone's battery as last reported, while Tether runs.
    batteries: Mutex<HashMap<Fingerprint, Battery>>,
    /// Phones whose media can be shown; a copy of the saved list, so that asking
    /// never waits for a reading of the PC.
    able: Mutex<Vec<Fingerprint>>,
    /// Held while the PC is read, so there is one reading at a time. What it brought, and when it
    /// was done.
    reading: Mutex<Option<(Instant, Stats)>>,
    start_menu: StartMenu,
    songs: Songs,
    /// With locks of its own only: what is slow there holds up nothing here.
    downloads: Option<Downloads>,
    pads: Seats,
}

impl<M: Machine> Inner<M> {
    /// What tells the screen with that corner from the others, also when its corner is another.
    fn key_of(&self, at: (i32, i32)) -> String {
        self.machine.screen_key(at.0, at.1).unwrap_or_else(|| format!("{},{}", at.0, at.1))
    }

    /// Where the screen is now that had its corner at `at`. `None`: it is not there any more.
    fn corner_of(&self, key: &str, at: (i32, i32)) -> Option<(i32, i32)> {
        let all: Vec<_> = self.machine.scales().iter().map(|s| (s.x, s.y)).collect();
        // Where Windows tells none of them from the others, only the corner is known.
        let untold = || all.iter().all(|(x, y)| self.machine.screen_key(*x, *y).is_none());
        let by_key = all.iter().copied().find(|at| self.key_of(*at) == key);
        by_key.or_else(|| all.iter().copied().find(|is| *is == at).filter(|_| untold()))
    }

    /// A scale that was not kept goes back, unless the size it was for has gone, and it as well.
    /// False: that could not be done, nor noted for later. It may be just the moment in which the
    /// screens change.
    fn unscale(&self, key: &str, undo: &Undo) -> bool {
        let Some(at) = self.corner_of(key, undo.at) else { return false };
        match (undo.viewing, self.hooks.viewing(at)) {
            (None, None) => self.hooks.beside(at, undo.percent, &|| self.rescale(key, undo)),
            // Not now, but with the screen's own size.
            (None, Some(_)) => self.hooks.unkept(at, undo.percent),
            (was, is) if was != is => true,
            _ => self.hooks.scaled(at, undo.percent) && self.rescale(key, undo),
        }
    }

    fn rescale(&self, key: &str, undo: &Undo) -> bool {
        let at = self.corner_of(key, undo.at);
        at.is_some_and(|(x, y)| self.machine.set_scale(x, y, undo.percent).is_ok())
    }

    /// Have the scale go back at `until` if it is still the same one then, and is not kept. False:
    /// nobody will see to it.
    fn unscale_at(self: &Arc<Self>, key: String, until: Instant) -> bool {
        let waiting = self.clone();
        let wait = move || {
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
            for left in (0..UNSCALES).rev() {
                {
                    let mut pending = lock(&waiting.scales);
                    // A later change has its own wait.
                    let Some(undo) = pending.get(&key).filter(|u| u.until == until) else { return };
                    let done = waiting.unscale(&key, undo);
                    if !done && left == 0 {
                        log::warn!("control: a display scale that nobody kept could not be put back");
                        waiting.rescale(&key, undo);
                    }
                    if done || left == 0 {
                        pending.remove(&key);
                        return;
                    }
                }
                std::thread::sleep(UNSCALE_AGAIN);
            }
        };
        std::thread::Builder::new().name("control-scale".into()).spawn(wait).is_ok()
    }

    /// Have `begin` give a screen another size. A scale of its own size that is not kept yet must
    /// not count as what that size had: it comes back with it, and nobody is asked any more.
    fn with_another_size<T>(self: &Arc<Self>, begin: impl FnOnce() -> T) -> T {
        let (aside, keeps): (Vec<_>, _) = {
            let mut pending = lock(&self.scales);
            (pending.extract_if(|_, undo| undo.viewing.is_none()).collect(), self.keeps.load(Ordering::SeqCst))
        };
        let begun = begin();
        for (key, undo) in aside {
            if self.keeps.load(Ordering::SeqCst) != keeps {
                // Someone has kept it meanwhile.
                break;
            }
            // Its corner may be another one by now.
            let size = self.corner_of(&key, undo.at).filter(|at| self.hooks.viewing(*at).is_some());
            if size.is_some_and(|at| self.hooks.unkept(at, undo.percent)) {
                continue;
            }
            // None has begun, or that of another screen: as if nothing had been.
            let mut pending = lock(&self.scales);
            if let Some(newer) = pending.get_mut(&key) {
                newer.percent = undo.percent;
                continue;
            }
            // Whoever waited for its time has gone if that is over: it was not there then.
            let (until, over) = (undo.until, undo.until <= Instant::now());
            pending.insert(key.clone(), undo);
            drop(pending);
            if over && !self.unscale_at(key.clone(), until) {
                if let Some(undo) = lock(&self.scales).remove(&key) {
                    self.unscale(&key, &undo);
                }
            }
        }
        begun
    }

    /// The screens go back to what they are without a phone, before the PC sleeps or is turned
    /// off. That happens all the same if they do not, or not soon.
    fn before_power(self: &Arc<Self>) {
        self.not_black();
        let ((done, heard), inner) = (channel(), self.clone());
        let started = std::thread::Builder::new().name("control-screens".into()).spawn(move || {
            inner.hooks.before_power();
            let _ = done.send(());
        });
        if started.is_ok() && heard.recv_timeout(self.options.power_wait) == Err(RecvTimeoutError::Timeout) {
            log::warn!("control: the screens take too long to go back; not waiting for them");
        }
    }

    /// The monitors show what is on them again, if they were black.
    fn not_black(&self) {
        if self.machine.black() == Some(true) && self.machine.set_black(false).is_err() {
            log::warn!("control: the screens could not be shown again");
        }
    }

    /// Phones may use the mouse and keyboard now, and with them whatever goes with those.
    fn may_input(&self) -> bool {
        self.machine.has_input() && self.hooks.input_allowed()
    }

    /// Whoever may use the mouse and keyboard can open anything, so opening apps goes
    /// with them.
    fn may_open(&self) -> bool {
        self.machine.has_apps() && self.may_input()
    }

    /// Behind the lock screen nobody sees what starts. And a program could answer the question
    /// that no phone may. Asked right before a start, which counts from here on.
    fn may_start(&self) -> bool {
        self.may_open() && self.machine.input_blocked(false) != Some(Blocked::LockScreen) && self.input.starts_app()
    }

    /// Until this is dropped no phone presses anything here, and what they hold is let go.
    fn rest(&self) -> Rest<'_, M> {
        self.input.rest(&self.machine);
        self.pads.rest();
        Rest(self)
    }
}

/// See [`Inner::rest`].
struct Rest<'a, M: Machine>(&'a Inner<M>);

impl<M: Machine> Drop for Rest<'_, M> {
    fn drop(&mut self) {
        self.0.input.rested();
        self.0.pads.rested();
    }
}

/// The gamepad as one connection of a phone holds it.
struct Seat<M: Machine> {
    inner: Arc<Inner<M>>,
    phone: Fingerprint,
    connection: u64,
}

impl<M: Machine> PadSeat for Seat<M> {
    fn set(&mut self, state: &PadState) -> Result<PadReply, PadNo> {
        let inner = &self.inner;
        inner.pads.set(&inner.machine, inner.may_input(), self.phone, self.connection, state)
    }
    fn quiet(&mut self) -> Result<bool, PadNo> {
        self.inner.pads.quiet(self.inner.may_input(), self.phone, self.connection)
    }
    fn leave(self: Box<Self>) {
        self.inner.pads.leave(self.phone, self.connection);
    }
}

/// The link was lost, unless the seat was left: then there is nothing of it to lose.
impl<M: Machine> Drop for Seat<M> {
    fn drop(&mut self) {
        let grace = self.inner.options.pad_grace;
        if !self.inner.pads.lost(self.phone, self.connection, grace) {
            return;
        }
        let waiting = self.inner.clone();
        let started = std::thread::Builder::new()
            .name("control-pad".into())
            .spawn(move || waiting.pads.wait(&|| waiting.may_input()));
        if started.is_err() {
            self.inner.pads.unwaited();
        }
    }
}

pub struct Controller<M: Machine> {
    inner: Arc<Inner<M>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl<M: Machine> Controller<M> {
    /// `state_file` keeps TV mode, the lights and their setting across restarts.
    pub fn new(machine: M, hooks: impl Hooks, state_file: PathBuf) -> Self {
        Self::with_options(machine, hooks, state_file, Options::default())
    }

    pub fn with_options(machine: M, hooks: impl Hooks, state_file: PathBuf, options: Options) -> Self {
        let file = SavedFile::new(state_file);
        let loaded = file.load();
        let able = Mutex::new(loaded.phone_sound.clone());
        let saved = Mutex::new(loaded);
        let calls = Arc::new(Calls::default());
        let downloads = machine.gopeed().map(|gopeed| {
            let calls = calls.clone();
            Downloads::new(gopeed, options.downloads, move || calls.nudge())
        });
        let inner = Inner {
            machine,
            hooks: Box::new(hooks),
            options,
            file,
            saved,
            slot: Mutex::default(),
            slot_changed: Condvar::new(),
            scales: Mutex::default(),
            keeps: AtomicU64::new(0),
            input: Input::default(),
            calls,
            media: Media::default(),
            phone_songs: PhoneSongs::default(),
            batteries: Mutex::default(),
            able,
            reading: Mutex::default(),
            start_menu: StartMenu::default(),
            songs: Songs::default(),
            downloads,
            pads: Seats::default(),
        };
        let inner = Arc::new(inner);
        if let Some(camera) = &inner.options.camera {
            camera.on_call(camera::while_there(&inner, |inner| inner.calls.nudge()));
        }
        Self { inner }
    }

    pub fn machine(&self) -> &M {
        &self.inner.machine
    }

    /// The download manager, where this PC can have one. Its switch is off until it is set.
    pub fn downloads(&self) -> Option<&Downloads> {
        self.inner.downloads.as_ref()
    }

    /// The "lights on" choice; `None` without SignalRGB.
    pub fn lights_setting(&self) -> Option<LightsSetting> {
        self.inner.machine.has_signalrgb().then(|| lock(&self.inner.saved).lights_setting())
    }

    pub fn set_lights_setting(&self, effect: &str, color: &str) -> Result<(), String> {
        let setting = LightsSetting::new(effect, color)?;
        let mut saved = lock(&self.inner.saved);
        let mut next = saved.clone();
        next.lights = Some(setting);
        self.inner.file.save(&next).map_err(|_| "Could not save the setting. Is the disk full?".to_string())?;
        *saved = next;
        Ok(())
    }

    pub fn cancel_timer(&self) {
        self.forget_timer();
        self.inner.hooks.timer_changed();
    }

    fn forget_timer(&self) {
        let mut slot = lock(&self.inner.slot);
        slot.generation += 1;
        slot.timer = None;
        self.inner.slot_changed.notify_all();
    }

    /// What the timer with this number does and when, if it is still the one that runs.
    pub fn timer_of(&self, number: u64) -> Option<(TimerAction, SystemTime)> {
        let slot = lock(&self.inner.slot);
        slot.timer.filter(|_| slot.generation == number).map(|t| (t.then, t.deadline()))
    }

    /// Cancel the timer with this number from [`Controller::start_timer`], if it is still the
    /// one that runs. `false`: it is not, and nothing was touched.
    pub fn cancel_timer_of(&self, number: u64) -> bool {
        {
            let mut slot = lock(&self.inner.slot);
            if slot.generation != number || slot.timer.is_none() {
                return false;
            }
            slot.generation += 1;
            slot.timer = None;
            self.inner.slot_changed.notify_all();
        }
        self.inner.hooks.timer_changed();
        true
    }

    /// Make a paired phone ring. Blocks for a few seconds at most: `true` when the
    /// phone picked the call up in that time. The call stays for a minute, so a
    /// phone that asks later still rings.
    pub fn ring(&self, phone: Fingerprint) -> bool {
        let id = self.inner.calls.call(phone, (self.inner.options.clock)());
        self.inner.calls.picked_up(phone, id, self.inner.options.pickup_wait)
    }

    /// As [`Controller::ring`], all of them at once: for each whether it picked up.
    pub fn ring_all(&self, phones: &[Fingerprint]) -> Vec<bool> {
        std::thread::scope(|scope| {
            let calls: Vec<_> = phones.iter().map(|id| scope.spawn(move || self.ring(*id))).collect();
            // Every call is waited for, not only the first that is picked up.
            calls.into_iter().map(|call| call.join().unwrap_or(false)).collect()
        })
    }

    /// Take back the calls that no phone has heard yet: whether there was one, and whether
    /// a phone rings already, which it alone can end.
    pub fn take_back_calls(&self) -> (bool, bool) {
        self.inner.calls.take_back((self.inner.options.clock)(), self.inner.options.ring_valid)
    }

    /// The phone whose media sound the PC can control; `None` if no phone ever
    /// said it can.
    pub fn phone_sound(&self) -> Option<PhoneSound> {
        let able = lock(&self.inner.able).clone();
        self.inner.media.choose(&able, self.inner.options.media_linger)
    }

    /// The battery as the phone last said; `None` from an older phone app.
    pub fn phone_battery(&self, phone: Fingerprint) -> Option<Battery> {
        lock(&self.inner.batteries).get(&phone).copied()
    }

    /// The media sound of this one; `None` if it never said it can be controlled.
    pub fn phone_sound_of(&self, phone: Fingerprint) -> Option<PhoneSound> {
        let able = lock(&self.inner.able).contains(&phone);
        able.then(|| self.inner.media.choose(&[phone], self.inner.options.media_linger)).flatten()
    }

    /// What this one plays, with its position as of now and its picture if that is here:
    /// only while the phone is there, and only if the person lets it tell. Whoever asks is
    /// about to show it, so a picture that is missing is asked for;
    /// [`Hooks::phone_sound_changed`] says when it has come.
    pub fn phone_song_of(&self, phone: Fingerprint) -> Option<(Song, Option<Picture>)> {
        if !self.phone_sound_of(phone).is_some_and(|s| s.reachable) {
            return None;
        }
        if self.inner.phone_songs.lacks(phone) {
            self.phone_media_do_for(phone, MediaAction::SongPicture);
        }
        self.inner.phone_songs.of(phone)
    }

    /// Have this one do something. `false` if it is not there to do it.
    pub fn phone_media_do_for(&self, phone: Fingerprint, action: MediaAction) -> bool {
        self.inner.media.push(phone, action, self.inner.options.media_linger)
    }

    /// Have the one of [`Controller::phone_sound`] do something. `false` if it is not there to do it.
    pub fn phone_media_do(&self, action: MediaAction) -> bool {
        self.phone_sound().is_some_and(|s| self.inner.media.push(s.phone, action, self.inner.options.media_linger))
    }

    /// Drop the timer if this phone set it. Whether it did.
    fn forget_timer_of(&self, phone: Fingerprint) -> bool {
        let mut slot = lock(&self.inner.slot);
        if slot.by != Some(phone) || slot.timer.is_none() {
            return false;
        }
        slot.generation += 1;
        slot.timer = None;
        self.inner.slot_changed.notify_all();
        true
    }

    /// The phone was removed: nothing of it stays pressed or waiting, and no timer of it runs.
    pub fn forget_phone(&self, phone: Fingerprint) {
        if self.forget_timer_of(phone) {
            self.inner.hooks.timer_changed();
        }
        self.inner.input.release(&self.inner.machine, phone);
        self.inner.pads.forget(phone);
        self.inner.calls.forget(phone);
        if let Some(camera) = self.camera_room() {
            camera.forget(phone);
        }
        self.inner.media.forget(phone);
        self.inner.phone_songs.forget(phone);
        let mut saved = lock(&self.inner.saved);
        lock(&self.inner.able).retain(|p| *p != phone);
        if saved.phone_sound.contains(&phone) {
            saved.phone_sound.retain(|p| *p != phone);
            self.keep(&saved);
        }
    }

    /// Tether is ending: let go of every held button and wake whoever waits. No
    /// input is taken after this.
    pub fn stop(&self) {
        self.inner.input.close(&self.inner.machine);
        self.inner.pads.close();
        self.inner.not_black();
        // Nobody would be left to take it back.
        for (key, undo) in lock(&self.inner.scales).drain() {
            self.inner.unscale(&key, &undo);
        }
        if let Some(camera) = self.camera_room() {
            camera.stop();
        }
        self.inner.calls.close();
        self.inner.media.close();
        self.inner.phone_songs.close();
        self.inner.songs.close();
        if let Some(downloads) = &self.inner.downloads {
            downloads.close();
        }
    }

    fn camera_room(&self) -> Option<&CameraRoom> {
        self.inner.options.camera.as_deref()
    }

    /// It changes what the person at the PC sees, so it goes with the mouse and keyboard.
    fn may_scale(&self) -> Result<(), CommandError> {
        self.inner.may_input().then_some(()).ok_or(CommandError::Unavailable)
    }

    /// So does the monitor's shape, and it has a switch of its own as well.
    fn match_shape(&self) -> Option<bool> {
        self.may_scale().ok().and_then(|()| self.inner.hooks.match_shape())
    }

    /// The same for a tablet that stands.
    fn match_upright(&self) -> Option<bool> {
        self.match_shape().filter(|_| self.inner.hooks.match_upright())
    }

    /// And another size for the screen, with the same switch.
    fn pc_size(&self) -> Option<bool> {
        self.may_scale().ok().and_then(|()| self.inner.hooks.pc_size())
    }

    /// Whether a phone shows the screen with that corner in another shape or size: then what is
    /// set for it goes back with that.
    pub fn is_for_a_phone(&self, at: (i32, i32)) -> bool {
        self.inner.hooks.viewing(at).is_some()
    }

    fn scales(&self) -> Vec<ScreenScale> {
        let now = self.inner.machine.scales();
        let undo = lock(&self.inner.scales);
        let of = |at| {
            // Mostly there is none, and Windows is not asked which screen it is.
            let undo = if undo.is_empty() { None } else { undo.get(&self.inner.key_of(at)) };
            undo.filter(|u| u.viewing == self.inner.hooks.viewing(at))
        };
        now.into_iter()
            .map(|s| ScreenScale {
                undo: of((s.x, s.y)).map(|u| ScaleUndo {
                    percent: u.percent,
                    secs: u.until.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u8,
                }),
                x: s.x,
                y: s.y,
                percent: s.percent,
                recommended: s.recommended,
                choices: s.choices,
            })
            .collect()
    }

    fn set_scale(&self, at: (i32, i32), percent: u16) -> Result<(), CommandError> {
        self.may_scale()?;
        let inner = &self.inner;
        let now = inner.machine.scales();
        let screen = now.iter().find(|s| (s.x, s.y) == at).ok_or(CommandError::Invalid)?;
        if !screen.choices.contains(&percent) {
            return Err(CommandError::Invalid);
        }
        if screen.percent == percent {
            return Ok(());
        }
        let key = inner.key_of(at);
        let mut pending = lock(&inner.scales);
        let viewing = inner.hooks.viewing(at);
        // What it goes back to is what it was before the first of several changes, all of them for
        // the same size.
        let before = pending.get(&key).filter(|u| u.viewing == viewing).map_or(screen.percent, |u| u.percent);
        if viewing.is_some() {
            let own = pending.get(&key).filter(|u| u.viewing.is_none()).map(|u| u.percent);
            if own.is_some_and(|own| !inner.hooks.unkept(at, own)) || !inner.hooks.scaled(at, percent) {
                return Err(CommandError::Failed);
            }
        }
        inner.machine.set_scale(at.0, at.1, percent)?;
        if percent == before {
            pending.remove(&key);
            return Ok(());
        }
        let until = Instant::now() + inner.options.scale_keep;
        pending.insert(key.clone(), Undo { at, percent: before, until, viewing });
        drop(pending);
        if !inner.unscale_at(key.clone(), until) {
            // Nothing would take it back: take it back now.
            lock(&inner.scales).remove(&key);
            let _ = inner.machine.set_scale(at.0, at.1, before);
            return Err(CommandError::Failed);
        }
        Ok(())
    }

    fn players(&self) -> Players {
        let inner = Arc::downgrade(&self.inner);
        Arc::new(move || inner.upgrade()?.machine.song_source())
    }

    fn app_shell(&self) -> Shell {
        let inner = self.inner.clone();
        Arc::new(move || inner.machine.app_shell())
    }

    /// It can take seconds, so it holds no lock that another command needs. On its own
    /// connection nothing else is answered meanwhile: the phone sends it over that of the
    /// page with the apps, not over Home's.
    fn open_app(&self, id: &str) -> Result<(), CommandError> {
        if !self.inner.may_start() {
            return Err(CommandError::Unavailable);
        }
        let inner = self.inner.clone();
        self.inner.start_menu.open(&self.app_shell(), &self.inner.options.apps, id, move || inner.may_start())
    }

    /// For how long "Allow" for a new device does not count yet, because a phone has just used
    /// this PC. It cannot grow while the question is open: nothing is taken from phones then.
    pub fn allow_in(&self) -> Duration {
        let acted = self.inner.input.acted().max(self.inner.pads.acted());
        acted.map_or(Duration::ZERO, |at| self.inner.options.allow_after.saturating_sub(at.elapsed()))
    }

    /// What the PC can tell without its reader with administrator rights: for everybody who is
    /// not a phone.
    pub fn plain_stats(&self) -> Option<Stats> {
        self.read_stats(false)
    }

    /// `heat`: with the processor's temperature, which has the reader for it started.
    fn read_stats(&self, heat: bool) -> Option<Stats> {
        let machine = &self.inner.machine;
        if !machine.has_stats() {
            return None;
        }
        // First: the reading below takes a while, and the next temperature is read meanwhile.
        let celsius = heat.then(|| machine.cpu_celsius()).flatten();
        // One at a time, and none queued: whoever asks during a reading gets what that one brings.
        // So a phone and the page on this PC can look at the same time.
        let asked = Instant::now();
        let mut last = self.inner.reading.lock().unwrap_or_else(|p| p.into_inner());
        if last.as_ref().is_none_or(|(done, _)| *done < asked) {
            let stats = machine.stats();
            *last = Some((Instant::now(), stats));
        }
        let stats = last.as_ref().map(|(_, stats)| stats.clone())?;
        drop(last);
        Some(stats::tidy(Stats { cpu_celsius: celsius.or(stats.cpu_celsius), ..stats }))
    }

    /// Let go of everything that phones hold with the mouse, the keyboard and the touch
    /// screen, do this, and take their input again: from here on another process may press
    /// what they press.
    pub fn swap_input(&self, change: impl FnOnce()) {
        struct Rested<'a>(&'a Input);
        impl Drop for Rested<'_> {
            fn drop(&mut self) {
                self.0.rested();
            }
        }
        self.inner.input.rest(&self.inner.machine);
        let _rested = Rested(&self.inner.input);
        change();
    }

    /// Whether anything of the Start menu is kept, and how many threads read it (for tests).
    #[doc(hidden)]
    pub fn start_menu_holds(&self) -> (bool, usize) {
        self.inner.start_menu.holds()
    }

    /// Whether the PC's players are listened to, and whether anything is kept of them (for
    /// tests).
    #[doc(hidden)]
    pub fn song_holds(&self) -> (bool, bool) {
        self.inner.songs.holds()
    }

    /// Whether a controller is plugged in, and whether a thread waits for its phone (for
    /// tests).
    #[doc(hidden)]
    pub fn pad_holds(&self) -> (bool, bool) {
        self.inner.pads.holds()
    }

    /// The connection a controller is being plugged in for (for tests).
    #[doc(hidden)]
    pub fn pad_awaited(&self) -> Option<u64> {
        self.inner.pads.awaited()
    }

    /// Whether a pointer move is being spread now (for tests).
    #[doc(hidden)]
    pub fn gliding(&self) -> bool {
        self.inner.input.gliding()
    }

    /// Whether a thread is watching a held button (for tests).
    #[doc(hidden)]
    pub fn watching(&self) -> bool {
        self.inner.input.watching()
    }

    /// As `Command::StartTimer`; gives the number of the new timer.
    pub fn start_timer(&self, minutes: u32, then: TimerAction) -> Result<u64, CommandError> {
        self.start_timer_by(None, minutes, then)
    }

    fn start_timer_by(&self, by: Option<Fingerprint>, minutes: u32, then: TimerAction) -> Result<u64, CommandError> {
        let now = (self.inner.options.clock)();
        let total = Duration::from_secs(u64::from(minutes) * 60);
        let generation = {
            let mut slot = lock(&self.inner.slot);
            slot.generation += 1;
            slot.timer = Some(Timer::new(then, total, now));
            slot.by = by;
            self.inner.slot_changed.notify_all();
            slot.generation
        };
        self.inner.hooks.timer_changed();
        let inner = self.inner.clone();
        std::thread::Builder::new()
            .name("control-timer".into())
            .spawn(move || wait_for_timer(&inner, generation))
            .map(|_| generation)
            .map_err(|_| {
                self.cancel_timer();
                CommandError::Failed
            })
    }

    fn timer_state(&self) -> Option<TimerState> {
        let now = (self.inner.options.clock)();
        let mut slot = lock(&self.inner.slot);
        let timer = slot.timer?;
        if timer.check(now, self.inner.options.too_late) == Check::Overdue {
            log::info!("control: the timer's time passed while the PC slept; dropped");
            slot.generation += 1;
            slot.timer = None;
            self.inner.slot_changed.notify_all();
            drop(slot);
            self.inner.hooks.timer_changed();
            return None;
        }
        Some(timer.state(now))
    }

    /// Run a power action after the answer has gone to the phone.
    fn later(&self, action: fn(&M) -> Result<(), CommandError>) -> Result<(), CommandError> {
        let inner = self.inner.clone();
        std::thread::Builder::new()
            .name("control-power".into())
            .spawn(move || {
                std::thread::sleep(inner.options.power_delay);
                inner.before_power();
                if action(&inner.machine).is_err() {
                    log::warn!("control: Windows refused the power action");
                }
            })
            .map(|_| ())
            .map_err(|_| CommandError::Failed)
    }

    fn keep(&self, saved: &Saved) {
        if let Err(e) = self.inner.file.save(saved) {
            log::warn!("control: state not saved: {}", e.kind());
        }
    }

    /// `id` is a row of the mixer as the phone last saw it.
    fn app_sound(&self, id: &str, volume: Option<u8>, muted: Option<bool>) -> Result<(), CommandError> {
        let machine = &self.inner.machine;
        if !machine.has_mixer() {
            return Err(CommandError::Unavailable);
        }
        // Only an app Windows lists right now is ever handed back to it.
        let sessions = machine.sound_sessions();
        let app = mixer::app_of(&sessions, id).ok_or(CommandError::Invalid)?;
        machine.set_sound_sessions(app, volume, muted)
    }

    fn lights(&self, saved: &mut Saved, on: bool) -> Result<(), CommandError> {
        if !self.inner.machine.has_signalrgb() {
            return Err(CommandError::Unavailable);
        }
        let link = if on { saved.lights_setting().on_link() } else { lights::OFF_LINK.to_string() };
        self.inner.machine.open_lights_link(&link)?;
        saved.lights_on = Some(on);
        self.keep(saved);
        Ok(())
    }
}

fn wait_for_timer<M: Machine>(inner: &Arc<Inner<M>>, generation: u64) {
    let mut slot = lock(&inner.slot);
    loop {
        if slot.generation != generation {
            return;
        }
        let Some(timer) = slot.timer else { return };
        match timer.check((inner.options.clock)(), inner.options.too_late) {
            Check::Wait(left) => {
                let wait = left.min(inner.options.timer_step);
                slot = inner.slot_changed.wait_timeout(slot, wait).unwrap_or_else(|p| p.into_inner()).0;
            }
            Check::Overdue => {
                log::info!("control: the timer's time passed while the PC slept; dropped");
                slot.timer = None;
                drop(slot);
                inner.hooks.timer_changed();
                return;
            }
            Check::Due => {
                slot.timer = None;
                drop(slot);
                log::info!("control: the timer ran out");
                inner.hooks.timer_changed();
                inner.before_power();
                let done = match timer.then {
                    TimerAction::Sleep => inner.machine.sleep(),
                    TimerAction::ShutDown => inner.machine.shut_down(),
                };
                if done.is_err() {
                    log::warn!("control: Windows refused the power action");
                }
                return;
            }
        }
    }
}

impl<M: Machine> Handler for Controller<M> {
    fn sync(&self, phone: Fingerprint, body: Value) -> Option<Value> {
        self.inner.hooks.sync(phone, body)
    }

    fn files(&self, phone: Fingerprint, up: bool) -> Option<FileWork> {
        self.inner.hooks.files(phone, up)
    }

    fn state(&self) -> State {
        let machine = &self.inner.machine;
        let mut saved = lock(&self.inner.saved);
        let volume = machine.volume();
        let projection = machine.projection();
        // Changed on the PC itself (Win+P).
        if let Some(now) = projection {
            self.tv_screen_changed(&mut saved, now);
        }
        let input = self.inner.may_input();
        let screen = self.inner.hooks.screen_allowed();
        State {
            volume: volume.map(|v| v.0),
            muted: volume.map(|v| v.1),
            outputs: machine.outputs(),
            projection,
            // Lights Tether never touched are taken to be on, so they can be turned off.
            lights: machine.has_signalrgb().then(|| saved.lights_on.unwrap_or(true)),
            tv_mode: (projection.is_some() || saved.tv_mode || saved.tv_settings.screen == TvScreen::Keep)
                .then_some(saved.tv_mode),
            timer: self.timer_state(),
            phone_audio_paused: self.inner.hooks.phone_audio_paused(),
            input,
            stats: machine.has_stats(),
            // The server fills this in for the phone that asked.
            ring: None,
            phone_sound: true,
            mixer: machine.has_mixer(),
            modifiers: input,
            smooth: input,
            middle: input,
            p1440: screen.is_some(),
            tv_settings: Some(saved.tv_settings.clone()),
            tv_note: saved.tv_note.filter(|_| saved.tv_mode),
            audio_watch: true,
            screen,
            scales: if input { self.scales() } else { Vec::new() },
            mic: machine.mic(),
            apps: self.inner.may_open(),
            match_shape: screen.and_then(|_| self.match_shape()),
            match_upright: screen.and_then(|_| self.match_upright()),
            pc_size: screen.and_then(|_| self.pc_size()),
            gamepad: input,
            admin_windows: input && machine.admin_windows(),
            // And this, by how that phone came here.
            invite: None,
            song: machine.has_song(),
            // From memory: its pipe is never asked for this.
            downloads: self.inner.downloads.as_ref().map(Downloads::on),
            camera: self.camera_room().map(CameraRoom::allowed),
            // The server fills these in as well.
            camera_chosen: None,
            camera_front: None,
            files: self.inner.hooks.has_files(),
            black: machine.black(),
        }
    }

    fn screen(&self, phone: Fingerprint, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        // Not allowed any more: the picture still comes, of the monitor as it is.
        let may = |shape: &PhoneShape| if shape.upright { self.match_upright() } else { self.match_shape() };
        let shape = ask.shape.filter(|shape| may(shape) == Some(true));
        let size = ask.size.filter(|_| shape.is_none() && self.pc_size() == Some(true));
        let open = || self.inner.hooks.screen_for(phone, &ScreenAsk { shape, size, ..*ask });
        if shape.is_some() || size.is_some() {
            self.inner.with_another_size(open)
        } else {
            open()
        }
    }

    fn screen_sizes(&self, _phone: Fingerprint, screen: Option<u32>) -> Option<ScreenSizes> {
        if self.pc_size() == Some(true) {
            self.inner.hooks.screen_sizes(screen)
        } else {
            None
        }
    }

    fn pad(
        &self,
        phone: Fingerprint,
        connection: u64,
        _ask: &PadAsk,
        paired: Paired,
    ) -> Result<Box<dyn PadSeat>, PadNo> {
        let inner = &self.inner;
        match inner.pads.take(&inner.machine, &|| inner.may_input(), paired, phone, connection) {
            Ok(()) => Ok(Box::new(Seat { inner: inner.clone(), phone, connection })),
            Err(why) => {
                log::info!("control: no gamepad: {why:?}");
                inner.hooks.pad_refused(why);
                Err(why)
            }
        }
    }

    fn input(
        &self,
        phone: Fingerprint,
        connection: u64,
        events: &[InputEvent],
    ) -> Result<Option<Blocked>, CommandError> {
        let inner = &self.inner;
        if !inner.may_input() {
            return Err(CommandError::Unavailable);
        }
        let applied = inner.input.apply(&inner.machine, phone, connection, events);
        // Before the watching, which may return early: nobody else would start it.
        if applied.glide {
            let gliding = inner.clone();
            let started = std::thread::Builder::new()
                .name("control-glide".into())
                .spawn(move || gliding.input.glide(&gliding.machine));
            if started.is_err() {
                inner.input.unglided(&inner.machine);
            }
        }
        if applied.watch {
            let watched = inner.clone();
            let started = std::thread::Builder::new()
                .name("control-held".into())
                .spawn(move || watched.input.watch(&watched.machine, watched.options.input_silence));
            if started.is_err() {
                inner.input.unwatched(&inner.machine);
                return Err(CommandError::Failed);
            }
        }
        applied.result
    }

    fn input_ended(&self, phone: Fingerprint, connection: u64) {
        self.inner.input.ended(&self.inner.machine, phone, connection);
    }

    fn stats(&self) -> Option<Stats> {
        self.read_stats(true)
    }

    fn ringing(&self, phone: Fingerprint) -> Option<u64> {
        let options = &self.inner.options;
        self.inner.calls.ringing(phone, (options.clock)(), options.ring_valid)
    }

    fn wait_ring(&self, phone: Fingerprint, seen: u64, timeout: Duration) -> Option<Option<u64>> {
        let options = &self.inner.options;
        Some(self.inner.calls.wait(phone, seen, timeout, &*options.clock, options.ring_valid))
    }

    fn wait_ring_or_audio(
        &self,
        phone: Fingerprint,
        seen: u64,
        paused: bool,
        timeout: Duration,
    ) -> Option<(Option<u64>, Option<bool>)> {
        let options = &self.inner.options;
        let look = || match self.inner.hooks.phone_audio_paused() {
            now if now != Some(paused) => Look::Now,
            _ => Look::Not(AUDIO_LOOK),
        };
        let ring = self.inner.calls.wait_or(phone, seen, timeout, &*options.clock, options.ring_valid, Some(&look));
        Some((ring, self.inner.hooks.phone_audio_paused()))
    }

    fn wait_all(&self, phone: Fingerprint, ask: &WaitAsk, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<Woken> {
        let options = &self.inner.options;
        // From away there is no camera, and such a wait says nothing about it either.
        let room = self.camera_room().filter(|_| !ask.away);
        let _waits = room.map(|room| room.waits(phone, ask.camera.as_ref()));
        let list = self.inner.downloads.as_ref().zip(ask.downloads);
        let _listens = list.map(|(downloads, _)| downloads.listen());
        let paused = || ask.paused.and_then(|_| self.inner.hooks.phone_audio_paused());
        let done = || list.and_then(|(downloads, mark)| downloads.done(mark));
        let called = || room.zip(ask.camera.as_ref()).and_then(|(room, ready)| room.news(phone, ready));
        let look = || {
            let stands = room.is_some_and(CameraRoom::calls);
            let finished = done().is_some_and(|done| Some(done.mark) != ask.downloads);
            // A phone that went: while a camera is wanted it matters soon whether it is still
            // there, and for one that is gone the download manager is not to be asked any more.
            if paused() != ask.paused || finished || called().is_some() || ((stands || list.is_some()) && gone()) {
                return Look::Now;
            }
            // A finished download and a wanted camera say so by themselves.
            let steps = [
                ask.paused.map(|_| AUDIO_LOOK),
                list.map(|_| options.downloads.signal),
                stands.then_some(camera::LOOK),
            ];
            Look::Not(steps.into_iter().flatten().min().unwrap_or(Duration::MAX))
        };
        let ring = self.inner.calls.wait_or(phone, ask.seen, timeout, &*options.clock, options.ring_valid, Some(&look));
        Some(Woken { ring, paused: paused(), downloads: done(), camera: called() })
    }

    fn downloads_wait(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsNow>> {
        self.inner.downloads.as_ref().map(|d| d.wait(seen, timeout, gone))
    }

    fn downloads_card(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsCard>> {
        self.inner.downloads.as_ref().map(|d| d.card(seen, timeout, gone))
    }

    fn downloads(
        &self,
        phone: Fingerprint,
        connection: u64,
        ask: DownloadsAsk,
        gone: &dyn Fn() -> bool,
    ) -> Option<DownloadsAnswer> {
        self.inner.downloads.as_ref().map(|d| d.act(phone, connection, ask, gone))
    }

    fn downloads_ended(&self, phone: Fingerprint, connection: u64) {
        if let Some(downloads) = &self.inner.downloads {
            downloads.ended(phone, connection);
        }
    }

    fn camera(&self, phone: Fingerprint, call: u64) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
        self.camera_room().ok_or(NoCamera::Off)?.take(phone, call)
    }

    fn camera_chosen(&self, phone: Fingerprint) -> Option<Fingerprint> {
        self.camera_room()?.chosen_for(phone)
    }

    fn camera_front(&self, phone: Fingerprint) -> Option<bool> {
        self.camera_room()?.front(phone)
    }

    fn camera_side(&self, phone: Fingerprint, front: bool) {
        if let Some(camera) = self.camera_room() {
            camera.side(phone, front);
        }
    }

    fn camera_no(&self, phone: Fingerprint, call: u64, why: CameraNo) {
        if let Some(camera) = self.camera_room() {
            camera.says_no(phone, call, why);
        }
    }

    fn camera_photo(&self, phone: Fingerprint, call: u64, photo: u64, _: u64) -> Result<Box<dyn PhotoSink>, NoCamera> {
        self.camera_room().ok_or(NoCamera::Off)?.photo_comes(phone, call, photo)
    }

    fn run_for(&self, phone: Fingerprint, command: &Command) -> Result<(), CommandError> {
        match command {
            Command::StartTimer { minutes, then } if command.is_valid() => {
                self.start_timer_by(Some(phone), *minutes, *then).map(|_| ())
            }
            _ => self.run(command),
        }
    }

    fn run(&self, command: &Command) -> Result<(), CommandError> {
        if !command.is_valid() {
            return Err(CommandError::Invalid);
        }
        if let Command::OpenApp { id } = command {
            return self.open_app(id);
        }
        // Changing the monitor back can take a moment: no lock is held for it.
        if let Command::KeepShape { keep } = command {
            self.may_scale()?;
            return self.inner.hooks.keep_shape(*keep);
        }
        let machine = &self.inner.machine;
        let mut saved = lock(&self.inner.saved);
        let has_sound = || machine.volume().map(|_| ()).ok_or(CommandError::Unavailable);
        let has_mic = || machine.mic().map(|_| ()).ok_or(CommandError::Unavailable);
        match command {
            Command::Sleep => self.later(M::sleep),
            Command::Restart => self.later(M::restart),
            Command::ShutDown => self.later(M::shut_down),
            Command::Lock => {
                // For whoever comes to unlock it.
                self.inner.not_black();
                machine.lock()
            }
            Command::SetBlack { on } => {
                machine.black().ok_or(CommandError::Unavailable)?;
                machine.set_black(*on)
            }
            Command::StartTimer { minutes, then } => self.start_timer(*minutes, *then).map(|_| ()),
            Command::CancelTimer => {
                self.cancel_timer();
                Ok(())
            }
            Command::SetVolume { percent } => has_sound().and_then(|()| machine.set_volume(*percent)),
            Command::SetMuted { muted } => has_sound().and_then(|()| machine.set_muted(*muted)),
            Command::PlayPause => machine.play_pause(),
            Command::NextTrack => machine.next_track(),
            Command::PreviousTrack => machine.previous_track(),
            Command::SetOutput { id } => {
                // By hand: TV mode no longer puts the sound back.
                saved.tv_sound_set = None;
                // Only an id Windows lists right now is ever handed back to it.
                let listed = machine.outputs().into_iter().find(|o| o.id == *id).ok_or(CommandError::Invalid)?;
                machine.set_output(&listed.id)
            }
            Command::SetProjection { mode } => {
                machine.projection().ok_or(CommandError::Unavailable)?;
                machine.set_projection(*mode)?;
                self.tv_screen_changed(&mut saved, *mode);
                Ok(())
            }
            Command::SetLights { on } => {
                // By hand: TV mode no longer puts the lights back.
                saved.tv_lights_set = None;
                self.lights(&mut saved, *on)
            }
            Command::SetTvSettings { screen, lights, sound } => {
                self.tv_choose(&mut saved, *screen, *lights, sound.as_deref())
            }
            Command::SetTvMode { on } => self.tv_mode(&mut saved, *on),
            Command::SetScale { x, y, percent } => self.set_scale((*x, *y), *percent),
            Command::KeepScale => {
                self.may_scale()?;
                let mut pending = lock(&self.inner.scales);
                self.inner.keeps.fetch_add(1, Ordering::SeqCst);
                pending.clear();
                Ok(())
            }
            Command::SetPhoneAudioPaused { paused } => {
                self.inner.hooks.phone_audio_paused().ok_or(CommandError::Unavailable)?;
                self.inner.hooks.set_phone_audio_paused(*paused)
            }
            Command::SetAppVolume { id, percent } => self.app_sound(id, Some(*percent), None),
            Command::SetAppMuted { id, muted } => self.app_sound(id, None, Some(*muted)),
            Command::SetMicVolume { percent } => has_mic().and_then(|()| machine.set_mic_volume(*percent)),
            Command::SetMicMuted { muted } => has_mic().and_then(|()| machine.set_mic_muted(*muted)),
            Command::OpenApp { .. } | Command::KeepShape { .. } => unreachable!("answered above"),
        }
    }

    fn pc_name(&self) -> String {
        self.inner.machine.pc_name()
    }

    fn wake_targets(&self, reached: Ipv4Addr) -> Vec<WakeTarget> {
        net::wake_targets(&self.inner.machine.adapters(), reached)
    }

    fn approve_pairing(&self, name: &str) -> bool {
        self.approve_pairing_as(name, None)
    }

    fn approve_pairing_as(&self, name: &str, becomes: Option<&str>) -> bool {
        // The answer is for the person at the PC. A phone that is paired already must not be able
        // to give it, and Windows cannot tell its clicks from real ones.
        let _rest = self.inner.rest();
        // The person has to see the question.
        self.inner.not_black();
        // No lock is held here: the person may take a while.
        self.inner.hooks.approve_pairing_as(name, becomes)
    }

    fn may_invite(&self) -> bool {
        true
    }

    fn invite_addresses(&self) -> Vec<Ipv4Addr> {
        net::pairing_addresses(&self.inner.machine.adapters())
    }

    fn phone_removed(&self, phone: Fingerprint) {
        self.forget_phone(phone);
    }

    fn phones_changed(&self) {
        self.inner.hooks.phones_changed();
    }

    fn battery(&self, phone: Fingerprint, battery: Option<Battery>) {
        let changed = {
            let mut all = lock(&self.inner.batteries);
            match battery {
                Some(b) => all.insert(phone, b) != Some(b),
                None => all.remove(&phone).is_some(),
            }
        };
        if changed {
            self.inner.hooks.phone_sound_changed();
        }
    }

    fn away_addresses(&self) -> Vec<String> {
        net::away_address(&self.inner.machine.adapters()).map(|ip| ip.to_string()).into_iter().collect()
    }

    fn media_report(&self, phone: Fingerprint, media: PhoneMedia) -> bool {
        let news = self.inner.media.report(phone, media);
        let new_phone = {
            let mut able = lock(&self.inner.able);
            let new = !able.contains(&phone);
            if new {
                able.push(phone);
            }
            new
        };
        if new_phone {
            let mut saved = lock(&self.inner.saved);
            saved.phone_sound.push(phone);
            self.keep(&saved);
        }
        if news || new_phone {
            self.inner.hooks.phone_sound_changed();
        }
        true
    }

    fn phone_song(&self, phone: Fingerprint, song: Option<Song>) {
        if self.inner.phone_songs.report(phone, song) {
            self.inner.hooks.phone_sound_changed();
        }
    }

    fn phone_picture(&self, phone: Fingerprint, picture: Picture) {
        if self.inner.phone_songs.picture(phone, picture) {
            self.inner.hooks.phone_sound_changed();
        }
    }

    fn media_wait(&self, phone: Fingerprint, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<Vec<MediaAction>> {
        let options = &self.inner.options;
        let changed = || self.inner.hooks.phone_sound_changed();
        let (linger, valid) = (options.media_linger, options.action_valid);
        Some(self.inner.media.wait(phone, timeout, linger, valid, gone, &changed))
    }

    fn apps(&self, _phone: Fingerprint, seen: u64) -> Option<Option<AppList>> {
        if !self.inner.may_open() {
            return None;
        }
        self.inner.start_menu.list(&self.app_shell(), &self.inner.options.apps, seen)
    }

    fn app_icons(&self, _phone: Fingerprint, ids: &[String]) -> Option<Vec<AppIcon>> {
        if !self.inner.may_open() {
            return None;
        }
        self.inner.start_menu.icons(&self.app_shell(), &self.inner.options.apps, ids)
    }

    fn mixer_wait(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<Mixer>> {
        let machine = &self.inner.machine;
        if !machine.has_mixer() {
            return None;
        }
        // The sessions are read only here, while a phone has the mixer open.
        let end = Instant::now() + timeout;
        loop {
            let list = mixer::list(&machine.sound_sessions());
            if list.rev != seen {
                return Some(Some(list));
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || gone() {
                return Some(None);
            }
            std::thread::sleep(left.min(self.inner.options.mixer_look));
        }
    }

    fn song_wait(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<SongNow>> {
        let (players, times) = (self.players(), &self.inner.options.song);
        self.inner.machine.has_song().then(|| self.inner.songs.wait(&players, times, seen, timeout, gone))
    }

    fn song_picture(&self, _phone: Fingerprint, id: &str) -> Option<Picture> {
        self.inner.songs.picture(id)
    }
}

impl<M: Machine> Drop for Controller<M> {
    fn drop(&mut self) {
        // Told to nobody: the app is on its way out.
        self.forget_timer();
        self.stop();
    }
}
