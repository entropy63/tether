//! Messages. Everything the phone can ask for is in [`Request`] and [`Command`];
//! there is no message that carries text to be run.

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::camera::{CameraCall, CameraChosen, CameraInfo, CameraNo, CameraReady, NoCamera};
use crate::downloads::{DownloadsAnswer, DownloadsAsk, DownloadsCard, DownloadsDone, DownloadsNow};
use crate::song::{PicturePart, Song, SongNow};

/// The fixed list of things the phone can make the PC do.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    Sleep,
    Restart,
    ShutDown,
    Lock,
    /// Sleep or shut down after `minutes` (1 to 1440). Replaces a running timer.
    StartTimer {
        minutes: u32,
        then: TimerAction,
    },
    CancelTimer,
    /// 0 to 100.
    SetVolume {
        percent: u8,
    },
    SetMuted {
        muted: bool,
    },
    PlayPause,
    NextTrack,
    /// Only to a PC whose [`State::song`] is true.
    PreviousTrack,
    /// `id` must be one of the outputs the PC listed; anything else is refused.
    SetOutput {
        id: String,
    },
    SetProjection {
        mode: Projection,
    },
    SetLights {
        on: bool,
    },
    /// Change the display scale of the screen at `x`, `y` to one of its
    /// [`ScreenScale::choices`]. It goes back unless [`Command::KeepScale`] follows.
    SetScale {
        x: i32,
        y: i32,
        percent: u16,
    },
    /// The scale just set is good.
    KeepScale,
    /// The monitor looks right in the phone's shape, or it does not and goes back at once.
    /// Only after [`crate::screen::ShapeNow::Trial`].
    KeepShape {
        keep: bool,
    },
    SetTvMode {
        on: bool,
    },
    /// What TV mode does from the next time it is switched on. Only to a PC whose
    /// [`State::tv_settings`] is there. `sound` is one of [`State::outputs`] (or the
    /// one already chosen); `None` leaves the sound to Windows.
    SetTvSettings {
        screen: TvScreen,
        lights: TvLights,
        sound: Option<String>,
    },
    /// The PC stops (or resumes) playing the phone's Bluetooth sound.
    SetPhoneAudioPaused {
        paused: bool,
    },
    /// One app in the volume mixer. `id` must be one the PC listed.
    SetAppVolume {
        id: String,
        percent: u8,
    },
    SetAppMuted {
        id: String,
        muted: bool,
    },
    /// The microphone, 0 to 100. Only to a PC whose [`State::mic`] is there.
    SetMicVolume {
        percent: u8,
    },
    SetMicMuted {
        muted: bool,
    },
    /// Every monitor shows only black, or what it shows again; the PC goes on either way. Only to
    /// a PC whose [`State::black`] is there.
    SetBlack {
        on: bool,
    },
    /// Open one app of the PC's Start menu. `id` must be one the PC listed
    /// ([`Request::Apps`]). Only to a PC whose [`State::apps`] is true.
    OpenApp {
        id: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// A key that is held while others are pressed ([`InputEvent::Hold`]).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Win,
}

/// The keys that are not typed as text. Letters, digits and punctuation are here for
/// shortcuts: they are the keys in their US places, whatever the PC types with them.
/// A phone sends them only to a PC whose [`State::modifiers`] is true.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Escape,
    Tab,
    Enter,
    Delete,
    Backspace,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    #[serde(rename = "0")]
    Digit0,
    #[serde(rename = "1")]
    Digit1,
    #[serde(rename = "2")]
    Digit2,
    #[serde(rename = "3")]
    Digit3,
    #[serde(rename = "4")]
    Digit4,
    #[serde(rename = "5")]
    Digit5,
    #[serde(rename = "6")]
    Digit6,
    #[serde(rename = "7")]
    Digit7,
    #[serde(rename = "8")]
    Digit8,
    #[serde(rename = "9")]
    Digit9,
    Space,
    Minus,
    Equals,
    LeftBracket,
    RightBracket,
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    Backtick,
}

