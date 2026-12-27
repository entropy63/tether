//! Stand-ins for non-Windows builds (developer machines, Linux CI).

use crate::host::{HostEvent, Rect, Target};
use tether_core::settings::PhoneRef;
use tether_core::{AudioBackend, AudioHandle, Outcome, Shortcut};

const NEEDS_WINDOWS: &str = "The clipboard history needs Windows";

pub struct WinAudio;

impl WinAudio {
    pub fn new(_events: AudioHandle) -> Self {
        Self
    }
}

impl AudioBackend for WinAudio {
    fn connect(&mut self, _phone_id: &str) -> Outcome {
        Outcome::Failed
    }
    fn disconnect(&mut self) {}
}

pub struct PhoneEntry;

impl tether_core::PhoneSound for PhoneEntry {
    fn listen(&mut self) -> tether_core::Heard {
        tether_core::Heard::NotListed
    }
    fn restart(&mut self) -> bool {
        false
    }
    fn unplugged(&mut self) -> Option<bool> {
        None
    }
}

pub fn finish_restart() {}

pub fn log_sound_check(_why: &str) {}

pub fn log_sound_check_later(_why: &'static str, _wait: std::time::Duration) {}

pub fn list_phones() -> Result<Vec<PhoneRef>, String> {
    Err("Phone audio needs Windows".into())
}

pub fn set_autostart(_exe: &std::path::Path, _flag: &str, _on: bool, _asked: bool) -> Result<(), String> {
    Ok(())
}

pub struct PowerWatch;

pub fn watch_power(_h: AudioHandle) -> Option<PowerWatch> {
    None
}

pub struct Dpapi;

impl tether_clip::Protector for Dpapi {
    fn protect(&self, _plain: &[u8]) -> Result<Vec<u8>, String> {
        Err(NEEDS_WINDOWS.into())
    }
    fn unprotect(&self, _sealed: &[u8]) -> Result<Vec<u8>, String> {
        Err(NEEDS_WINDOWS.into())
    }
}

pub struct ClipHost;

impl ClipHost {
    pub fn start(_on_event: impl FnMut(HostEvent) + Send + 'static) -> Result<ClipHost, String> {
        Err(NEEDS_WINDOWS.into())
    }
    pub fn set_shortcut(&self, _shortcut: Option<Shortcut>) -> Result<(), String> {
        Err(NEEDS_WINDOWS.into())
    }
}

pub fn set_clipboard(_content: &tether_clip::Content, _plain: bool) -> Result<(), String> {
    Err(NEEDS_WINDOWS.into())
}

pub fn paste_into(_window: isize, _again: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    Err(NEEDS_WINDOWS.into())
}

pub fn current_target() -> Target {
    Target { window: 0, x: 0, y: 0, height: 0, work: Rect::default(), scale: 1.0 }
}

pub mod winv {
    pub fn enable() -> Result<(), String> {
        Err(super::NEEDS_WINDOWS.into())
    }
    /// Nothing was changed, so there is nothing to undo.
    pub fn disable() -> Result<(), String> {
        Ok(())
    }
    pub fn restart_explorer() -> Result<(), String> {
        Err(super::NEEDS_WINDOWS.into())
    }
}

pub fn foreground_window() -> isize {
    0
}

pub fn watch_foreground(_popup: isize) {}

pub fn last_program() -> isize {
    0
}

pub fn screen_at(_x: i32, _y: i32) -> (Rect, f64) {
    (Rect::default(), 1.0)
}

pub fn pick_file(_owner: isize) -> Option<std::path::PathBuf> {
    None
}

/// No text reader outside Windows: the pipe just closes.
pub fn serve_pictures() {}
