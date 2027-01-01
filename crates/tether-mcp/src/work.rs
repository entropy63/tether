//! Carries a call out with the same [`Controller`] that answers the phone. Nothing is
//! written a second time here: a call becomes the commands a phone would send.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value as Json};
use tether_actions::{Call, MediaKey, PhoneKey, Power, TimerThen};
use tether_clip::Store;
use tether_control::{Controller, Machine};
use tether_link::types::{MediaAction, PhoneMedia, TvNote};
use tether_link::{Command, CommandError, Fingerprint, Handler, State, TimerAction};

use crate::desk::{Done, No, Timer, Works};
use crate::lines::unseen;
use crate::{files, texts};

/// The paired phone as the PC sees it now.
#[derive(Clone, Debug, Default)]
pub struct PhoneNow {
    /// `None`: the one that plays, or was heard last.
    pub id: Option<Fingerprint>,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    /// Only while the phone is there to take what is pressed.
    pub media: Option<PhoneMedia>,
}

/// What only the app knows.
pub trait Around: Send + Sync + 'static {
    /// `None`: no phone is paired.
    fn phone(&self) -> Option<PhoneNow>;
    /// The phones that can be rung now.
    fn connected(&self) -> Vec<(Fingerprint, String)>;
    /// Whether clipboard sync, which carries files, is on.
    fn sync_on(&self) -> bool;
    /// `true`: the phone fetches it now. `false`: it waits there for a tap.
    fn send_file(&self, path: &Path) -> Result<bool, String>;
    /// Tether's own folders: nothing in them is ever sent.
    fn own_folders(&self) -> Vec<PathBuf>;
    /// Have the open history looked at. `false` when it is not open.
    fn history(&self, look: &mut dyn FnMut(&Store)) -> bool;
    fn now_ms(&self) -> u64;
}

pub struct Work<M: Machine, A: Around> {
    controller: Arc<Controller<M>>,
    around: A,
    /// The number of the last timer that Claude set.
    timer: Mutex<Option<u64>>,
    /// When Claude last rang the phone.
    rang: Mutex<Option<u64>>,
}

const NO_PHONE: &str = "No phone is paired with this PC.";
const AWAY: &str =
    "The phone is not connected. It is while its clipboard sync or PC camera is on, or Tether is open on it.";
/// The phone rings that long. Claude does not start it again and again.
const BETWEEN_RINGS_MS: u64 = 60_000;
const CANNOT: &str = "This PC cannot do that.";
/// Phones may not either, and for the same reason.
const NOT_NOW: &str = "This PC cannot do that, or not while Tether runs as administrator.";

fn done(line: impl Into<String>) -> Result<Done, No> {
    done_with(line, json!({ "done": true }))
}

fn done_with(line: impl Into<String>, value: Json) -> Result<Done, No> {
    Ok(Done { value, line: Some(line.into()) })
}

fn looked(value: Json) -> Result<Done, No> {
    Ok(Done { value, line: None })
}

/// A name from outside for the list on the PC: one line, and not a long one.
fn short(name: &str) -> String {
    const MOST: usize = 60;
    let clean: String = name.chars().filter(|c| !c.is_control() && !unseen(*c)).collect();
    if clean.chars().count() <= MOST {
        return clean;
    }
    clean.chars().take(MOST).chain(['\u{2026}']).collect()
}

/// Without what this PC cannot tell.
fn told(value: Json) -> Json {
    match value {
        Json::Object(all) => all
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k, told(v)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Json::Array(all) => all.into_iter().map(told).collect::<Vec<_>>().into(),
        other => other,
    }
}

fn place(x: i32, y: i32) -> String {
    format!("{x},{y}")
}