/// One thing the phone's touchpad or keyboard did. A fixed list, like [`Command`].
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum InputEvent {
    /// Move the pointer by this much.
    Move {
        dx: i32,
        dy: i32,
        /// How many milliseconds the finger took: the PC spreads the move over them.
        /// Left out, it is made at once. Only for a PC whose [`State::smooth`] is true.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<u16>,
    },
    /// Turn the wheel: 120 is one notch, positive is away from the person (up).
    Scroll {
        dy: i32,
    },
    /// Hold or let go of a mouse button, for dragging. A held button is let go by
    /// the PC when the phone falls silent or the connection ends.
    Button {
        button: MouseButton,
        down: bool,
    },
    Click {
        button: MouseButton,
    },
    /// Hold or let go of Ctrl, Alt, Shift or Win. Held like a mouse button. Win or
    /// Alt pressed and let go in one message is a tap (the Start menu); let go in a
    /// later message with no key in between, it does nothing.
    Hold {
        modifier: Modifier,
        down: bool,
    },
    /// One press and release.
    Key {
        key: Key,
    },
    /// Typed into whatever has the keyboard on the PC. Never run and never logged.
    Text {
        text: String,
    },
    /// One finger of a touch screen, `id` telling the fingers apart. `x` and `y` are
    /// desktop pixels, worked out from the screen the phone is being shown
    /// ([`crate::screen::Screen`]). Lifted by the PC like a held button.
    Touch {
        id: u8,
        phase: TouchPhase,
        x: i32,
        y: i32,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TouchPhase {
    Down,
    Move,
    Up,
}

/// Most fingers at once.
pub const MAX_FINGERS: u8 = 10;
/// Farthest a finger can be from the main screen's corner.
const MAX_DESKTOP: u32 = 100_000;

/// Most events in one message.
pub const MAX_INPUT_EVENTS: usize = 128;
/// Most typed characters in one message.
pub const MAX_INPUT_TEXT: usize = 512;
/// Farthest one pointer move goes, on each axis.
pub const MAX_MOVE: i32 = 5_000;
/// Longest time one pointer move may say it took, in milliseconds.
pub const MAX_OVER: u16 = 1_000;
/// Most wheel travel in one event (20 notches).
pub const MAX_SCROLL: i32 = 2_400;

impl InputEvent {
    pub fn is_valid(&self) -> bool {
        match self {
            InputEvent::Move { dx, dy, over } => {
                dx.unsigned_abs() <= MAX_MOVE as u32
                    && dy.unsigned_abs() <= MAX_MOVE as u32
                    && over.is_none_or(|o| o <= MAX_OVER)
            }
            InputEvent::Scroll { dy } => dy.unsigned_abs() <= MAX_SCROLL as u32,
            InputEvent::Touch { id, x, y, .. } => {
                *id < MAX_FINGERS && x.unsigned_abs() <= MAX_DESKTOP && y.unsigned_abs() <= MAX_DESKTOP
            }
            // New lines and tabs are keys; no other control character is typed.
            InputEvent::Text { text } => !text.is_empty() && !text.chars().any(char::is_control),
            _ => true,
        }
    }

    /// Whether a whole message is within bounds.
    pub fn batch_is_valid(events: &[InputEvent]) -> bool {
        let typed: usize = events
            .iter()
            .map(|e| match e {
                InputEvent::Text { text } => text.chars().count(),
                _ => 0,
            })
            .sum();
        events.len() <= MAX_INPUT_EVENTS && typed <= MAX_INPUT_TEXT && events.iter().all(InputEvent::is_valid)
    }
}

/// Never print what was typed, nor which keys.
impl std::fmt::Debug for InputEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            InputEvent::Touch { .. } => "Touch",
            InputEvent::Move { .. } => "Move",
            InputEvent::Scroll { .. } => "Scroll",
            InputEvent::Button { .. } => "Button",
            InputEvent::Click { .. } => "Click",
            InputEvent::Hold { .. } => "Hold",
            InputEvent::Key { .. } => "Key",
            InputEvent::Text { .. } => "Text",
        })
    }
}

/// Why Windows will not take input from Tether right now.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Blocked {
    /// A window with administrator rights is in front.
    AdminWindow,
    /// The lock screen or a Windows permission question.
    LockScreen,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Bytes.
    pub used: u64,
    pub total: u64,
}

/// One graphics card. `None`: Windows or its driver does not tell.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct GpuStats {
    pub name: String,
    pub percent: Option<u8>,
    pub celsius: Option<i16>,
    /// The card's own memory, in bytes.
    pub memory: Option<Usage>,
}

/// One drive with a letter, on a disk inside the PC.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DiskStats {
    /// Such as `C:`.
    pub name: String,
    pub space: Option<Usage>,
    /// How much of the time it was busy.
    pub active_percent: Option<u8>,
    /// Bytes a second.
    pub read: Option<u64>,
    pub write: Option<u64>,
}

/// Most cards and most drives in one reading.
pub const MAX_GPUS: usize = 8;
pub const MAX_DISKS: usize = 26;

/// One reading of the PC, made only when the phone asks. `None` means the PC
/// cannot tell. A phone that shows it live asks about once a second.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Stats {
    pub cpu_percent: Option<u8>,
    pub cpu_mhz: Option<u32>,
    pub cpu_celsius: Option<i16>,
    pub memory: Option<Usage>,
    pub gpu_name: Option<String>,
    pub gpu_percent: Option<u8>,
    pub gpu_celsius: Option<i16>,
    /// The drive Windows is on.
    pub disk: Option<Usage>,
    /// Such as `C:`.
    pub disk_name: Option<String>,
    /// Bytes a second.
    pub net_down: Option<u64>,
    pub net_up: Option<u64>,
    pub uptime_secs: Option<u64>,
    /// Every graphics card; the `gpu_*` fields above are the one with the most
    /// memory, for older phones. Empty from an older PC.
    pub gpus: Vec<GpuStats>,
    /// Every drive; `disk` above is the one Windows is on. Empty from an older PC.
    pub disks: Vec<DiskStats>,
}

