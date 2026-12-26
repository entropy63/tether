use tether_link::types::{AudioOutput, Blocked, Key, Mic, Modifier, MouseButton, Stats, TouchPhase};
use tether_link::{CommandError, Projection};

use crate::net::Adapter;

/// The display scale of one screen, by its corner on the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scale {
    pub x: i32,
    pub y: i32,
    pub percent: u16,
    pub recommended: u16,
    pub choices: Vec<u16>,
}

/// One finger in a frame of [`Machine::touch`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contact {
    /// 0 to 9; the same one as long as the finger is down.
    pub slot: u8,
    pub phase: TouchPhase,
    pub x: i32,
    pub y: i32,
}

/// One sound session on the output in use, as Windows lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundSession {
    /// The same for every session of one app, and only for those. Never sent.
    pub app: String,
    pub name: String,
    /// 0 to 100.
    pub volume: u8,
    pub muted: bool,
    pub playing: bool,
    /// Windows' own sounds.
    pub system: bool,
}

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
    /// Level (0 to 100) and mute of the microphone in use; `None` without one.
    fn mic(&self) -> Option<Mic>;
    fn set_mic_volume(&self, percent: u8) -> Result<(), CommandError>;
    fn set_mic_muted(&self, muted: bool) -> Result<(), CommandError>;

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
    /// Press or let go of one of the keys that are held.
    fn modifier(&self, modifier: Modifier, down: bool) -> Result<(), CommandError>;
    /// The display scale of each screen in use; empty when Windows does not tell.
    fn scales(&self) -> Vec<Scale>;
    /// `percent` is one of that screen's choices.
    fn set_scale(&self, x: i32, y: i32, percent: u16) -> Result<(), CommandError>;
    /// One frame of the touch screen: every finger that is down or has just been
    /// lifted, in desktop pixels.
    fn touch(&self, contacts: &[Contact]) -> Result<(), CommandError>;
    /// Press and let go of a key that means nothing, so that letting go of Win or
    /// Alt next opens nothing.
    fn mask_tap(&self) -> Result<(), CommandError>;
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

    /// Whether this PC can list and change each app's volume.
    fn has_mixer(&self) -> bool {
        false
    }
    /// Every session that has not ended.
    fn sound_sessions(&self) -> Vec<SoundSession> {
        Vec::new()
    }
    /// Sets the volume, the mute, or both, of every session whose [`SoundSession::app`]
    /// is `app`, which [`Machine::sound_sessions`] has just listed.
    fn set_sound_sessions(&self, _app: &str, _volume: Option<u8>, _muted: Option<bool>) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
}
