//! Watching the PC's screen.
//!
//! The phone opens a second connection for it. After [`crate::types::Request::Screen`]
//! is answered with [`crate::types::Response::Screen`], that connection carries only
//! the packets of this module from the PC, and single bytes back from the phone:
//!
//! * PC to phone: 4 bytes of length, 1 byte of kind, the body.
//! * Phone to PC: [`SHOWN`], [`WANT_KEY`] or [`HERE`].
//!
//! The PC sends a picture only when the phone has shown earlier ones, so a slow
//! network means fewer pictures and not a growing delay. Nothing here keeps or
//! logs a picture.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use rustls::{ServerConnection, StreamOwned};
use serde::{Deserialize, Serialize};

use crate::timed::Timed;

/// The phone has shown one picture.
pub const SHOWN: u8 = b'a';
/// The phone needs a picture that stands on its own (its decoder was restarted).
pub const WANT_KEY: u8 = b'k';
/// Nothing to say but "still here".
pub const HERE: u8 = b'p';

/// A picture of this size would be a fault, not a screen.
pub const MAX_PACKET: usize = 4 * 1024 * 1024;
/// The PC sends something at least this often.
pub const BEAT: Duration = Duration::from_secs(2);
/// Nothing from the other side for this long: it is gone.
pub const SILENCE: Duration = Duration::from_secs(12);

pub const HEIGHTS: [u16; 4] = [540, 720, 1080, 1440];
pub const RATES: [u8; 4] = [10, 15, 30, 60];

/// The phone's whole screen, lying down, in pixels: the long side is the width, also when
/// `upright`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneShape {
    pub width: u32,
    pub height: u32,
    /// It stands, and the monitor is to be as narrow as that. Only from a tablet, and only to a
    /// PC whose [`crate::State::match_upright`] is true: an older one does not look at it, and
    /// would give the shape of one that lies.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upright: bool,
}

/// A size of the PC's desktop, in pixels: one of [`ScreenSizes::sizes`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcSize {
    pub width: u32,
    pub height: u32,
}

/// The PC names no more sizes than this for a screen.
pub const MAX_SIZES: usize = 24;

/// One of the sizes Windows lists for a screen.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListedSize {
    pub width: u32,
    pub height: u32,
    /// The highest refresh rate it is listed with, in hertz, but none above the one in use.
    pub rate: u32,
    /// The one saved in Windows.
    #[serde(default)]
    pub saved: bool,
    /// The monitor's own.
    #[serde(default)]
    pub own: bool,
}

/// The sizes a screen can be given for as long as a phone watches it, the biggest first.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenSizes {
    pub sizes: Vec<ListedSize>,
    /// Why there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<ShapeNow>,
}

/// What became of [`ScreenAsk::shape`] or of [`ScreenAsk::size`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShapeNow {
    /// The monitor has the phone's shape, or the size that was asked for.
    Matched,
    /// The same, for the first time: it goes back by itself unless
    /// [`crate::Command::KeepShape`] follows.
    Trial,
    /// Something is in full screen on the PC, such as a game: nothing was changed. To an ask
    /// with [`ScreenAsk::over`] only a program that fills the screen and does not own it.
    Busy,
    /// A game owns the screen, and nothing changes that. Only to an ask with
    /// [`ScreenAsk::over`]: an older phone does not know the word.
    Owned,
    /// Another program has changed the PC's screens for a while: they stay so.
    Borrowed,
    Failed,
    /// Only for a size: two screens show the same, or the screen is turned.
    Duplicated,
    Turned,
    /// Only for a size: the screens are not back from the last time yet.
    Waiting,
    /// Only for a size: another phone has chosen one just now, and that one counts.
    Overtaken,
}

/// What the phone asks to see.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenAsk {
    /// One of [`ScreenInfo::screens`]; `None` is the main screen.
    #[serde(default)]
    pub screen: Option<u32>,
    pub height: u16,
    pub fps: u8,
    /// Have the monitor take this shape for as long as the phone watches it. Only to a
    /// PC whose [`crate::State::match_shape`] is true; an older one does not look at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<PhoneShape>,
    /// Have the monitor take this size for as long as the phone watches it, at any quality of
    /// the video. Not looked at beside a `shape`. Only to a PC whose [`crate::State::pc_size`]
    /// is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<PcSize>,
    /// Whether the shape may also come under a program that fills the screen and does not own
    /// it. `None`, as from an older phone: no, and [`ShapeNow::Busy`] stands for a game as well.
    /// `Some(false)`: no, and the two are told apart. `Some(true)`: a person has said so. Only
    /// looked at beside a `shape`; an older PC does not look at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<bool>,
}