/// What the phone's media sound is doing, told to the PC when it changes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhoneMedia {
    /// 0 to 100.
    pub volume: u8,
    pub muted: bool,
    pub playing: bool,
}

/// The phone's battery, sent beside its media sound.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// 0 to 100.
    pub percent: u8,
    pub charging: bool,
}

/// One thing the person at the PC wants the phone's media to do.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
    SetVolume {
        percent: u8,
    },
    SetMuted {
        muted: bool,
    },
    /// The PC would like the picture of the song it was told last ([`Request::PhonePicture`]).
    SongPicture,
    /// From a newer PC. The phone's [`Session`](crate::Session) leaves it out.
    #[serde(other)]
    Unknown,
}

/// One app in the PC's volume mixer.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct MixerApp {
    /// Opaque, and only good for the output in use.
    pub id: String,
    pub name: String,
    /// 0 to 100.
    pub volume: u8,
    pub muted: bool,
    /// It is making sound now.
    pub playing: bool,
    /// Windows' own system sounds.
    pub system: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Mixer {
    /// Says whether the list is the same one; never 0.
    pub rev: u64,
    pub apps: Vec<MixerApp>,
}

/// Most rows in a [`Mixer`].
pub const MAX_MIXER_APPS: usize = 32;
/// Longest app id a command may carry.
pub const MAX_APP_ID: usize = 200;
/// Longest a phone may ask the PC to hold a [`Request::MixerWait`], in seconds:
/// short, so that the PC soon stops looking once the menu is closed.
pub const MAX_MIXER_WAIT_SECS: u32 = 30;

/// One app of the PC's Start menu.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AppEntry {
    /// 16 hex digits, the same after a restart of the PC. Opaque to the phone.
    pub id: String,
    pub name: String,
    /// Another number when the icon may be another one.
    pub stamp: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AppList {
    /// Says whether the list is the same one; never 0.
    pub rev: u64,
    pub apps: Vec<AppEntry>,
}

/// The picture of one app.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AppIcon {
    pub id: String,
    /// A PNG of 96 x 96 in base64; `None` for an app without a picture and for an
    /// id that is not in the list.
    pub png: Option<String>,
}

/// Most apps in an [`AppList`].
pub const MAX_APPS: usize = 400;
/// Longest name of an app, in characters.
pub const MAX_APP_NAME: usize = 64;
/// Most icons a phone may ask for at once.
pub const MAX_ICONS: usize = 12;
/// Largest picture, in bytes before base64.
pub const MAX_ICON_PNG: usize = 40 * 1024;
/// What the list, or the icons, may take of a frame: the rest is for what is around them.
const APPS_ROOM: usize = crate::frame::MAX_FRAME - 256;

/// Whether this looks like the id of an app: 16 small hex digits.
pub fn is_app_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// How much room a character takes in JSON, at most.
fn json_len(c: char) -> usize {
    match c {
        '"' | '\\' => 2,
        c if c.is_control() => 6,
        c => c.len_utf8(),
    }
}

impl AppList {
    /// Make it fit to send and to show: at most [`MAX_APPS`], clean names, and all of
    /// it in one message. If it is still too much, the longest names get shorter, all
    /// to the same length and only as far as needed; no app is left out for it.
    pub fn fit(&mut self) {
        self.apps.truncate(MAX_APPS);
        let mut taken = 0;
        let mut names = Vec::with_capacity(self.apps.len());
        for app in &mut self.apps {
            app.name = crate::store::clean_text(&app.name, MAX_APP_NAME, "App");
            names.push(app.name.chars().map(json_len).sum::<usize>());
            // What is around the name, with the longest stamp.
            taken += r#"{"id":"","name":"","stamp":4294967295},"#.len() + app.id.len();
        }
        let room = APPS_ROOM.saturating_sub(taken);
        if names.iter().sum::<usize>() <= room {
            return;
        }
        // The greatest length a name may have: `low` fits, `high` does not.
        let fits = |most: usize| names.iter().map(|n| *n.min(&most)).sum::<usize>() <= room;
        let (mut low, mut high) = (0, names.iter().copied().max().unwrap_or(0));
        while low + 1 < high {
            let middle = (low + high) / 2;
            if fits(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        for (app, length) in self.apps.iter_mut().zip(names) {
            if length > low {
                let mut left = low;
                let whole = |c: &char| {
                    let fits = json_len(*c) <= left;
                    left -= if fits { json_len(*c) } else { left };
                    fits
                };
                app.name = app.name.chars().take_while(whole).collect::<String>().trim_end().to_string();
            }
        }
    }
}

impl AppIcon {
    /// `png` as the bytes of the file. One that is too large is none.
    pub fn new(id: &str, png: Option<&[u8]>) -> Self {
        let png = png.filter(|p| p.len() <= MAX_ICON_PNG);
        Self { id: id.into(), png: png.map(|p| base64::engine::general_purpose::STANDARD.encode(p)) }
    }
}

/// As many of the first ones as fit in one message, and always at least one: a
/// picture that never fits is left out of its icon.
pub fn fit_icons(mut icons: Vec<AppIcon>) -> Vec<AppIcon> {
    let mut left = APPS_ROOM;
    let mut fit = 0;
    for icon in &mut icons {
        let around = r#"{"id":"","png":null},"#.len() + icon.id.len();
        if fit == 0 && icon.png.as_ref().is_some_and(|p| p.len() + around > left) {
            icon.png = None;
        }
        let size = around + icon.png.as_ref().map_or(0, String::len);
        if size > left {
            break;
        }
        left -= size;
        fit += 1;
    }
    icons.truncate(fit);
    icons
}

/// Never print which apps the person has.
impl std::fmt::Debug for AppEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AppEntry {}", self.id)
    }
}

