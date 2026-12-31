//! "Let the phone control administrator windows": a second Tether process with
//! administrator rights that presses what phones press.
//!
//! ```text
//! phone -> Controller -> Machine -> AdminInput --local pipe--> helper -> Windows
//! ```
//!
//! Windows drops what a normal program types or clicks into a window with administrator
//! rights. The helper is this same program, started with "runas" and nothing else of
//! Tether in it. It knows only the [`Act`]s: no paths, no commands, no files, no network,
//! no clipboard. It logs nothing, and ends with its pipe.
//!
//! * [`act`] is what goes over the pipe, and what of it is taken.
//! * [`hands`] is the helper's part: it does one act after the other, and lets go of
//!   everything at the end.
//! * [`AdminInput`] is Tether's end: with the helper there, all of the phones' input goes
//!   through it, so nothing is split over two senders.
//! * [`switch`] is the switch on the PC: off until the person turns it on there.
//!
//! The pipe itself, and who may be at its two ends, is in `windows/admin.rs`.

mod act;
mod hands;
mod switch;

pub use act::{Act, MAX_MESSAGE};
pub use hands::{attend, End, Line};
pub use switch::{AdminSays, AdminSwitch, Around, Own, StartNo, Started, Starter};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tether_link::CommandError;

/// Starts the program as the helper; the name of the pipe follows it.
pub const FLAG: &str = "--admin-input";

/// Tether's way to the helper. Dropped, the helper lets go of everything and ends.
pub trait Link: Send {
    /// Say one act and wait for its answer. `None`: the helper is gone, or no longer makes
    /// sense.
    fn ask(&mut self, message: &[u8]) -> Option<u8>;
}

#[derive(Default)]
struct Inner {
    link: Mutex<Option<Box<dyn Link>>>,
    /// Whether `link` is there, so that nobody waits for a lock without a helper.
    on: AtomicBool,
}

/// Where the phones' input goes. All clones are the same one.
#[derive(Clone, Default)]
pub struct AdminInput(Arc<Inner>);

impl AdminInput {
    fn link(&self) -> MutexGuard<'_, Option<Box<dyn Link>>> {
        self.0.link.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn set(&self, link: Option<Box<dyn Link>>) {
        let mut now = self.link();
        self.0.on.store(link.is_some(), Ordering::SeqCst);
        *now = link;
    }

    /// The helper is there, and gets the input.
    pub fn on(&self) -> bool {
        self.0.on.load(Ordering::SeqCst)
    }

    /// Have the helper do it, or do it here in the `normal` way without one.
    pub fn act(&self, act: Act, normal: impl FnOnce(&Act) -> Result<(), CommandError>) -> Result<(), CommandError> {
        if self.on() {
            let mut link = self.link();
            if let Some(helper) = link.as_mut() {
                let message = act.message().ok_or(CommandError::Invalid)?;
                if let Some(done) = helper.ask(&message).and_then(act::answer) {
                    return done;
                }
                // Whether this one was still done is not known, and nothing may be typed or
                // clicked twice. The next ones go the normal way.
                log::warn!("admin: the helper no longer answers");
                self.0.on.store(false, Ordering::SeqCst);
                *link = None;
                return Err(CommandError::Failed);
            }
        }
        normal(&act)
    }
}
