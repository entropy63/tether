//! The phone side of the link.

use crate::camera::{CameraNo, CameraReady, CameraStream, NoCamera, PhotoAsk};
use crate::screen::{self, Packet, ScreenAsk, ScreenInfo, ScreenNo, ScreenSizes, MAX_SIZES};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::downloads::{
    torrent_part, DownloadsAnswer, DownloadsAsk, DownloadsCard, DownloadsNow, Why, MAX_DOWNLOADS_WAIT_SECS, MAX_TORRENT,
};
use crate::files::{self, Felt, FileLine};
use crate::identity::{Fingerprint, Identity};
use crate::pad::{PadFrame, PadReply, PadState, Parts, LEAVE, MOST_UNANSWERED, SILENCE};
use crate::pairing::PairCode;
use crate::photo::{self, PhotoRefused};
use crate::server::Woken;
use crate::song::{self, Picture, Pieces, Song, SongNow, PICTURE_PART};
use crate::store::{clean_name, clean_text};
use crate::timed::Timed;
use crate::types::{
    is_app_id, AppIcon, AppList, Battery, Blocked, Envelope, InputEvent, InviteNo, InviteNow, MediaAction, Mixer,
    PadAsk, PadNo, PcInfo, PhoneMedia, Refusal, Request, Response, State, Stats, WakeTarget, MAX_APP_ID, MAX_AWAY,
    MAX_INVITE_WAIT_SECS, MAX_MIXER_APPS,
};
use crate::{discovery, frame, tls, Command, DISCOVERY_PORT, PROTOCOL};

/// Closes a [`Session`] from outside: its pending request fails.
pub struct Closer(TcpStream);

impl Closer {
    pub(crate) fn new(sock: TcpStream) -> Self {
        Self(sock)
    }

    pub fn close(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// How long one address gets before the next is tried.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(1500);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const REPLY_TIMEOUT: Duration = Duration::from_secs(8);
/// Longer for a monitor that takes the phone's shape or another size first: the graphics
/// card's driver is slow to learn a new one.
const SHAPE_TIMEOUT: Duration = Duration::from_secs(25);
/// Pairing waits for a person at the PC, who has a minute.
const PAIR_TIMEOUT: Duration = Duration::from_secs(75);
/// Downloads: what the download manager does at once, and what it may take a minute for. Longer than
/// the PC needs at most (22 and 62 seconds, and up to 13 for its turn and a look at the list before), so
/// that a phone is not told "not reachable" of something that is being done.
const DOWNLOADS_TIMEOUT: Duration = Duration::from_secs(40);
const DOWNLOADS_SLOW: Duration = Duration::from_secs(80);
const DISCOVERY_WAIT: Duration = Duration::from_millis(1500);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum LinkError {
    /// Not on this network, off or asleep.
    Unreachable,
    /// The PC no longer knows this phone.
    NotPaired,
    BadCode,
    CodeExpired,
    /// The person at the PC did not allow this phone.
    Declined,
    /// Something answered that is not the paired PC.
    WrongPc,
    /// The two apps are too different.
    Protocol,
    Command(crate::CommandError),
}

impl LinkError {
    /// Stable name used across the Android boundary.
    pub fn code(self) -> &'static str {
        match self {
            LinkError::Unreachable => "unreachable",
            LinkError::NotPaired => "not_paired",
            LinkError::BadCode => "bad_code",
            LinkError::CodeExpired => "code_expired",
            LinkError::Declined => "declined",
            LinkError::WrongPc => "wrong_pc",
            LinkError::Protocol => "protocol",
            LinkError::Command(crate::CommandError::Invalid) => "invalid",
            LinkError::Command(crate::CommandError::Unavailable) => "unavailable",
            LinkError::Command(crate::CommandError::Failed) => "failed",
        }
    }
}

/// What the phone remembers about its PC. Nothing in it is secret.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PcRecord {
    pub pc: Fingerprint,
    pub name: String,
    pub port: u16,
    pub addresses: Vec<Ipv4Addr>,
    pub wake: Vec<WakeTarget>,
    /// Where it can be reached away from home, as the PC last said ([`PcInfo::away`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub away: Vec<String>,
    /// Where it was reached last, tried first.
    #[serde(default)]
    pub last: Option<SocketAddr>,
}

/// Which of the PC's addresses a connection may try. The caller knows the phone's
/// networks: home addresses only make sense on a Wi-Fi.
#[derive(Clone, Copy, Debug)]
pub struct Ways<'a> {
    /// The home network: last address, known ones, then asking around.
    pub home: bool,
    /// Through Tailscale: what the PC said, and `typed`.
    pub away: bool,
    /// An address the person entered: a Tailscale IPv4 or MagicDNS name.
    pub typed: &'a str,
}

