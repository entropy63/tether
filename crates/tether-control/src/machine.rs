use std::sync::Arc;

use tether_link::types::{AudioOutput, Blocked, Key, Mic, Modifier, MouseButton, PadNo, Stats, TouchPhase};
use tether_link::{CommandError, Projection};

use crate::gopeed::Gopeed;
use crate::net::Adapter;
use crate::pad::{Pad, PadDriver};
use crate::song::SongSource;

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

/// One entry of the PC's Start menu. Only its name leaves the PC, and nothing of it is
/// logged.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct StartApp {
    /// What Windows calls it (its AppUserModelID): unique, and the same after a restart.
    pub key: String,
    pub name: String,
    /// The file or address it opens; `None` when Windows does not say, as for apps from
    /// the Store.
    pub target: Option<String>,
    pub arguments: Option<String>,
    /// From the Store, or installed as if it were.
    pub store: bool,
    /// Another text when the icon may be another one, such as a version.
    pub look: String,
}

/// The PC's Start menu as Windows' shell shows it. Made, used and dropped on one thread.
/// Any of these calls may hang, by the doing of whoever made the entry.
pub trait AppShell {
    /// What Windows calls each entry; empty when it does not tell.
    fn keys(&mut self) -> Vec<String>;
    /// `None`: this one cannot be read.
    fn read(&mut self, key: &str) -> Option<StartApp>;
    /// Its icon as a PNG of 96 x 96.
    fn icon(&mut self, key: &str) -> Option<Vec<u8>>;
    /// Start it as the Start menu does. `Invalid`: it is no longer there. `key` is one
    /// that this PC listed.
    fn open(&mut self, key: &str) -> Result<(), CommandError>;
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

    /// Whether the monitors show only black now; `None`: this PC cannot do that. They can go
    /// back by themselves, as when someone presses Esc at the PC.
    fn black(&self) -> Option<bool> {
        None
    }
    /// Back once they are black, or are not any more.
    fn set_black(&self, _on: bool) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }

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
    /// Whether the phones' input reaches windows with administrator rights: the person has
    /// turned that on at the PC, and the helper for it is there.
    fn admin_windows(&self) -> bool {
        false
    }
    /// Whether the person has swapped the mouse buttons.
    fn buttons_swapped(&self) -> bool;
    /// Press or let go of one of the keys that are held.
    fn modifier(&self, modifier: Modifier, down: bool) -> Result<(), CommandError>;
    /// The display scale of each screen in use; empty when Windows does not tell.
    fn scales(&self) -> Vec<Scale>;
    /// Tells the monitor with that corner from the others, wherever its corner goes.
    fn screen_key(&self, _x: i32, _y: i32) -> Option<String> {
        None
    }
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

    /// The processor's temperature in whole degrees, where the person has turned that on at the
    /// PC. Never waits: see [`crate::heat`]. Asking is what has it read.
    fn cpu_celsius(&self) -> Option<i16> {
        None
    }

    /// Whether this PC can tell the song it plays, and go to the one before it.
    fn has_song(&self) -> bool {
        false
    }
    /// Its players, for the thread this is called on. Asked only while a phone wants to know.
    fn song_source(&self) -> Option<Box<dyn SongSource>> {
        None
    }
    fn previous_track(&self) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }

    /// The download manager that phones may see and steer; `None` where there is no such thing.
    /// Asked once, when Tether starts.
    fn gopeed(&self) -> Option<Arc<dyn Gopeed>> {
        None
    }

    /// Whether this PC can list and change each app's volume.
    fn has_mixer(&self) -> bool {
        false
    }
    /// Whether this PC can list and open its apps.
    fn has_apps(&self) -> bool {
        false
    }
    /// Its Start menu, for the thread this is called on.
    fn app_shell(&self) -> Option<Box<dyn AppShell>> {
        None
    }
    /// How the driver for a game controller is. Asked only when a phone wants to be one, or
    /// a page shows it.
    fn pad_driver(&self) -> PadDriver {
        PadDriver::Missing
    }
    /// Plug one in and wait until games can see it, at most a few seconds; or why not, also
    /// when it is the driver that is missing.
    fn plug_pad(&self) -> Result<Box<dyn Pad>, PadNo> {
        Err(PadNo::NoDriver)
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
