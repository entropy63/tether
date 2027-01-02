//! The phone as this PC's webcam: the switch, the camera that Windows shows to apps, and the
//! second process that decodes the video while an app uses it. The rules are in
//! `tether_control::camera`; what the pages get is in `docs/camera-page.md`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tether_control::camera::{
    Asks, CameraPart, CameraRoom, Chosen, Ended, Feed, Folder, Heard, Hears, Host, Microphone, NoSound, Place, SetupNo,
    Source, Studio, Times, Turned, View, Wishes,
};
use tether_control::camera_files::VERSION;
use tether_control::camera_setup::{self, Removed};
use tether_core::{files, settings::CameraKeeps};
use tether_frames::{Offer, Say};
use tether_link::camera::{CameraKept, LensId};
use tether_link::Fingerprint;
use tether_win::camera::{chosen_ear, Address, Child, Device, Ear, Listener, NoEar, Sound, Who};

use crate::phones::{self, Phones};
use crate::{commands, popup, window, App};

/// Starts the program as the second process.
pub const FLAG: &str = "--camera";
/// Only looks whether the graphics card decodes the largest video.
pub const CARD_FLAG: &str = "--camera-card";
/// Run by the uninstaller, after the person's yes.
pub const REMOVE_FLAG: &str = "--remove-camera";
/// Tells the pages to ask for `camera_state` again.
const EVENT: &str = "camera";
/// The camera part, see `build.rs`. Empty: this Tether was built without.
const PART: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/camera-part.dll"));

// Of Windows' answers, those that the person can do something about.
const ACCESS_DENIED: u32 = 0x8007_0005;
const NOT_REGISTERED: u32 = 0x8004_0154;

pub struct Camera(Arc<Host<ThisPc>>);

pub struct ThisPc {
    app: AppHandle,
    local: PathBuf,
    kept: PathBuf,
}

/// In this order they go: first the camera, then what apps reach through it.
pub struct TheCamera {
    _device: Device,
    _listener: Listener,
}

impl Place for ThisPc {
    type Camera = TheCamera;

    fn part(&self) -> CameraPart {
        match camera_setup::installed() {
            Some(VERSION) => CameraPart::Now,
            Some(_) => CameraPart::Old,
            None => CameraPart::None,
        }
    }

    fn add(&self) -> Result<(), SetupNo> {
        camera_setup::add(PART, &self.local).map_err(no)
    }

    fn remove(&self) -> Result<bool, SetupNo> {
        camera_setup::remove().map(|left| left == Removed::FileStays).map_err(no)
    }

    fn make(&self, offer: Offer, host: &Arc<Host<Self>>) -> Result<TheCamera, String> {
        let weak = Arc::downgrade(host);
        let used = Box::new(move |used: tether_win::camera::Used| {
            if let Some(host) = weak.upgrade() {
                host.used(used.ask, |asks, ended| second(used, asks, ended));
            }
        });
        let made = Listener::start(Who::CameraService, used).and_then(|(listener, address): (_, Address)| {
            Ok(TheCamera { _device: Device::make(&address, offer, None)?, _listener: listener })
        });
        made.map_err(|e| {
            let code = e.code().0 as u32;
            log::warn!("camera: not made, windows code {code:#x}");
            match code {
                ACCESS_DENIED => {
                    "Windows does not let apps use the camera. Check Settings > Privacy > Camera.".to_string()
                }
                NOT_REGISTERED => "The camera part is missing. Turn the switch off and on again.".to_string(),
                _ => format!("Windows could not make the camera (code {code:#x})."),
            }
        })
    }

