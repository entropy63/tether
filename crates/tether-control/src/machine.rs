use tether_link::types::AudioOutput;
use tether_link::{CommandError, Projection};

use crate::net::Adapter;

/// Everything that depends on the system. A reading that is `None` or empty means
/// "this PC cannot do or tell that", and the phone then hides the control.
pub trait Machine: Send + Sync + 'static {
    fn pc_name(&self) -> String;
    /// The network cards, as they are now.
    fn adapters(&self) -> Vec<Adapter>;

    fn sleep(&self) -> Result<(), CommandError>;
    /// Closes programs without asking them: unsaved work is lost.
    fn restart(&self) -> Result<(), CommandError>;
    /// Closes programs without asking them: unsaved work is lost.
    fn shut_down(&self) -> Result<(), CommandError>;
    fn lock(&self) -> Result<(), CommandError>;

    /// Volume (0 to 100) and mute of the sound output in use; `None` without one.
    fn volume(&self) -> Option<(u8, bool)>;
    fn set_volume(&self, percent: u8) -> Result<(), CommandError>;
    fn set_muted(&self, muted: bool) -> Result<(), CommandError>;
    fn play_pause(&self) -> Result<(), CommandError>;
    fn next_track(&self) -> Result<(), CommandError>;
    fn outputs(&self) -> Vec<AudioOutput>;
    /// `id` is one that [`Machine::outputs`] has just listed.
    fn set_output(&self, id: &str) -> Result<(), CommandError>;

    /// `None` with only one screen connected, or when Windows cannot tell.
    fn projection(&self) -> Option<Projection>;
    fn set_projection(&self, mode: Projection) -> Result<(), CommandError>;

    fn has_signalrgb(&self) -> bool;
    /// Hand a link made by [`crate::lights`] to Windows.
    fn open_lights_link(&self, link: &str) -> Result<(), CommandError>;
}