impl ScreenAsk {
    pub fn is_valid(&self) -> bool {
        HEIGHTS.contains(&self.height) && RATES.contains(&self.fps)
    }

    /// The most the video may use, in bits a second. A still screen uses far less.
    pub fn bitrate(&self) -> u32 {
        let at_30 = match self.height {
            540 => 1_200_000,
            720 => 2_500_000,
            1080 => 5_000_000,
            _ => 8_500_000,
        };
        let percent = match self.fps {
            10 => 45,
            15 => 60,
            30 => 100,
            _ => 160,
        };
        at_30 / 100 * percent
    }

    /// Pictures that may be on the way at once: about 0.4 s of them.
    pub fn window(&self) -> u32 {
        (u32::from(self.fps) * 2 / 5).max(4)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
    /// Its corner on the desktop, in pixels: where a touch on it goes.
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScreenInfo {
    pub screens: Vec<Screen>,
    /// The one being sent.
    pub screen: u32,
    /// The size of the pictures, which keep the screen's shape.
    pub width: u32,
    pub height: u32,
    pub fps: u8,
    /// `None`: the monitor has its own shape, also when the phone's was put back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<ShapeNow>,
    /// The seconds left of a trial, by the PC's clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial_left: Option<u8>,
}

/// Why the PC will not show its screen.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScreenNo {
    /// The switch on the PC is off.
    Off,
    /// This PC cannot.
    Unavailable,
    /// It tried and Windows said no.
    Failed,
}

/// Something about the screen that the phone says in words.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    /// The lock screen or an administrator question: Windows shows it to nobody.
    Hidden,
    /// Pictures follow again.
    Visible,
    /// Only between Tether and its own screen process: the first way of looking at
    /// the screen showed nothing and another one is in use.
    Fallback,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// "Stop" at the PC, or the switch turned off.
    Stopped,
    Failed,
    /// There was nothing to see by any way of looking: the screen is off, or a
    /// laptop's lid is closed.
    Blind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packet {
    /// One H.264 picture (Annex B). A `key` one carries what a decoder needs to start.
    Video {
        key: bool,
        data: Vec<u8>,
    },
    Notice(Notice),
    /// Where the mouse pointer is, in 65535ths of the screen; `None` when it is not
    /// on this screen. Apart from the video, so that moving it costs next to nothing.
    Pointer(Option<(u16, u16)>),
    Beat,
    End(End),
    /// The pictures changed size (the screen did). Also the first packet between
    /// Tether and its own screen process.
    Info(ScreenInfo),
    /// Only between Tether and its own screen process: it cannot start.
    No(ScreenNo),
}

const DELTA: u8 = 1;
const KEY: u8 = 2;
const NOTICE: u8 = 3;
const BEAT_KIND: u8 = 4;
const END: u8 = 5;
const INFO: u8 = 6;
const NO: u8 = 7;
const POINTER: u8 = 8;

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "unreadable screen packet")
}

impl Packet {
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        let json;
        let at;
        let (kind, body): (u8, &[u8]) = match self {
            Packet::Video { key, data } => (if *key { KEY } else { DELTA }, data),
            Packet::Notice(n) => {
                json = serde_json::to_vec(n)?;
                (NOTICE, &json)
            }
            Packet::Beat => (BEAT_KIND, &[]),
            Packet::Pointer(None) => (POINTER, &[]),
            Packet::Pointer(Some((x, y))) => {
                let (x, y) = (x.to_be_bytes(), y.to_be_bytes());
                at = [x[0], x[1], y[0], y[1]];
                (POINTER, &at)
            }
            Packet::End(e) => {
                json = serde_json::to_vec(e)?;
                (END, &json)
            }
            Packet::Info(i) => {
                json = serde_json::to_vec(i)?;
                (INFO, &json)
            }
            Packet::No(n) => {
                json = serde_json::to_vec(n)?;
                (NO, &json)
            }
        };
        if body.len() > MAX_PACKET {
            return Err(bad());
        }
        let mut head = [0; 5];
        head[..4].copy_from_slice(&(body.len() as u32).to_be_bytes());
        head[4] = kind;
        w.write_all(&head)?;
        w.write_all(body)?;
        w.flush()
    }

    pub fn read(r: &mut impl Read) -> io::Result<Packet> {
        let mut head = [0; 5];
        r.read_exact(&mut head)?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if len > MAX_PACKET {
            return Err(bad());
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body)?;
        Ok(match head[4] {
            DELTA => Packet::Video { key: false, data: body },
            KEY => Packet::Video { key: true, data: body },
            NOTICE => Packet::Notice(serde_json::from_slice(&body).map_err(|_| bad())?),
            BEAT_KIND => Packet::Beat,
            END => Packet::End(serde_json::from_slice(&body).map_err(|_| bad())?),
            INFO => Packet::Info(serde_json::from_slice(&body).map_err(|_| bad())?),
            NO => Packet::No(serde_json::from_slice(&body).map_err(|_| bad())?),
            POINTER => Packet::Pointer(match body[..] {
                [] => None,
                [a, b, c, d] => Some((u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]))),
                _ => return Err(bad()),
            }),
            _ => return Err(bad()),
        })
    }
}

