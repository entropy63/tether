//! What the phone controls beside the tray icon ask for. Read when they open and
//! when something changes while they show; nothing runs for them while closed.

use std::path::Path;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tether_core::StatusKind;
use tether_link::Fingerprint;
use tether_sync::Sending;

use crate::history::{limits, Clip};
use crate::phones::{Phones, TrayPhone};
use crate::{commands, popup, reading, sync, window, App};

#[derive(Serialize)]
pub struct Audio {
    /// A phone has been picked for audio.
    chosen: bool,
    paused: bool,
    can_reconnect: bool,
    text: String,
}

#[derive(Serialize)]
pub struct FileSend {
    name: String,
    done: u64,
    total: u64,
    state: Sending,
}

#[derive(Serialize)]
pub struct TrayState {
    #[serde(flatten)]
    phone: TrayPhone,
    audio: Audio,
    sync: bool,
    send: Option<FileSend>,
}

#[tauri::command(async)]
pub fn tray_state(handle: AppHandle, app: State<'_, App>) -> TrayState {
    let settings = app.settings();
    let status = app.audio.status();
    let chosen = settings.audio.phone.is_some();
    TrayState {
        phone: handle.try_state::<Phones>().map(|p| p.tray_phone()).unwrap_or_default(),
        audio: Audio {
            chosen,
            paused: settings.audio.paused,
            can_reconnect: chosen && !settings.audio.paused && status.kind != StatusKind::Connecting,
            text: status.text_short(),
        },
        sync: settings.clipboard.sync,
        send: sync::sending(&handle).map(|(name, _, s)| FileSend {
            name,
            done: s.done,
            total: s.total,
            state: s.state,
        }),
    }
}

#[tauri::command]
pub fn tray_fit(handle: AppHandle, height: f64) {
    popup::fit(&handle, height);
}

#[tauri::command]
pub fn tray_history(handle: AppHandle) {
    popup::history_from_tray(&handle);
}

/// Async: a window is made, which must not be waited for on the window's own thread.
#[tauri::command(async)]
pub fn tray_settings(handle: AppHandle) {
    popup::hide(&handle);
    window::open(&handle);
}

/// "Send a file". `None`: nothing chosen. `"sending"`: the phone is fetching it.
/// `"transfer"`: it waits on the phone for a tap (an older phone app).
#[tauri::command(async)]
pub fn tray_send_file(handle: AppHandle, app: State<'_, App>) -> Result<Option<&'static str>, String> {
    if !app.settings().clipboard.sync {
        return Err("Turn on clipboard sync to send files.".into());
    }
    let owner = popup::hold(&handle, true);
    let picked = tether_win::pick_file(owner);
    popup::hold(&handle, false);
    let Some(path) = picked else { return Ok(None) };
    Ok(Some(if send_file(&handle, &app, &path)? { "sending" } else { "transfer" }))
}

/// Send the file at `path` to the phone. `true`: the phone fetches it, now or when it is
/// back. `false`: it waits on the phone for a tap (an older phone app).
pub fn send_file(handle: &AppHandle, app: &App, path: &Path) -> Result<bool, String> {
    // Before the file is added: nothing is, when nobody is there to have it.
    let to = handle.try_state::<Phones>().and_then(|p| Fingerprint::from_hex(&p.tray_phone().id));
    let to = to.ok_or("No phone is paired.")?;
    let clip = handle.try_state::<Clip>().ok_or("The history is not ready")?;
    let id = clip
        .add_file(path, &limits(&app.settings().clipboard))
        .ok_or("That file could not be added. Folders cannot be sent.")?;
    reading::wake(handle);
    sync::changed(handle);
    commands::push_state(handle);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(sync::send(handle, to, &id, name))
}

#[tauri::command(async)]
pub fn tray_stop_send(handle: AppHandle) {
    sync::stop_send(&handle);
}
