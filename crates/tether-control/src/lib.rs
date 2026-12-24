//! What a paired phone can make the PC do.
//!
//! [`Controller`] holds every rule (timer, TV mode, lights, what is shown or hidden)
//! and answers [`tether_link::Handler`]. It reaches the PC only through [`Machine`],
//! so the rules are tested with a pretend PC on any system, and no test changes
//! anything. The real Windows calls are in [`SystemMachine`].
//!
//! The phone can only ask for the fixed commands of `tether-link`. No text from the
//! phone is ever run, opened or put into a link.

pub mod approval;
mod controller;
pub mod lights;
mod machine;
pub mod net;
#[cfg_attr(not(windows), allow(dead_code))]
mod rules;
mod saved;
mod timer;

pub use controller::{Controller, Hooks, Options};
pub use lights::LightsSetting;
pub use machine::Machine;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{firewall, public_network, SystemMachine};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{firewall, public_network, SystemMachine};
