//! Windows-only parts of Tether.
//!
//! * `WinAudio`: phone audio through `AudioPlaybackConnection` (Windows 10 2004+).
//! * `watch_power`: tells the audio part when the PC wakes from sleep.
//! * `ClipHost`: reports copies and the global shortcut; `set_clipboard` and
//!   `paste_into` paste from the history.
//! * `Dpapi`: seals the history's key to the Windows sign-in.
//! * `winv`: takes Win+V over from Windows, if the person asks for it.
//! * `Reader` / `serve_pictures`: reads the text in pictures, for search.
//! * `camera`: Tether as a camera of Windows, and the pipe its pictures go through.
//!
//! On other systems the same names exist as inert stand-ins so the workspace builds
//! and its logic tests run everywhere. The modules that only work on bytes and rules
//! are built and tested on every OS. The Windows calls cannot be tested without real
//! Windows (and phone audio not without real Bluetooth hardware); see
//! `docs/NOT-TESTED.md`.

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
pub mod camera;
#[cfg(windows)]
mod clip_host;
#[cfg(windows)]
mod clip_io;
#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
mod file_dialog;
#[cfg(windows)]
mod imp;
#[cfg(windows)]
mod ocr;
#[cfg(windows)]
mod paste;
#[cfg(windows)]
mod phone_sound;
#[cfg(windows)]
pub mod screen;
#[cfg(windows)]
mod sound_check;
#[cfg(windows)]
mod target;
#[cfg(windows)]
pub mod winv;
#[cfg(windows)]
pub use autostart::set_autostart;
#[cfg(windows)]
pub use clip_host::ClipHost;
#[cfg(windows)]
pub use clip_io::set_clipboard;
#[cfg(windows)]
pub use dpapi::Dpapi;
#[cfg(windows)]
pub use file_dialog::{pick_file, pick_folder};
#[cfg(windows)]
pub use imp::{list_phones, watch_power, PowerWatch, WinAudio};
#[cfg(windows)]
pub use ocr::serve_pictures;
#[cfg(windows)]
pub use paste::paste_into;
#[cfg(windows)]
pub use phone_sound::{finish_restart, PhoneEntry};
#[cfg(windows)]
pub use sound_check::{list_sources, log_sound_check, log_sound_check_later};
#[cfg(windows)]
pub use target::{current_target, foreground_window, screen_at};
#[cfg(windows)]
mod watch;
#[cfg(windows)]
pub use watch::{last_program, watch_foreground};

#[cfg_attr(not(windows), allow(dead_code))]
mod capture;
#[cfg_attr(not(windows), allow(dead_code))]
mod formats;
#[cfg_attr(not(windows), allow(dead_code))]
mod front;
mod host;
#[cfg_attr(not(windows), allow(dead_code))]
mod keys;
mod pictures;
#[cfg_attr(not(windows), allow(dead_code))]
mod settle;
#[cfg_attr(not(windows), allow(dead_code))]
mod winv_rules;
pub use host::{place, place_tray, HostEvent, Rect, Target};
pub use pictures::{Reader, Reading};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{
    current_target, finish_restart, foreground_window, last_program, list_phones, log_sound_check,
    log_sound_check_later, paste_into, pick_file, screen_at, serve_pictures, set_autostart, set_clipboard,
    watch_foreground, watch_power, winv, ClipHost, Dpapi, PhoneEntry, PowerWatch, WinAudio,
};
