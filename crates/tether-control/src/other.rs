//! Inert stand-ins so the app builds on other systems. Nothing is ever changed.

use std::path::Path;

use tether_link::types::{AudioOutput, Blocked, Key, Mic, Modifier, MouseButton, Stats};
use tether_link::{CommandError, Projection};

use crate::admin::AdminInput;
use crate::heat::CpuHeat;
use crate::machine::{Contact, Machine, Scale};
use crate::net::Adapter;

#[derive(Default)]
pub struct SystemMachine {
    pub admin: AdminInput,
    pub heat: CpuHeat,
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

    struct Helper;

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

    pub fn helper() -> impl Starter {
        Helper
    }

    pub fn serve(_name: Option<&str>) -> i32 {
        1
    }
}

/// Only Windows has this driver.
pub mod heat_reader {
    use crate::heat::{DriverIs, Place, Starter};

    pub fn helper() -> impl Starter {
        super::admin_helper::helper()
    }

    pub fn serve(_name: Option<&str>) -> i32 {
        1
    }

    pub struct ThisPc;

    impl Place for ThisPc {
        fn processor(&self) -> bool {
            false
        }
        fn driver(&self) -> DriverIs {
            DriverIs::Missing
        }
    }
}

pub mod driver_setup {
    use crate::heat::{FetchNo, Setup, Shop};

    pub struct Maker;

    impl Maker {
        pub fn new(_folder: &super::Path) -> Self {
            Self
        }
    }

    impl Shop for Maker {
        fn fetch(&self) -> Result<Box<dyn Setup>, FetchNo> {
            Err(FetchNo::Failed)
        }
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

pub mod camera_setup {
    use std::path::PathBuf;

    pub use super::firewall::Error;
    use super::Path;

    pub fn installed() -> Option<u32> {
        None
    }
    pub fn add(_dll: &[u8], _work: &Path) -> Result<(), Error> {
        Err(Error::Failed)
    }
    pub fn file() -> Result<PathBuf, Error> {
        Err(Error::Failed)
    }
    #[derive(Debug, PartialEq, Eq)]
    pub enum Removed {
        All,
        FileStays,
    }
    pub fn remove() -> Result<Removed, Error> {
        Err(Error::Failed)
    }
}

pub fn small_photo(_: &[u8]) -> Option<Vec<u8>> {
    None
}

/// Year, month, day, hour, minute and second. No clock on the wall here: only so that names differ.
pub fn local_time() -> [u16; 6] {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    [1970, 1, (secs / 86_400 % 10_000) as u16, (secs / 3600 % 24) as u16, (secs / 60 % 60) as u16, (secs % 60) as u16]
}
