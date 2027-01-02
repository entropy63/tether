//! Phone control: pairing, the list of paired phones, the listener, and "Find my
//! phone".
//!
//! The listener exists only while a pairing code is showing or being answered, or a
//! phone is paired and the firewall rule is there (without the rule Windows would
//! ask with its own pop-up and could make a wider one). A code works only while the
//! Phones page is on screen, and a phone that shows it still needs the person's yes.
//! A paired phone can show a code of its own (see `tether-link`): that one and its question
//! are the phone's, and nothing here shows, answers or closes them.
//! Nothing here logs a key, a secret or a code.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State, Window, WindowEvent};
use tether_clip::Protector;
use tether_control::admin::{AdminSays, AdminSwitch, Around};
use tether_control::approval::{Approval, ANSWER_TIME};
use tether_control::heat::{DriverInstall, HeatSwitch, HeatView, InstallSays};
use tether_control::{
    admin_helper, driver_setup, firewall, heat_reader, net, public_network, run_as_administrator, Controller, Hooks,
    LightsSetting, Machine, Options, PadSays, SystemMachine,
};
use tether_core::StatusKind;
use tether_link::screen::{ScreenAsk, ScreenNo, ScreenSizes, ScreenSource};
use tether_link::server::FileWork;
use tether_link::song::{Picture, Song};
use tether_link::types::{MediaAction, PadNo, PhoneMedia, TvLights, TvNote, TvScreen, TvSound};
use tether_link::{
    shown, CommandError, Fingerprint, Handler, Identity, NameNo, PairedPhone, PhoneStore, Server, ServerOptions,
    MAX_PHONES,
};
use tether_win::Dpapi;

#[cfg(windows)]
use crate::camera;
use crate::{commands, popup, screen, shape, tray, window, App};

/// Tells the settings page to look again.
const EVENT: &str = "phones";
/// Tells the settings page to ask for `phone_sound` again.
const SOUND: &str = "phone-sound";
/// Sound needs this long to arrive after the phone starts playing.
const CHECK_AFTER: Duration = Duration::from_secs(4);
/// At most one such check in this time.
const CHECK_GAP: Duration = Duration::from_secs(60);
/// Tells the settings page to ask for `ring_notice`.
const NOTICE: &str = "ring-notice";
/// Tells the settings page to ask for `phones_gamepad` again.
const GAMEPAD: &str = "gamepad";
/// Where the person gets the driver behind the gamepad. Tether never installs it.
const DRIVER_PAGE: &str = "https://github.com/nefarius/ViGEmBus/releases/latest";
/// Why a phone may not hear a call.
const UNREACHABLE: &str =
    "A device can be rung only while its clipboard sync or PC camera is on, or Tether is open on it.";
/// After a code is used or a question answered, the listener stays this long before
/// it may close, so that the phone still gets its reply.
const LINGER: Duration = Duration::from_secs(3);

struct AppHooks(AppHandle);

impl Hooks for AppHooks {
    fn phone_audio_paused(&self) -> Option<bool> {
        let audio = self.0.try_state::<App>()?.settings().audio;
        audio.phone.is_some().then_some(audio.paused)
    }

    fn set_phone_audio_paused(&self, paused: bool) -> Result<(), CommandError> {
        let app = self.0.try_state::<App>().ok_or(CommandError::Unavailable)?;
        app.update(&self.0, |s| s.audio.paused = paused).map_err(|_| CommandError::Failed)?;
        commands::push_state(&self.0);
        Ok(())
    }

    fn input_allowed(&self) -> bool {
        !run_as_administrator()
    }

    fn screen_allowed(&self) -> Option<bool> {
        cfg!(windows).then(screen::allowed)
    }

    fn screen_for(&self, phone: Fingerprint, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        screen::open(&self.0, phone, ask)
    }

    fn match_shape(&self) -> Option<bool> {
        shape::option(&self.0)
    }

    fn match_upright(&self) -> bool {
        shape::UPRIGHT
    }

    fn pc_size(&self) -> Option<bool> {
        shape::size_option(&self.0)
    }

    fn screen_sizes(&self, screen: Option<u32>) -> Option<ScreenSizes> {
        shape::sizes(&self.0, screen)
    }

    fn viewing(&self, at: (i32, i32)) -> Option<u64> {
        shape::viewing(&self.0, at)
    }

    fn scaled(&self, at: (i32, i32), percent: u16) -> bool {
        shape::scaled(&self.0, at, percent)
    }

    fn unkept(&self, at: (i32, i32), percent: u16) -> bool {
        shape::unkept(&self.0, at, percent)
    }

    fn beside(&self, at: (i32, i32), percent: u16, set: &dyn Fn() -> bool) -> bool {
        shape::beside(&self.0, at, percent, set)
    }

    fn before_power(&self) {
        shape::before_power(&self.0);
    }

    fn keep_shape(&self, keep: bool) -> Result<(), CommandError> {
        shape::keep(&self.0, keep)
    }

    fn sync(&self, phone: Fingerprint, body: Value) -> Option<Value> {
        crate::sync::handle(&self.0, phone, body)
    }

    fn has_files(&self) -> bool {
        true
    }

    fn files(&self, phone: Fingerprint, up: bool) -> Option<FileWork> {
        crate::sync::files(&self.0, phone, up)
    }

    fn pad_refused(&self, _why: PadNo) {
        if self.0.get_webview_window(window::LABEL).is_some() {
            let _ = self.0.emit_to(window::LABEL, GAMEPAD, ());
        }
    }

    fn approve_pairing(&self, name: &str) -> bool {
        self.approve_pairing_as(name, None)
    }

    fn approve_pairing_as(&self, name: &str, becomes: Option<&str>) -> bool {
        let Some(phones) = self.0.try_state::<Phones>() else { return false };
        let allowed = phones.approval.ask(name, ANSWER_TIME, || {
            // Only the question that is on the page comes here: a second device cannot change
            // the words of the first.
            *phones.becomes() = becomes.map(Into::into);
            changed(&self.0);
        });
        changed(&self.0);
        allowed
    }

    fn phone_sound_changed(&self) {
        let app = self.0.clone();
        std::thread::spawn(move || {
            if let Some(phones) = app.try_state::<Phones>() {
                phones.sound_changed();
            }
        });
    }

