//! Icon near the clock and its menu.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tether_core::{AudioEvent, Status, StatusKind};
use tether_link::types::MediaAction;
use tether_win::Rect;

use crate::{commands, phones, popup, window, App};

const ID: &str = "tether";
const FIND: &str = "Find my phone";
/// Shown greyed: a phone hears a call only while it is connected.
const FIND_NONE: &str = "Find my phone (no phone connected)";

pub struct TrayItems {
    status: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    reconnect: MenuItem<Wry>,
    sync: CheckMenuItem<Wry>,
    find: MenuItem<Wry>,
    menu: Menu<Wry>,
    sound: Submenu<Wry>,
    sound_mute: MenuItem<Wry>,
    sound_keys: [MenuItem<Wry>; 3],
    /// Whether `sound` is in the menu: only for a phone that can be controlled.
    sound_shown: AtomicBool,
}

/// Where "Phone sound" goes: after "Find my phone".
const SOUND_AT: usize = 5;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "status", "Phone audio", false, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause connection", true, false, None::<&str>)?;
    let reconnect = MenuItem::with_id(app, "reconnect", "Reconnect phone audio", false, None::<&str>)?;
    let sync = CheckMenuItem::with_id(app, "sync", "Clipboard sync", true, true, None::<&str>)?;
    let find = MenuItem::with_id(app, "find", FIND_NONE, false, None::<&str>)?;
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
            "find" => phones::find(app),
            "sound-play" => phones::sound_from_tray(app, Some(MediaAction::PlayPause)),
            "sound-next" => phones::sound_from_tray(app, Some(MediaAction::Next)),
            "sound-previous" => phones::sound_from_tray(app, Some(MediaAction::Previous)),
            "sound-mute" => phones::sound_from_tray(app, None),
            "settings" => window::open(app),
            "quit" => app.exit(0),
            _ => {}
        }
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    let sound_shown = AtomicBool::new(false);
    app.manage(TrayItems { status, pause, reconnect, sync, find, menu, sound, sound_mute, sound_keys, sound_shown });
    Ok(())
}

fn clicked(app: &AppHandle, event: TrayIconEvent) {
    match event {
        TrayIconEvent::Enter { .. } => popup::tray_hover(app),
        TrayIconEvent::Click { button: MouseButton::Left, button_state, rect, .. } => match button_state {
            MouseButtonState::Down => popup::tray_press(app),
            MouseButtonState::Up => {
                // Given in real pixels already.
                let at = rect.position.to_physical::<i32>(1.0);
                let size = rect.size.to_physical::<i32>(1.0);
                let icon = Rect { left: at.x, top: at.y, right: at.x + size.width, bottom: at.y + size.height };
                popup::tray_click(app, icon);
            }
        },
        _ => {}
    }
}

/// Offer "Find my phone" only while a phone is connected.
pub fn set_find(app: &AppHandle, connected: bool) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.find.set_text(if connected { FIND } else { FIND_NONE });
        let _ = items.find.set_enabled(connected);
    }
}

/// The "Phone sound" menu: `None` takes it away; otherwise whether the phone is
/// there to take a press, and whether it is muted.
pub fn set_sound(app: &AppHandle, phone: Option<(bool, bool)>) {
    let Some(items) = app.try_state::<TrayItems>() else { return };
    let shown = phone.is_some();
    if items.sound_shown.swap(shown, Ordering::SeqCst) != shown {
        let done = if shown { items.menu.insert(&items.sound, SOUND_AT) } else { items.menu.remove(&items.sound) };
        if done.is_err() {
            items.sound_shown.store(!shown, Ordering::SeqCst);
        }
    }
    if let Some((connected, muted)) = phone {
        let _ = items.sound.set_text(if connected { "Phone sound" } else { "Phone sound (not connected)" });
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
        // "&" would be read as a keyboard shortcut marker in a Windows menu.
        Some(name) => format!("{}: {what}", name.replace('&', "&&")),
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