impl Ways<'_> {
    pub const HOME: Ways<'static> = Ways { home: true, away: false, typed: "" };
}

/// An address the person may enter, or the PC may name: an IPv4 in Tailscale's
/// range, or a host name. A name is only used if it resolves into that range.
pub fn is_away_address(text: &str) -> bool {
    if let Ok(ip) = text.parse::<Ipv4Addr>() {
        return discovery::is_tailscale(ip) || ip.is_loopback();
    }
    let labels = text.strip_suffix('.').unwrap_or(text);
    text.len() <= 253
        && labels.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
        // All digits and dots is a mistyped number, not a name.
        && text.bytes().any(|b| b.is_ascii_alphabetic())
}

/// The addresses one entry stands for. Never outside Tailscale's range (or this
/// machine), whatever a name resolves to.
fn away_targets(text: &str, port: u16) -> Vec<SocketAddr> {
    if !is_away_address(text) {
        return Vec::new();
    }
    let resolved: Vec<SocketAddr> = match text.parse::<Ipv4Addr>() {
        Ok(ip) => vec![SocketAddr::V4(SocketAddrV4::new(ip, port))],
        Err(_) => (text, port).to_socket_addrs().map(Iterator::collect).unwrap_or_default(),
    };
    resolved.into_iter().filter(|a| is_away_ip(a.ip())).take(2).collect()
}

fn is_away_ip(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if discovery::is_tailscale(v4) || v4.is_loopback())
}

pub struct Session {
    tls: StreamOwned<ClientConnection, Timed>,
    seq: u64,
    pub address: SocketAddr,
}

/// The video from the PC, once [`Session::watch`] has started it.
pub struct ScreenStream {
    tls: StreamOwned<ClientConnection, Timed>,
    pub info: ScreenInfo,
    _live: Felt,
}

impl ScreenStream {
    /// The next packet. The PC sends one at least every [`screen::BEAT`].
    pub fn next_packet(&mut self) -> Result<Packet, LinkError> {
        self.tls.sock.within(screen::SILENCE);
        Packet::read(&mut self.tls).map_err(|e| {
            if e.kind() == io::ErrorKind::InvalidData {
                LinkError::Protocol
            } else {
                LinkError::Unreachable
            }
        })
    }

    /// [`screen::SHOWN`], [`screen::WANT_KEY`] or [`screen::HERE`].
    pub fn tell(&mut self, byte: u8) -> Result<(), LinkError> {
        self.tls.sock.within(screen::SILENCE);
        self.tls.write_all(&[byte]).and_then(|()| self.tls.flush()).map_err(|_| LinkError::Unreachable)
    }

    /// Ends the stream from another thread.
    pub fn closer(&self) -> Option<Closer> {
        self.tls.sock.sock.try_clone().ok().map(Closer)
    }
}

/// This phone as the PC's controller, once [`Session::pad`] has started it. Nothing here
/// waits for the PC.
pub struct PadStream {
    tls: StreamOwned<ClientConnection, Timed>,
    /// Of the last frame sent.
    count: u32,
    unanswered: u8,
    /// When each of the unanswered frames went, by its count.
    sent_at: [Instant; MOST_UNANSWERED as usize],
    parts: Parts<{ PadReply::SIZE }>,
    /// The newest answer.
    last: PadReply,
    delay: Duration,
    left: bool,
    _live: Felt,
}

/// What [`PadStream::send`] did, with the newest answer there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadSent {
    /// `false`: too many are unanswered, so this one was not sent.
    pub sent: bool,
    pub large: u8,
    pub small: u8,
    /// As in [`PadReply`].
    pub flags: u8,
    pub unanswered: u8,
    /// From sending the frame that was answered last to reading its answer, which happens
    /// only when the next one is sent.
    pub delay_us: u32,
}

impl PadStream {
    fn new(tls: StreamOwned<ClientConnection, Timed>) -> io::Result<Self> {
        tls.sock.sock.set_nodelay(true)?;
        tls.sock.sock.set_nonblocking(true)?;
        Ok(Self {
            tls,
            count: 0,
            unanswered: 0,
            sent_at: [Instant::now(); MOST_UNANSWERED as usize],
            parts: Parts::new(),
            last: PadReply::default(),
            delay: Duration::ZERO,
            left: false,
            _live: Felt::new(),
        })
    }

