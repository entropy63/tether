// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod tray;
mod window;

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tether_core::logfile::FileLogger;
use tether_core::settings::LoadNote;
use tether_core::{AudioHandle, AudioRunner, Settings, SettingsStore, Status, Timing};
use tether_win::WinAudio;

/// Passed by the autostart entry, so a start at sign-in never pops up a window.
const AUTOSTART_FLAG: &str = "--autostart";

/// Everything the resident part holds. No window is part of it.
pub struct App {
    store: SettingsStore,
    settings: Mutex<Settings>,
    pub audio: AudioHandle,
    _runner: Mutex<AudioRunner>,
    _power: Option<tether_win::PowerWatch>,
}

impl App {
    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Change settings, save them, then apply them. Nothing changes if saving fails.
    pub fn update(&self, app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let (old, new) = {
            let mut current = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            let old = current.clone();
            let mut new = old.clone();
            change(&mut new);
            self.store.save(&new).map_err(|e| {
                log::error!("settings not saved: {}", e.kind());
                "Could not save the setting. Is the disk full?".to_string()
            })?;
            *current = new.clone();
            (old, new)
        };
        if old.audio != new.audio {
            self.audio.apply_settings(new.audio.clone());
        }
        if old.start_with_windows != new.start_with_windows {
            apply_autostart(app, new.start_with_windows);
        }
        tray::refresh(app);
        Ok(())
    }
}

fn apply_autostart(app: &AppHandle, on: bool) {
    // A developer build must not register itself to start with Windows.
    if cfg!(debug_assertions) {
        return;
    }
    let launcher = app.autolaunch();
    let result = if on { launcher.enable() } else { launcher.disable() };
    // Turning off what was never on reports an error on Windows; that is fine.
    if result.is_err() && on {
        log::warn!("could not set start with Windows");
    }
}

fn on_status(app: &AppHandle, status: &Status) {
    log::info!("audio: {:?}, try {}, last failure {:?}", status.kind, status.attempt, status.last_failure);
    tray::refresh_with(app, status);
    if app.get_webview_window(window::LABEL).is_some() {
        // The window may be gone by the time this runs; that is fine.
        let _ = app.emit_to(window::LABEL, "state", commands::state_with(app, status.clone()));
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();

    let log_dir = app.path().app_log_dir()?;
    let _ = FileLogger::install(log_dir.join("tether.log"));
    std::panic::set_hook(Box::new(|info| {
        // Only where it happened: a message could carry a path or a name.
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line()));
        log::error!("crashed at {}", at.unwrap_or_default());
        log::logger().flush();
    }));
    log::info!("Tether {} starting", env!("CARGO_PKG_VERSION"));

    let store = SettingsStore::new(app.path().app_config_dir()?.join("settings.json"));
    let (settings, note) = store.load();
    log::info!("settings: {note:?}");
    if note != LoadNote::Loaded {
        if let Err(e) = store.save(&settings) {
            log::warn!("settings not saved: {}", e.kind());
        }
    }

    tray::create(&handle)?;

    let for_status = handle.clone();
    let runner = AudioRunner::start(WinAudio::new, Timing::default(), move |s| on_status(&for_status, s));
    let audio = runner.handle();
    let power = tether_win::watch_power(audio.clone());

    let audio_settings = settings.audio.clone();
    let start_with_windows = settings.start_with_windows;
    let needs_phone = settings.audio.phone.is_none();
    app.manage(App {
        store,
        settings: Mutex::new(settings),
        audio: audio.clone(),
        _runner: Mutex::new(runner),
        _power: power,
    });
    // Only now, so the first status change finds the app state in place.
    audio.apply_settings(audio_settings);
    apply_autostart(&handle, start_with_windows);
    tray::refresh(&handle);

    // Started by hand with no phone chosen yet: show where to pick one.
    if needs_phone && !std::env::args().any(|a| a == AUTOSTART_FLAG) {
        window::open(&handle);
    }
    Ok(())
}

fn main() {
    let result = tauri::Builder::default()
        // Must be first: a second launch just shows the running one's settings.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == AUTOSTART_FLAG) {
                window::open(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![AUTOSTART_FLAG])))
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::window_ready,
            commands::list_phones,
            commands::set_option,
            commands::select_phone,
            commands::connect_now,
            commands::disconnect_now,
            commands::open_bluetooth_settings,
            commands::open_log_folder,
        ])
        .setup(setup)
        .build(tauri::generate_context!());

    match result {
        Ok(app) => app.run(|_app, event| match event {
            // Closing the settings window must not end the app.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => {
                // Windows closes the Bluetooth connection when the process ends.
                log::info!("quitting");
                log::logger().flush();
            }
            _ => {}
        }),
        Err(e) => {
            log::error!("could not start: {e}");
            std::process::exit(1);
        }
    }
}
