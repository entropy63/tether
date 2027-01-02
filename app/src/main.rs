// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod camera;
#[cfg(windows)]
mod claude;
mod clip_commands;
mod commands;
mod downloads;
mod history;
mod phones;
mod popup;
mod reading;
mod screen;
mod shape;
mod stats;
mod sync;
mod theme;
mod tray;
mod tray_view;
mod window;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tether_core::logfile::FileLogger;
use tether_core::repair;
use tether_core::settings::LoadNote;
use tether_core::{
    AudioEvent, AudioHandle, AudioRunner, RepairHandle, RepairTiming, Settings, SettingsStore, Status, StatusKind,
    Timing,
};
use tether_win::WinAudio;

/// Passed by the autostart entry, so a start at sign-in never pops up a window.
const AUTOSTART_FLAG: &str = "--autostart";

/// Everything the resident part holds. No window is part of it.
pub struct App {
    store: SettingsStore,
    settings: Mutex<Settings>,
    pub audio: AudioHandle,
    /// What is done when the link is open but nothing is heard.
    pub repair: RepairHandle,
    _runner: Mutex<AudioRunner>,
    _power: Option<tether_win::PowerWatch>,
    connected: AtomicBool,
}

impl App {
    /// Every change of the audio status passes here.
    fn audio_is(&self, connected: bool) {
        if self.connected.swap(connected, Ordering::SeqCst) != connected {
            self.repair.connected(connected);
            // Closed, the phone's source should no longer be in use. If it is,
            // something else holds the link open too.
            if !connected {
                tether_win::log_sound_check_later("after the link closed", Duration::from_secs(1));
            }
        }
    }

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
        if old.clipboard.sync != new.clipboard.sync {
            sync::set_on(app, new.clipboard.sync);
        }
        #[cfg(windows)]
        if old.claude != new.claude {
            claude::apply(app);
        }
        if old.theme != new.theme {
            theme::apply(app);
        }
        if old.start_with_windows != new.start_with_windows {
            apply_autostart(new.start_with_windows, true);
        }
        tray::refresh(app);
        Ok(())
    }
}

fn apply_autostart(on: bool, asked: bool) {
    // A developer build must not register itself to start with Windows.
    if cfg!(debug_assertions) {
        return;
    }
    let result = std::env::current_exe()
        .map_err(|e| e.kind().to_string())
        .and_then(|exe| tether_win::set_autostart(&exe, AUTOSTART_FLAG, on, asked));
    if let Err(e) = result {
        log::warn!("could not set start with Windows: {e}");
    }
}

fn on_status(app: &AppHandle, status: &Status) {
    log::info!("audio: {:?}, try {}, last failure {:?}", status.kind, status.attempt, status.last_failure);
    if let Some(state) = app.try_state::<App>() {
        state.audio_is(status.kind == StatusKind::Connected);
    }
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
    app.manage(history::Clip::new(app.path().app_local_data_dir()?.join("clipboard")));
    app.manage(popup::Popup::default());

    let for_status = handle.clone();
    let runner = AudioRunner::start(WinAudio::new, Timing::default(), move |s| on_status(&for_status, s));
    let audio = runner.handle();
    let reopen = audio.clone();
    let repair =
        repair::start(tether_win::PhoneEntry, RepairTiming::default(), move || reopen.send(AudioEvent::Reconnect));
    let power = tether_win::watch_power(audio.clone());

    screen::set_allowed(settings.screen_share);
    theme::start(&handle, settings.theme);
    let audio_settings = settings.audio.clone();
    let start_with_windows = settings.start_with_windows;
    let match_shape = settings.match_shape;
    let needs_phone = settings.audio.phone.is_none();
    let clipboard_settings = settings.clipboard.clone();
    app.manage(App {
        store,
        settings: Mutex::new(settings),
        audio: audio.clone(),
        _runner: Mutex::new(runner),
        _power: power,
        repair,
        connected: AtomicBool::new(false),
    });
    // Only now, so the first status change finds the app state in place.
    audio.apply_settings(audio_settings);
    apply_autostart(start_with_windows, false);
    tray::refresh(&handle);
    popup::create(&handle);
    history::start(&handle, &clipboard_settings);
    reading::start(&handle);
    // Without a Downloads folder, next to the history.
    let downloads = app.path().download_dir().or_else(|_| app.path().app_local_data_dir())?;
    sync::start(&handle, downloads.join("Tether"), clipboard_settings.sync);
    // Before a phone can ask for anything.
    shape::start(&handle, &app.path().app_local_data_dir()?, match_shape);
    phones::start(&handle, &app.path().app_data_dir()?, &app.path().app_local_data_dir()?);
    // Last: what Claude may ask for is all there now.
    #[cfg(windows)]
    claude::start(&handle);

    // Started by hand with no phone chosen yet: show where to pick one.
    if needs_phone && !std::env::args().any(|a| a == AUTOSTART_FLAG) {
        window::open(&handle);
    }
    Ok(())
}