/// What the PC part gives the link to send. Dropping it ends the capture.
pub trait ScreenSource: Send {
    fn info(&self) -> ScreenInfo;
    /// The next packet, waiting at most `wait`.
    fn next(&mut self, wait: Duration) -> Option<Packet>;
    /// [`SHOWN`] or [`WANT_KEY`] from the phone.
    fn told(&mut self, byte: u8);
    /// The connection is over, and not by an [`End`] of this source. Nothing is asked of it after that.
    fn over(&mut self, _how: Over) {}
}

/// How a viewing ended that the source did not end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// The device closed it.
    Closed,
    /// Nothing came from the device any more, or nothing got there.
    Lost,
    /// The link is closing.
    Quit,
}

/// The screen as a second process sends it: packets on its output, the phone's
/// bytes to its input. Dropping this ends the process.
pub struct ChildSource {
    child: std::process::Child,
    told: Option<std::process::ChildStdin>,
    packets: Receiver<Packet>,
    info: ScreenInfo,
}

/// Longer than this to say what it can show: it hangs.
const START: Duration = Duration::from_secs(8);

impl ChildSource {
    pub fn start(mut command: Command) -> Result<Self, ScreenNo> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().map_err(|_| ScreenNo::Failed)?;
        let (told, out) = (child.stdin.take(), child.stdout.take());
        let Some(mut out) = out else {
            let _ = child.kill();
            return Err(ScreenNo::Failed);
        };
        // Small: a phone that is slow to take packets slows the process down.
        let (sender, packets) = sync_channel(4);
        std::thread::spawn(move || {
            while let Ok(packet) = Packet::read(&mut out) {
                if sender.send(packet).is_err() {
                    break;
                }
            }
        });
        let mut source = Self {
            child,
            told,
            packets,
            info: ScreenInfo {
                screens: Vec::new(),
                screen: 0,
                width: 0,
                height: 0,
                fps: 0,
                shape: None,
                trial_left: None,
            },
        };
        match source.packets.recv_timeout(START) {
            Ok(Packet::Info(info)) => source.info = info,
            Ok(Packet::No(why)) => return Err(why),
            _ => return Err(ScreenNo::Failed),
        }
        Ok(source)
    }
}

impl ScreenSource for ChildSource {
    fn info(&self) -> ScreenInfo {
        self.info.clone()
    }

    fn next(&mut self, wait: Duration) -> Option<Packet> {
        match self.packets.recv_timeout(wait) {
            Ok(packet) => Some(packet),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Packet::End(End::Failed)),
        }
    }

    fn told(&mut self, byte: u8) {
        if let Some(told) = &mut self.told {
            if told.write_all(&[byte]).and_then(|()| told.flush()).is_err() {
                self.told = None;
            }
        }
    }
}

