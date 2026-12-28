//! Tether as a tool for Claude on this PC: joins the pipe and its rules (`tether-mcp`) to
//! what the app already does for the phone, and the page "Claude" in the settings.
//!
//! While "Let Claude use Tether" is off there is no pipe and no thread.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tether_clip::Store;
use tether_control::SystemMachine;
use tether_core::settings::ClaudeSettings;
use tether_link::Fingerprint;
use tether_mcp::connect;
use tether_mcp::desk::{Desk, Switches, Timer};
use tether_mcp::lines::Line;
use tether_mcp::pipe::{Place, Server};
use tether_mcp::work::{Around, PhoneNow, Work};

use crate::commands::{current, StateView};
use crate::history::{now_ms, Clip};
use crate::phones::Phones;
use crate::{tray_view, window, App};

/// Tells the settings page to ask for `claude_state` again.
const EVENT: &str = "claude";

pub struct Claude {
    desk: Desk,
    pipe: Mutex<Pipe>,
}

#[derive(Default)]
struct Pipe {
    server: Option<Server>,
    /// It is on, and Windows did not let the pipe be made.
    failed: bool,
}

struct AppAround(AppHandle);

impl Around for AppAround {
    fn phone(&self) -> Option<PhoneNow> {
        let phone = self.0.try_state::<Phones>()?.tray_phone(None);
        phone.paired.then_some(PhoneNow {
            id: Fingerprint::from_hex(&phone.id),
            name: phone.name,
            connected: phone.connected,
            battery: phone.battery,
            charging: phone.charging,
            media: phone.media,
        })
    }

    fn connected(&self) -> Vec<(Fingerprint, String)> {
        self.0.try_state::<Phones>().map(|p| p.connected()).unwrap_or_default()
    }

    fn sync_on(&self) -> bool {
        self.0.try_state::<App>().is_some_and(|a| a.settings().clipboard.sync)
    }

    fn send_file(&self, path: &Path) -> Result<bool, String> {
        let app = self.0.try_state::<App>().ok_or("Tether is still starting.")?;
        tray_view::send_file(&self.0, &app, path, None)
    }

    fn own_folders(&self) -> Vec<PathBuf> {
        let path = self.0.path();
        let all = [path.app_config_dir(), path.app_data_dir(), path.app_local_data_dir(), path.app_log_dir()];
        all.into_iter().flatten().collect()
    }

    fn history(&self, look: &mut dyn FnMut(&Store)) -> bool {
        let Some(clip) = self.0.try_state::<Clip>() else { return false };
        let history = clip.history();
        history.store.as_ref().map(look).is_some()
    }

    fn now_ms(&self) -> u64 {
        now_ms()
    }
}

fn switches(s: ClaudeSettings) -> Switches {
    Switches { on: s.on, power: s.power, clipboard: s.clipboard }
}

impl Claude {
    fn pipe(&self) -> MutexGuard<'_, Pipe> {
        self.pipe.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// After the phones: the controller is theirs.
pub fn start(app: &AppHandle) {
    let Some(phones) = app.try_state::<Phones>() else { return };
    let work: Work<SystemMachine, _> = Work::new(phones.controller(), AppAround(app.clone()));
    let page = app.clone();
    let heard = move || {
        if page.get_webview_window(window::LABEL).is_some() {
            // The window may be gone by the time this runs; that is fine.
            let _ = page.emit_to(window::LABEL, EVENT, ());
        }
    };
    app.manage(Claude { desk: Desk::new(work, heard), pipe: Mutex::default() });
    apply(app);
}

/// Do what the settings say now.
pub fn apply(app: &AppHandle) {
    let (Some(claude), Some(state)) = (app.try_state::<Claude>(), app.try_state::<App>()) else { return };
    // At once, also for a call that is just coming in.
    claude.desk.set_switches(switches(state.settings().claude));
    let mut pipe = claude.pipe();
    // Read again: of two changes the later one counts, whichever gets here first.
    let now = switches(state.settings().claude);
    claude.desk.set_switches(now);
    pipe.failed = false;
    match (&pipe.server, now.on) {
        (Some(server), true) => server.changed(),
        (Some(_), false) => {
            pipe.server = None;
            log::info!("claude: off");
        }
        (None, true) => match Server::start(Place::real(), claude.desk.clone()) {
            Ok(server) => {
                pipe.server = Some(server);
                log::info!("claude: on");
            }
            Err(e) => {
                pipe.failed = true;
                log::error!("claude: {e}");
            }
        },
        (None, false) => {}
    }
}

/// The controller says so of every timer; the page looks whether it is Claude's.
pub fn timer_changed(app: &AppHandle) {
    if let Some(claude) = app.try_state::<Claude>() {
        claude.desk.tell();
    }
}

/// Tether is quitting: nothing more is taken. Windows closes the pipe with the program.
pub fn close(app: &AppHandle) {
    if let Some(claude) = app.try_state::<Claude>() {
        claude.desk.set_switches(Switches::default());
    }
}

#[derive(Serialize)]
pub struct ClaudeView {
    /// Claude's timer while it runs.
    timer: Option<Timer>,
    /// The last things done, the newest first.
    lines: Vec<Line>,
    /// What to paste for Claude Code, and for the desktop app.
    code: String,
    desktop: String,
    failed: bool,
}

#[tauri::command(async)]
pub fn claude_state(claude: State<'_, Claude>) -> ClaudeView {
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    let pipe = claude.pipe();
    ClaudeView {
        timer: claude.desk.timer(),
        lines: claude.desk.lines(),
        code: connect::claude_code(&exe),
        desktop: connect::desktop_app(&exe),
        failed: pipe.failed || pipe.server.as_ref().is_some_and(Server::lost),
    }
}

/// "Cancel timer": only the one that the page shows. When that is gone already, the page has
/// been told and looks again.
#[tauri::command(async)]
pub fn cancel_claude_timer(claude: State<'_, Claude>, number: u64) {
    claude.desk.cancel_timer(number);
}

/// Async: turning it off waits until the last connection is closed.
#[tauri::command(async)]
pub fn set_claude(handle: AppHandle, app: State<'_, App>, name: String, value: bool) -> Result<StateView, String> {
    if !["on", "power", "clipboard"].contains(&name.as_str()) {
        return Err("Unknown setting".into());
    }
    app.update(&handle, |s| match name.as_str() {
        "on" => s.claude.on = value,
        "power" => s.claude.power = value,
        _ => s.claude.clipboard = value,
    })?;
    Ok(current(&handle, &app))
}