/// Run by the uninstaller: give Win+V back to Windows.
const UNDO_WINV_FLAG: &str = "--undo-winv";
/// As in tauri.conf.json: the name of Tether's folders, before there is an app to ask.
#[cfg(windows)]
const APP_ID: &str = "app.tether.pc";

fn main() {
    // The helper with administrator rights is this and nothing else: no log, no settings, no
    // window, nothing of the app.
    if std::env::args().nth(1).as_deref() == Some(tether_control::admin::FLAG) {
        std::process::exit(tether_control::admin_helper::serve(std::env::args().nth(2).as_deref()));
    }
    // The same goes for the reader of the processor's temperature.
    if std::env::args().nth(1).as_deref() == Some(tether_control::heat::FLAG) {
        std::process::exit(tether_control::heat_reader::serve(std::env::args().nth(2).as_deref()));
    }
    // The go-between for Claude: nothing of the app may start, or touch the running one.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some(tether_mcp::FLAG) {
        tether_mcp::serve::run();
    }
    if std::env::args().any(|a| a == UNDO_WINV_FLAG) {
        std::process::exit(i32::from(tether_win::winv::disable().is_err()));
    }
    // Before anything of the app: this process only reads pictures for the running one.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some(screen::FLAG) {
        let args: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(tether_win::screen::serve_screen(&args));
    }
    #[cfg(windows)]
    match std::env::args().nth(1).as_deref() {
        Some(camera::FLAG) => std::process::exit(tether_win::camera::serve_camera()),
        Some(camera::CARD_FLAG) => std::process::exit(tether_win::camera::probe_card()),
        Some(camera::REMOVE_FLAG) => std::process::exit(i32::from(!camera::remove())),
        _ => {}
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some(shape::FLAG) {
        std::process::exit(tether_control::screens::serve());
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some(shape::LEAVE_FLAG) {
        return shape::leave(APP_ID);
    }
    if std::env::args().nth(1).as_deref() == Some(reading::FLAG) {
        tether_win::serve_pictures();
        return;
    }
    let result = tauri::Builder::default()
        // Must be first: a second launch just shows the running one's settings.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == AUTOSTART_FLAG) {
                window::open(app);
            }
        }))
        // A phone pairing code works only while the settings window can be seen.
        .on_window_event(phones::window_event)
        .on_window_event(theme::window_event)
        .on_window_event(stats::window_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::window_ready,
            commands::list_phones,
            commands::set_option,
            commands::set_theme,
            commands::select_phone,
            commands::connect_now,
            commands::disconnect_now,
            commands::reconnect_now,
            commands::open_bluetooth_settings,
            commands::open_log_folder,
            clip_commands::clip_list,
            clip_commands::clip_reveal,
            clip_commands::clip_paste,
            clip_commands::clip_pin,
            clip_commands::clip_remove,
            clip_commands::clip_add_saved,
            clip_commands::clip_save_image,
            clip_commands::clip_start_fresh,
            clip_commands::clip_delete_old,
            clip_commands::clip_go_back,
            clip_commands::popup_hide,
            clip_commands::popup_ready,
            clip_commands::popup_enter,
            clip_commands::set_clipboard_option,
            clip_commands::set_shortcut,
            clip_commands::set_win_v,
            clip_commands::restart_explorer,
            clip_commands::clip_transfer,
            clip_commands::clip_cancel_transfer,
            phones::phones_state,
            phones::phones_leave,
            phones::phones_answer,
            phones::phones_pair,
            phones::phones_allow,
            phones::phones_allow_away,
            #[cfg(windows)]
            camera::camera_state,
            #[cfg(windows)]
            camera::camera_switch,
            #[cfg(windows)]
            camera::camera_remove,
            #[cfg(windows)]
            camera::camera_update,
            #[cfg(windows)]
            camera::camera_choose,
            #[cfg(windows)]
            camera::camera_side,
            #[cfg(windows)]
            camera::camera_lens,
            #[cfg(windows)]
            camera::camera_quality,
            #[cfg(windows)]
            camera::camera_rate,
            #[cfg(windows)]
            camera::camera_auto,
            #[cfg(windows)]
            camera::camera_zoom,
            #[cfg(windows)]
            camera::camera_move,
            #[cfg(windows)]
            camera::camera_middle,
            #[cfg(windows)]
            camera::camera_picture,
            #[cfg(windows)]
            camera::camera_hand,
            #[cfg(windows)]
            camera::camera_record,
            #[cfg(windows)]
            camera::camera_photo,
            #[cfg(windows)]
            camera::camera_keep,
            #[cfg(windows)]
            camera::camera_folder_pick,
            #[cfg(windows)]
            camera::camera_folder,
            #[cfg(windows)]
            camera::camera_show,
            #[cfg(windows)]
            claude::claude_state,
            #[cfg(windows)]
            claude::set_claude,
            #[cfg(windows)]
            claude::cancel_claude_timer,
            stats::pc_stats,
            tray_view::tray_state,
            tray_view::tray_picture,
            tray_view::tray_fit,
            tray_view::tray_history,
            tray_view::tray_settings,
            tray_view::tray_send_file,
            tray_view::tray_send_to,
            tray_view::tray_stop_send,
            phones::phones_cancel,
            phones::phones_ring,
            phones::ring_notice,
            phones::phone_sound,
            phones::phone_sound_do,
            phones::tray_choose,
            phones::phones_rename,
            phones::phones_remove,
            phones::phones_remove_rule,
            phones::phones_set_lights,
            phones::phones_set_tv,
            phones::phones_set_tv_color,
            phones::phones_set_screen,
            phones::phones_set_admin,
            phones::phones_set_heat,
            downloads::phones_downloads,
            downloads::phones_set_downloads,
            phones::phones_install_driver,
            phones::phones_clean_driver,
            phones::phones_gamepad,
            phones::phones_gamepad_page,
            phones::screen_stop,
            phones::phones_set_shape,
            phones::phones_forget_shapes,
            phones::screen_shape,
            phones::screen_shape_back,
            phones::screen_settings,
            phones::screen_leave,
        ])
        .setup(setup)
        .build(tauri::generate_context!());

    match result {
        Ok(app) => app.run(|app, event| match event {
            // Closing the settings window must not end the app.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => {
                #[cfg(windows)]
                claude::close(app);
                #[cfg(windows)]
                camera::stop(app);
                // A mouse button a phone holds would stay down.
                if let Some(phones) = app.try_state::<phones::Phones>() {
                    phones.stop();
                }
                // Nor a monitor in the phone's shape.
                shape::close(app);
                // A mute put on for a moment must not outlive the app.
                tether_win::finish_restart();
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