    fn timer_changed(&self) {
        #[cfg(windows)]
        crate::claude::timer_changed(&self.0);
    }

    fn phones_changed(&self) {
        // The link may call this while `link` is locked here, so look from aside.
        let app = self.0.clone();
        std::thread::spawn(move || {
            if let Some(phones) = app.try_state::<Phones>() {
                phones.settle(&mut phones.link());
                changed(&app);
                // What is connected, in the popup, and "Find my phone" in the tray.
                popup::history_changed(&app);
                phones.update_tray();
                phones.sound_changed();
            }
        });
    }
}

/// What the switch for administrator windows needs of the app.
struct AdminAround {
    app: AppHandle,
    controller: Arc<Controller<SystemMachine>>,
}

impl Around for AdminAround {
    fn swap(&self, change: &mut dyn FnMut()) {
        self.controller.swap_input(change);
    }
    fn keep(&self, on: bool) -> bool {
        self.app.try_state::<App>().is_some_and(|a| a.update(&self.app, |s| s.admin_windows = on).is_ok())
    }
    fn changed(&self) {
        changed(&self.app);
    }
}

/// What the switch for the processor's temperature needs of the app.
struct HeatAround(AppHandle);

impl Around for HeatAround {
    fn keep(&self, on: bool) -> bool {
        self.0.try_state::<App>().is_some_and(|a| a.update(&self.0, |s| s.cpu_temperature = on).is_ok())
    }
    fn changed(&self) {
        changed(&self.0);
    }
}

pub fn changed(app: &AppHandle) {
    if app.get_webview_window(window::LABEL).is_some() {
        // The window may be gone by the time this runs; that is fine.
        let _ = app.emit_to(window::LABEL, EVENT, ());
    }
}

#[derive(Default)]
struct Link {
    server: Option<Server>,
    identity: Option<Identity>,
    /// The picture of the code while one is showing.
    qr: Option<String>,
    /// Counts codes, so the watcher of an older one leaves.
    shown: u64,
    /// The person has left the Phones page: no code may appear.
    away: bool,
    /// The stored key cannot be used: paired phones cannot connect.
    key_lost: bool,
}

pub struct Phones {
    app: AppHandle,
    controller: Arc<Controller<SystemMachine>>,
    /// Phones may use windows with administrator rights.
    admin: AdminSwitch,
    /// Phones may see the processor's temperature.
    heat: HeatSwitch,
    /// The button for the driver that this needs.
    driver: DriverInstall,
    store: Arc<Mutex<PhoneStore>>,
    key_path: PathBuf,
    link: Mutex<Link>,
    approval: Approval,
    /// The name that the device in the question gets, where another one has its name.
    becomes: Mutex<Option<String>>,
    /// Why "Find my phone" in the tray rang nothing, until the window shows it.
    notice: Mutex<Option<String>>,
    /// Held while the tray item is set, so an older answer cannot come last.
    tray: Mutex<()>,
    /// Whether the phone last said it was playing, and when the sound was last
    /// checked for that.
    playing: Mutex<(bool, Option<Instant>)>,
    /// What `seen` last saw.
    seen: Mutex<Vec<Seen>>,
}

/// A paired device as the popup shows it.
#[derive(Clone)]
pub struct Seen {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Serialize)]
pub struct PhoneRow {
    id: String,
    name: String,
    /// Seconds since 1970.
    paired_at: u64,
    connected: bool,
    /// In percent, while it is connected and has said it.
    battery: Option<u8>,
    /// What it calls itself, where that is not `name`.
    own: Option<String>,
    /// The name of the device that let this one in; `None` for one allowed here.
    added_with: Option<String>,
    /// The names of all that it let in itself, or through one of those.
    added: Vec<String>,
}

/// The phone whose media sound can be controlled from here.
#[derive(Serialize)]
pub struct SoundView {
    /// Goes back with what is pressed, so that it reaches the one that is shown.
    id: String,
    name: String,
    /// It is there to take what is pressed.
    connected: bool,
    volume: Option<u8>,
    muted: Option<bool>,
    playing: Option<bool>,
}

