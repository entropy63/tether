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

/// What the phone asks to see.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenAsk {
    /// One of [`ScreenInfo::screens`]; `None` is the main screen.
    #[serde(default)]
    pub screen: Option<u32>,
    pub height: u16,
    pub fps: u8,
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
    Video { key: bool, data: Vec<u8> },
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
            info: ScreenInfo { screens: Vec::new(), screen: 0, width: 0, height: 0, fps: 0 },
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
                return Ok(());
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
    Ok(())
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

    #[test]
    fn a_huge_packet_is_refused_without_allocating() {
        let mut wire = u32::MAX.to_be_bytes().to_vec();
        wire.push(DELTA);
        assert_eq!(Packet::read(&mut wire.as_slice()).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn data_per_hour_stays_within_the_plan() {
        let gb = |height, fps| f64::from(ScreenAsk { screen: None, height, fps }.bitrate()) * 3600.0 / 8e9;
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
            let most = ScreenAsk { screen: None, height, fps }.bitrate() as usize / 8;
            assert!(most < MAX_PACKET / 2, "{height}p at {fps}");
        }
    }

    #[test]
    fn only_listed_choices_are_valid() {
        assert!(ScreenAsk { screen: None, height: 720, fps: 30 }.is_valid());
        assert!(ScreenAsk { screen: None, height: 1440, fps: 60 }.is_valid());
        assert!(!ScreenAsk { screen: None, height: 721, fps: 30 }.is_valid());
        assert!(!ScreenAsk { screen: None, height: 720, fps: 0 }.is_valid());
    }
}
