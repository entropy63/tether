//! Windows-only parts of Tether.
//!
//! * `WinAudio`: phone audio through `AudioPlaybackConnection` (Windows 10 2004+).
//! * `watch_power`: tells the audio part when the PC wakes from sleep.
//!
//! On other systems the same names exist as inert stand-ins so the workspace builds
//! and its logic tests run everywhere. Nothing in this crate can be tested without
//! real Bluetooth hardware; see `docs/NOT-TESTED.md`.

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod imp;
#[cfg(windows)]
pub use autostart::set_autostart;
#[cfg(windows)]
pub use imp::{list_phones, watch_power, PowerWatch, WinAudio};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{list_phones, set_autostart, watch_power, PowerWatch, WinAudio};
