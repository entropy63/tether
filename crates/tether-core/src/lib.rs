//! Platform-free logic for Tether.
//!
//! Everything here compiles and is tested on any OS. Windows-only code lives in
//! `tether-win`, and the Tauri shell lives in `app`.

pub mod audio;
pub mod files;
pub mod logfile;
pub mod menu;
pub mod repair;
pub mod runner;
pub mod settings;

pub use audio::{AudioEvent, Command, Controller, Outcome, Status, StatusKind, Timing};
pub use repair::{Heard, PhoneSound, RepairHandle, RepairTiming};
pub use runner::{AudioBackend, AudioHandle, AudioRunner};
pub use settings::{AudioSettings, ClipboardSettings, PhoneRef, Settings, SettingsStore, Shortcut, Theme};