/// One of several devices, for the tray controls.
#[derive(Serialize, Clone)]
pub struct TrayDevice {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

/// The one phone the tray controls show.
#[derive(Serialize, Default)]
pub struct TrayPhone {
    pub paired: bool,
    pub connected: bool,
    pub id: String,
    pub name: String,
    pub battery: Option<u8>,
    pub charging: bool,
    /// Only while the phone is there to take what is pressed.
    pub media: Option<PhoneMedia>,
    /// All of them; empty with one.
    pub devices: Vec<TrayDevice>,
    /// Another one than this that plays now.
    pub playing: Option<TrayDevice>,
}

#[derive(Serialize)]
pub struct CodeView {
    picture: String,
    seconds: u64,
}

#[derive(Serialize)]
pub struct QuestionView {
    id: u64,
    name: String,
    /// The name it gets here, where another device has `name`.
    becomes: Option<String>,
    /// "Allow" does not count yet: a phone has just used this PC.
    wait: bool,
}

#[derive(Serialize)]
pub struct PhonesView {
    phones: Vec<PhoneRow>,
    /// There is no room for another one.
    full: bool,
    code: Option<CodeView>,
    /// A phone showed the code and waits for the person.
    question: Option<QuestionView>,
    /// `None` without SignalRGB.
    lights: Option<LightsSetting>,
    tv: TvView,
    key_lost: bool,
    /// The phone may watch the screen.
    screen: bool,
    /// Phones may change the screen's size; `None` where Tether cannot.
    shape: Option<bool>,
    /// Phones may use windows with administrator rights; `None` where there is no such switch.
    admin: Option<AdminView>,
    /// The processor's temperature for phones; `None` where there is no such switch.
    heat: Option<HeatRow>,
    /// The screens are not back as they were, and whether Tether can still try.
    note: Option<String>,
    note_back: bool,
    /// Sizes that Tether added for phones are in the driver's list.
    shape_sizes: bool,
    /// Asked for a code, but the firewall rule has to be allowed first.
    need_rule: bool,
    /// Phones are paired but the rule is gone, so nothing is listening for them.
    rule_missing: bool,
    /// No phone is paired and the rule is still there.
    rule_left: bool,
    public_network: bool,
    /// This PC is on Tailscale, but its firewall rules are from before 0.10.0.
    away_missing: bool,
}

#[derive(Serialize)]
pub struct AdminView {
    says: AdminSays,
    /// Turning it on does not count for so many seconds: a phone has just used this PC.
    wait: u64,
}

#[derive(Serialize)]
pub struct HeatRow {
    #[serde(flatten)]
    is: HeatView,
    install: InstallSays,
    /// As in [`AdminView`], also for the driver's button.
    wait: u64,
}

/// What TV mode does, and what it can be told to do.
#[derive(Serialize)]
pub struct TvView {
    screen: TvScreen,
    lights: TvLights,
    /// `None`: Windows decides.
    sound: Option<TvSound>,
    outputs: Vec<TvSound>,
    /// For [`TvLights::Color`].
    color: LightsSetting,
    /// The chosen output did not appear the last time.
    missing: bool,
}

enum KeyFile {
    Ready(Identity),
    Missing,
    Unreadable,
}

fn read_key(path: &Path) -> KeyFile {
    match std::fs::read(path) {
        Ok(sealed) => match Dpapi.unprotect(&sealed).ok().and_then(|plain| Identity::from_bytes(&plain)) {
            Some(identity) => KeyFile::Ready(identity),
            None => KeyFile::Unreadable,
        },
        Err(e) if e.kind() == ErrorKind::NotFound => KeyFile::Missing,
        Err(_) => KeyFile::Unreadable,
    }
}

/// A new key, sealed to the Windows sign-in before it touches the disk.
fn new_key(path: &Path) -> Result<Identity, String> {
    let identity = Identity::generate()?;
    let sealed = Dpapi.protect(&identity.to_bytes())?;
    let save = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Flushed before it takes the name: a power cut must not leave an empty key,
        // which would unpair every phone.
        tether_core::files::replace(path, &sealed)
    };
    save().map_err(|e| {
        log::error!("phones: key not saved: {}", e.kind());
        "Could not save the pairing key. Is the disk full?".to_string()
    })?;
    Ok(identity)
}

fn picture(text: &str) -> Result<String, String> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|_| "Could not draw the code".to_string())?;
    let svg = code.render::<qrcode::render::svg::Color>().min_dimensions(200, 200).build();
    Ok(format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg)))
}

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|_| "Windows did not say where Tether is".to_string())
}

fn firewall_message(e: firewall::Error, refused: &str) -> String {
    match e {
        firewall::Error::Refused => refused.to_string(),
        firewall::Error::Failed => "Windows Firewall could not be changed.".to_string(),
    }
}

impl Phones {
    fn link(&self) -> MutexGuard<'_, Link> {
        self.link.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The paired devices, and which of them are connected now. The popup asks
    /// while opening, so it never waits: while the link is being changed (the
    /// firewall is slow to answer), the last answer stands.
    pub fn seen(&self) -> Vec<Seen> {
        let mut seen = self.seen.lock().unwrap_or_else(|p| p.into_inner());
        if let Ok(link) = self.link.try_lock() {
            let device = |p: &PairedPhone| Seen {
                id: p.fingerprint.to_hex(),
                name: p.name.clone(),
                connected: link.server.as_ref().is_some_and(|s| s.is_connected(p.fingerprint)),
            };
            *seen = self.store().phones().iter().map(device).collect();
        }
        seen.clone()
    }

    /// The name the person sees for this device; empty when it is not paired.
    pub fn name_of(&self, who: Fingerprint) -> String {
        let store = self.store();
        store.phones().iter().find(|p| p.fingerprint == who).map(|p| p.name.clone()).unwrap_or_default()
    }

    fn store(&self) -> MutexGuard<'_, PhoneStore> {
        self.store.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The same controller that answers the phones, for Claude.
    pub fn controller(&self) -> Arc<Controller<SystemMachine>> {
        self.controller.clone()
    }

    pub fn paired(&self) -> Vec<Fingerprint> {
        self.store().phones().iter().map(|p| p.fingerprint).collect()
    }

    #[cfg(windows)]
    pub fn list(&self) -> Vec<PairedPhone> {
        self.store().phones().to_vec()
    }

    /// The paired phones that are connected now: only these can be rung.
    pub fn connected(&self) -> Vec<(Fingerprint, String)> {
        let link = self.link();
        let Some(server) = &link.server else { return Vec::new() };
        self.store()
            .phones()
            .iter()
            .filter(|p| server.is_connected(p.fingerprint))
            .map(|p| (p.fingerprint, p.name.clone()))
            .collect()
    }

    fn update_tray(&self) {
        let _one = self.tray.lock().unwrap_or_else(|p| p.into_inner());
        let connected: Vec<_> = self.connected().into_iter().map(|(id, name)| (id.to_hex(), name)).collect();
        let phone = self.tray_phone(None);
        tray::set_find(&self.app, &connected, !phone.devices.is_empty());
        let sound = Fingerprint::from_hex(&phone.id).and_then(|id| self.controller.phone_sound_of(id));
        let name = (!phone.devices.is_empty()).then_some(phone.name.as_str());
        tray::set_sound(&self.app, name, sound.map(|s| (s.reachable, s.media.is_some_and(|m| m.muted))));
    }

    pub fn downloads(&self) -> Option<&tether_control::downloads::Downloads> {
        self.controller.downloads()
    }

