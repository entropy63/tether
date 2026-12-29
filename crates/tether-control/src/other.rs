//! Inert stand-ins so the app builds on other systems. Nothing is ever changed.

use std::path::Path;

use tether_link::types::{AudioOutput, Blocked, Key, Mic, Modifier, MouseButton, Stats};
use tether_link::{CommandError, Projection};

use crate::admin::AdminInput;
use crate::machine::{Contact, Machine, Scale};
use crate::net::Adapter;

#[derive(Default)]
pub struct SystemMachine {
    pub admin: AdminInput,
}

impl Machine for SystemMachine {
    fn pc_name(&self) -> String {
        "PC".into()
    }
    fn adapters(&self) -> Vec<Adapter> {
        Vec::new()
    }
    fn sleep(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn restart(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn shut_down(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn lock(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn volume(&self) -> Option<(u8, bool)> {
        None
    }
    fn set_volume(&self, _percent: u8) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn set_muted(&self, _muted: bool) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn play_pause(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn next_track(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn outputs(&self) -> Vec<AudioOutput> {
        Vec::new()
    }
    fn set_output(&self, _id: &str) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn mic(&self) -> Option<Mic> {
        None
    }
    fn set_mic_volume(&self, _percent: u8) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn set_mic_muted(&self, _muted: bool) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn projection(&self) -> Option<Projection> {
        None
    }
    fn set_projection(&self, _mode: Projection) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn has_signalrgb(&self) -> bool {
        false
    }
    fn open_lights_link(&self, _link: &str) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn has_input(&self) -> bool {
        false
    }
    fn input_blocked(&self, _at_pointer: bool) -> Option<Blocked> {
        None
    }
    fn buttons_swapped(&self) -> bool {
        false
    }
    fn mouse_button(&self, _button: MouseButton, _down: bool) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn modifier(&self, _modifier: Modifier, _down: bool) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn scales(&self) -> Vec<Scale> {
        Vec::new()
    }
    fn set_scale(&self, _x: i32, _y: i32, _percent: u16) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn touch(&self, _contacts: &[Contact]) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn mask_tap(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn mouse_click(&self, _button: MouseButton) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn mouse_move(&self, _dx: i32, _dy: i32) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn mouse_wheel(&self, _dy: i32) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn key(&self, _key: Key) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn type_text(&self, _text: &str) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn has_stats(&self) -> bool {
        false
    }
    fn stats(&self) -> Stats {
        Stats::default()
    }
}

pub fn run_as_administrator() -> bool {
    false
}

pub fn public_network() -> bool {
    false
}

/// Only Windows has such windows.
pub mod admin_helper {
    use crate::admin::{Own, StartNo, Started, Starter};

    pub struct Helper;

    impl Starter for Helper {
        fn own(&self) -> Own {
            Own::Enough
        }
        fn silent(&self) -> bool {
            false
        }
        fn start(&self) -> Result<Started, StartNo> {
            Err(StartNo::Failed)
        }
    }

    pub fn serve(_name: Option<&str>) -> i32 {
        1
    }
}

pub mod firewall {
    use super::Path;

    #[derive(Debug, PartialEq, Eq)]
    pub enum Error {
        Refused,
        Failed,
    }

    pub fn allows(_exe: &Path) -> bool {
        false
    }
    pub fn allows_away(_exe: &Path) -> bool {
        false
    }
    pub fn add(_exe: &Path) -> Result<(), Error> {
        Err(Error::Failed)
    }
    pub fn remove() -> Result<(), Error> {
        Err(Error::Failed)
    }
}
