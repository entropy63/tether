//! Icon near the clock and its menu.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tether_core::menu::{find_entries, plain, sound_title, to_ring};
use tether_core::{AudioEvent, Status, StatusKind};
use tether_link::types::MediaAction;
use tether_link::Fingerprint;
use tether_win::Rect;

use crate::{commands, phones, popup, window, App};

const ID: &str = "tether";
const FIND: &str = "Find my phone";
/// Shown greyed: a phone hears a call only while it is connected.
const FIND_NONE: &str = "Find my phone (no device connected)";

pub struct TrayItems {
    status: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    reconnect: MenuItem<Wry>,
    sync: CheckMenuItem<Wry>,
    find: MenuItem<Wry>,
    /// In place of `find` while several devices are paired and one is connected.
    find_menu: Submenu<Wry>,
    find_sub: AtomicBool,
    /// What `find_menu` was last made of.
    find_list: Mutex<Vec<(String, String)>>,
    menu: Menu<Wry>,
    sound: Submenu<Wry>,
    sound_mute: MenuItem<Wry>,
    sound_keys: [MenuItem<Wry>; 3],
    /// Whether `sound` is in the menu: only for a phone that can be controlled.
    sound_shown: AtomicBool,
    /// Since when the camera records, in milliseconds of this PC's clock.
    records: Mutex<Option<u64>>,
}