    /// The device that the tray controls are for: the one `asked` for, which is the one they show
    /// already; else the one the person chose; else the first that is connected or paired. Never
    /// by who plays: nothing changes under the finger.
    pub fn tray_phone(&self, asked: Option<&str>) -> TrayPhone {
        let connected = self.connected();
        let is_connected = |id: Fingerprint| connected.iter().any(|c| c.0 == id);
        let phones: Vec<PairedPhone> = self.store().phones().to_vec();
        let paired = |id: &str| Fingerprint::from_hex(id).filter(|id| phones.iter().any(|p| p.fingerprint == *id));
        let chosen = asked.and_then(paired).or_else(|| {
            let settings = self.app.try_state::<App>()?.settings();
            paired(settings.tray_phone.as_deref()?)
        });
        let shown = shown(&phones, chosen, is_connected);
        let Some(phone) = phones.iter().find(|p| Some(p.fingerprint) == shown) else { return TrayPhone::default() };
        let id = phone.fingerprint;
        let several = phones.len() > 1;
        let device = |p: &PairedPhone| TrayDevice {
            id: p.fingerprint.to_hex(),
            name: p.name.clone(),
            connected: is_connected(p.fingerprint),
        };
        let battery = self.controller.phone_battery(id).filter(|_| is_connected(id));
        let plays = self
            .controller
            .phone_sound()
            .filter(|s| several && s.phone != id && s.reachable && s.media.is_some_and(|m| m.playing));
        TrayPhone {
            paired: true,
            connected: is_connected(id),
            id: id.to_hex(),
            name: phone.name.clone(),
            battery: battery.map(|b| b.percent),
            charging: battery.is_some_and(|b| b.charging),
            media: self.controller.phone_sound_of(id).filter(|s| s.reachable).and_then(|s| s.media),
            devices: if several { phones.iter().map(device).collect() } else { Vec::new() },
            playing: plays.and_then(|s| phones.iter().find(|p| p.fingerprint == s.phone)).map(device),
        }
    }

    /// What this one plays, for the tray controls while they are open.
    pub fn song_of(&self, phone: Fingerprint) -> Option<(Song, Option<Picture>)> {
        self.controller.phone_song_of(phone)
    }

    /// `None` until a paired phone has said it can, so nothing is shown for one
    /// that cannot.
    fn sound(&self) -> Option<SoundView> {
        let sound = self.controller.phone_sound()?;
        let name = self.store().phones().iter().find(|p| p.fingerprint == sound.phone)?.name.clone();
        Some(SoundView {
            id: sound.phone.to_hex(),
            name,
            connected: sound.reachable,
            volume: sound.media.map(|m| m.volume),
            muted: sound.media.map(|m| m.muted),
            playing: sound.media.map(|m| m.playing),
        })
    }

    /// The phone starting to play is the moment to note whether the PC hears it.
    fn check_when_playing(&self) {
        let playing = self
            .sound()
            .is_some_and(|s| s.connected && s.playing == Some(true) && s.muted == Some(false) && s.volume > Some(0));
        let connected = self.app.try_state::<App>().is_some_and(|a| a.audio.status().kind == StatusKind::Connected);
        let mut last = self.playing.lock().unwrap_or_else(|p| p.into_inner());
        let changed = std::mem::replace(&mut last.0, playing) != playing;
        let started = changed && playing;
        if changed {
            if let Some(app) = self.app.try_state::<App>() {
                app.repair.phone_playing(playing);
            }
        }
        if started && connected && last.1.is_none_or(|at| at.elapsed() >= CHECK_GAP) {
            last.1 = Some(Instant::now());
            tether_win::log_sound_check_later("the phone says it is playing", CHECK_AFTER);
        }
    }

    fn sound_changed(&self) {
        self.check_when_playing();
        if self.app.get_webview_window(window::LABEL).is_some() {
            // The window may be gone by the time this runs; that is fine.
            let _ = self.app.emit_to(window::LABEL, SOUND, ());
        }
        popup::phone_changed(&self.app);
        self.update_tray();
    }

    fn notice(&self) -> MutexGuard<'_, Option<String>> {
        self.notice.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Tether is ending: no mouse button may stay held, and a list of phones that is being
    /// written gets to the disk.
    pub fn stop(&self) {
        self.controller.stop();
        self.admin.stop();
        self.heat.stop();
        if let Err(e) = PhoneStore::save(&self.store) {
            log::error!("phones: the list is not saved: {}", e.kind());
        }
    }

    fn listen(&self, link: &mut Link) -> Result<(), String> {
        if link.server.is_some() {
            return Ok(());
        }
        let identity = link.identity.as_ref().ok_or("The pairing key is not ready")?;
        let server = Server::start(ServerOptions::default(), identity, self.store.clone(), self.controller.clone())
            .map_err(|e| {
                log::error!("phones: {e}");
                "Tether could not start listening for the phone.".to_string()
            })?;
        link.server = Some(server);
        Ok(())
    }

    /// Open or close the listener to match what is allowed now.
    fn settle(&self, link: &mut Link) {
        let showing = link.server.as_ref().and_then(Server::pairing_remaining).is_some();
        if !showing {
            link.qr = None;
        }
        let paired = !self.store().phones().is_empty();
        // Listening for paired phones needs the rule, read through the firewall's
        // own interface, so the Windows language does not matter.
        if paired && !link.key_lost && exe().is_ok_and(|exe| firewall::allows(&exe)) {
            // Said in the log by `listen` if it fails.
            let _ = self.listen(link);
        } else if !showing && !self.approval.holding(LINGER) {
            // Dropping the server closes its sockets.
            link.server = None;
        }
    }

    /// The stored key, or a new one. A key that cannot be used is put aside, and
    /// the phones that trusted it are forgotten: they could never connect again.
    fn ready_key(&self, link: &mut Link) -> Result<(), String> {
        if link.identity.is_some() {
            return Ok(());
        }
        let found = read_key(&self.key_path);
        let identity = match found {
            KeyFile::Ready(identity) => identity,
            KeyFile::Missing | KeyFile::Unreadable => {
                if matches!(found, KeyFile::Unreadable) {
                    std::fs::rename(&self.key_path, self.key_path.with_extension("bad"))
                        .map_err(|_| "The old pairing key could not be moved aside.".to_string())?;
                }
                for phone in self.paired() {
                    let removed = PhoneStore::remove(&self.store, phone);
                    crate::sync::forget(&self.app, phone);
                    removed.map_err(|_| "Could not save. Is the disk full?".to_string())?;
                }
                new_key(&self.key_path)?
            }
        };
        link.identity = Some(identity);
        link.key_lost = false;
        Ok(())
    }

