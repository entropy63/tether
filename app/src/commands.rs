//! What the settings window can ask for.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tether_clip::Store;
use tether_core::{AudioEvent, PhoneRef, Settings, Status, StatusKind, Theme};

use crate::history::{Clip, Problem};
use crate::{window, App};

#[derive(Serialize, Clone)]
pub struct StatusView {
    #[serde(flatten)]
    status: Status,
    text: String,
    hint: Option<&'static str>,
}

#[derive(Serialize, Clone)]
pub struct ClipboardView {
    count: usize,
    bytes: u64,
    shortcut_label: String,
    shortcut_error: Option<String>,
    winv_waiting: bool,
    problem: Option<&'static str>,
    /// Until when the history from before the update is kept; `None` when there is none.
    old_until: Option<u64>,
    /// That one is to be put back, which could not be done yet.
    old_waits: bool,
    /// Until when the history it took the place of is kept.
    after_until: Option<u64>,
}

#[derive(Serialize, Clone)]
pub struct StateView {
    settings: Settings,
    status: StatusView,
    clipboard: ClipboardView,
    version: &'static str,
}

pub fn state_with(app: &AppHandle, status: Status) -> Option<StateView> {
    let state = app.try_state::<App>()?;
    let clip = app.try_state::<Clip>()?;
    Some(view(&state, &clip, status))
}

/// Tell the settings window, if it is open.
pub fn push_state(app: &AppHandle) {
    if app.get_webview_window(window::LABEL).is_none() {
        return;
    }
    if let Some(state) = app.try_state::<App>() {
        // The window may be gone by the time this runs; that is fine.
        let _ = app.emit_to(window::LABEL, "state", state_with(app, state.audio.status()));
    }
}

fn clipboard(app: &App, clip: &Clip) -> ClipboardView {
    let (shortcut_label, shortcut_error, winv_waiting) = clip.keys_view(&app.settings().clipboard);
    let history = clip.history();
    let until = |kept: fn(&Store) -> Option<u64>| {
        history.store.as_ref().and_then(kept).map(|made| made + tether_clip::COPY_KEPT_MS)
    };
    ClipboardView {
        count: history.store.as_ref().map_or(0, |s| s.len()),
        bytes: history.store.as_ref().map_or(0, |s| s.stored_bytes()),
        shortcut_label,
        shortcut_error,
        winv_waiting,
        problem: history.problem.map(Problem::name),
        old_until: until(Store::copied),
        old_waits: history.store.is_none() && clip.goes_back(),
        after_until: until(Store::after),
    }
}

fn view(app: &App, clip: &Clip, status: Status) -> StateView {
    StateView {
        settings: app.settings(),
        status: StatusView { text: status.text(), hint: status.hint(), status },
        clipboard: clipboard(app, clip),
        version: env!("CARGO_PKG_VERSION"),
    }
}

pub fn current(handle: &AppHandle, app: &App) -> StateView {
    view(app, &handle.state::<Clip>(), app.audio.status())
}

#[tauri::command]
pub fn get_state(handle: AppHandle, app: State<'_, App>) -> StateView {
    current(&handle, &app)
}

#[tauri::command]
pub fn window_ready(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// Async: asking Windows for devices can take seconds and must not freeze the UI.
#[tauri::command]
pub async fn list_phones() -> Result<Vec<PhoneRef>, String> {
    tauri::async_runtime::spawn_blocking(tether_win::list_phones)
        .await
        .map_err(|_| "Could not look for phones".to_string())?
}

#[tauri::command]
pub fn set_option(handle: AppHandle, app: State<'_, App>, name: String, value: bool) -> Result<StateView, String> {
    if !["auto_connect", "paused", "start_with_windows"].contains(&name.as_str()) {
        return Err("Unknown setting".into());
    }
    app.update(&handle, |s| match name.as_str() {
        "auto_connect" => s.audio.auto_connect = value,
        "paused" => s.audio.paused = value,
        _ => s.start_with_windows = value,
    })?;
    Ok(current(&handle, &app))
}

/// Async: the main thread must be free to change the windows.
#[tauri::command(async)]
pub fn set_theme(handle: AppHandle, app: State<'_, App>, theme: Theme) -> Result<StateView, String> {
    app.update(&handle, |s| s.theme = theme)?;
    Ok(current(&handle, &app))
}

#[tauri::command]
pub fn select_phone(handle: AppHandle, app: State<'_, App>, id: String, name: String) -> Result<StateView, String> {
    app.update(&handle, |s| s.audio.phone = Some(PhoneRef { id, name }))?;
    Ok(current(&handle, &app))
}

#[tauri::command]
pub fn connect_now(app: State<'_, App>) {
    app.audio.send(AudioEvent::ConnectNow);
}

#[tauri::command]
pub fn disconnect_now(app: State<'_, App>) {
    after_checking(&app, "Disconnect pressed", AudioEvent::DisconnectNow);
}

#[tauri::command]
pub fn reconnect_now(app: State<'_, App>) {
    after_checking(&app, "Reconnect pressed", AudioEvent::Reconnect);
}

/// Either button pressed while connected usually means the sound has stopped: the
/// log gets what Windows says first, so that it shows why. Reconnect then goes
/// through the repair, which reopens the link only if the smaller step is no use.
pub fn after_checking(app: &App, why: &'static str, then: AudioEvent) {
    let audio = app.audio.clone();
    if audio.status().kind != StatusKind::Connected {
        return audio.send(then);
    }
    let repair = app.repair.clone();
    std::thread::spawn(move || {
        tether_win::log_sound_check(why);
        match then {
            AudioEvent::Reconnect => repair.reconnect(),
            then => audio.send(then),
        }
    });
}

pub(crate) fn explorer(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|_| "Windows could not open it".to_string())
}

#[tauri::command]
pub fn open_bluetooth_settings() -> Result<(), String> {
    explorer("ms-settings:bluetooth")
}

#[tauri::command]
pub fn open_log_folder(handle: AppHandle) -> Result<(), String> {
    let dir = handle.path().app_log_dir().map_err(|_| "No log folder".to_string())?;
    explorer(dir)
}
