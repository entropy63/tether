//! Icon near the clock and its menu.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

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
    if let Some(tray) = app.tray_by_id(ID) {
        let _ = tray.set_tooltip(Some(format!("Tether\n{}", status.text_short())));
    }
}