    /// Send the whole controller. With [`MOST_UNANSWERED`] messages unanswered it sends
    /// nothing and says so.
    pub fn send(&mut self, state: &PadState) -> Result<PadSent, LinkError> {
        self.answers()?;
        let sent = self.unanswered < MOST_UNANSWERED;
        if sent {
            let count = self.count.wrapping_add(1);
            self.write(&PadFrame { count, state: *state }.to_bytes())?;
            self.count = count;
            self.sent_at[count as usize % self.sent_at.len()] = Instant::now();
            self.unanswered += 1;
            self.left |= state.buttons & LEAVE != 0;
        } else {
            self.flush()?;
        }
        Ok(PadSent {
            sent,
            large: self.last.large,
            small: self.last.small,
            flags: self.last.flags,
            unanswered: self.unanswered,
            delay_us: self.delay.as_micros().try_into().unwrap_or(u32::MAX),
        })
    }

    /// Take in the answers that have arrived; how many are still to come.
    pub fn answers(&mut self) -> Result<u8, LinkError> {
        let now = Instant::now();
        loop {
            // Also what came together with the answer to the request.
            while let Some(bytes) = self.parts.next(&mut self.tls.conn.reader()).map_err(|_| LinkError::Unreachable)? {
                let reply = PadReply::from_bytes(&bytes);
                if self.unanswered == 0 || reply.count != self.oldest() {
                    return Err(LinkError::Protocol);
                }
                self.delay = now.saturating_duration_since(self.sent_at[reply.count as usize % self.sent_at.len()]);
                self.unanswered -= 1;
                self.last = reply;
            }
            match self.tls.conn.read_tls(&mut self.tls.sock.sock) {
                Ok(0) => return Err(LinkError::Unreachable),
                Ok(_) => {
                    self.tls.conn.process_new_packets().map_err(|_| LinkError::Protocol)?;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => return Err(LinkError::Unreachable),
            }
        }
        // The network may be gone without a word.
        let waiting = self.sent_at[self.oldest() as usize % self.sent_at.len()];
        if self.unanswered > 0 && now.saturating_duration_since(waiting) >= SILENCE {
            return Err(LinkError::Unreachable);
        }
        Ok(self.unanswered)
    }

    /// The count of the frame whose answer comes next.
    fn oldest(&self) -> u32 {
        self.count.wrapping_sub(u32::from(self.unanswered)).wrapping_add(1)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), LinkError> {
        self.tls.conn.writer().write_all(bytes).map_err(|_| LinkError::Unreachable)?;
        self.flush()
    }

    /// What the socket does not take now goes with the next frame.
    fn flush(&mut self) -> Result<(), LinkError> {
        while self.tls.conn.wants_write() {
            match self.tls.conn.write_tls(&mut self.tls.sock.sock) {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => return Err(LinkError::Unreachable),
            }
        }
        Ok(())
    }

    /// The last word was "the page is closed".
    pub fn left(&self) -> bool {
        self.left
    }

    /// For tests of what the PC takes: any bytes, however they are cut.
    #[doc(hidden)]
    pub fn send_raw(&mut self, bytes: &[u8]) -> Result<(), LinkError> {
        self.write(bytes)
    }
}

/// How long a closed page waits for the PC to have heard so.
const GOODBYE: Duration = Duration::from_millis(300);

impl Drop for PadStream {
    fn drop(&mut self) {
        if !self.left {
            return;
        }
        // Closing a socket with unread answers in it makes the other side forget what it has
        // not read yet, which would be "the page is closed". So the rest is read first.
        let _ = self.flush();
        if self.tls.sock.sock.set_nonblocking(false).is_ok() {
            self.tls.sock.leave(GOODBYE);
        }
    }
}

impl Session {
    pub fn connect(identity: &Identity, pc: Fingerprint, address: SocketAddr) -> Result<Self, LinkError> {
        let stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|_| LinkError::Unreachable)?;
        let _ = stream.set_nodelay(true);
        let config = tls::client_config(identity, pc).map_err(|_| LinkError::Protocol)?;
        let name = ServerName::try_from("tether").map_err(|_| LinkError::Protocol)?;
        let connection = ClientConnection::new(config, name).map_err(|_| LinkError::Protocol)?;
        let mut tls = StreamOwned::new(connection, Timed::new(stream));
        tls.sock.within(HANDSHAKE_TIMEOUT);
        while tls.conn.is_handshaking() {
            tls.conn.complete_io(&mut tls.sock).map_err(|e| {
                // A rejected certificate surfaces as invalid data.
                if e.kind() == io::ErrorKind::InvalidData {
                    LinkError::WrongPc
                } else {
                    LinkError::Unreachable
                }
            })?;
        }
        Ok(Self { tls, seq: 0, address })
    }