    fn show_code(&self) -> Result<(), String> {
        // Asked before locking: this waits for the main thread.
        let visible = on_screen(&self.app);
        let mut link = self.link();
        // The person may have left while Windows was asking.
        if !visible || link.away {
            self.settle(&mut link);
            return Ok(());
        }
        // A new code ends the old one, and whatever was asked about it.
        self.approval.close();
        let addresses = net::pairing_addresses(&self.controller.machine().adapters());
        if addresses.is_empty() {
            return Err("This PC is not on a home network.".into());
        }
        self.ready_key(&mut link)?;
        // Only now: a lost key has just emptied the list.
        if self.store().is_full() {
            return Err("This PC can keep 8 devices. Remove one first.".into());
        }
        self.listen(&mut link)?;
        self.approval.open();
        let shown = link.server.as_ref().ok_or("Not listening".to_string()).and_then(|s| {
            let code = s.open_pairing(addresses)?;
            picture(&code.to_text())
        });
        match shown {
            Ok(qr) => link.qr = Some(qr),
            Err(e) => {
                self.close(&mut link);
                return Err(e);
            }
        }
        link.shown += 1;
        watch(self.app.clone(), link.shown);
        Ok(())
    }

    /// End pairing: no code works and an open question is answered "no".
    fn close(&self, link: &mut Link) {
        self.approval.close();
        if let Some(server) = &link.server {
            server.close_pairing();
        }
        self.settle(link);
    }

    fn view(&self, need_rule: bool) -> PhonesView {
        let (phones, code, key_lost) = {
            let link = self.link();
            let server = link.server.as_ref();
            let store = self.store();
            let phones: Vec<PhoneRow> = store
                .phones()
                .iter()
                .map(|p| {
                    let connected = server.is_some_and(|s| s.is_connected(p.fingerprint));
                    let battery = self.controller.phone_battery(p.fingerprint).filter(|_| connected);
                    PhoneRow {
                        id: p.fingerprint.to_hex(),
                        name: p.name.clone(),
                        paired_at: p.paired_at,
                        connected,
                        battery: battery.map(|b| b.percent),
                        own: p.own.clone(),
                        added_with: store.added_with(p),
                        added: store.added_through(p.fingerprint).iter().map(|a| a.name.clone()).collect(),
                    }
                })
                .collect();
            drop(store);
            let seconds = server.and_then(Server::pairing_remaining);
            let code = seconds.zip(link.qr.clone()).map(|(seconds, picture)| CodeView { picture, seconds });
            (phones, code, link.key_lost)
        };
        let allowed = exe().is_ok_and(|exe| firewall::allows(&exe));
        PhonesView {
            need_rule,
            rule_missing: !phones.is_empty() && !allowed,
            rule_left: phones.is_empty() && code.is_none() && allowed,
            public_network: public_network(),
            away_missing: allowed
                && !phones.is_empty()
                && !self.controller.away_addresses().is_empty()
                && !exe().is_ok_and(|exe| firewall::allows_away(&exe)),
            lights: self.controller.lights_setting(),
            tv: self.tv_view(),
            screen: screen::allowed(),
            shape: shape::size_option(&self.app),
            admin: self.admin.says().map(|says| AdminView { says, wait: self.wait_secs() }),
            heat: cfg!(windows).then(|| HeatRow {
                is: self.heat.view(),
                install: self.driver.says(),
                wait: self.wait_secs(),
            }),
            note: screen::note(),
            note_back: screen::stuck(),
            shape_sizes: shape::has_sizes(&self.app),
            question: self.approval.question().map(|q| QuestionView {
                id: q.id,
                name: q.name,
                becomes: self.becomes().clone(),
                wait: self.waits(),
            }),
            full: phones.len() >= MAX_PHONES && !key_lost,
            phones,
            code,
            key_lost,
        }
    }

    /// Take one device off the list. It is out also if that could not be saved.
    fn remove(&self, phone: Fingerprint) -> std::io::Result<bool> {
        let removed = match &self.link().server {
            // Tells the controller as well.
            Some(server) => server.remove_phone(phone),
            None => {
                self.controller.forget_phone(phone);
                PhoneStore::remove(&self.store, phone)
            }
        };
        crate::sync::forget(&self.app, phone);
        removed
    }

    fn becomes(&self) -> MutexGuard<'_, Option<String>> {
        self.becomes.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// For so many seconds nothing counts that a phone could have pressed.
    fn wait_secs(&self) -> u64 {
        self.controller.allow_in().as_millis().div_ceil(1000) as u64
    }

    /// Whether "Allow" does not count yet.
    fn waits(&self) -> bool {
        !self.controller.allow_in().is_zero()
    }

    fn tv_view(&self) -> TvView {
        let settings = self.controller.tv_settings();
        let outputs = self.controller.sound_outputs();
        TvView {
            screen: settings.screen,
            lights: settings.lights,
            sound: settings.sound,
            outputs: outputs.into_iter().map(|o| TvSound { id: o.id, name: o.name }).collect(),
            color: self.controller.tv_color(),
            missing: self.controller.tv_note() == Some(TvNote::SoundMissing),
        }
    }
}

/// Whether the settings window can be seen. Waits for the main thread, so it is
/// never called while `link` is locked.
fn on_screen(app: &AppHandle) -> bool {
    app.get_webview_window(window::LABEL)
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
}

/// Runs while a code or a question is open: ends pairing when the window is out of
/// sight, and closes the listener again once nothing is left to do.
fn watch(app: AppHandle, shown: u64) {
    std::thread::spawn(move || {
        let phones = app.state::<Phones>();
        let mut quiet_since = None;
        let mut was = (true, false, false);
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let visible = on_screen(&app);
            let mut link = phones.link();
            if link.shown != shown {
                return;
            }
            let showing = |link: &Link| link.server.as_ref().and_then(Server::pairing_remaining).is_some();
            if !visible && (showing(&link) || phones.approval.question().is_some()) {
                phones.close(&mut link);
            }
            let asking = phones.approval.question().is_some();
            let now = (showing(&link), asking, asking && phones.waits());
            let busy = now.0 || phones.approval.holding(LINGER);
            drop(link);
            // The code went, a question came or went, or "Allow" works from now on.
            if now != was {
                was = now;
                changed(&app);
            }
            if busy {
                quiet_since = None;
                continue;
            }
            // A used code is gone a moment before its question appears.
            if quiet_since.get_or_insert_with(Instant::now).elapsed() >= LINGER {
                break;
            }
        }
        let mut link = phones.link();
        if link.shown == shown {
            phones.settle(&mut link);
        }
        drop(link);
        changed(&app);
    });
}