    /// In a process of its own: a fault in a driver would end Tether, and what it loads would stay.
    fn card(&self) -> bool {
        const PATIENCE: Duration = Duration::from_secs(10);
        let Ok(mut child) = this_program().and_then(|mut c| hidden(c.arg(CARD_FLAG)).spawn()) else { return false };
        let begun = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(code)) => return code.code() == Some(1),
                Ok(None) if begun.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(50)),
                _ => {
                    let _ = child.kill();
                    return false;
                }
            }
        }
    }

    fn keep_switch(&self, on: bool) -> Result<(), String> {
        let app = self.app.try_state::<App>().ok_or("Tether is not ready yet.")?;
        app.update(&self.app, |s| s.camera = on)
    }

    fn keep(&self, kept: &CameraKept) {
        let saved =
            serde_json::to_vec(kept).map_err(std::io::Error::other).and_then(|data| files::replace(&self.kept, &data));
        if let Err(e) = saved {
            log::warn!("camera: what was chosen is not saved: {}", e.kind());
        }
    }

    fn changed(&self) {
        changed(&self.app);
    }

    fn watch(&self, asks: Asks, ended: Ended) -> std::io::Result<Arc<dyn Feed>> {
        let mut command = this_program()?;
        command.arg(FLAG);
        Ok(Arc::new(Second(Child::watch(command, asks, ended)?)))
    }

    fn wishes(&self) -> Wishes {
        let keeps = self.app.try_state::<App>().map(|app| app.settings().camera_keeps).unwrap_or_default();
        // Without such a folder, next to the history.
        let usual = |folder: tauri::Result<PathBuf>| folder.unwrap_or_else(|_| self.local.clone()).join("Tether");
        let path = self.app.path();
        Wishes {
            photos: Folder { chosen: keeps.photos.map(Into::into), usual: usual(path.picture_dir()) },
            videos: Folder { chosen: keeps.videos.map(Into::into), usual: usual(path.video_dir()) },
            turned: if keeps.one_file { Turned::Same } else { Turned::New },
            sound: Source::named(&keeps.sound).unwrap_or_default(),
        }
    }

    fn studio(&self) -> Arc<dyn Studio> {
        Arc::new(tether_control::film::ThisPc)
    }

    fn microphone(&self, hears: Hears) -> Box<dyn Microphone> {
        let heard = move |sound: Result<Sound, NoEar>| {
            hears(sound.map(|Sound { at, shifted, data }| Heard { at, shifted, data }).map_err(no_sound));
        };
        Box::new(Listens(Ear::open(Box::new(heard))))
    }

    fn chosen_microphone(&self) -> Chosen {
        let (name, no) = chosen_ear();
        Chosen { name, no: no.map(no_sound) }
    }
}

struct Listens(Ear);

impl Microphone for Listens {
    fn shift(&self, samples: i64) {
        self.0.shift(samples);
    }
}

fn no_sound(why: NoEar) -> NoSound {
    match why {
        NoEar::None => NoSound::PcNone,
        NoEar::Off => NoSound::PcOff,
        NoEar::Taken => NoSound::PcTaken,
        NoEar::Failed => NoSound::PcFailed,
    }
}

/// The names of the devices may be others now, or something of the camera.
pub fn changed(app: &AppHandle) {
    if app.get_webview_window(window::LABEL).is_some() {
        // The window may be gone by the time this runs; that is fine.
        let _ = app.emit_to(window::LABEL, EVENT, ());
    }
    popup::tell_phone(app, EVENT);
    crate::tray::set_recording(app, host(app).ok().and_then(|host| host.room.recording()));
}

fn no(error: camera_setup::Error) -> SetupNo {
    match error {
        camera_setup::Error::Refused => SetupNo::Refused,
        _ => SetupNo::Failed,
    }
}

fn this_program() -> std::io::Result<Command> {
    Ok(Command::new(std::env::current_exe()?))
}

fn hidden(command: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW)
}

fn second(used: tether_win::camera::Used, asks: Asks, ended: Ended) -> std::io::Result<Second> {
    let mut command = this_program()?;
    command.arg(FLAG);
    Child::start(command, used, asks, ended).map(Second)
}

/// The second process of one app, or of the preview alone.
struct Second(Child);

impl Feed for Second {
    fn look(&self, turn: u8) {
        self.0.look(turn);
    }

    fn picture(&self, key: bool, data: &[u8]) {
        self.0.picture(key, data);
    }