    /// Try the last address, then the known ones, then ask the network.
    pub fn open(identity: &Identity, record: &PcRecord) -> Result<Self, LinkError> {
        Self::open_ways(identity, record, Ways::HOME)
    }

    /// As [`Session::open`], over the ways given: home first, then away.
    pub fn open_ways(identity: &Identity, record: &PcRecord, ways: Ways) -> Result<Self, LinkError> {
        Self::open_via(identity, record, ways, &broadcast_targets(record), DISCOVERY_PORT)
    }

    pub fn open_via(
        identity: &Identity,
        record: &PcRecord,
        ways: Ways,
        ask: &[Ipv4Addr],
        discovery_port: u16,
    ) -> Result<Self, LinkError> {
        let mut worst = LinkError::Unreachable;
        let mut tried: Vec<SocketAddr> = Vec::new();
        // `Some`: connected. A failure is kept: another machine may have taken the
        // PC's old address, so the next one is tried.
        let mut attempt = |address: SocketAddr, worst: &mut LinkError| {
            if tried.contains(&address) {
                return None;
            }
            tried.push(address);
            Self::connect(identity, record.pc, address).map_err(|e| *worst = e).ok()
        };
        if ways.home {
            let known = record.addresses.iter().map(|ip| SocketAddr::V4(SocketAddrV4::new(*ip, record.port)));
            for address in record.last.into_iter().chain(known) {
                if discovery::is_local(address.ip()) {
                    if let Some(session) = attempt(address, &mut worst) {
                        return Ok(session);
                    }
                }
            }
            // Try every answer: a false one must not hide the real PC behind it.
            let found = discovery::find(record.pc, ask, discovery_port, DISCOVERY_WAIT, |address| {
                Self::connect(identity, record.pc, address).ok()
            });
            if let Some(session) = found.ok().flatten() {
                return Ok(session);
            }
        }
        if ways.away {
            if let Some(last) = record.last.filter(|a| is_away_ip(a.ip())) {
                if let Some(session) = attempt(last, &mut worst) {
                    return Ok(session);
                }
            }
            // Numbers before names: looking a name up can take a while.
            let mut entries: Vec<&str> = record.away.iter().map(String::as_str).collect();
            entries.push(ways.typed.trim());
            entries.sort_by_key(|e| e.parse::<Ipv4Addr>().is_err());
            for entry in entries {
                for address in away_targets(entry, record.port) {
                    if let Some(session) = attempt(address, &mut worst) {
                        return Ok(session);
                    }
                }
            }
        }
        Err(worst)
    }

    /// A handle that ends this session from another thread, even while it waits
    /// for an answer: the PC then knows at once that nobody is waiting.
    pub fn closer(&self) -> Option<Closer> {
        self.tls.sock.sock.try_clone().ok().map(Closer)
    }

    /// For tests of the PC's replay check: the next request reuses a number.
    #[doc(hidden)]
    pub fn repeat_last_number(&mut self) {
        self.seq = self.seq.saturating_sub(1);
    }

    pub fn request(&mut self, body: Request) -> Result<Response, LinkError> {
        let limit = if matches!(body, Request::Pair { .. }) { PAIR_TIMEOUT } else { REPLY_TIMEOUT };
        self.request_within(body, limit)
    }

    fn request_within(&mut self, body: Request, limit: Duration) -> Result<Response, LinkError> {
        self.tls.sock.within(limit);
        self.seq += 1;
        let envelope = Envelope { seq: self.seq, body };
        frame::write(&mut self.tls, &envelope).map_err(|_| LinkError::Unreachable)?;
        let answer: Envelope<Response> = frame::read(&mut self.tls).map_err(|e| {
            if e.kind() == io::ErrorKind::InvalidData {
                LinkError::Protocol
            } else {
                LinkError::Unreachable
            }
        })?;
        if answer.seq != self.seq {
            return Err(LinkError::Protocol);
        }
        match answer.body {
            Response::Refused { why } => Err(match why {
                Refusal::NotPaired => LinkError::NotPaired,
                Refusal::BadCode => LinkError::BadCode,
                Refusal::CodeExpired => LinkError::CodeExpired,
                Refusal::Declined => LinkError::Declined,
                Refusal::BadMessage => LinkError::Protocol,
                Refusal::Command(c) => LinkError::Command(c),
            }),
            other => Ok(other),
        }
    }

    pub fn info(&mut self) -> Result<PcInfo, LinkError> {
        match self.request(Request::Hello)? {
            Response::Info { mut info } if info.protocol == PROTOCOL => {
                info.away.retain(|a| is_away_address(a));
                info.away.truncate(MAX_AWAY);
                Ok(PcInfo { pc_name: pc_name(&info.pc_name), ..info })
            }
            _ => Err(LinkError::Protocol),
        }
    }

