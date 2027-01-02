//! The monitor takes the phone's shape while the phone watches it in full screen, or one of
//! the sizes Windows lists for it while the phone watches it at all, and gets its own back
//! whatever happens meanwhile.

mod hold;
mod keeper;
mod place;

use serde::{Deserialize, Serialize};
use tether_link::screen::{PcSize, PhoneShape};

#[cfg(windows)]
pub(crate) use hold::near;
pub use hold::{
    alike, exactly, guard, is_kept, put_back, standing, Display, Filled, Held, Left, Look, Outcome, Placed, Refused,
    Size, Sizes, Spent, Waits,
};
pub use keeper::{leave, Lease, Leftover, Options, Shaper, Told};
pub use place::{changed, plan, plan_for, size, size_for, with_size};

/// One monitor in use, as Windows drives it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Monitor {
    /// What Windows calls it: the same after a restart. Never sent and never logged.
    pub key: String,
    /// Its desktop: the corner and the size, in pixels.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// The size of the signal it is sent, and its rate in thousandths of a hertz.
    pub signal: (i32, i32),
    pub rate: u32,
    /// Windows' own numbers for that signal, all of them: only with these can another one be
    /// left again. All 0 when they are not known.
    pub timing: [u64; 11],
    /// The part of the signal the desktop is drawn on: left, top, right, bottom.
    pub region: [i32; 4],
    /// Windows' own numbers for how it is turned, and how a picture is brought to its signal.
    pub rotation: i32,
    pub scaling: i32,
    /// Its shape can be changed: neither upright nor duplicated, and the card can.
    pub able: bool,
}

/// One of the sizes Windows lists for a monitor, with one of its rates in hertz.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: i32,
    pub height: i32,
    pub rate: u32,
}

/// What a phone wants of a monitor for as long as it watches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Phone(PhoneShape),
    Size(PcSize),
}

impl From<PhoneShape> for Wish {
    fn from(shape: PhoneShape) -> Self {
        Wish::Phone(shape)
    }
}

impl From<PcSize> for Wish {
    fn from(size: PcSize) -> Self {
        Wish::Size(size)
    }
}

/// Every monitor in use, by its key.
pub type Layout = Vec<Monitor>;

#[cfg(test)]
pub(crate) fn monitor(key: &str, x: i32, y: i32, width: i32, height: i32) -> Monitor {
    let region = [0, 0, width, height];
    Monitor {
        key: key.into(),
        x,
        y,
        width,
        height,
        signal: (width, height),
        rate: 240_000,
        region,
        able: true,
        ..Monitor::default()
    }
}