impl std::fmt::Debug for AppList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AppList of {}", self.apps.len())
    }
}

impl std::fmt::Debug for AppIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AppIcon {} {}", self.id, if self.png.is_some() { "with a picture" } else { "without" })
    }
}

/// Longest a phone may ask the PC to hold a [`Request::Wait`], in seconds.
pub const MAX_WAIT_SECS: u32 = 120;

/// Longest timer, one day.
pub const MAX_TIMER_MINUTES: u32 = 24 * 60;

impl Command {
    /// Bounds that hold for every PC. The PC checks more (such as known outputs).
    pub fn is_valid(&self) -> bool {
        match self {
            Command::StartTimer { minutes, .. } => (1..=MAX_TIMER_MINUTES).contains(minutes),
            Command::SetVolume { percent } | Command::SetMicVolume { percent } => *percent <= 100,
            Command::SetOutput { id } => !id.is_empty() && id.len() <= 512,
            Command::SetTvSettings { sound: Some(id), .. } => !id.is_empty() && id.len() <= 512,
            Command::SetAppVolume { id, percent } => !id.is_empty() && id.len() <= MAX_APP_ID && *percent <= 100,
            Command::SetAppMuted { id, .. } => !id.is_empty() && id.len() <= MAX_APP_ID,
            Command::OpenApp { id } => is_app_id(id),
            Command::SetScale { x, y, percent } => {
                x.unsigned_abs() <= MAX_DESKTOP && y.unsigned_abs() <= MAX_DESKTOP && (100..=500).contains(percent)
            }
            _ => true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimerAction {
    Sleep,
    ShutDown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    PcOnly,
    Duplicate,
    Extend,
    SecondOnly,
}

/// What TV mode does to the screen.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TvScreen {
    #[default]
    SecondOnly,
    Duplicate,
    Extend,
    /// Do not change it.
    Keep,
}

/// What TV mode does to the lights.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TvLights {
    #[default]
    Off,
    /// The effect and color chosen for TV mode in Tether on the PC.
    Color,
    /// Do not change them.
    Keep,
}

/// The sound output TV mode switches to.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TvSound {
    pub id: String,
    /// Kept so that it can be named while the TV is off.
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct TvSettings {
    pub screen: TvScreen,
    pub lights: TvLights,
    /// `None`: Windows decides, and Tether does not touch the sound.
    pub sound: Option<TvSound>,
}

/// Something about TV mode the person should know.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TvNote {
    /// The chosen output did not appear, so the sound was left alone.
    SoundMissing,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub current: bool,
}

/// The PC's microphone: Windows' default one, and the default one for calls when that is
/// another. `muted` only when every one Tether would mute is muted.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Mic {
    /// 0 to 100, of the default one.
    pub volume: u8,
    pub muted: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerState {
    pub then: TimerAction,
    pub total_secs: u32,
    pub remaining_secs: u32,
}

/// The Windows display scale of one screen, by its corner on the desktop as in
/// [`crate::screen::Screen`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScreenScale {
    pub x: i32,
    pub y: i32,
    /// In use now.
    pub percent: u16,
    /// What Windows suggests for this screen.
    pub recommended: u16,
    /// What it lists for it; only these can be set.
    pub choices: Vec<u16>,
    /// Set from a phone and not yet kept.
    pub undo: Option<ScaleUndo>,
}

/// The scale goes back to `percent` in `secs` seconds unless it is kept.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaleUndo {
    pub percent: u16,
    pub secs: u8,
}

