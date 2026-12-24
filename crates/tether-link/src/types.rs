//! Messages. Everything the phone can ask for is in [`Request`] and [`Command`];
//! there is no message that carries text to be run.

use serde::{Deserialize, Serialize};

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
    SetTvMode {
        on: bool,
    },
    /// The PC stops (or resumes) playing the phone's Bluetooth sound.
    SetPhoneAudioPaused {
        paused: bool,
    },
}

/// Longest timer, one day.
pub const MAX_TIMER_MINUTES: u32 = 24 * 60;

impl Command {
    /// Bounds that hold for every PC. The PC checks more (such as known outputs).
    pub fn is_valid(&self) -> bool {
        match self {
            Command::StartTimer { minutes, .. } => (1..=MAX_TIMER_MINUTES).contains(minutes),
            Command::SetVolume { percent } => *percent <= 100,
            Command::SetOutput { id } => !id.is_empty() && id.len() <= 512,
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub current: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerState {
    pub then: TimerAction,
    pub total_secs: u32,
    pub remaining_secs: u32,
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
}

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
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Info { info: PcInfo },
    State { state: State },
    Refused { why: Refusal },
    Sync { body: serde_json::Value },
}

/// Never print what is being synced.
impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Response::Info { info } => write!(f, "Info {info:?}"),
            Response::State { state } => write!(f, "State {state:?}"),
            Response::Refused { why } => write!(f, "Refused {why:?}"),
            Response::Sync { .. } => f.write_str("Sync"),
        }
    }
}

/// Every request carries a number that must go up on each connection.
#[derive(Serialize, Deserialize, Debug)]
pub struct Envelope<T> {
    pub seq: u64,
    pub body: T,
}
