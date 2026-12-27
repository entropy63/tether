//! The phone side of the link.

use crate::screen::{self, Packet, ScreenAsk, ScreenInfo, ScreenNo};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, ToSocketAddrs};
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::identity::{Fingerprint, Identity};
use crate::pairing::PairCode;
use crate::store::{clean_name, clean_text};
use crate::timed::Timed;
use crate::types::{
    is_app_id, AppIcon, AppList, Battery, Blocked, Envelope, InputEvent, MediaAction, Mixer, PcInfo, PhoneMedia,
    Refusal, Request, Response, State, Stats, WakeTarget, MAX_APP_ID, MAX_AWAY, MAX_MIXER_APPS,
};
use crate::{discovery, frame, tls, Command, DISCOVERY_PORT, PROTOCOL};

/// Closes a [`Session`] from outside: its pending request fails.
pub struct Closer(TcpStream);

impl Closer {
    pub fn close(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// How long one address gets before the next is tried.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(1500);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const REPLY_TIMEOUT: Duration = Duration::from_secs(8);
/// Pairing waits for a person at the PC, who has a minute.
const PAIR_TIMEOUT: Duration = Duration::from_secs(75);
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

    pub fn input(&mut self, events: Vec<InputEvent>) -> Result<Option<Blocked>, LinkError> {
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
        match self.request_within(Request::Wait { secs, seen, paused: None }, limit)? {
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
        match self.request_within(Request::Wait { secs, seen, paused: Some(paused) }, limit)? {
            Response::Wait { ring, paused } => Ok((ring, paused)),
            _ => Err(LinkError::Protocol),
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
        match self.request(Request::MediaReport { media, battery })? {
            Response::Media { .. } => Ok(()),
            _ => Err(LinkError::Protocol),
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

    /// Watch the PC's screen. This session then carries the video and nothing else.
    /// Only when its state says the screen may be watched.
    pub fn watch(mut self, ask: ScreenAsk) -> Result<Result<ScreenStream, ScreenNo>, LinkError> {
        match self.request(Request::Screen { ask })? {
            Response::Screen { info } => Ok(Ok(ScreenStream { tls: self.tls, info })),
            Response::NoScreen { why } => Ok(Err(why)),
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