/// What the PC is like now. `None` means "this PC cannot do or tell that", and the
/// phone then hides the control instead of showing a dead one.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct State {
    pub volume: Option<u8>,
    pub muted: Option<bool>,
    pub outputs: Vec<AudioOutput>,
    pub projection: Option<Projection>,
    pub lights: Option<bool>,
    pub tv_mode: Option<bool>,
    pub timer: Option<TimerState>,
    pub phone_audio_paused: Option<bool>,
    /// The PC takes mouse and keyboard input ([`Request::Input`]).
    pub input: bool,
    /// The PC can be asked for [`Stats`].
    pub stats: bool,
    /// The person at the PC is looking for this phone: a number for this one call,
    /// so it rings once.
    pub ring: Option<u64>,
    /// The PC can show and control the phone's media ([`Request::MediaReport`]).
    pub phone_sound: bool,
    /// The PC can list each app's volume ([`Request::MixerWait`]).
    pub mixer: bool,
    /// The PC can hold Ctrl, Alt, Shift and Win ([`InputEvent::Hold`]).
    pub modifiers: bool,
    /// The PC can spread a pointer move over the time it took (`over` of
    /// [`InputEvent::Move`]).
    pub smooth: bool,
    /// The PC has a middle mouse button ([`MouseButton::Middle`]).
    pub middle: bool,
    /// [`Request::Screen`] may ask for 1440 lines: an older PC refuses that height.
    pub p1440: bool,
    /// What TV mode does ([`Command::SetTvSettings`]); `None` from an older PC.
    pub tv_settings: Option<TvSettings>,
    /// Shown while TV mode is on.
    pub tv_note: Option<TvNote>,
    /// [`Request::Wait`] also answers when [`State::phone_audio_paused`] changes.
    pub audio_watch: bool,
    /// Whether the phone may watch this PC's screen ([`Request::Screen`]): `None`
    /// when it cannot at all, `Some(false)` while the switch on the PC is off.
    pub screen: Option<bool>,
    /// Only for a phone that may use the mouse and keyboard; empty when Windows
    /// does not tell.
    pub scales: Vec<ScreenScale>,
    /// `None` from an older PC and from one without a microphone.
    pub mic: Option<Mic>,
    /// The phone may list and open the PC's apps ([`Request::Apps`]): the PC can, and
    /// phones may use its mouse and keyboard.
    pub apps: bool,
    /// Whether the monitor may take the phone's shape while the phone watches it in full
    /// screen ([`crate::screen::ScreenAsk::shape`]): `None` when it cannot, as from an
    /// older PC, `Some(false)` while the switch on the PC is off.
    pub match_shape: Option<bool>,
    /// The same for a tablet that stands ([`crate::screen::PhoneShape::upright`]): `None` also
    /// from a PC that can only take the shape of one that lies.
    pub match_upright: Option<bool>,
    /// Whether the phone may give the PC's screen another size while it watches it
    /// ([`Request::ScreenSizes`], [`crate::screen::ScreenAsk::size`]): as `match_shape`, and
    /// with the same switch, but on any graphics card.
    pub pc_size: Option<bool>,
    /// The phone may be a controller for the PC's games ([`Request::Pad`]): the PC knows
    /// how, and phones may use its mouse and keyboard. Says nothing about the driver.
    pub gamepad: bool,
    /// The phone's mouse, keyboard and touches reach windows with administrator rights too:
    /// a switch on the PC. `false` from an older PC.
    pub admin_windows: bool,
    /// Whether this phone may ask for a code to add another device ([`Request::Invite`]):
    /// `None` when the PC cannot, as an older one, `Some(false)` while the phone is not on the
    /// home network.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invite: Option<bool>,
    /// The PC tells the song it plays ([`Request::SongWait`]) and knows
    /// [`Command::PreviousTrack`]. `false` from an older PC.
    pub song: bool,
    /// Whether the phone may see and steer the PC's downloads ([`Request::Downloads`]):
    /// `None` when the PC cannot, as an older one, `Some(false)` while the switch on the PC is
    /// off. It does not say whether the download manager runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downloads: Option<bool>,
    /// Whether the phone may be this PC's camera ([`Request::Camera`]): `None` when the PC
    /// cannot, as an older one, `Some(false)` while the switch on the PC is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<bool>,
    /// Which device is the camera. Only for a phone that has spoken of its camera in its wait,
    /// and only while one is chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_chosen: Option<CameraChosen>,
    /// Whether this phone, as the camera, would use its front one. As above, and only once it
    /// has told of its lenses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_front: Option<bool>,
    /// The PC takes and gives files on a connection of their own ([`Request::Files`]). `false`
    /// from an older PC: files then go piece by piece in [`Request::Sync`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub files: bool,
    /// Whether the PC's monitors are black now ([`Command::SetBlack`]): `None` when the PC cannot
    /// do that, as an older one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub black: Option<bool>,
}

/// How to wake the PC: read by the PC itself and stored on the phone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WakeTarget {
    /// `aa:bb:cc:dd:ee:ff`
    pub mac: String,
    /// IPv4 broadcast address of that network adapter, such as `192.168.1.255`.
    pub broadcast: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PcInfo {
    pub protocol: u32,
    pub pc_name: String,
    pub wake: Vec<WakeTarget>,
    /// Addresses that also work away from home, on the same port: the PC's
    /// Tailscale IPv4 (100.64.0.0/10) and, if known, its full MagicDNS name
    /// (`pc.tailnet.ts.net`). At most [`MAX_AWAY`]; empty when the PC has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub away: Vec<String>,
}