impl<M: Machine, A: Around> Works for Work<M, A> {
    fn carry(&self, call: Call) -> Result<Done, No> {
        match call {
            Call::PcStatus => looked(self.pc()),
            Call::SetVolume { percent, muted } => {
                const NONE: &str = "This PC has no sound output now.";
                let words = loudness("the volume", "the PC", percent, muted);
                let set = percent.map(|percent| Command::SetVolume { percent });
                let mute = muted.map(|muted| Command::SetMuted { muted });
                self.each([set, mute], words, NONE)
            }
            Call::SetMic { percent, muted } => {
                const NONE: &str = "This PC has no microphone now.";
                let words = loudness("the microphone", "the microphone", percent, muted);
                let set = percent.map(|percent| Command::SetMicVolume { percent });
                let mute = muted.map(|muted| Command::SetMicMuted { muted });
                self.each([set, mute], words, NONE)
            }
            Call::SetOutput { id } => {
                const NONE: &str = "There is no such output. pc_status lists the outputs that are there now.";
                let name = self.controller.state().outputs.into_iter().find(|o| o.id == id).ok_or(NONE)?.name;
                self.run(Command::SetOutput { id }, NONE)?;
                done(format!("switched the sound to {}", short(&name)))
            }
            Call::SetAppVolume { id, percent, muted } => {
                const NONE: &str = "There is no such app. pc_status lists the apps with sound.";
                let name = self.mixer().into_iter().find(|a| a.id == id).ok_or(NONE)?.name;
                let name = short(&name);
                let words = loudness(&format!("the volume of {name}"), &name, percent, muted);
                let set = percent.map(|percent| Command::SetAppVolume { id: id.clone(), percent });
                let mute = muted.map(|muted| Command::SetAppMuted { id, muted });
                self.each([set, mute], words, NONE)
            }
            Call::Media(MediaKey::PlayPause) => {
                self.run(Command::PlayPause, CANNOT)?;
                done("pressed play or pause")
            }
            Call::Media(MediaKey::Next) => {
                self.run(Command::NextTrack, CANNOT)?;
                done("skipped to the next track")
            }
            Call::ListApps { name } => {
                let name = name.map(|n| n.to_lowercase());
                let wanted = |app: &str| name.as_ref().is_none_or(|n| app.to_lowercase().contains(n));
                let apps: Vec<Json> = self
                    .apps()?
                    .into_iter()
                    .filter(|a| wanted(&a.name))
                    .map(|a| json!({ "id": a.id, "name": a.name }))
                    .collect();
                looked(json!({ "apps": apps }))
            }
            Call::OpenApp { id } => {
                const NONE: &str = "There is no such app. list_apps lists the apps and their ids.";
                let name = self.apps()?.into_iter().find(|a| a.id == id).ok_or(NONE)?.name;
                let open = Command::OpenApp { id };
                self.controller.run(&open).map_err(|e| match e {
                    CommandError::Invalid => NONE,
                    CommandError::Unavailable => {
                        "Not now: this PC is locked, or it asks the person whether a new phone may pair."
                    }
                    CommandError::Failed => "Windows did not do that.",
                })?;
                done(format!("opened {}", short(&name)))
            }
            Call::SetDisplayScale { percent, screen, keep } => self.scale(percent, screen, keep),
            Call::SetTvMode { on } => {
                self.run(Command::SetTvMode { on }, CANNOT)?;
                done(format!("turned TV mode {}", on_off(on)))
            }
            Call::SetLights { on } => {
                self.run(Command::SetLights { on }, CANNOT)?;
                done(format!("turned the lights {}", on_off(on)))
            }
            Call::PhoneStatus => looked(self.phone()),
            Call::RingPhone => self.ring(),
            Call::StopRinging => self.stop_ringing(),
            Call::PhoneMedia { key, percent, muted } => self.phone_media(key, percent, muted),
            Call::SendFile { path } => self.send(&path),
            Call::Power(power) => {
                let (command, line) = match power {
                    Power::Lock => (Command::Lock, "locked the PC"),
                    Power::Sleep => (Command::Sleep, "let the PC sleep"),
                    Power::Restart => (Command::Restart, "restarted the PC"),
                    Power::ShutDown => (Command::ShutDown, "shut the PC down"),
                };
                self.run(command, CANNOT)?;
                done(line)
            }
            Call::SetTimer { minutes, then } => {
                let then = match then {
                    TimerThen::Sleep => TimerAction::Sleep,
                    TimerThen::ShutDown => TimerAction::ShutDown,
                };
                let number = self.controller.start_timer(minutes, then).map_err(|_| "Windows did not do that.")?;
                {
                    // Of two at once the later one runs.
                    let mut timer = lock(&self.timer);
                    *timer = (*timer).max(Some(number));
                }
                let unit = if minutes == 1 { "minute" } else { "minutes" };
                done(format!("set a timer: {} in {minutes} {unit}", in_words(then)))
            }
            Call::CancelTimer => {
                // By its number: nobody is asked before this, so it never reaches another one.
                let own = *lock(&self.timer);
                if own.is_some_and(|number| self.controller.cancel_timer_of(number)) {
                    return done("cancelled the timer that it had set");
                }
                let why = if self.controller.state().timer.is_some() {
                    "The timer that is running was set by the person, not Claude. Only the person can cancel it, on \
                     the phone."
                } else {
                    "No timer is running."
                };
                looked(json!({ "done": false, "why": why }))
            }
            Call::SearchClipboard { text, most } => {
                let now = self.around.now_ms();
                let found = self.history(|s| texts::search(s, text.as_deref().unwrap_or(""), most as usize, now))?;
                done_with("looked through the clipboard history", json!({ "texts": found }))
            }
            Call::ReadClipboardItem { id } => {
                let text = self.history(|s| texts::read(s, &id))??;
                done_with("read a copied text", text)
            }
        }
    }

