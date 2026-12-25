//! Icon near the clock and its menu.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use tether_core::Status;

use crate::{commands, window, App};

const ID: &str = "tether";

pub struct TrayItems {
    status: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    sync: CheckMenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "status", "Phone audio", false, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause connection", true, false, None::<&str>)?;
    let sync = CheckMenuItem::with_id(app, "sync", "Clipboard sync", true, true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let line1 = PredefinedMenuItem::separator(app)?;
    let line2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&status, &pause, &sync, &line1, &settings, &line2, &quit])?;

    let mut tray = TrayIconBuilder::with_id(ID).tooltip("Tether").menu(&menu).on_menu_event(|app, event| {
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
            "sync" => {
                if let Some(state) = app.try_state::<App>() {
                    let on = !state.settings().clipboard.sync;
                    if state.update(app, |s| s.clipboard.sync = on).is_err() {
                        refresh(app);
                    }
                    commands::push_state(app);
                }
            }
            "settings" => window::open(app),
            "quit" => app.exit(0),
            _ => {}
        }
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    app.manage(TrayItems { status, pause, sync });
    Ok(())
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
    let _ = items.sync.set_checked(settings.clipboard.sync);
    let text = line(status, audio.phone.as_ref().map(|p| p.name.as_str()));
    let _ = items.status.set_text(&text);
    let _ = items.pause.set_checked(audio.paused);
    if let Some(tray) = app.tray_by_id(ID) {
        let _ = tray.set_tooltip(Some(format!("Tether\n{}", status.text_short())));
    }
}
