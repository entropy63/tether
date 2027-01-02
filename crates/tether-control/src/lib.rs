//! What a paired phone can make the PC do.
//!
//! [`Controller`] holds every rule (timer, TV mode, lights, what is shown or hidden)
//! and answers [`tether_link::Handler`]. It reaches the PC only through [`Machine`],
//! so the rules are tested with a pretend PC on any system, and no test changes
//! anything. The real Windows calls are in [`SystemMachine`].
//!
//! The phone can only ask for the fixed commands of `tether-link`. No text from the
//! phone is ever run, opened or put into a link. What it types with its keyboard is
//! handed to Windows as characters, as a keyboard would, and is never logged.

pub mod admin;
pub mod approval;
mod apps;
pub mod bar;
pub mod camera;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod camera_files;
mod controller;
pub mod downloads;
mod glide;
pub mod gopeed;
pub mod heat;
mod input;
pub mod lights;
mod machine;
mod mixer;
pub mod net;
mod pad;
pub mod page;
mod phone_media;
mod phone_song;
#[cfg_attr(not(windows), allow(dead_code))]
mod picture;
mod ring;
#[cfg_attr(not(windows), allow(dead_code))]
mod rules;
mod saved;
pub mod shape;
mod song;
mod start_menu;
#[cfg_attr(not(windows), allow(dead_code))]
mod stats;
mod timer;
#[cfg_attr(not(windows), allow(dead_code))]
mod window_guard;

pub use controller::{Controller, Hooks, Options};
pub use lights::LightsSetting;
pub use machine::{AppShell, Contact, Machine, Scale, SoundSession, StartApp};
pub use pad::{Pad, PadDriver, PadError, PadSays};
pub use phone_media::PhoneSound;
pub use song::{SongSource, SongTimes};
pub use start_menu::AppTimes;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    admin as admin_helper, camera_setup, film, firewall, heat as heat_reader, own_window, public_network,
    run_as_administrator, setup as driver_setup, shape as screens, stats_report, SystemMachine,
};
#[cfg(windows)]
pub use windows::{sizes_report, Driver};

#[cfg(windows)]
use windows::{local_time, small_photo};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{
    admin_helper, camera_setup, driver_setup, firewall, heat_reader, public_network, run_as_administrator,
    SystemMachine,
};
#[cfg(not(windows))]
use other::{local_time, small_photo};
