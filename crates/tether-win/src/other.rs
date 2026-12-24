//! Stand-ins for non-Windows builds (developer machines, Linux CI).

use tether_core::settings::PhoneRef;
use tether_core::{AudioBackend, AudioHandle, Outcome};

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

pub fn list_phones() -> Result<Vec<PhoneRef>, String> {
    Err("Phone audio needs Windows".into())
}

pub struct PowerWatch;

pub fn watch_power(_h: AudioHandle) -> Option<PowerWatch> {
    None
}