/// Called once at start-up, after the app's own state is in place.
pub fn start(app: &AppHandle, data: &Path, local: &Path) {
    if run_as_administrator() {
        log::warn!("phones: run as administrator, so the phone's mouse and keyboard are off");
    }
    let machine = SystemMachine::default();
    let (input, seen) = (machine.admin.clone(), machine.heat.clone());
    let options = Options {
        #[cfg(windows)]
        camera: camera::start(app, local),
        ..Options::default()
    };
    let state = local.join("phone-control.json");
    let controller = Arc::new(Controller::with_options(machine, AppHooks(app.clone()), state, options));
    let around = AdminAround { app: app.clone(), controller: controller.clone() };
    let admin = AdminSwitch::new(input, admin_helper::helper(), around);
    if app.try_state::<App>().is_some_and(|a| a.settings().admin_windows) {
        let admin = admin.clone();
        std::thread::spawn(move || admin.at_start(true));
    }
    let place = Arc::new(heat_reader::ThisPc);
    let heat = HeatSwitch::new(seen, heat_reader::helper(), place.clone(), HeatAround(app.clone()));
    // Starts no reader: that waits until a phone looks.
    heat.at_start(app.try_state::<App>().is_some_and(|a| a.settings().cpu_temperature));
    let told = app.clone();
    let driver = DriverInstall::new(place, driver_setup::Maker::new(local), move || changed(&told));
    let store = PhoneStore::load(data.join("phones.json"));
    let paired = !store.phones().is_empty();
    let key_path = local.join("phone-key.bin");
    let mut link = Link::default();
    match read_key(&key_path) {
        KeyFile::Ready(identity) => link.identity = Some(identity),
        KeyFile::Missing => link.key_lost = paired,
        KeyFile::Unreadable => link.key_lost = true,
    }
    if link.key_lost {
        log::error!("phones: the pairing key cannot be opened");
    }
    let confirmed = app.try_state::<App>().and_then(|a| a.settings().downloads_from);
    crate::downloads::at_start(controller.downloads(), confirmed);
    app.manage(Phones {
        app: app.clone(),
        controller,
        admin,
        heat,
        driver,
        store: Arc::new(Mutex::new(store)),
        key_path,
        link: Mutex::new(link),
        approval: Approval::default(),
        becomes: Mutex::default(),
        notice: Mutex::default(),
        tray: Mutex::default(),
        playing: Mutex::default(),
        seen: Mutex::default(),
    });
    // Reading the firewall can take a moment and must not hold up the start.
    settle_aside(app);
}

fn settle_aside(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(phones) = app.try_state::<Phones>() {
            phones.settle(&mut phones.link());
        }
    });
}

fn no_answer(name: &str) -> String {
    format!("{name} did not answer. {UNREACHABLE}")
}

/// "Find my phone" in the tray menu: ring every connected phone, or `only` this one. If
/// none picks up, the settings window opens and says so.
pub fn find(app: &AppHandle, only: Option<Fingerprint>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(phones) = app.try_state::<Phones>() else { return };
        let mut targets = phones.connected();
        if let Some(only) = only {
            // Also when it has just gone away: it then does not answer.
            let name = phones.store().phones().iter().find(|p| p.fingerprint == only).map(|p| p.name.clone());
            targets = name.map(|name| (only, name)).into_iter().collect();
        }
        let ids: Vec<Fingerprint> = targets.iter().map(|(id, _)| *id).collect();
        if phones.controller.ring_all(&ids).contains(&true) {
            return;
        }
        *phones.notice() = Some(match targets.as_slice() {
            [] => format!("No device is connected. {UNREACHABLE}"),
            [(_, name)] => no_answer(name),
            _ => format!("No device answered. {UNREACHABLE}"),
        });
        phones.update_tray();
        // A window that is still being made asks by itself once its page runs.
        window::open(&app);
        let _ = app.emit_to(window::LABEL, NOTICE, ());
    });
}

/// A code works only while it can be seen: closing, minimizing or hiding the
/// settings window ends pairing.
pub fn window_event(w: &Window, event: &WindowEvent) {
    if w.label() != window::LABEL {
        return;
    }
    let gone = match event {
        WindowEvent::Destroyed => true,
        // Minimizing and hiding have no event of their own.
        WindowEvent::Resized(_) | WindowEvent::Focused(false) => {
            w.is_minimized().unwrap_or(false) || !w.is_visible().unwrap_or(true)
        }
        _ => false,
    };
    if gone {
        let app = w.app_handle().clone();
        std::thread::spawn(move || {
            if let Some(phones) = app.try_state::<Phones>() {
                phones.close(&mut phones.link());
                changed(&app);
            }
        });
    }
}

// All of these run off the main thread: they ask Windows things and may wait.

#[tauri::command(async)]
pub fn phones_state(phones: State<'_, Phones>, opened: bool) -> PhonesView {
    if opened {
        log::info!("phones: page shown");
        let mut link = phones.link();
        link.away = false;
        // The rule may have been added or removed since.
        phones.settle(&mut link);
    }
    phones.view(false)
}

/// What stands between a phone and the gamepad. Only looks, and only when the page asks.
#[tauri::command(async)]
pub fn phones_gamepad() -> PadSays {
    if run_as_administrator() {
        PadSays::Admin
    } else {
        PadSays::Driver(SystemMachine::default().pad_driver())
    }
}

#[tauri::command(async)]
pub fn phones_gamepad_page() -> Result<(), String> {
    commands::explorer(DRIVER_PAGE)
}

/// The person went to another page.
#[tauri::command(async)]
pub fn phones_leave(phones: State<'_, Phones>) -> PhonesView {
    {
        let mut link = phones.link();
        link.away = true;
        phones.close(&mut link);
    }
    phones.view(false)
}

#[tauri::command(async)]
pub fn phones_answer(phones: State<'_, Phones>, id: u64, allow: bool) -> PhonesView {
    phones.approval.answer(id, allow, phones.controller.allow_in());
    phones.view(false)
}