    fn show(&self, say: Option<Say>) {
        self.0.show(say);
    }

    fn preview(&self, after: u32) -> Option<(u32, Vec<u8>)> {
        self.0.preview(after)
    }

    fn lines(&self) -> u16 {
        self.0.lines()
    }
}

/// This Tether was built with the camera part, and this Windows has such cameras.
fn there_can_be_one(part: &[u8]) -> bool {
    !part.is_empty() && Device::on_this_windows()
}

/// Before the phones may connect. `None`: there is no such camera on this PC.
pub fn start(app: &AppHandle, local: &Path) -> Option<Arc<CameraRoom>> {
    if !there_can_be_one(PART) {
        return None;
    }
    let kept = local.join("camera.json");
    let chosen = std::fs::read(&kept).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
    let place = ThisPc { app: app.clone(), local: local.to_path_buf(), kept };
    let host = Host::new(chosen, place, Times::default())
        .map_err(|e| log::error!("camera: it did not start: {}", e.kind()))
        .ok()?;
    host.start(app.try_state::<App>().is_some_and(|a| a.settings().camera));
    let room = host.room.clone();
    app.manage(Camera(host));
    Some(room)
}

/// Tether ends: the camera goes, before what it needs does.
pub fn stop(app: &AppHandle) {
    if let Some(camera) = app.try_state::<Camera>() {
        camera.0.stop();
    }
}

/// Run by the uninstaller.
pub fn remove() -> bool {
    camera_setup::remove().is_ok()
}

/// The camera view of `docs/camera-page.md`.
pub fn view(app: &AppHandle) -> View {
    let Some(camera) = app.try_state::<Camera>() else { return View::default() };
    let paired = app.try_state::<Phones>().map(|p| p.list()).unwrap_or_default();
    camera.0.view(&paired)
}

#[tauri::command(async)]
pub fn camera_state(app: AppHandle) -> View {
    view(&app)
}

fn host(app: &AppHandle) -> Result<Arc<Host<ThisPc>>, String> {
    app.try_state::<Camera>().map(|c| c.0.clone()).ok_or("This PC cannot show a phone as a webcam.".into())
}

#[tauri::command(async)]
pub fn camera_switch(app: AppHandle, on: bool, install: bool) -> Result<View, String> {
    host(&app)?.switch(on, install)?;
    Ok(view(&app))
}

#[tauri::command(async)]
pub fn camera_remove(app: AppHandle) -> Result<View, String> {
    host(&app)?.remove()?;
    Ok(view(&app))
}

/// The person pressed "Update": Windows asks once.
#[tauri::command(async)]
pub fn camera_update(app: AppHandle) -> Result<View, String> {
    host(&app)?.update()?;
    Ok(view(&app))
}

/// The camera on or off without an app. On: it goes off by itself after a minute if nobody looks at it and
/// nothing is recorded.
#[tauri::command(async)]
pub fn camera_hand(app: AppHandle, on: bool) -> Result<View, String> {
    host(&app)?.by_hand(on)?;
    Ok(view(&app))
}

/// Records into a file, or ends that. With the camera off it is turned on.
#[tauri::command(async)]
pub fn camera_record(app: AppHandle, on: bool) -> Result<View, String> {
    host(&app)?.record(on)?;
    Ok(view(&app))
}

/// A photo in the camera's full quality. Answers when it is saved or has failed.
#[tauri::command(async)]
pub fn camera_photo(app: AppHandle) -> Result<View, String> {
    host(&app)?.photo()?;
    Ok(view(&app))
}

/// Both are for the next recording, and what is not given stays. `turned`: "new" or "same". `sound`: "phone",
/// "pc" or "none".
#[tauri::command(async)]
pub fn camera_keep(app: AppHandle, turned: Option<String>, sound: Option<String>) -> Result<View, String> {
    let known = turned.as_deref().is_none_or(|turned| ["new", "same"].contains(&turned));
    if !known || sound.as_deref().is_some_and(|sound| Source::named(sound).is_none()) {
        return Err("Unknown choice".into());
    }
    keeps(&app, |keeps| {
        if let Some(turned) = turned {
            keeps.one_file = turned == "same";
        }
        if let Some(sound) = sound {
            keeps.sound = sound;
        }
    })
}