impl Drop for ChildSource {
    fn drop(&mut self) {
        self.told = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The bytes the phone has sent, without waiting for any.
fn heard(tls: &mut StreamOwned<ServerConnection, Timed>, out: &mut Vec<u8>) -> io::Result<()> {
    tls.sock.sock.set_nonblocking(true)?;
    let got = loop {
        match tls.conn.read_tls(&mut tls.sock.sock) {
            Ok(0) => break Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => {
                if let Err(e) = tls.conn.process_new_packets() {
                    break Err(io::Error::other(e));
                }
                // Take the text out, or rustls stops reading when it is full.
                let mut buf = [0; 256];
                while let Ok(n @ 1..) = tls.conn.reader().read(&mut buf) {
                    out.extend_from_slice(&buf[..n]);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    tls.sock.sock.set_nonblocking(false)?;
    got
}

/// Send the screen until either side ends it. `stop`: the link is closing.
pub(crate) fn serve(
    tls: &mut StreamOwned<ServerConnection, Timed>,
    source: &mut dyn ScreenSource,
    stop: &dyn Fn() -> bool,
) -> io::Result<()> {
    let ended = send(tls, source, stop);
    match &ended {
        Ok(true) => {}
        Ok(false) => source.over(Over::Quit),
        Err(e) => source.over(over(e.kind())),
    }
    ended.map(|_| ())
}

fn over(error: io::ErrorKind) -> Over {
    use io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    match error {
        // The device has answered that nobody is there: a picture was on its way when it closed.
        UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe => Over::Closed,
        _ => Over::Lost,
    }
}

/// True: the source ended it.
fn send(
    tls: &mut StreamOwned<ServerConnection, Timed>,
    source: &mut dyn ScreenSource,
    stop: &dyn Fn() -> bool,
) -> io::Result<bool> {
    tls.sock.relax(SILENCE)?;
    let socket: TcpStream = tls.sock.sock.try_clone()?;
    socket.set_write_timeout(Some(SILENCE))?;
    let (mut sent, mut last_heard) = (Instant::now(), Instant::now());
    let mut bytes = Vec::new();
    while !stop() {
        // Short, so that the phone's answers are taken in while pictures wait.
        let packet = source.next(Duration::from_millis(8));
        let packet = match packet {
            Some(Packet::Beat | Packet::No(_)) | None => (sent.elapsed() >= BEAT).then_some(Packet::Beat),
            Some(p) => Some(p),
        };
        if let Some(packet) = packet {
            packet.write(tls)?;
            sent = Instant::now();
            if matches!(packet, Packet::End(_)) {
                tls.conn.send_close_notify();
                let _ = tls.conn.complete_io(&mut tls.sock);
                return Ok(true);
            }
        }
        bytes.clear();
        heard(tls, &mut bytes)?;
        if !bytes.is_empty() {
            last_heard = Instant::now();
        } else if last_heard.elapsed() >= SILENCE {
            return Err(io::ErrorKind::TimedOut.into());
        }
        for &byte in &bytes {
            if byte == SHOWN || byte == WANT_KEY {
                source.told(byte);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_come_back_as_sent() {
        let all = [
            Packet::Video { key: true, data: vec![0, 0, 0, 1, 9] },
            Packet::Video { key: false, data: vec![7; 100_000] },
            Packet::Notice(Notice::Hidden),
            Packet::Beat,
            Packet::Pointer(None),
            Packet::Pointer(Some((1, 65535))),
            Packet::End(End::Stopped),
            Packet::No(ScreenNo::Off),
        ];
        let mut wire = Vec::new();
        for p in &all {
            p.write(&mut wire).unwrap();
        }
        let mut r = wire.as_slice();
        for p in &all {
            assert_eq!(&Packet::read(&mut r).unwrap(), p);
        }
    }

    /// Each side with the messages of the version before the monitor could change.
    #[test]
    fn older_versions_and_this_one_understand_each_other() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct OldAsk {
            #[serde(default)]
            screen: Option<u32>,
            height: u16,
            fps: u8,
        }
        #[derive(Serialize, Deserialize)]
        struct OldInfo {
            screens: Vec<Screen>,
            screen: u32,
            width: u32,
            height: u32,
            fps: u8,
        }
        let ask = ScreenAsk { screen: Some(1), height: 720, fps: 30, shape: None, size: None, over: None };
        assert_eq!(serde_json::to_string(&ask).unwrap(), r#"{"screen":1,"height":720,"fps":30}"#);
        assert_eq!(serde_json::from_str::<ScreenAsk>(r#"{"screen":1,"height":720,"fps":30}"#).unwrap(), ask);
        let shaped = ScreenAsk { shape: Some(PhoneShape { width: 3088, height: 1440, upright: false }), ..ask };
        let json = serde_json::to_string(&shaped).unwrap();
        assert_eq!(json, r#"{"screen":1,"height":720,"fps":30,"shape":{"width":3088,"height":1440}}"#);
        assert_eq!(serde_json::from_str::<ScreenAsk>(&json).unwrap(), shaped);
        let old: OldAsk = serde_json::from_str(&json).unwrap();
        assert_eq!(old, OldAsk { screen: Some(1), height: 720, fps: 30 });

        let sized = ScreenAsk { size: Some(PcSize { width: 1920, height: 1080 }), ..ask };
        let json = serde_json::to_string(&sized).unwrap();
        assert_eq!(json, r#"{"screen":1,"height":720,"fps":30,"size":{"width":1920,"height":1080}}"#);
        assert_eq!(serde_json::from_str::<ScreenAsk>(&json).unwrap(), sized);
        let old: OldAsk = serde_json::from_str(&json).unwrap();
        assert_eq!(old, OldAsk { screen: Some(1), height: 720, fps: 30 });

        // A tablet that stands. An older PC takes it for one that lies.
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct OldShape {
            width: u32,
            height: u32,
        }
        let stands = PhoneShape { width: 2800, height: 1752, upright: true };
        let json = serde_json::to_string(&stands).unwrap();
        assert_eq!(json, r#"{"width":2800,"height":1752,"upright":true}"#);
        assert_eq!(serde_json::from_str::<PhoneShape>(&json).unwrap(), stands);
        assert_eq!(serde_json::from_str::<OldShape>(&json).unwrap(), OldShape { width: 2800, height: 1752 });

        // From the gamepad.
        for (over, says) in [(false, "false"), (true, "true")] {
            let of_pad = ScreenAsk { over: Some(over), ..shaped };
            let json = serde_json::to_string(&of_pad).unwrap();
            let asks = r#"{"screen":1,"height":720,"fps":30,"shape":{"width":3088,"height":1440},"over":"#;
            assert_eq!(json, format!("{asks}{says}}}"));
            assert_eq!(serde_json::from_str::<ScreenAsk>(&json).unwrap(), of_pad);
            let old: OldAsk = serde_json::from_str(&json).unwrap();
            assert_eq!(old, OldAsk { screen: Some(1), height: 720, fps: 30 });
        }
        assert_eq!(serde_json::to_string(&ShapeNow::Owned).unwrap(), r#""owned""#);

        let info = ScreenInfo {
            screens: vec![],
            screen: 0,
            width: 1544,
            height: 720,
            fps: 30,
            shape: Some(ShapeNow::Trial),
            trial_left: Some(14),
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.ends_with(r#""shape":"trial","trial_left":14}"#), "{json}");
        let old: OldInfo = serde_json::from_str(&json).unwrap();
        let back: ScreenInfo = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        assert_eq!(back, ScreenInfo { shape: None, trial_left: None, ..info });
    }

    #[test]
    fn a_huge_packet_is_refused_without_allocating() {
        let mut wire = u32::MAX.to_be_bytes().to_vec();
        wire.push(DELTA);
        assert_eq!(Packet::read(&mut wire.as_slice()).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn data_per_hour_stays_within_the_plan() {
        let gb = |height, fps| {
            f64::from(ScreenAsk { screen: None, height, fps, shape: None, size: None, over: None }.bitrate()) * 3600.0
                / 8e9
        };
        assert!(gb(540, 10) < 0.25);
        assert!(gb(720, 15) < 0.7);
        assert!(gb(720, 30) < 1.2);
        assert!(gb(1080, 30) < 2.3);
        assert!(gb(1080, 60) <= 3.6);
        assert!((3.8..3.9).contains(&gb(1440, 30)));
        assert!((6.1..6.2).contains(&gb(1440, 60)));
    }

    /// Also when a second of video comes as one picture.
    #[test]
    fn every_choice_fits_its_packets() {
        for (height, fps) in HEIGHTS.into_iter().flat_map(|h| RATES.map(|f| (h, f))) {
            let most =
                ScreenAsk { screen: None, height, fps, shape: None, size: None, over: None }.bitrate() as usize / 8;
            assert!(most < MAX_PACKET / 2, "{height}p at {fps}");
        }
    }

    #[test]
    fn only_listed_choices_are_valid() {
        assert!(ScreenAsk { screen: None, height: 720, fps: 30, shape: None, size: None, over: None }.is_valid());
        assert!(ScreenAsk { screen: None, height: 1440, fps: 60, shape: None, size: None, over: None }.is_valid());
        assert!(!ScreenAsk { screen: None, height: 721, fps: 30, shape: None, size: None, over: None }.is_valid());
        assert!(!ScreenAsk { screen: None, height: 720, fps: 0, shape: None, size: None, over: None }.is_valid());
    }
}