pub const MAX_AWAY: usize = 4;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommandError {
    /// Outside the allowed bounds, or not one of the listed choices.
    Invalid,
    /// This PC cannot do that.
    Unavailable,
    /// Windows said no.
    Failed,
}

/// What the phone asks of [`Request::Pad`]: nothing yet.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct PadAsk {}

/// Why the phone cannot be the controller.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PadNo {
    /// ViGEmBus is not installed on the PC.
    NoDriver,
    /// It is installed and not running.
    DriverOff,
    DriverOld,
    /// Another phone is the controller.
    Taken,
    /// Phones may not use the mouse and keyboard.
    NotAllowed,
    Failed,
    /// From a newer PC.
    #[serde(other)]
    Unknown,
}

/// Why a phone gets no code to add another device with.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InviteNo {
    /// The PC shows a code or a question itself, or another phone has one.
    Busy,
    /// The PC has as many devices as it can keep.
    Full,
    /// The phone is not on the home network.
    Away,
    /// This phone has had many codes lately.
    TooOften,
    /// The PC cannot do it, or is on no home network.
    Unavailable,
    /// From a newer PC.
    #[serde(other)]
    Unknown,
}

/// Why nothing came of a code that a phone was given.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InviteEnd {
    Expired,
    /// The person said no.
    Declined,
    /// Nobody answered in time.
    NoAnswer,
    /// The new device went away before the answer.
    Left,
    /// The PC shows a code of its own now, or this phone asked for another one.
    Replaced,
    Full,
    Failed,
    /// From a newer PC.
    #[serde(other)]
    Unknown,
}

/// How the code of a phone stands.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum InviteNow {
    /// No device has shown it yet.
    Open {
        secs: u64,
    },
    /// A device has shown it, and waits for [`Request::InviteAnswer`].
    Asks {
        id: u64,
        name: String,
        /// The name it gets on the PC, where another device has `name`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        becomes: Option<String>,
        secs: u64,
    },
    /// The new device is paired, under this name.
    Added {
        name: String,
    },
    Over {
        why: InviteEnd,
    },
}

/// Never print what a device is called.
impl std::fmt::Debug for InviteNow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InviteNow::Open { .. } => f.write_str("Open"),
            InviteNow::Asks { id, .. } => write!(f, "Asks {id}"),
            InviteNow::Added { .. } => f.write_str("Added"),
            InviteNow::Over { why } => write!(f, "Over {why:?}"),
        }
    }
}

/// Longest a phone may ask the PC to hold a [`Request::InviteWait`], in seconds: short, so
/// that a phone that lost its network soon loses its code as well.
pub const MAX_INVITE_WAIT_SECS: u32 = 10;

