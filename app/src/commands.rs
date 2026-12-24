//! What the settings window can ask for.

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tether_core::{AudioEvent, PhoneRef, Settings, Status};

use crate::App;

#[derive(Serialize, Clone)]
pub struct StatusView {
    #[serde(flatten)]
    status: Status,
    text: String,
    hint: Option<&'static str>,
}

#[derive(Serialize, Clone)]
pub struct StateView {
    settings: Settings,
    status: StatusView,
    version: &'static str,
}

pub fn state_with(app: &AppHandle, status: Status) -> Option<StateView> {
    let state = app.try_state::<App>()?;
    Some(view(&state, status))
}

fn view(app: &App, status: Status) -> StateView {
    StateView {
        settings: app.settings(),
        status: StatusView { text: status.text(), hint: status.hint(), status },
        version: env!("CARGO_PKG_VERSION"),
    }
}

fn current(app: &App) -> StateView {
    view(app, app.audio.status())
}

#[tauri::command]
pub fn get_state(app: State<'_, App>) -> StateView {
    current(&app)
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
    Ok(current(&app))
}

#[tauri::command]
pub fn select_phone(handle: AppHandle, app: State<'_, App>, id: String, name: String) -> Result<StateView, String> {
    app.update(&handle, |s| s.audio.phone = Some(PhoneRef { id, name }))?;
    Ok(current(&app))
}

#[tauri::command]
pub fn connect_now(app: State<'_, App>) {
    app.audio.send(AudioEvent::ConnectNow);
}

#[tauri::command]
pub fn disconnect_now(app: State<'_, App>) {
    app.audio.send(AudioEvent::DisconnectNow);
}

fn explorer(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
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
