//! What the phone controls beside the tray icon ask for. Read when they open and
//! when something changes while they show; nothing runs for them while closed.

use std::path::Path;

use base64::Engine;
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
    /// Whose sound it is, where several are paired: not the one that is shown, perhaps.
    device: Option<String>,
}

#[derive(Serialize)]
pub struct FileSend {
    name: String,
    done: u64,
    total: u64,
    state: Sending,
    /// The name of the device it is for, where several are paired.
    to: Option<String>,
    /// Whether that device is connected.
    there: bool,
}

#[derive(Serialize)]
pub struct TrayState {
    #[serde(flatten)]
    phone: TrayPhone,
    audio: Audio,
    sync: bool,
    send: Option<FileSend>,
    song: Option<TraySong>,
    #[cfg(windows)]
    camera: tether_control::camera::View,
}

/// What the phone shown plays. Of this page only: it is in no other answer, and Claude
/// is told what [`TrayPhone`] holds.
#[derive(Serialize)]
pub struct TraySong {
    title: String,
    artist: String,
    playing: bool,
    /// As of now: the page counts on from it.
    position_ms: Option<u64>,
    length_ms: Option<u64>,
    speed: u16,
    picture: Option<String>,
    /// That picture can be had with `tray_picture`.
    here: bool,
}

#[tauri::command(async)]
pub fn tray_state(handle: AppHandle, app: State<'_, App>, id: Option<String>) -> TrayState {
    let settings = app.settings();
    let status = app.audio.status();
    let chosen = settings.audio.phone.is_some();
    // `id`: the one that is shown already.
    let phone = handle.try_state::<Phones>().map(|p| p.tray_phone(id.as_deref())).unwrap_or_default();
    let several = !phone.devices.is_empty();
    let send = sync::sending(&handle).map(|(name, to, s)| {
        let to = to.to_hex();
        let to = phone.devices.iter().find(|d| d.id == to);
        FileSend {
            name,
            done: s.done,
            total: s.total,
            state: s.state,
            to: to.map(|d| d.name.clone()),
            there: to.map_or(phone.connected, |d| d.connected),
        }
    });
    let song = Fingerprint::from_hex(&phone.id).and_then(|id| handle.try_state::<Phones>()?.song_of(id)).map(
        |(song, picture)| TraySong {
            title: song.title,
            artist: song.artist,
            playing: song.playing,
            position_ms: song.position_ms,
            length_ms: song.length_ms,
            speed: song.speed,
            picture: song.picture,
            here: picture.is_some(),
        },
    );
    TrayState {
        phone,
        audio: Audio {
            chosen,
            paused: settings.audio.paused,
            can_reconnect: chosen && !settings.audio.paused && status.kind != StatusKind::Connecting,
            text: status.text_short(),
            device: settings.audio.phone.map(|p| p.name).filter(|_| several),
        },
        sync: settings.clipboard.sync,
        send,
        song,
        #[cfg(windows)]
        camera: crate::camera::view(&handle),
    }
}

/// The picture of the song shown, for an `img`. `None`: it plays something else by now.
#[tauri::command(async)]
pub fn tray_picture(phones: State<'_, Phones>, id: String, picture: String) -> Option<String> {
    let (_, now) = phones.song_of(Fingerprint::from_hex(&id)?)?;
    let now = now.filter(|p| p.id() == picture)?;
    Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(now.jpeg())))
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
/// `"transfer"`: it waits on the phone for a tap (an older phone app). `"choose"`: several
/// are paired, and `tray_send_to` says which one gets it.
#[tauri::command(async)]
pub fn tray_send_file(handle: AppHandle, app: State<'_, App>) -> Result<Option<&'static str>, String> {
    can_send(&app)?;
    let owner = popup::hold(&handle, true);
    let picked = tether_win::pick_file(owner);
    popup::hold(&handle, false);
    let Some(path) = picked else { return Ok(None) };
    if handle.try_state::<Phones>().is_some_and(|p| p.paired().len() > 1) {
        sync::choose(&handle, Some(path));
        return Ok(Some("choose"));
    }
    Ok(Some(told(send_file(&handle, &app, &path, None)?)))
}

/// Who gets the file that was picked. `None`: nobody, after all.
#[tauri::command(async)]
pub fn tray_send_to(
    handle: AppHandle,
    app: State<'_, App>,
    phones: State<'_, Phones>,
    id: Option<String>,
) -> Result<Option<&'static str>, String> {
    // Taken out: one press sends one file.
    let path = sync::choose(&handle, None);
    let Some(id) = id else { return Ok(None) };
    can_send(&app)?;
    let to = Fingerprint::from_hex(&id).filter(|to| phones.paired().contains(to));
    let to = to.ok_or("This device is not paired any more.")?;
    let path = path.ok_or("Choose the file again.")?;
    Ok(Some(told(send_file(&handle, &app, &path, Some(to))?)))
}

fn can_send(app: &App) -> Result<(), String> {
    app.settings().clipboard.sync.then_some(()).ok_or_else(|| "Turn on clipboard sync to send files.".into())
}

fn told(fetches: bool) -> &'static str {
    if fetches {
        "sending"
    } else {
        "transfer"
    }
}

/// Send the file at `path` to this device, or to the one of the tray controls. `true`: the
/// phone fetches it, now or when it is back. `false`: it waits on the phone for a tap (an
/// older phone app).
pub fn send_file(handle: &AppHandle, app: &App, path: &Path, to: Option<Fingerprint>) -> Result<bool, String> {
    // Before the file is added: nothing is, when nobody is there to have it.
    let shown = || handle.try_state::<Phones>().and_then(|p| Fingerprint::from_hex(&p.tray_phone(None).id));
    let to = to.or_else(shown).ok_or("No phone is paired.")?;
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