/// Why the PC refused a request.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    NotPaired,
    /// Wrong secret, or the code was already used.
    BadCode,
    /// The PC is not showing a code (closed or timed out).
    CodeExpired,
    /// The person at the PC did not allow this phone.
    Declined,
    /// Message number not higher than the last one, or unreadable message.
    BadMessage,
    Command(CommandError),
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Only valid while the PC shows a pairing code.
    Pair {
        secret: String,
        name: String,
    },
    Hello,
    GetState,
    Run {
        command: Command,
    },
    /// Clipboard sync. The link does not look inside; the PC's [`Handler::sync`]
    /// decides what it means.
    ///
    /// [`Handler::sync`]: crate::server::Handler::sync
    Sync {
        body: serde_json::Value,
    },
    /// Watch the screen. The connection that asks carries only the video from
    /// then on (see [`crate::screen`]).
    Screen {
        ask: crate::screen::ScreenAsk,
    },
    /// Be the controller for the PC's games. The connection that asks carries only that
    /// from then on (see [`crate::pad`]). Only to a PC whose [`State::gamepad`] is true.
    Pad {
        #[serde(default)]
        ask: PadAsk,
    },
    /// Files: from the phone with `up`, else to it. The connection that asks carries only them
    /// from then on (see [`crate::files`]). Only to a PC whose [`State::files`] is true.
    Files {
        up: bool,
    },
    /// Mouse and keyboard.
    Input {
        events: Vec<InputEvent>,
    },
    /// Read the PC once.
    Stats,
    /// Answered when the PC wants this phone to ring, or after `secs` seconds.
    /// `seen` is the last call the phone already rang for.
    Wait {
        secs: u32,
        seen: u64,
        /// The phone audio pause as the phone last saw it: the PC also answers
        /// when it is something else. Only to a PC whose [`State::audio_watch`]
        /// is true.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paused: Option<bool>,
        /// The last [`DownloadsDone::mark`], 0 for none: the PC also answers when a
        /// download has finished since. Only to a PC whose [`State::downloads`] is there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        downloads: Option<u64>,
        /// The PC also answers when it wants this phone's camera, and when it wants it no
        /// more. Only to a PC whose [`State::camera`] is there. See `docs/camera.md`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        camera: Option<CameraReady>,
    },
    /// Be the PC's camera, in answer to its call. The connection that asks carries only the
    /// video from then on (see [`crate::camera`]).
    Camera {
        call: u64,
    },
    /// The person chose the front or the back camera on the phone. Answered with the state.
    CameraSide {
        front: bool,
    },
    /// There is no video for that call.
    CameraNo {
        call: u64,
        why: CameraNo,
    },
    /// The photo that the PC has asked for with [`crate::camera::PHOTO`], so never to an older one. The
    /// connection carries only that from then on (see [`crate::photo`]), answered with [`Response::Files`] or
    /// [`Response::NoCamera`].
    CameraPhoto {
        call: u64,
        photo: u64,
        /// How many bytes it has: [`crate::photo::MAX_PHOTO`] at most.
        total: u64,
    },
    /// The phone's media sound changed. See `docs/phone-sound.md`.
    MediaReport {
        media: PhoneMedia,
        /// Sent with every report, also when only the battery changed. An older
        /// PC does not look at it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        battery: Option<Battery>,
        /// What plays, if the person lets the phone tell: with every report too, also when
        /// something else changed. An older PC does not look at it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        song: Option<Song>,
    },
    /// A piece of the picture of that song. Only after [`MediaAction::SongPicture`].
    PhonePicture {
        part: PicturePart,
    },
    /// Answered when the PC has something for the phone's media to do, or after
    /// `secs` seconds.
    MediaWait {
        secs: u32,
    },
    /// Answered when the mixer differs from the list `seen`, or after `secs`.
    MixerWait {
        secs: u32,
        seen: u64,
    },
    /// Answered when the PC plays something other than what `seen` stands for (0: now), or
    /// after `secs`. Only to a PC whose [`State::song`] is true, and only while a person
    /// looks at it. See `docs/song.md`.
    SongWait {
        secs: u32,
        seen: u64,
    },
    /// The piece that begins at `from` of the picture `id` of that song.
    SongPicture {
        id: String,
        from: u32,
    },
    /// Answered when the downloads are not what `seen` stands for (0: now), or after `secs`.
    /// Only to a PC whose [`State::downloads`] is there, and only while a person looks at
    /// them. See `docs/downloads.md`.
    DownloadsWait {
        secs: u32,
        seen: u64,
    },
    /// The same in short, for Home.
    DownloadsCard {
        secs: u32,
        seen: u64,
    },
    /// Have something done with them.
    Downloads {
        ask: DownloadsAsk,
    },
    /// The apps of the PC's Start menu. Answered at once. See `docs/phone-apps.md`.
    Apps {
        /// The list the phone has, 0 for none.
        seen: u64,
    },
    /// Their pictures, at most [`MAX_ICONS`] at once.
    AppIcons {
        ids: Vec<String>,
    },
    /// The sizes one of the PC's screens can be given. Only to a PC whose
    /// [`State::pc_size`] is true, and only when a person wants to see them.
    ScreenSizes {
        /// As in [`crate::screen::ScreenAsk::screen`].
        #[serde(default)]
        screen: Option<u32>,
    },
    /// A pairing code for another device, to be shown on this phone. It lasts as long as this
    /// connection and no longer than any other code. Only to a PC whose [`State::invite`] is
    /// `Some(true)`.
    Invite,
    /// Answered when a device has shown the code or it is over, or after `secs` seconds.
    InviteWait {
        secs: u32,
    },
    /// The answer to the question `id` of [`InviteNow::Asks`], over the connection that asked
    /// for the code. Answered when the device is paired, or is not.
    InviteAnswer {
        id: u64,
        allow: bool,
    },
}