/// Show a new code, or say that the firewall rule has to be allowed first.
#[tauri::command(async)]
pub fn phones_pair(phones: State<'_, Phones>) -> Result<PhonesView, String> {
    if !firewall::allows(&exe()?) {
        return Ok(phones.view(true));
    }
    phones.show_code()?;
    Ok(phones.view(false))
}

/// The person pressed "Allow and show the code".
#[tauri::command(async)]
pub fn phones_allow(phones: State<'_, Phones>) -> Result<PhonesView, String> {
    let exe = exe()?;
    if !firewall::allows(&exe) {
        firewall::add(&exe)
            .map_err(|e| firewall_message(e, "Windows did not get permission to add the rule, so no code is shown."))?;
        // Paired phones are heard again even if no code can be shown now.
        phones.settle(&mut phones.link());
    }
    // The page says so itself. With a lost key none of them counts.
    if !phones.link().key_lost && phones.store().is_full() {
        return Ok(phones.view(false));
    }
    // With phones already paired this restores the rule, and they are heard again.
    phones.show_code()?;
    Ok(phones.view(false))
}

/// "Allow Tailscale": write the rules again, with the one for away from home.
#[tauri::command(async)]
pub fn phones_allow_away(phones: State<'_, Phones>) -> Result<PhonesView, String> {
    let exe = exe()?;
    if !firewall::allows_away(&exe) {
        firewall::add(&exe).map_err(|e| {
            firewall_message(e, "Windows did not get permission, so the phone can reach this PC at home only.")
        })?;
    }
    phones.settle(&mut phones.link());
    Ok(phones.view(false))
}

#[tauri::command(async)]
pub fn phones_cancel(phones: State<'_, Phones>) -> PhonesView {
    phones.close(&mut phones.link());
    phones.view(false)
}

/// The Ring button: `true` when the phone picked the call up within a few seconds.
#[tauri::command(async)]
pub fn phones_ring(phones: State<'_, Phones>, id: String) -> Result<bool, String> {
    let phone = Fingerprint::from_hex(&id).ok_or("Unknown phone")?;
    if !phones.connected().iter().any(|(connected, _)| *connected == phone) {
        return Err(format!("This device is not connected. {UNREACHABLE}"));
    }
    Ok(phones.controller.ring(phone))
}

#[tauri::command(async)]
pub fn phone_sound(phones: State<'_, Phones>) -> Option<SoundView> {
    phones.sound()
}

/// A button or the slider of "Phone sound". `false`: the phone is not there.
#[tauri::command(async)]
pub fn phone_sound_do(phones: State<'_, Phones>, id: Option<String>, action: MediaAction) -> bool {
    let fine =
        !matches!(action, MediaAction::Unknown | MediaAction::SongPicture | MediaAction::SetVolume { percent: 101.. });
    fine && match id {
        Some(id) => Fingerprint::from_hex(&id).is_some_and(|phone| phones.controller.phone_media_do_for(phone, action)),
        None => phones.controller.phone_media_do(action),
    }
}

/// The person picked the device that the phone controls beside the clock are for.
#[tauri::command(async)]
pub fn tray_choose(app: AppHandle, phones: State<'_, Phones>, id: String) -> Result<(), String> {
    let phone = Fingerprint::from_hex(&id).filter(|phone| phones.paired().contains(phone));
    let phone = phone.ok_or("This device is not paired any more.")?;
    app.state::<App>().update(&app, |s| s.tray_phone = Some(phone.to_hex()))?;
    phones.update_tray();
    popup::phone_changed(&app);
    Ok(())
}

/// The same from the tray menu. `None` is "mute or unmute".
pub fn sound_from_tray(app: &AppHandle, action: Option<MediaAction>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(phones) = app.try_state::<Phones>() else { return };
        let Some(phone) = Fingerprint::from_hex(&phones.tray_phone(None).id) else { return };
        let sound = phones.controller.phone_sound_of(phone).and_then(|s| s.media);
        let muted = sound.is_some_and(|m| m.muted);
        phones.controller.phone_media_do_for(phone, action.unwrap_or(MediaAction::SetMuted { muted: !muted }));
    });
}

/// What the tray's "Find my phone" has to say, once.
#[tauri::command(async)]
pub fn ring_notice(phones: State<'_, Phones>) -> Option<String> {
    phones.notice().take()
}

/// Give a device another name on this PC; an empty one gives it its own back.
#[tauri::command(async)]
pub fn phones_rename(phones: State<'_, Phones>, id: String, name: String) -> Result<PhonesView, String> {
    let phone = Fingerprint::from_hex(&id).ok_or("Unknown phone")?;
    let renamed = PhoneStore::rename(&phones.store, phone, &name);
    if !matches!(renamed, Err(NameNo::Unknown | NameNo::Taken(_))) {
        // The new name is everywhere at once.
        changed(&phones.app);
        popup::phone_changed(&phones.app);
        #[cfg(windows)]
        camera::changed(&phones.app);
        phones.update_tray();
    }
    renamed.map_err(|no| match no {
        NameNo::Unknown => "This device is not paired any more.".to_string(),
        NameNo::Taken(name) => format!("{name} is already used for another device."),
        NameNo::Disk => "The name is changed for now, but that could not be saved. Is the disk full?".to_string(),
    })?;
    Ok(phones.view(false))
}

/// `with_added`: and every device that this one let in.
#[tauri::command(async)]
pub fn phones_remove(phones: State<'_, Phones>, id: String, with_added: bool) -> Result<PhonesView, String> {
    let phone = Fingerprint::from_hex(&id).ok_or("Unknown phone")?;
    // First, so that it lets in no more. Then looked at again each time: one of the others may
    // just be letting another one in.
    let mut removed = phones.remove(phone);
    let next = || phones.store().added_through(phone).first().map(|p| p.fingerprint);
    while let Some(next) = with_added.then(next).flatten() {
        removed = removed.and(phones.remove(next));
    }
    phones.settle(&mut phones.link());
    removed.map_err(|_| "The phone is removed for now, but that could not be saved. Is the disk full?".to_string())?;
    log::info!("phones: a phone was removed");
    phones.sound_changed();
    Ok(phones.view(false))
}

#[tauri::command(async)]
pub fn phones_remove_rule(phones: State<'_, Phones>) -> Result<PhonesView, String> {
    firewall::remove()
        .map_err(|e| firewall_message(e, "Windows did not get permission, so the rule is still there."))?;
    Ok(phones.view(false))
}