fn keeps(app: &AppHandle, change: impl FnOnce(&mut CameraKeeps)) -> Result<View, String> {
    app.try_state::<App>().ok_or("Tether is not ready yet.")?.update(app, |s| change(&mut s.camera_keeps))?;
    changed(app);
    Ok(view(app))
}

/// Of the two folders, as the pages call them.
fn videos(which: &str) -> Result<bool, String> {
    match which {
        "photos" => Ok(false),
        "videos" => Ok(true),
        _ => Err("Unknown folder".into()),
    }
}

/// Windows' own box for a folder. Nothing chosen in it: all stays as it was.
#[tauri::command(async)]
pub fn camera_folder_pick(app: AppHandle, window: WebviewWindow, which: String) -> Result<View, String> {
    let videos = videos(&which)?;
    let from_popup = window.label() == popup::LABEL;
    let owner = if from_popup { popup::hold(&app, true) } else { window.hwnd().map_or(0, |h| h.0 as isize) };
    let picked = tether_win::pick_folder(owner, if videos { "Recordings" } else { "Photos" });
    if from_popup {
        popup::hold(&app, false);
    }
    let Some(picked) = picked else { return Ok(view(&app)) };
    let picked = picked.into_os_string().into_string().map_err(|_| "Tether cannot use this folder.")?;
    keeps(&app, |keeps| *(if videos { &mut keeps.videos } else { &mut keeps.photos }) = Some(picked))
}

/// Shows it in Windows' Explorer: where things go now.
#[tauri::command(async)]
pub fn camera_folder(app: AppHandle, which: String) -> Result<View, String> {
    let wishes = host(&app)?.wishes();
    let folder = if videos(&which)? { wishes.videos } else { wishes.photos };
    std::fs::create_dir_all(folder.now()).map_err(|_| "This folder cannot be opened.")?;
    commands::explorer(folder.now())?;
    Ok(view(&app))
}

/// Shows a photo or a recording in its folder. `id`: of `saved`.
#[tauri::command(async)]
pub fn camera_show(app: AppHandle, id: u64) -> Result<View, String> {
    use std::os::windows::process::CommandExt;
    let path = host(&app)?.path(id)?;
    // No file name has a quote in it. Explorer wants them just here, and not around all of it.
    let shown = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    shown.map_err(|_| "Windows could not open it")?;
    Ok(view(&app))
}

/// What the person did with the device that they saw as the camera.
fn with(app: &AppHandle, device: &str, what: impl FnOnce(&CameraRoom, Fingerprint)) -> Result<View, String> {
    let phone = Fingerprint::from_hex(device).ok_or("Unknown device")?;
    what(&host(app)?.room, phone);
    Ok(view(app))
}

#[tauri::command(async)]
pub fn camera_choose(app: AppHandle, id: String) -> Result<View, String> {
    let paired = app.try_state::<Phones>().map(|p| p.list()).unwrap_or_default();
    if !paired.iter().any(|p| p.fingerprint.to_hex() == id) {
        return Err("This device is not paired any more.".into());
    }
    with(&app, &id, |room, phone| {
        log::info!("camera: {} is chosen", phones::device(&app, phone));
        room.choose(phone);
    })
}

#[tauri::command(async)]
pub fn camera_side(app: AppHandle, device: String, front: bool) -> Result<View, String> {
    with(&app, &device, |room, phone| room.use_side(phone, front))
}

#[tauri::command(async)]
pub fn camera_lens(app: AppHandle, device: String, lens: String) -> Result<View, String> {
    let lens = LensId::new(&lens).ok_or("Unknown lens")?;
    with(&app, &device, |room, phone| room.use_lens(phone, lens))
}