    pub fn state(&mut self) -> Result<State, LinkError> {
        match self.request(Request::GetState)? {
            Response::State { state } => Ok(state),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Send a sync message. `wait` is how long the PC may hold the answer back
    /// (long poll), on top of the usual time for a reply.
    pub fn sync(&mut self, body: Value, wait: Duration) -> Result<Value, LinkError> {
        match self.request_within(Request::Sync { body }, REPLY_TIMEOUT + wait)? {
            Response::Sync { body } => Ok(body),
            _ => Err(LinkError::Protocol),
        }
    }

    /// A code to add another device with, and for how many seconds it works. It ends with
    /// this session. Only to a PC whose [`State::invite`] is `Some(true)`.
    pub fn invite(&mut self) -> Result<Result<(PairCode, u64), InviteNo>, LinkError> {
        match self.request(Request::Invite)? {
            Response::Invite { code, secs } => Ok(Ok((PairCode::parse(&code).ok_or(LinkError::Protocol)?, secs))),
            Response::NoInvite { why } => Ok(Err(why)),
            _ => Err(LinkError::Protocol),
        }
    }

    /// How that code stands, as soon as a device has shown it or it is over, or after `secs`.
    pub fn invite_wait(&mut self, secs: u32) -> Result<InviteNow, LinkError> {
        let secs = secs.min(MAX_INVITE_WAIT_SECS);
        self.invite_now(Request::InviteWait { secs }, Duration::from_secs(u64::from(secs)))
    }

    /// Let the device of question `id` in, or not.
    pub fn invite_answer(&mut self, id: u64, allow: bool) -> Result<InviteNow, LinkError> {
        self.invite_now(Request::InviteAnswer { id, allow }, Duration::ZERO)
    }

    fn invite_now(&mut self, request: Request, wait: Duration) -> Result<InviteNow, LinkError> {
        // What a device calls itself went through the PC, and is made fit to show here too.
        let fit = |now| match now {
            InviteNow::Asks { id, name, becomes, secs } => {
                InviteNow::Asks { id, name: clean_name(&name), becomes: becomes.map(|b| clean_name(&b)), secs }
            }
            InviteNow::Added { name } => InviteNow::Added { name: clean_name(&name) },
            now => now,
        };
        match self.request_within(request, REPLY_TIMEOUT + wait)? {
            Response::InviteNow { now } => Ok(fit(now)),
            _ => Err(LinkError::Protocol),
        }
    }

    pub fn input(&mut self, events: Vec<InputEvent>) -> Result<Option<Blocked>, LinkError> {
        if !events.is_empty() {
            files::touched();
        }
        match self.request(Request::Input { events })? {
            Response::Input { blocked } => Ok(blocked),
            _ => Err(LinkError::Protocol),
        }
    }

    pub fn stats(&mut self) -> Result<Stats, LinkError> {
        match self.request(Request::Stats)? {
            Response::Stats { stats } => Ok(stats),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Wait up to `secs` seconds for the PC to call this phone.
    pub fn wait(&mut self, secs: u32, seen: u64) -> Result<Option<u64>, LinkError> {
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        match self.request_within(Request::Wait { secs, seen, paused: None, downloads: None, camera: None }, limit)? {
            Response::Wait { ring, .. } => Ok(ring),
            _ => Err(LinkError::Protocol),
        }
    }

    /// As [`Session::wait`], answered also when the PC's phone audio pause is not
    /// `paused`. Returns the call and how the pause is now. Only when its state says
    /// `audio_watch`.
    pub fn wait_watching(
        &mut self,
        secs: u32,
        seen: u64,
        paused: bool,
    ) -> Result<(Option<u64>, Option<bool>), LinkError> {
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        let ask = Request::Wait { secs, seen, paused: Some(paused), downloads: None, camera: None };
        match self.request_within(ask, limit)? {
            Response::Wait { ring, paused, .. } => Ok((ring, paused)),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Wait up to `secs` seconds for everything the PC calls a phone for. `paused` as in
    /// [`Session::wait_watching`]. `downloads`, the last mark (0: none), only when the PC's state
    /// has `downloads`: then it is answered also when one has finished since. `camera` only when
    /// the state has a `camera`, and then the answer tells a call other than the one that was
    /// `seen`, or its end.
    pub fn wait_all(
        &mut self,
        secs: u32,
        seen: u64,
        paused: Option<bool>,
        downloads: Option<u64>,
        camera: Option<CameraReady>,
    ) -> Result<Woken, LinkError> {
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        match self.request_within(Request::Wait { secs, seen, paused, downloads, camera }, limit)? {
            Response::Wait { ring, paused, downloads, camera } => {
                Ok(Woken { ring, paused, downloads, camera: camera.map(|c| c.fit()) })
            }
            _ => Err(LinkError::Protocol),
        }
    }

    /// Be the PC's camera for call `call`. This session then carries the video and nothing
    /// else.
    pub fn camera(mut self, call: u64) -> Result<Result<CameraStream, NoCamera>, LinkError> {
        match self.request(Request::Camera { call })? {
            Response::Camera { info } if info.is_valid() => Ok(Ok(CameraStream::new(self.tls, info))),
            Response::NoCamera { why } => Ok(Err(why)),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The person chose the front or the back camera on the phone. How it is then.
    pub fn camera_side(&mut self, front: bool) -> Result<State, LinkError> {
        match self.request(Request::CameraSide { front })? {
            Response::State { state } => Ok(state),
            _ => Err(LinkError::Protocol),
        }
    }

    /// There is no video for call `call`.
    pub fn camera_no(&mut self, call: u64, why: CameraNo) -> Result<(), LinkError> {
        match self.request(Request::CameraNo { call, why })? {
            Response::Noted => Ok(()),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The photo that the PC has asked for ([`crate::camera::CameraStream::photo`]). Returns once the PC has
    /// kept it, or cannot.
    pub fn camera_photo(mut self, ask: PhotoAsk, photo: &[u8]) -> Result<Result<(), PhotoRefused>, LinkError> {
        let PhotoAsk { photo: number, call } = ask;
        match self.request(Request::CameraPhoto { call, photo: number, total: photo.len() as u64 })? {
            Response::Files => {
                let line = FileLine::new(self.tls.conn, self.tls.sock.sock);
                let sent = line.and_then(|mut line| photo::send(&mut line, photo));
                sent.map(|kept| kept.map_err(PhotoRefused::Disk)).map_err(|_| LinkError::Unreachable)
            }
            Response::NoCamera { why } => Ok(Err(PhotoRefused::Camera(why))),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The PC's downloads, once they are not what `seen` stands for (0: now). `None` after
    /// `secs` seconds without a change. Only when its state has `downloads`. Names are made fit
    /// to show.
    pub fn downloads_wait(&mut self, secs: u32, seen: u64) -> Result<Option<DownloadsNow>, LinkError> {
        let secs = secs.min(MAX_DOWNLOADS_WAIT_SECS);
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        match self.request_within(Request::DownloadsWait { secs, seen }, limit)? {
            Response::DownloadsNow { now } => Ok(now.map(DownloadsNow::clean)),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The same in short.
    pub fn downloads_card(&mut self, secs: u32, seen: u64) -> Result<Option<DownloadsCard>, LinkError> {
        let secs = secs.min(MAX_DOWNLOADS_WAIT_SECS);
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        match self.request_within(Request::DownloadsCard { secs, seen }, limit)? {
            Response::DownloadsCard { now } => Ok(now),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Have something done with them. What is looked at is given up when this session ends.
    pub fn downloads(&mut self, ask: DownloadsAsk) -> Result<DownloadsAnswer, LinkError> {
        if let Err(why) = ask.check() {
            return Ok(DownloadsAnswer::No { why });
        }
        let ask = ask.limited();
        let limit = match &ask {
            DownloadsAsk::RemoveFile { .. } | DownloadsAsk::Cancel { .. } => DOWNLOADS_SLOW,
            DownloadsAsk::LookResult { secs, .. } => DOWNLOADS_TIMEOUT + Duration::from_secs(u64::from(*secs)),
            _ => DOWNLOADS_TIMEOUT,
        };
        match self.request_within(Request::Downloads { ask }, limit)? {
            Response::Downloads { answer } => Ok(answer.fit()),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Have the PC look at this torrent file. The answer is as for [`DownloadsAsk::Look`].
    pub fn downloads_torrent(&mut self, torrent: &[u8]) -> Result<DownloadsAnswer, LinkError> {
        if torrent.len() > MAX_TORRENT {
            return Ok(DownloadsAnswer::No { why: Why::TooLarge });
        }
        // As the PC sees it from the first piece: a page of a website, for example.
        if torrent.first() != Some(&b'd') {
            return Ok(DownloadsAnswer::No { why: Why::BadTorrent });
        }
        let mut from = 0;
        loop {
            let Some(part) = torrent_part(torrent, from) else {
                return Ok(DownloadsAnswer::No { why: Why::BadTorrent });
            };
            match self.downloads(part)? {
                // Never back, so that it comes to an end.
                DownloadsAnswer::More { from: next } if next as usize > from => from = next as usize,
                DownloadsAnswer::More { .. } => return Err(LinkError::Protocol),
                answer => return Ok(answer),
            }
        }
    }

    /// Tell the PC what the phone's media sound is doing. Only when its state says
    /// `phone_sound`, and only when something changed.
    pub fn media_report(&mut self, media: PhoneMedia) -> Result<(), LinkError> {
        self.report(media, None)
    }

    /// As [`Self::media_report`], with the battery: also send this when only the
    /// battery changed.
    pub fn report(&mut self, media: PhoneMedia, battery: Option<Battery>) -> Result<(), LinkError> {
        self.report_song(media, battery, None)
    }

    /// As [`Self::report`], with what plays: also send this when only the song changed.
    pub fn report_song(
        &mut self,
        media: PhoneMedia,
        battery: Option<Battery>,
        song: Option<Song>,
    ) -> Result<(), LinkError> {
        match self.request(Request::MediaReport { media, battery, song: song.and_then(Song::clean) })? {
            Response::Media { .. } => Ok(()),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Give the PC the picture of the song it was told. Only when it has asked for it
    /// ([`MediaAction::SongPicture`]).
    pub fn phone_picture(&mut self, picture: &Picture) -> Result<(), LinkError> {
        let mut from = 0;
        while let Some(part) = picture.part(from) {
            from += PICTURE_PART as u32;
            match self.request(Request::PhonePicture { part })? {
                Response::Media { .. } => {}
                _ => return Err(LinkError::Protocol),
            }
        }
        Ok(())
    }

    /// What the PC plays, once that is not what `seen` stands for (0: now). `None` after
    /// `secs` seconds without a change. Only when its state says `song`. The text is made
    /// fit to show.
    pub fn song_wait(&mut self, secs: u32, seen: u64) -> Result<Option<SongNow>, LinkError> {
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        match self.request_within(Request::SongWait { secs, seen }, limit)? {
            Response::Song { now } => Ok(now.map(|now| SongNow { song: now.song.and_then(Song::clean), ..now })),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The picture of that song; `None` when the PC has it no more.
    pub fn song_picture(&mut self, id: &str) -> Result<Option<Picture>, LinkError> {
        let (mut parts, mut from) = (song::Parts::default(), 0);
        loop {
            let part = match self.request(Request::SongPicture { id: id.into(), from })? {
                Response::SongPicture { part } => part,
                _ => return Err(LinkError::Protocol),
            };
            let Some(part) = part.filter(|p| p.id == id && p.from == from) else { return Ok(None) };
            match parts.add(&part) {
                Pieces::More(next) => from = next,
                Pieces::Whole(picture) => return Ok(Some(picture)),
                Pieces::Bad => return Ok(None),
            }
        }
    }

    /// Wait up to `secs` seconds for something to do with the phone's media.
    /// Actions this version does not know, or out of bounds, are left out.
    pub fn media_wait(&mut self, secs: u32) -> Result<Vec<MediaAction>, LinkError> {
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        match self.request_within(Request::MediaWait { secs }, limit)? {
            Response::Media { actions } => Ok(actions
                .into_iter()
                .filter(|a| !matches!(a, MediaAction::Unknown | MediaAction::SetVolume { percent: 101.. }))
                .collect()),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The PC's volume mixer, once it differs from the list `seen` (0: now).
    /// `None` after `secs` seconds without a change. Names are made fit to show.
    pub fn mixer_wait(&mut self, secs: u32, seen: u64) -> Result<Option<Mixer>, LinkError> {
        let limit = REPLY_TIMEOUT + Duration::from_secs(u64::from(secs));
        match self.request_within(Request::MixerWait { secs, seen }, limit)? {
            Response::Mixer { mixer } => Ok(mixer.map(|mut mixer| {
                mixer.apps.truncate(MAX_MIXER_APPS);
                mixer.apps.retain(|app| !app.id.is_empty() && app.id.len() <= MAX_APP_ID);
                for app in &mut mixer.apps {
                    app.name = clean_text(&app.name, 64, "App");
                    app.volume = app.volume.min(100);
                }
                mixer
            })),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The PC's apps, or `None` when that is still the list `seen` (0: none). Names are
    /// made fit to show. Only when its state says `apps`.
    pub fn apps(&mut self, seen: u64) -> Result<Option<AppList>, LinkError> {
        match self.request(Request::Apps { seen })? {
            Response::Apps { list } => Ok(list.map(|mut list| {
                list.apps.retain(|app| is_app_id(&app.id));
                list.fit();
                list
            })),
            _ => Err(LinkError::Protocol),
        }
    }

    /// The pictures of at most [`MAX_ICONS`] of them, in this order. There may be fewer
    /// than asked for: ask again for the rest.
    ///
    /// [`MAX_ICONS`]: crate::types::MAX_ICONS
    pub fn app_icons(&mut self, ids: Vec<String>) -> Result<Vec<AppIcon>, LinkError> {
        match self.request(Request::AppIcons { ids })? {
            Response::AppIcons { mut icons } => {
                icons.retain(|icon| is_app_id(&icon.id));
                Ok(icons)
            }
            _ => Err(LinkError::Protocol),
        }
    }

    /// The sizes one of the PC's screens can be given, the biggest first. Only when its state
    /// says `pc_size`.
    pub fn screen_sizes(&mut self, screen: Option<u32>) -> Result<ScreenSizes, LinkError> {
        match self.request(Request::ScreenSizes { screen })? {
            Response::ScreenSizes { mut list } => {
                list.sizes.truncate(MAX_SIZES);
                Ok(list)
            }
            _ => Err(LinkError::Protocol),
        }
    }

    /// Watch the PC's screen. This session then carries the video and nothing else.
    /// Only when its state says the screen may be watched.
    pub fn watch(mut self, ask: ScreenAsk) -> Result<Result<ScreenStream, ScreenNo>, LinkError> {
        let limit = if ask.shape.is_some() || ask.size.is_some() { SHAPE_TIMEOUT } else { REPLY_TIMEOUT };
        match self.request_within(Request::Screen { ask }, limit)? {
            Response::Screen { info } => Ok(Ok(ScreenStream { tls: self.tls, info, _live: Felt::new() })),
            Response::NoScreen { why } => Ok(Err(why)),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Send files (`up`) or fetch them. This session then carries them and nothing else. Only
    /// when its state says `files`.
    pub fn files(mut self, up: bool) -> Result<FileLine, LinkError> {
        match self.request(Request::Files { up })? {
            Response::Files => FileLine::new(self.tls.conn, self.tls.sock.sock).map_err(|_| LinkError::Unreachable),
            _ => Err(LinkError::Protocol),
        }
    }

    /// Be the controller for the PC's games. This session then carries that and nothing
    /// else. Only when its state says `gamepad`.
    pub fn pad(mut self, ask: PadAsk) -> Result<Result<PadStream, PadNo>, LinkError> {
        match self.request(Request::Pad { ask })? {
            Response::Pad => PadStream::new(self.tls).map(Ok).map_err(|_| LinkError::Unreachable),
            Response::NoPad { why } => Ok(Err(why)),
            _ => Err(LinkError::Protocol),
        }
    }

    pub fn run(&mut self, command: Command) -> Result<State, LinkError> {
        match self.request(Request::Run { command })? {
            Response::State { state } => Ok(state),
            _ => Err(LinkError::Protocol),
        }
    }
}

/// The PC's word for itself, made fit to show: short, on one line.
fn pc_name(raw: &str) -> String {
    let name = clean_name(raw);
    if raw.trim().is_empty() {
        "PC".to_string()
    } else {
        name
    }
}

/// Where to shout "where are you": everywhere, and the PC's own networks.
fn broadcast_targets(record: &PcRecord) -> Vec<Ipv4Addr> {
    let mut out = vec![Ipv4Addr::BROADCAST];
    for w in &record.wake {
        if let Ok(ip) = w.broadcast.parse() {
            if !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

/// Pair with the PC whose QR code was scanned.
pub fn pair(identity: &Identity, qr_text: &str, phone_name: &str) -> Result<PcRecord, LinkError> {
    let code = PairCode::parse(qr_text).ok_or(LinkError::BadCode)?;
    let mut record = PcRecord {
        pc: code.pc,
        name: pc_name(&code.pc_name),
        port: code.port,
        addresses: code.addresses.clone(),
        wake: Vec::new(),
        away: Vec::new(),
        last: None,
    };
    let mut session = Session::open(identity, &record)?;
    let request = Request::Pair { secret: code.secret, name: phone_name.to_string() };
    match session.request(request)? {
        Response::Info { info } if info.protocol == PROTOCOL => {
            record.name = pc_name(&info.pc_name);
            record.wake = info.wake;
            record.away = info.away.into_iter().filter(|a| is_away_address(a)).take(MAX_AWAY).collect();
            record.last = Some(session.address);
            Ok(record)
        }
        _ => Err(LinkError::Protocol),
    }
}
