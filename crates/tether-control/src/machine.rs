use tether_link::types::{AudioOutput, Blocked, Key, MouseButton, Stats};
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

    /// Whether this PC takes mouse and keyboard from a phone.
    fn has_input(&self) -> bool;
    /// Why Windows will not take input now. `at_pointer` also looks at the window
    /// under the pointer, which is where a click or the wheel goes.
    fn input_blocked(&self, at_pointer: bool) -> Option<Blocked>;
    /// Whether the person has swapped the mouse buttons.
    fn buttons_swapped(&self) -> bool;
    /// Press or let go of a button of the mouse as it is built: with swapped
    /// buttons the right one is the primary one.
    fn mouse_button(&self, button: MouseButton, down: bool) -> Result<(), CommandError>;
    /// Press and let go, in one call.
    fn mouse_click(&self, button: MouseButton) -> Result<(), CommandError>;
    fn mouse_move(&self, dx: i32, dy: i32) -> Result<(), CommandError>;
    /// 120 is one notch, positive is up.
    fn mouse_wheel(&self, dy: i32) -> Result<(), CommandError>;
    /// Press and let go, in one call: a key is never left down.
    fn key(&self, key: Key) -> Result<(), CommandError>;
    /// Type the characters into whatever has the keyboard. Never logged.
    fn type_text(&self, text: &str) -> Result<(), CommandError>;

    /// Whether this PC can be asked for [`Stats`].
    fn has_stats(&self) -> bool;
    /// Read the PC once; what cannot be read is `None`. May take about a second.
    fn stats(&self) -> Stats;
}