#[tauri::command(async)]
pub fn camera_quality(app: AppHandle, device: String, lines: u16) -> Result<View, String> {
    with(&app, &device, |room, phone| room.use_height(phone, lines))
}

/// `rate`: pictures a second, 0 for "Auto".
#[tauri::command(async)]
pub fn camera_rate(app: AppHandle, device: String, rate: u8) -> Result<View, String> {
    with(&app, &device, |room, phone| room.use_rate(phone, rate))
}

#[tauri::command(async)]
pub fn camera_auto(app: AppHandle, device: String, on: bool) -> Result<View, String> {
    with(&app, &device, |room, phone| room.use_auto(phone, on))
}

#[tauri::command(async)]
pub fn camera_zoom(app: AppHandle, device: String, total: u16) -> Result<View, String> {
    with(&app, &device, |room, phone| room.zoom(phone, total))
}

#[tauri::command(async)]
pub fn camera_move(app: AppHandle, device: String, right: f64, down: f64, begin: bool) -> Result<View, String> {
    with(&app, &device, |room, phone| room.drag(phone, right, down, begin))
}

#[tauri::command(async)]
pub fn camera_middle(app: AppHandle, device: String) -> Result<View, String> {
    with(&app, &device, |room, phone| room.middle(phone))
}

/// In place of a rate: no video is seen now.
const NO_RATE: u16 = u16::MAX;

/// The preview of the popup, and with it how the video comes: 8 bytes, little-endian, and a JPEG if
/// there is a new one. Nothing at all while the camera is off. It waits up to a second. Nothing of
/// it is saved or logged.
#[tauri::command(async)]
pub fn camera_picture(app: AppHandle, after: u32) -> Response {
    let Ok(host) = host(&app) else { return Response::new(Vec::new()) };
    const SOON: Duration = Duration::from_millis(250);
    let begun = Instant::now();
    let fresh = host.preview(after);
    if fresh.is_none() {
        // A page that has not heard of it yet would ask without end, and so would one without a preview.
        std::thread::sleep(SOON.saturating_sub(begun.elapsed()));
        if !host.room.using() {
            return Response::new(Vec::new());
        }
    }
    Response::new(answer(after, fresh, host.room.coming()))
}

/// The number of the picture (the last one's if there is no new one), the pictures a second and the
/// lines of the video, the picture.
fn answer(after: u32, fresh: Option<(u32, Vec<u8>)>, rate: Option<(u16, u16)>) -> Vec<u8> {
    let (number, jpeg) = fresh.unwrap_or((after, Vec::new()));
    let (rate, lines) = rate.unwrap_or((NO_RATE, 0));
    [&number.to_le_bytes()[..], &rate.to_le_bytes(), &lines.to_le_bytes(), &jpeg].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_rides_on_the_preview_and_comes_without_one() {
        let with = answer(7, Some((258, vec![0xFF, 0xD8])), Some((26, 720)));
        assert_eq!(with, [2, 1, 0, 0, 26, 0, 0xD0, 2, 0xFF, 0xD8]);
        assert_eq!(answer(7, None, Some((0, 2160))), [7, 0, 0, 0, 0, 0, 0x70, 8]);
        assert_eq!(answer(7, None, None), [7, 0, 0, 0, 0xFF, 0xFF, 0, 0]);
    }

    /// Run both ways before a release: with the camera part in the program the pages get a camera, and
    /// without it they get what hides it.
    #[test]
    fn a_camera_is_possible_only_with_the_part_in_the_program() {
        assert!(!there_can_be_one(b""));
        assert_eq!(serde_json::to_value(View::default()).unwrap()["possible"], false);
        match option_env!("TETHER_CAMERA_DLL").filter(|dll| !dll.is_empty()) {
            None => assert!(PART.is_empty() && !there_can_be_one(PART)),
            Some(dll) => {
                assert!(PART.starts_with(b"MZ"));
                assert_eq!(PART, std::fs::read(dll).unwrap(), "the one that was built, byte for byte");
                assert_eq!(there_can_be_one(PART), Device::on_this_windows());
            }
        }
    }
}