/// Never print the secret or what is being synced.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Request::Pair { .. } => f.write_str("Pair"),
            Request::Hello => f.write_str("Hello"),
            Request::GetState => f.write_str("GetState"),
            Request::Run { command } => write!(f, "Run {command:?}"),
            Request::Sync { .. } => f.write_str("Sync"),
            Request::Input { .. } => f.write_str("Input"),
            Request::Screen { .. } => f.write_str("Screen"),
            Request::Pad { .. } => f.write_str("Pad"),
            Request::Files { .. } => f.write_str("Files"),
            Request::Stats => f.write_str("Stats"),
            Request::Wait { .. } => f.write_str("Wait"),
            Request::Camera { .. } => f.write_str("Camera"),
            Request::CameraSide { .. } => f.write_str("CameraSide"),
            Request::CameraNo { why, .. } => write!(f, "CameraNo {why:?}"),
            Request::CameraPhoto { total, .. } => write!(f, "CameraPhoto of {total}"),
            Request::MediaReport { .. } => f.write_str("MediaReport"),
            Request::MediaWait { .. } => f.write_str("MediaWait"),
            Request::MixerWait { .. } => f.write_str("MixerWait"),
            Request::PhonePicture { .. } => f.write_str("PhonePicture"),
            Request::SongWait { .. } => f.write_str("SongWait"),
            Request::SongPicture { .. } => f.write_str("SongPicture"),
            Request::DownloadsWait { .. } => f.write_str("DownloadsWait"),
            Request::DownloadsCard { .. } => f.write_str("DownloadsCard"),
            Request::Downloads { ask } => write!(f, "Downloads {ask:?}"),
            Request::Apps { .. } => f.write_str("Apps"),
            Request::AppIcons { .. } => f.write_str("AppIcons"),
            Request::ScreenSizes { .. } => f.write_str("ScreenSizes"),
            Request::Invite => f.write_str("Invite"),
            Request::InviteWait { .. } => f.write_str("InviteWait"),
            Request::InviteAnswer { .. } => f.write_str("InviteAnswer"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    /// The video follows.
    Screen {
        info: crate::screen::ScreenInfo,
    },
    NoScreen {
        why: crate::screen::ScreenNo,
    },
    /// The phone is the controller now.
    Pad,
    NoPad {
        why: PadNo,
    },
    Info {
        info: PcInfo,
    },
    State {
        state: State,
    },
    Refused {
        why: Refusal,
    },
    Sync {
        body: serde_json::Value,
    },
    Input {
        blocked: Option<Blocked>,
    },
    Stats {
        stats: Stats,
    },
    Wait {
        ring: Option<u64>,
        /// In answer to a `Wait` with `paused`: how it is now (`None`: no phone
        /// audio is set up).
        #[serde(default)]
        paused: Option<bool>,
        /// In answer to a `Wait` with `downloads`; `None` while they are switched off.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        downloads: Option<DownloadsDone>,
        /// In answer to a `Wait` with `camera`, when that is not the call it knew.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        camera: Option<CameraCall>,
    },
    /// The video may come.
    Camera {
        info: CameraInfo,
    },
    NoCamera {
        why: NoCamera,
    },
    /// In answer to [`Request::CameraNo`].
    Noted,
    /// The files may come, or be asked for.
    Files,
    Media {
        actions: Vec<MediaAction>,
    },
    Mixer {
        mixer: Option<Mixer>,
    },
    Song {
        /// `None`: still what the phone has.
        now: Option<SongNow>,
    },
    SongPicture {
        /// `None`: the PC has no such picture any more.
        part: Option<PicturePart>,
    },
    DownloadsNow {
        /// `None`: nothing has changed.
        now: Option<DownloadsNow>,
    },
    DownloadsCard {
        now: Option<DownloadsCard>,
    },
    Downloads {
        answer: DownloadsAnswer,
    },
    Apps {
        /// `None`: still the list the phone has.
        list: Option<AppList>,
    },
    AppIcons {
        /// In the order asked, as many as fit: ask again for the rest.
        icons: Vec<AppIcon>,
    },
    ScreenSizes {
        list: crate::screen::ScreenSizes,
    },
    /// The text of the QR code, which holds a secret, and how long it works.
    Invite {
        code: String,
        secs: u64,
    },
    NoInvite {
        why: InviteNo,
    },
    InviteNow {
        now: InviteNow,
    },
}

/// Never print what is being synced.
impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Response::Screen { .. } => f.write_str("Screen"),
            Response::NoScreen { why } => write!(f, "NoScreen {why:?}"),
            Response::Pad => f.write_str("Pad"),
            Response::NoPad { why } => write!(f, "NoPad {why:?}"),
            Response::Info { info } => write!(f, "Info {info:?}"),
            Response::State { state } => write!(f, "State {state:?}"),
            Response::Refused { why } => write!(f, "Refused {why:?}"),
            Response::Sync { .. } => f.write_str("Sync"),
            Response::Input { blocked } => write!(f, "Input {blocked:?}"),
            Response::Stats { .. } => f.write_str("Stats"),
            Response::Wait { ring, .. } => write!(f, "Wait {ring:?}"),
            Response::Camera { .. } => f.write_str("Camera"),
            Response::NoCamera { why } => write!(f, "NoCamera {why:?}"),
            Response::Noted => f.write_str("Noted"),
            Response::Files => f.write_str("Files"),
            Response::Media { actions } => write!(f, "Media {actions:?}"),
            Response::Mixer { .. } => f.write_str("Mixer"),
            Response::Song { .. } => f.write_str("Song"),
            Response::SongPicture { .. } => f.write_str("SongPicture"),
            Response::DownloadsNow { now } => write!(f, "DownloadsNow {now:?}"),
            Response::DownloadsCard { .. } => f.write_str("DownloadsCard"),
            Response::Downloads { answer } => write!(f, "Downloads {answer:?}"),
            Response::Apps { .. } => f.write_str("Apps"),
            Response::AppIcons { .. } => f.write_str("AppIcons"),
            Response::ScreenSizes { .. } => f.write_str("ScreenSizes"),
            Response::Invite { .. } => f.write_str("Invite"),
            Response::NoInvite { why } => write!(f, "NoInvite {why:?}"),
            Response::InviteNow { now } => write!(f, "InviteNow {now:?}"),
        }
    }
}

/// Every request carries a number that must go up on each connection.
#[derive(Serialize, Deserialize, Debug)]
pub struct Envelope<T> {
    pub seq: u64,
    pub body: T,
}
