//! Phone control: pairing, the list of paired phones, and the listener.
//!
//! The listener exists only while a phone is paired or a pairing code is showing;
//! otherwise no socket is open. Nothing here logs a key, a secret or a code.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tether_clip::Protector;
use tether_control::{firewall, net, public_network, Controller, Hooks, LightsSetting, Machine, SystemMachine};
use tether_link::{CommandError, Fingerprint, Identity, PhoneStore, Server, ServerOptions};
use tether_win::Dpapi;

use crate::{commands, window, App};

/// Tells the settings page to look again.
const EVENT: &str = "phones";
/// After a code stops showing, the listener stays this long before it may close, so
/// that a phone which just used the code still gets its answer.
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

    fn phones_changed(&self) {
        // The link may call this while `link` is locked here, so look from aside.
        let app = self.0.clone();
        std::thread::spawn(move || {
            if let Some(phones) = app.try_state::<Phones>() {
                phones.settle(&mut phones.link());
                changed(&app);
            }
        });
    }
}

fn changed(app: &AppHandle) {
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
    /// The stored key cannot be used: paired phones cannot connect.
    key_lost: bool,
}

pub struct Phones {
    app: AppHandle,
    controller: Arc<Controller<SystemMachine>>,
    store: Arc<Mutex<PhoneStore>>,
    key_path: PathBuf,
    link: Mutex<Link>,
}

#[derive(Serialize)]
pub struct PhoneRow {
    id: String,
    name: String,
    /// Seconds since 1970.
    paired_at: u64,
    connected: bool,
}

#[derive(Serialize)]
pub struct CodeView {
    picture: String,
    seconds: u64,
}

#[derive(Serialize)]
pub struct PhonesView {
    phones: Vec<PhoneRow>,
    code: Option<CodeView>,
    /// `None` without SignalRGB.
    lights: Option<LightsSetting>,
    key_lost: bool,
    /// Asked for a code, but the firewall rule has to be allowed first.
    need_rule: bool,
    /// Phones are paired but the rule is gone.
    rule_missing: bool,
    /// No phone is paired and the rule is still there.
    rule_left: bool,
    public_network: bool,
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
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &sealed)?;
        std::fs::rename(&tmp, path)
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

    fn store(&self) -> MutexGuard<'_, PhoneStore> {
        self.store.lock().unwrap_or_else(|p| p.into_inner())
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

    /// Open or close the listener to match: a paired phone or a showing code.
    fn settle(&self, link: &mut Link) {
        let showing = link.server.as_ref().and_then(Server::pairing_remaining).is_some();
        if !showing {
            link.qr = None;
        }
        if !self.store().phones().is_empty() {
            if !link.key_lost {
                // Said in the log by `listen` if it fails.
                let _ = self.listen(link);
            }
        } else if !showing {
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
                let old: Vec<Fingerprint> = self.store().phones().iter().map(|p| p.fingerprint).collect();
                for phone in old {
                    self.store().remove(phone).map_err(|_| "Could not save. Is the disk full?".to_string())?;
                }
                new_key(&self.key_path)?
            }
        };
        link.identity = Some(identity);
        link.key_lost = false;
        Ok(())
    }

    fn show_code(&self) -> Result<(), String> {
        let mut link = self.link();
        // The window may have closed while Windows was asking.
        if self.app.get_webview_window(window::LABEL).is_none() {
            return Ok(());
        }
        let addresses = net::pairing_addresses(&self.controller.machine().adapters());
        if addresses.is_empty() {
            return Err("This PC is not on a home network.".into());
        }
        self.ready_key(&mut link)?;
        self.listen(&mut link)?;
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

    fn close(&self, link: &mut Link) {
        if let Some(server) = &link.server {
            server.close_pairing();
        }
        self.settle(link);
    }

    fn view(&self, need_rule: bool) -> PhonesView {
        let (phones, code, key_lost) = {
            let link = self.link();
            let server = link.server.as_ref();
            let phones: Vec<PhoneRow> = self
                .store()
                .phones()
                .iter()
                .map(|p| PhoneRow {
                    id: p.fingerprint.to_hex(),
                    name: p.name.clone(),
                    paired_at: p.paired_at,
                    connected: server.is_some_and(|s| s.is_connected(p.fingerprint)),
                })
                .collect();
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
            lights: self.controller.lights_setting(),
            phones,
            code,
            key_lost,
        }
    }
}

/// Close the listener again when the code runs out or has been used.
fn watch(app: AppHandle, shown: u64) {
    std::thread::spawn(move || {
        let phones = app.state::<Phones>();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let link = phones.link();
            if link.shown != shown {
                return;
            }
            if link.server.as_ref().and_then(Server::pairing_remaining).is_none() {
                break;
            }
        }
        changed(&app);
        std::thread::sleep(LINGER);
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
    let controller = Arc::new(Controller::new(SystemMachine, AppHooks(app.clone()), local.join("phone-control.json")));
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
    let phones = Phones {
        app: app.clone(),
        controller,
        store: Arc::new(Mutex::new(store)),
        key_path,
        link: Mutex::new(Link::default()),
    };
    phones.settle(&mut link);
    *phones.link() = link;
    app.manage(phones);
}

/// Closing the settings window closes pairing.
pub fn window_closed(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(phones) = app.try_state::<Phones>() {
            phones.close(&mut phones.link());
        }
    });
}

// All of these run off the main thread: they ask Windows things and may wait.

#[tauri::command(async)]
pub fn phones_state(phones: State<'_, Phones>, opened: bool) -> PhonesView {
    if opened {
        log::info!("phones: page shown");
    }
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
    }
    // With phones already paired this only restores the rule; a code is shown too.
    phones.show_code()?;
    Ok(phones.view(false))
}

#[tauri::command(async)]
pub fn phones_cancel(phones: State<'_, Phones>) -> PhonesView {
    phones.close(&mut phones.link());
    phones.view(false)
}

#[tauri::command(async)]
pub fn phones_remove(phones: State<'_, Phones>, id: String) -> Result<PhonesView, String> {
    let phone = Fingerprint::from_hex(&id).ok_or("Unknown phone")?;
    let removed = {
        let mut link = phones.link();
        let removed = match &link.server {
            Some(server) => server.remove_phone(phone),
            None => phones.store().remove(phone),
        };
        // A timer may be that phone's doing.
        phones.controller.cancel_timer();
        phones.settle(&mut link);
        removed
    };
    removed.map_err(|_| "The phone is removed for now, but that could not be saved. Is the disk full?".to_string())?;
    log::info!("phones: a phone was removed");
    Ok(phones.view(false))
}

#[tauri::command(async)]
pub fn phones_remove_rule(phones: State<'_, Phones>) -> Result<PhonesView, String> {
    firewall::remove()
        .map_err(|e| firewall_message(e, "Windows did not get permission, so the rule is still there."))?;
    Ok(phones.view(false))
}

#[tauri::command(async)]
pub fn phones_set_lights(phones: State<'_, Phones>, effect: String, color: String) -> Result<PhonesView, String> {
    phones.controller.set_lights_setting(&effect, &color)?;
    Ok(phones.view(false))
}