    fn power_off(&self) -> Option<&'static str> {
        // One that a phone set in the meantime has another number, and stays.
        let number = lock(&self.timer).take()?;
        self.controller.cancel_timer_of(number).then_some("Claude's timer was cancelled: Power is off for Claude")
    }

    fn timer(&self) -> Option<Timer> {
        let number = (*lock(&self.timer))?;
        let (then, at) = self.controller.timer_of(number)?;
        let at = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        Some(Timer { number, then: in_words(then), at })
    }

    fn cancel_timer(&self, number: u64) -> bool {
        *lock(&self.timer) == Some(number) && self.controller.cancel_timer_of(number)
    }
}

fn in_words(then: TimerAction) -> &'static str {
    match then {
        TimerAction::Sleep => "sleep",
        TimerAction::ShutDown => "shut down",
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// "set the volume to 30" and "unmuted the PC", each if it was asked for.
fn loudness(level: &str, thing: &str, percent: Option<u8>, muted: Option<bool>) -> [Option<String>; 2] {
    let level = percent.map(|p| format!("set {level} to {p}"));
    let muted = muted.map(|m| format!("{} {thing}", if m { "muted" } else { "unmuted" }));
    [level, muted]
}

/// Several changes in one call, one after the other. When one fails, those before it were
/// made all the same: Claude hears that, and the person sees which.
fn in_turn(changes: impl IntoIterator<Item = (impl FnOnce() -> Result<(), No>, String)>) -> Result<Done, No> {
    let mut made: Vec<String> = Vec::new();
    for (change, words) in changes {
        match change() {
            Ok(()) => made.push(words),
            Err(no) if made.is_empty() => return Err(no),
            Err(no) => {
                return Err(No {
                    words: format!("The first change was made, the next one was not. {}", no.words),
                    line: Some(made.join(" and ")),
                })
            }
        }
    }
    done(made.join(" and "))
}

impl<M: Machine, A: Around> Work<M, A> {
    pub fn new(controller: Arc<Controller<M>>, around: A) -> Self {
        Self { controller, around, timer: Mutex::default(), rang: Mutex::default() }
    }

    /// `unknown` are the words for an id that is not listed, and for what is not there.
    fn run(&self, command: Command, missing: &'static str) -> Result<(), No> {
        self.controller.run(&command).map_err(|e| {
            No::from(match e {
                CommandError::Invalid => missing,
                CommandError::Unavailable if missing != CANNOT => missing,
                CommandError::Unavailable => NOT_NOW,
                CommandError::Failed => "Windows did not do that.",
            })
        })
    }

    /// The commands that are there, with the words for each.
    fn each<const N: usize>(
        &self,
        commands: [Option<Command>; N],
        words: [Option<String>; N],
        missing: &'static str,
    ) -> Result<Done, No> {
        let all = commands.into_iter().flatten().zip(words.into_iter().flatten());
        in_turn(all.map(|(command, words)| (move || self.run(command, missing), words)))
    }

    /// The apps that have sound, as the phone's mixer shows them.
    fn mixer(&self) -> Vec<tether_link::types::MixerApp> {
        let nobody = Fingerprint([0; 32]);
        self.controller.mixer_wait(nobody, 0, Duration::ZERO, &|| false).flatten().map(|m| m.apps).unwrap_or_default()
    }

    fn apps(&self) -> Result<Vec<tether_link::types::AppEntry>, No> {
        match self.controller.apps(Fingerprint([0; 32]), 0) {
            None => Err(NOT_NOW.into()),
            Some(None) => Err("The list of apps is not ready yet. Try again in a moment.".into()),
            Some(Some(list)) => Ok(list.apps),
        }
    }

    fn pc(&self) -> Json {
        let State { volume, muted, outputs, projection, lights, tv_mode, timer, scales, mic, tv_note, .. } =
            self.controller.state();
        let screens: Vec<Json> = scales
            .iter()
            .map(|s| {
                json!({
                    "screen": place(s.x, s.y),
                    "main": (s.x, s.y) == (0, 0),
                    "scale": s.percent,
                    "recommended": s.recommended,
                    "choices": s.choices,
                    "goes_back_in_seconds": s.undo.map(|u| u.secs),
                })
            })
            .collect();
        let sounds: Vec<Json> = self
            .mixer()
            .into_iter()
            .map(|a| json!({ "id": a.id, "name": a.name, "volume": a.volume, "muted": a.muted, "playing": a.playing }))
            .collect();
        let mut load = serde_json::to_value(self.controller.plain_stats()).unwrap_or_default();
        if let Some(load) = load.as_object_mut() {
            // Only for older phones: the same is in `gpus` and `disks`.
            for old in ["gpu_name", "gpu_percent", "gpu_celsius", "disk", "disk_name"] {
                load.remove(old);
            }
        }
        told(json!({
            "name": self.controller.pc_name(),
            "volume": volume,
            "muted": muted,
            "microphone": mic.map(|m| json!({ "level": m.volume, "muted": m.muted })),
            "outputs": outputs,
            "app_volumes": sounds,
            "picture_on": projection,
            "screens": screens,
            "lights": lights,
            "tv_mode": tv_mode,
            "tv_note": tv_note
                .filter(|n| *n == TvNote::SoundMissing)
                .map(|_| "The sound output chosen for TV mode did not appear, so the sound was left alone."),
            "timer": timer.map(|t| json!({ "then": t.then, "seconds_left": t.remaining_secs })),
            "load": load,
        }))
    }

    fn phone(&self) -> Json {
        let Some(phone) = self.around.phone() else { return json!({ "paired": false }) };
        told(json!({
            "paired": true,
            "name": phone.name,
            "connected": phone.connected,
            "battery_percent": phone.battery,
            "charging": phone.battery.map(|_| phone.charging),
            "media": phone.media,
        }))
    }

    fn scale(&self, percent: Option<u16>, screen: Option<String>, keep: bool) -> Result<Done, No> {
        const NONE: &str = "This PC does not say how its screens are scaled.";
        const WITH_IT: &str = "It goes back when the phone no longer shows this screen, also if it is kept.";
        let screens = self.controller.state().scales;
        let note = |x: i32, y: i32| self.controller.is_for_a_phone((x, y)).then_some(WITH_IT);
        let Some(percent) = percent else {
            let back = "There is nothing to keep: no scale was set in the last 15 seconds.";
            screens.iter().find(|s| s.undo.is_some()).ok_or(back)?;
            let note = screens.iter().filter(|s| s.undo.is_some()).find_map(|s| note(s.x, s.y));
            self.run(Command::KeepScale, NOT_NOW)?;
            return done_with("kept the display scale", told(json!({ "done": true, "note": note })));
        };
        let wanted = screen.unwrap_or_else(|| place(0, 0));
        if screens.is_empty() {
            return Err(NONE.into());
        }
        let screen = screens
            .iter()
            .find(|s| place(s.x, s.y) == wanted)
            .ok_or("There is no such screen. pc_status lists the screens.")?;
        if !screen.choices.contains(&percent) {
            let choices: Vec<String> = screen.choices.iter().map(u16::to_string).collect();
            let words = format!("Windows does not offer that for this screen. It offers: {}.", choices.join(", "));
            return Err(No { words, line: None });
        }
        let same = screen.percent == percent;
        self.run(Command::SetScale { x: screen.x, y: screen.y, percent }, NOT_NOW)?;
        let line = format!("set the display scale to {percent}%");
        if keep {
            if let Err(no) = self.run(Command::KeepScale, NOT_NOW) {
                let words =
                    format!("The scale was set, and it goes back in 15 seconds: it could not be kept. {}", no.words);
                return Err(No { words, line: Some(line) });
            }
        }
        let back = !keep && !same;
        let note = note(screen.x, screen.y);
        done_with(line, told(json!({ "done": true, "goes_back_in_seconds": back.then_some(15), "note": note })))
    }

    fn ring(&self) -> Result<Done, No> {
        let phones = self.around.connected();
        if phones.is_empty() {
            return Err(if self.around.phone().is_some() { AWAY } else { NO_PHONE }.into());
        }
        {
            let now = self.around.now_ms();
            let mut rang = lock(&self.rang);
            // The clock can be set back too.
            if rang.is_some_and(|at| now.abs_diff(at) < BETWEEN_RINGS_MS) {
                return Err("The phone was rung less than a minute ago. Wait a minute.".into());
            }
            *rang = Some(now);
        }
        let ids: Vec<Fingerprint> = phones.iter().map(|p| p.0).collect();
        let picked_up = self.controller.ring_all(&ids);
        let named = |ringing: bool| -> Vec<&str> {
            phones.iter().zip(&picked_up).filter(|(_, up)| **up == ringing).map(|(p, _)| p.1.as_str()).collect()
        };
        if !picked_up.contains(&true) {
            return Err(No {
                words: "The phone has not answered. It still rings if it is heard from within a minute.".into(),
                line: Some("tried to ring the phone".into()),
            });
        }
        done_with("rang the phone", json!({ "ringing": named(true), "not_answered": named(false) }))
    }

    fn stop_ringing(&self) -> Result<Done, No> {
        let (taken_back, ringing) = self.controller.take_back_calls();
        if ringing {
            return Err("The phone is ringing already. It stops with Stop on the phone, or by itself after a minute; \
                        the PC cannot stop it."
                .into());
        }
        if !taken_back {
            return looked(json!({ "done": false, "why": "The phone was not being called." }));
        }
        // A phone that got it a moment ago rings, and the PC has not heard of that yet.
        done_with(
            "asked to take back the call to the phone",
            json!({
                "done": true,
                "note": "If the phone rings all the same, it had heard the call already. It stops with Stop on the \
                         phone, or by itself after a minute.",
            }),
        )
    }

    fn phone_media(&self, key: Option<PhoneKey>, percent: Option<u8>, muted: Option<bool>) -> Result<Done, No> {
        let Some(phone) = self.around.phone() else { return Err(NO_PHONE.into()) };
        let press = |action| match phone.id {
            Some(id) => self.controller.phone_media_do_for(id, action),
            None => self.controller.phone_media_do(action),
        };
        let sound = percent.map(|percent| MediaAction::SetVolume { percent });
        let mute = muted.map(|muted| MediaAction::SetMuted { muted });
        let pressed = key.map(|key| match key {
            PhoneKey::PlayPause => (MediaAction::PlayPause, "pressed play or pause on the phone"),
            PhoneKey::Next => (MediaAction::Next, "skipped to the next track on the phone"),
            PhoneKey::Previous => (MediaAction::Previous, "went back a track on the phone"),
        });
        let [loud, quiet] = loudness("the phone's volume", "the phone's media", percent, muted);
        let all = [sound.zip(loud), mute.zip(quiet), pressed.map(|(action, words)| (action, words.to_owned()))];
        in_turn(
            all.into_iter()
                .flatten()
                .map(|(action, words)| (move || press(action).then_some(()).ok_or_else(|| AWAY.into()), words)),
        )
    }

    fn send(&self, path: &str) -> Result<Done, No> {
        if self.around.phone().is_none() {
            return Err(NO_PHONE.into());
        }
        if !self.around.sync_on() {
            return Err(
                "Files go to the phone only while clipboard sync is on. It is turned on in Tether's settings on \
                        the PC, on the page Clipboard."
                    .into(),
            );
        }
        let name = short(path.rsplit(['\\', '/']).next().unwrap_or(path));
        let refused = |words: &str| No {
            words: words.into(),
            // The person should see what was tried.
            line: Some(format!("asked to send {name} to the phone; it was not sent")),
        };
        let file = files::may_send(path, &self.around.own_folders()).map_err(refused)?;
        let true_name = short(&file.file_name().unwrap_or_default().to_string_lossy());
        let now = self.around.send_file(&file).map_err(|words| refused(&words))?;
        let how = if now {
            "The phone fetches it now, or when it is back."
        } else {
            "It is in the phone's clipboard list, to be fetched."
        };
        done_with(format!("sent {true_name} to the phone"), json!({ "done": true, "how": how }))
    }

    fn history<T>(&self, look: impl Fn(&Store) -> T) -> Result<T, No> {
        let mut found = None;
        self.around.history(&mut |store| found = Some(look(store)));
        found.ok_or_else(|| "The clipboard history is not open now.".into())
    }
}