/// The switch "Let the phone see this screen". Turning it off ends any viewing.
#[tauri::command(async)]
pub fn phones_set_screen(app: AppHandle, on: bool) -> Result<PhonesView, String> {
    app.state::<App>()
        .update(&app, |s| s.screen_share = on)
        .map_err(|_| "Could not save the setting. Is the disk full?")?;
    screen::set_allowed(on);
    Ok(app.state::<Phones>().view(false))
}

/// The switch "Let phones and tablets change the screen's size while they watch".
#[tauri::command(async)]
pub fn phones_set_shape(app: AppHandle, on: bool) -> Result<PhonesView, String> {
    app.state::<App>()
        .update(&app, |s| s.match_shape = on)
        .map_err(|_| "Could not save the setting. Is the disk full?")?;
    shape::set_allowed(&app, on);
    Ok(app.state::<Phones>().view(false))
}

#[tauri::command(async)]
pub fn phones_forget_shapes(app: AppHandle) -> Result<PhonesView, String> {
    if !shape::forget(&app) {
        return Err(
            "Not all of them could be removed. Turn on every monitor, close what fills the screen, and try again."
                .into(),
        );
    }
    Ok(app.state::<Phones>().view(false))
}

#[derive(Serialize)]
pub struct Bar {
    /// It offers "Put the screen back".
    back: bool,
    /// A phone is viewing. If not, it is there only for the other.
    watched: bool,
    /// The size a phone has set.
    size: Option<(i32, i32)>,
    /// The name of the screen that has it, if there are more than one.
    on: Option<String>,
    /// What is not as it was before.
    note: Option<String>,
}

/// A device in words for the log: its place in the list, and never its name.
pub fn device(app: &AppHandle, phone: Fingerprint) -> String {
    let paired = app.try_state::<Phones>().map(|p| p.paired()).unwrap_or_default();
    let place = paired.iter().position(|p| *p == phone).map_or("not in the list".into(), |i| (i + 1).to_string());
    format!("device {place} of {}", paired.len())
}

/// What the bar is to show.
#[tauri::command(async)]
pub fn screen_shape() -> Bar {
    Bar {
        back: screen::shaped(),
        watched: screen::watched(),
        size: screen::size(),
        on: screen::set_on(),
        note: screen::note(),
    }
}

/// The page of Windows' own settings where all of it can be changed.
#[tauri::command(async)]
pub fn screen_settings() -> Result<(), String> {
    commands::explorer("ms-settings:display")
}

/// The note is closed: it stays as it is.
#[tauri::command(async)]
pub fn screen_leave(app: AppHandle) {
    shape::leave_it(&app);
}

/// "Put the screen back" on the bar. The phone goes on watching.
#[tauri::command(async)]
pub fn screen_shape_back(app: AppHandle) {
    shape::back(&app);
}

/// "Stop" on the bar: the viewing ends and the switch goes off.
#[tauri::command(async)]
pub fn screen_stop(app: AppHandle) {
    screen::stop();
    if app.state::<App>().update(&app, |s| s.screen_share = false).is_err() {
        log::warn!("screen: stopped, but the switch could not be saved");
    }
    changed(&app);
}

/// The person pressed the switch at the PC. Turning it on waits for Windows' question; while a
/// phone has just used this PC it does nothing, and the page says why.
#[tauri::command(async)]
pub fn phones_set_admin(phones: State<'_, Phones>, on: bool) -> Result<PhonesView, String> {
    let saved = if on { phones.admin.turn_on(phones.controller.allow_in()) } else { phones.admin.turn_off() };
    switched(&phones, on, saved)
}

/// The same for the processor's temperature.
#[tauri::command(async)]
pub fn phones_set_heat(phones: State<'_, Phones>, on: bool) -> Result<PhonesView, String> {
    let saved = if on { phones.heat.turn_on(phones.controller.allow_in()) } else { phones.heat.turn_off() };
    switched(&phones, on, saved)
}

fn switched(phones: &Phones, on: bool, saved: bool) -> Result<PhonesView, String> {
    kept(on, saved).map(|()| phones.view(false))
}

/// What to say when a switch was used but the choice could not be saved.
pub fn kept(on: bool, saved: bool) -> Result<(), String> {
    match (saved, on) {
        (true, _) => Ok(()),
        (false, true) => {
            Err("This is on, but only until Tether ends: the choice could not be saved. Is the disk full?".into())
        }
        (false, false) => Err("This is off now, but may be on again after a restart: the choice could not be saved. \
                               Is the disk full?"
            .into()),
    }
}

/// The person pressed "Install the driver" at the PC. Takes as long as that takes; the page is
/// told of each step. While a phone has just used this PC it does nothing.
#[tauri::command(async)]
pub fn phones_install_driver(phones: State<'_, Phones>) -> PhonesView {
    phones.driver.install(phones.controller.allow_in());
    phones.view(false)
}

/// "Clean up and install", after a half-removed copy was in the way.
#[tauri::command(async)]
pub fn phones_clean_driver(phones: State<'_, Phones>) -> PhonesView {
    phones.driver.clean_up(phones.controller.allow_in());
    phones.view(false)
}

#[tauri::command(async)]
pub fn phones_set_lights(phones: State<'_, Phones>, effect: String, color: String) -> Result<PhonesView, String> {
    phones.controller.set_lights_setting(&effect, &color)?;
    Ok(phones.view(false))
}

#[tauri::command(async)]
pub fn phones_set_tv(
    phones: State<'_, Phones>,
    screen: TvScreen,
    lights: TvLights,
    sound: Option<String>,
) -> Result<PhonesView, String> {
    phones.controller.set_tv_settings(screen, lights, sound.as_deref()).map_err(|e| match e {
        CommandError::Invalid => "That sound output is not there any more.".to_string(),
        _ => "Could not save the setting. Is the disk full?".to_string(),
    })?;
    Ok(phones.view(false))
}

#[tauri::command(async)]
pub fn phones_set_tv_color(phones: State<'_, Phones>, effect: String, color: String) -> Result<PhonesView, String> {
    phones.controller.set_tv_color(&effect, &color)?;
    Ok(phones.view(false))
}