/// Where "Find my phone" is: after "Clipboard sync".
const FIND_AT: usize = 4;
/// Where "Phone sound" goes: after "Find my phone".
const SOUND_AT: usize = 5;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "status", "Phone audio", false, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause connection", true, false, None::<&str>)?;
    let reconnect = MenuItem::with_id(app, "reconnect", "Reconnect phone audio", false, None::<&str>)?;
    let sync = CheckMenuItem::with_id(app, "sync", "Clipboard sync", true, true, None::<&str>)?;
    let find = MenuItem::with_id(app, "find", FIND_NONE, false, None::<&str>)?;
    let find_menu = Submenu::new(app, FIND, true)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let line1 = PredefinedMenuItem::separator(app)?;
    let line2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&status, &pause, &reconnect, &sync, &find, &line1, &settings, &line2, &quit])?;
    let sound_keys = [
        MenuItem::with_id(app, "sound-play", "Play or pause", true, None::<&str>)?,
        MenuItem::with_id(app, "sound-next", "Next", true, None::<&str>)?,
        MenuItem::with_id(app, "sound-previous", "Previous", true, None::<&str>)?,
    ];
    let sound_mute = MenuItem::with_id(app, "sound-mute", "Mute", true, None::<&str>)?;
    let [play, next, previous] = &sound_keys;
    let sound = Submenu::with_items(app, "Phone sound", true, &[play, next, previous, &sound_mute])?;

    // A left click opens the phone controls; the menu is the right click's.
    let builder = TrayIconBuilder::with_id(ID).tooltip("Tether").menu(&menu).show_menu_on_left_click(false);
    let builder = builder.on_tray_icon_event(|tray, event| clicked(tray.app_handle(), event));
    let mut tray = builder.on_menu_event(|app, event| {
        match event.id().as_ref() {
            "pause" => {
                if let Some(state) = app.try_state::<App>() {
                    // The tick has already flipped; store what it now shows.
                    let paused = !state.settings().audio.paused;
                    if state.update(app, |s| s.audio.paused = paused).is_err() {
                        refresh(app);
                    }
                }
            }
            "reconnect" => {
                if let Some(state) = app.try_state::<App>() {
                    commands::after_checking(&state, "Reconnect pressed", AudioEvent::Reconnect);
                }
            }
            "sync" => {
                if let Some(state) = app.try_state::<App>() {
                    let on = !state.settings().clipboard.sync;
                    if state.update(app, |s| s.clipboard.sync = on).is_err() {
                        refresh(app);
                    }
                    commands::push_state(app);
                }
            }
            "sound-play" => phones::sound_from_tray(app, Some(MediaAction::PlayPause)),
            "sound-next" => phones::sound_from_tray(app, Some(MediaAction::Next)),
            "sound-previous" => phones::sound_from_tray(app, Some(MediaAction::Previous)),
            "sound-mute" => phones::sound_from_tray(app, None),
            "settings" => window::open(app),
            "quit" => app.exit(0),
            id => match to_ring(id).map(|one| one.map(Fingerprint::from_hex)) {
                Some(None) => phones::find(app, None),
                Some(Some(Some(one))) => phones::find(app, Some(one)),
                // Not an id: that must not ring all of them.
                Some(Some(None)) | None => {}
            },
        }
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    app.manage(TrayItems {
        status,
        pause,
        reconnect,
        sync,
        find,
        find_menu,
        find_sub: AtomicBool::new(false),
        find_list: Mutex::default(),
        menu,
        sound,
        sound_mute,
        sound_keys,
        sound_shown: AtomicBool::new(false),
        records: Mutex::default(),
    });
    Ok(())
}

fn clicked(app: &AppHandle, event: TrayIconEvent) {
    let TrayIconEvent::Click { button: MouseButton::Left, button_state, rect, .. } = event else { return };
    match button_state {
        MouseButtonState::Down => popup::tray_press(app),
        MouseButtonState::Up => {
            // Given in real pixels already.
            let at = rect.position.to_physical::<i32>(1.0);
            let size = rect.size.to_physical::<i32>(1.0);
            let icon = Rect { left: at.x, top: at.y, right: at.x + size.width, bottom: at.y + size.height };
            popup::tray_click(app, icon);
        }
    }
}

/// Offer "Find my phone" only while a phone is connected; with `several` paired it lists
/// the connected ones, as id and name.
pub fn set_find(app: &AppHandle, connected: &[(String, String)], several: bool) {
    let Some(items) = app.try_state::<TrayItems>() else { return };
    let any = !connected.is_empty();
    let _ = items.find.set_text(if any { FIND } else { FIND_NONE });
    let _ = items.find.set_enabled(any);
    let list = several && any;
    if list {
        let mut last = items.find_list.lock().unwrap_or_else(|p| p.into_inner());
        if *last != connected {
            while let Ok(Some(_)) = items.find_menu.remove_at(0) {}
            for (id, text) in find_entries(connected) {
                let _ = MenuItem::with_id(app, id, text, true, None::<&str>).and_then(|i| items.find_menu.append(&i));
            }
            *last = connected.to_vec();
        }
    }
    if items.find_sub.swap(list, Ordering::SeqCst) != list {
        let menu = &items.menu;
        let done = if list {
            menu.remove(&items.find).and_then(|()| menu.insert(&items.find_menu, FIND_AT))
        } else {
            menu.remove(&items.find_menu).and_then(|()| menu.insert(&items.find, FIND_AT))
        };
        if done.is_err() {
            items.find_sub.store(!list, Ordering::SeqCst);
        }
    }
}

/// The "Phone sound" menu: `None` takes it away; otherwise whether the phone is
/// there to take a press, and whether it is muted. `name` where there are several.
pub fn set_sound(app: &AppHandle, name: Option<&str>, phone: Option<(bool, bool)>) {
    let Some(items) = app.try_state::<TrayItems>() else { return };
    let shown = phone.is_some();
    if items.sound_shown.swap(shown, Ordering::SeqCst) != shown {
        let done = if shown { items.menu.insert(&items.sound, SOUND_AT) } else { items.menu.remove(&items.sound) };
        if done.is_err() {
            items.sound_shown.store(!shown, Ordering::SeqCst);
        }
    }
    if let Some((connected, muted)) = phone {
        let _ = items.sound.set_text(sound_title(name, connected));
        let _ = items.sound_mute.set_text(if muted { "Unmute" } else { "Mute" });
        for item in items.sound_keys.iter().chain([&items.sound_mute]) {
            let _ = item.set_enabled(connected);
        }
    }
}

/// The menu line. No countdown here: a menu is not redrawn every second.
fn line(status: &Status, phone: Option<&str>) -> String {
    let what = status.text_short();
    match phone {
        Some(name) => format!("{}: {what}", plain(name)),
        None => what,
    }
}

pub fn refresh(app: &AppHandle) {
    if let Some(state) = app.try_state::<App>() {
        refresh_with(app, &state.audio.status());
    }
}

pub fn refresh_with(app: &AppHandle, status: &Status) {
    let (Some(state), Some(items)) = (app.try_state::<App>(), app.try_state::<TrayItems>()) else {
        return;
    };
    let settings = state.settings();
    let audio = settings.audio;
    popup::phone_changed(app);
    let _ = items.sync.set_checked(settings.clipboard.sync);
    let text = line(status, audio.phone.as_ref().map(|p| p.name.as_str()));
    let _ = items.status.set_text(&text);
    let _ = items.pause.set_checked(audio.paused);
    let _ = items.reconnect.set_enabled(status.kind == StatusKind::Connected);
    tip(app, status);
}

/// What is said at the icon: how long it records, else how the sound stands.
fn tip(app: &AppHandle, status: &Status) {
    let text = match recording(app) {
        Some(since) => format!("Tether, recording {}", lasted(since, now())),
        None => format!("Tether\n{}", status.text_short()),
    };
    if let Some(tray) = app.tray_by_id(ID) {
        let _ = tray.set_tooltip(Some(text));
    }
}

fn recording(app: &AppHandle) -> Option<u64> {
    let items = app.try_state::<TrayItems>()?;
    let since = *items.records.lock().unwrap_or_else(|p| p.into_inner());
    since
}

/// The camera records since then (milliseconds of this PC's clock), or not any more: a red dot on the
/// icon, and the time in its words. From any thread, and as often as one likes.
pub fn set_recording(app: &AppHandle, since: Option<u64>) {
    let Some(items) = app.try_state::<TrayItems>() else { return };
    let was = std::mem::replace(&mut *items.records.lock().unwrap_or_else(|p| p.into_inner()), since);
    if was == since {
        return;
    }
    if was.is_some() != since.is_some() {
        if let (Some(tray), Some(icon)) = (app.tray_by_id(ID), app.default_window_icon()) {
            let (width, height) = (icon.width(), icon.height());
            let mut image = icon.rgba().to_vec();
            if since.is_some() {
                red_dot(&mut image, width, height);
            }
            let _ = tray.set_icon(Some(Image::new_owned(image, width, height)));
        }
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // Each time from what holds then: whoever is last writes what is right.
        loop {
            if let Some(state) = app.try_state::<App>() {
                tip(&app, &state.audio.status());
            }
            if since.is_none() || recording(&app) != since {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// 03:12, or 1:03:12, as the pages write it.
fn lasted(since: u64, now: u64) -> String {
    let all = now.saturating_sub(since) / 1000;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Below on the right, with a gap around it, so that it stands out on any icon and any taskbar.
fn red_dot(rgba: &mut [u8], width: u32, height: u32) {
    const RED: [u8; 3] = [0xff, 0x5d, 0x73];
    let size = width.min(height) as f32;
    let (radius, gap) = (size * 0.25, size * 0.08);
    let (x0, y0) = (width as f32 - radius, height as f32 - radius);
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % width) as f32 + 0.5, (i as u32 / width) as f32 + 0.5);
        let away = ((x - x0).powi(2) + (y - y0).powi(2)).sqrt();
        // How much of the pixel lies within: its edge is smooth.
        let within = |radius: f32| (radius - away + 0.5).clamp(0.0, 1.0);
        let dot = within(radius);
        if dot > 0.0 {
            pixel[..3].copy_from_slice(&RED);
            pixel[3] = (dot * 255.0) as u8;
        } else {
            pixel[3] = (f32::from(pixel[3]) * (1.0 - within(radius + gap))) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_it_records_is_written_as_on_the_pages() {
        let at = |seconds: u64| lasted(1_000_000, 1_000_000 + seconds * 1000 + 999);
        assert_eq!([at(0), at(192), at(3_599), at(3_725)], ["00:00", "03:12", "59:59", "1:02:05"]);
        assert_eq!(lasted(5_000, 1_000), "00:00", "the clock was set back");
    }

    #[test]
    fn the_dot_is_red_with_a_gap_and_leaves_the_rest_of_the_icon() {
        for size in [16, 32, 256] {
            let mut icon = [10, 20, 30, 255].repeat((size * size) as usize);
            red_dot(&mut icon, size, size);
            let at = |x: u32, y: u32| {
                let i = ((y * size + x) * 4) as usize;
                [icon[i], icon[i + 1], icon[i + 2], icon[i + 3]]
            };
            let middle = size * 3 / 4;
            assert_eq!(at(middle, middle), [0xff, 0x5d, 0x73, 255], "{size}");
            assert_eq!(at(0, 0), [10, 20, 30, 255], "{size}");
            assert_eq!(at(size / 4, size / 4), [10, 20, 30, 255], "{size}");
            // Between the dot and the icon: nothing.
            let row = (0..middle).map(|x| at(x, middle)[3]);
            assert!(row.min().unwrap() < 130, "{size}");
        }
    }
}
