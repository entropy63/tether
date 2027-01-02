//! The PC side of the link. Plain threads, no async runtime: the PC part runs all
//! day and has at most a phone or two to talk to. It costs nothing while idle
//! (both threads are blocked in the operating system).

use std::io;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::Value;

use crate::camera::{self, CameraCall, CameraChosen, CameraInfo, CameraNo, CameraReady, CameraSink, NoCamera};
use crate::downloads::{
    DownloadsAnswer, DownloadsAsk, DownloadsCard, DownloadsDone, DownloadsNow, MAX_DOWNLOADS_WAIT_SECS,
};
use crate::files::{self, Felt, FileLine};
use crate::identity::{Fingerprint, Identity};
use crate::invite::{By, Door, ANSWER_TIME};
use crate::pad::{self, PadSeat};
use crate::pairing::{self, Claim, PairCode, CODE_LIFETIME};
use crate::photo::{self, PhotoSink};
use crate::screen::{self, ScreenAsk, ScreenNo, ScreenSizes, ScreenSource};
use crate::song::{is_picture_id, Parts, Picture, Pieces, Song, SongNow, MAX_SONG_WAIT_SECS};
use crate::store::{clean_name, PairedPhone, PhoneStore};
use crate::timed::Timed;
use crate::types::{
    fit_icons, is_app_id, AppIcon, AppList, Battery, Blocked, Command, CommandError, Envelope, InputEvent, InviteEnd,
    InviteNo, MediaAction, Mixer, PadAsk, PadNo, PcInfo, PhoneMedia, Refusal, Request, Response, State, Stats,
    WakeTarget, MAX_AWAY, MAX_ICONS, MAX_INVITE_WAIT_SECS, MAX_MIXER_WAIT_SECS, MAX_WAIT_SECS,
};
use crate::{discovery, frame, tls, PROTOCOL};

/// The handshake and the first message together must be done this fast.
const FIRST_TIMEOUT: Duration = Duration::from_secs(10);
/// A paired phone that says nothing for this long is dropped.
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// The same for one that shows a code: it asks how that stands all the time, so one that
/// does not has lost its network, and its code ends.
const INVITE_IDLE: Duration = Duration::from_secs(8);
/// Connections that have not proved they are a paired phone: in all, and from one
/// address. Paired phones are counted apart, so strangers cannot take their place.
const MAX_WAITING: usize = 24;
const MAX_WAITING_PER_ADDRESS: usize = 4;
/// A phone holds separate connections for commands, input, waiting and transfers: up to 14 with the
/// downloads open. The others are room for those that a change of the network left dead.
const MAX_PER_PHONE: usize = 20;

/// Runs a step while the phone cannot be removed. `false`: it is not paired any more, and the
/// step did not run.
pub type Paired<'a> = &'a dyn Fn(&mut dyn FnMut()) -> bool;

/// What a phone waits for in [`Request::Wait`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitAsk {
    /// The last call it rang for.
    pub seen: u64,
    pub paused: Option<bool>,
    /// The last [`DownloadsDone::mark`], 0 for none. `None`: it does not ask for downloads.
    pub downloads: Option<u64>,
    /// `None`: it does not speak of a camera.
    pub camera: Option<CameraReady>,
    /// It is not on the home network: its camera is not called.
    pub away: bool,
}

/// What ended that wait; each `None` when it was something else, or nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Woken {
    pub ring: Option<u64>,
    /// As in [`Handler::wait_ring_or_audio`].
    pub paused: Option<bool>,
    /// Only for one that asked, and only while downloads are switched on.
    pub downloads: Option<DownloadsDone>,
    pub camera: Option<CameraCall>,
}

/// Gives or takes files on a connection until either side ends it.
pub type FileWork = Box<dyn FnOnce(&mut FileLine) -> io::Result<()> + Send>;

/// What the PC part of the app provides.
pub trait Handler: Send + Sync + 'static {
    fn state(&self) -> State;
    /// `command` has already passed [`Command::is_valid`].
    fn run(&self, command: &Command) -> Result<(), CommandError>;
    /// As [`Handler::run`], for one that asks which phone it was.
    fn run_for(&self, _phone: Fingerprint, command: &Command) -> Result<(), CommandError> {
        self.run(command)
    }
    fn pc_name(&self) -> String;
    /// Network cards to wake, preferably the one the phone reached (`reached`).
    fn wake_targets(&self, reached: Ipv4Addr) -> Vec<WakeTarget>;
    /// Where a paired phone can reach this PC away from home: see [`PcInfo::away`].
    fn away_addresses(&self) -> Vec<String> {
        Vec::new()
    }
    /// Ask the person at the PC whether the phone calling itself `name`, which has
    /// shown the right code, may pair. Blocks until answered, at most about a
    /// minute. No default: forgetting it must not mean "yes".
    fn approve_pairing(&self, name: &str) -> bool;
    /// The same. `becomes` is the name it gets on this PC where another device has `name`.
    fn approve_pairing_as(&self, name: &str, _becomes: Option<&str>) -> bool {
        self.approve_pairing(name)
    }
    /// Whether a paired phone may add another device: it shows the code, and the question goes
    /// to it and never to [`Handler::approve_pairing_as`], nor the other way round.
    fn may_invite(&self) -> bool {
        false
    }
    /// The addresses of this PC on the home network, for that code.
    fn invite_addresses(&self) -> Vec<Ipv4Addr> {
        Vec::new()
    }
    /// Answer a sync message from the paired phone `phone`. May block for up to a
    /// minute (long poll); each connection has its own thread. `None` means this
    /// PC does not sync.
    fn sync(&self, _phone: Fingerprint, _body: Value) -> Option<Value> {
        None
    }
    /// A connection for files from the paired phone `phone` (`up`) or to it. `None`: this PC has
    /// none for them, and [`State::files`] is false.
    fn files(&self, _phone: Fingerprint, _up: bool) -> Option<FileWork> {
        None
    }
    /// Mouse and keyboard from a paired phone, on its connection `connection` (a
    /// later one has a higher number). `events` has passed
    /// [`InputEvent::batch_is_valid`]; it may be empty, which only says "still here".
    fn input(
        &self,
        _phone: Fingerprint,
        _connection: u64,
        _events: &[InputEvent],
    ) -> Result<Option<Blocked>, CommandError> {
        Err(CommandError::Unavailable)
    }
    /// A connection that sent input has ended: let go of whatever it held.
    fn input_ended(&self, _phone: Fingerprint, _connection: u64) {}
    /// Read the PC once. May take about a second. `None`: this PC does not tell.
    fn stats(&self) -> Option<Stats> {
        None
    }
    /// The number of the call for `phone` that is waiting now, if any.
    fn ringing(&self, _phone: Fingerprint) -> Option<u64> {
        None
    }
    /// Block until there is a call for `phone` other than `seen`, or `timeout` has
    /// passed. The outer `None`: this PC does not ring phones.
    fn wait_ring(&self, _phone: Fingerprint, _seen: u64, _timeout: Duration) -> Option<Option<u64>> {
        None
    }
    /// As [`Handler::wait_ring`], but also return as soon as the phone audio pause
    /// is not `paused`; say how it is then.
    fn wait_ring_or_audio(
        &self,
        phone: Fingerprint,
        seen: u64,
        _paused: bool,
        timeout: Duration,
    ) -> Option<(Option<u64>, Option<bool>)> {
        self.wait_ring(phone, seen, timeout).map(|ring| (ring, None))
    }
    /// Block until there is something of all that the phone waits for, or `timeout` has
    /// passed: a call, the pause, a download that has finished since `ask.downloads`, its
    /// camera. `None`: this PC does not call phones. `gone` as for [`Handler::media_wait`]:
    /// worth a look when a camera is wanted or now and then, not all the time.
    fn wait_all(
        &self,
        phone: Fingerprint,
        ask: &WaitAsk,
        timeout: Duration,
        _gone: &dyn Fn() -> bool,
    ) -> Option<Woken> {
        let (ring, paused) = match ask.paused {
            Some(paused) => self.wait_ring_or_audio(phone, ask.seen, paused, timeout)?,
            None => (self.wait_ring(phone, ask.seen, timeout)?, None),
        };
        Some(Woken { ring, paused, ..Woken::default() })
    }
    /// Take the video of this phone's camera for call `call`. Must answer within a few
    /// seconds. Only one connection carries it: the newest.
    fn camera(&self, _phone: Fingerprint, _call: u64) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
        Err(NoCamera::Off)
    }
    /// The device that is the camera, if `phone` may hear of it:
    /// [`camera::CameraPhones::chosen_for`].
    fn camera_chosen(&self, _phone: Fingerprint) -> Option<Fingerprint> {
        None
    }
    /// Whether `phone` would use its front camera: [`camera::CameraPhones::front`].
    fn camera_front(&self, _phone: Fingerprint) -> Option<bool> {
        None
    }
    /// The person chose that on the phone: [`camera::CameraPhones::use_side`].
    fn camera_side(&self, _phone: Fingerprint, _front: bool) {}
    /// The phone sends no video for call `call`.
    fn camera_no(&self, _phone: Fingerprint, _call: u64, _why: CameraNo) {}
    /// The photo `photo` of `total` bytes that was asked for in call `call`: only one with a number that
    /// [`camera::CameraSink::say`] has given out, and only once.
    fn camera_photo(
        &self,
        _phone: Fingerprint,
        _call: u64,
        _photo: u64,
        _total: u64,
    ) -> Result<Box<dyn PhotoSink>, NoCamera> {
        Err(NoCamera::Off)
    }
    /// The phone's media sound changed. `false`: this PC does not show it.
    fn media_report(&self, _phone: Fingerprint, _media: PhoneMedia) -> bool {
        false
    }
    /// The battery as last reported; `None` from an older phone app.
    fn battery(&self, _phone: Fingerprint, _battery: Option<Battery>) {}
    /// What the phone plays, made fit to show; `None` when that is nothing, when the person
    /// does not let it tell, and from an older phone app. Comes with every report.
    fn phone_song(&self, _phone: Fingerprint, _song: Option<Song>) {}
    /// The picture that was asked for with [`MediaAction::SongPicture`].
    fn phone_picture(&self, _phone: Fingerprint, _picture: Picture) {}
    /// Block until there is something for the phone's media to do, or `timeout`
    /// has passed (then the list is empty). `None`: this PC does not control it.
    /// `gone` says that the phone has closed the connection; ask it now and then.
    fn media_wait(
        &self,
        _phone: Fingerprint,
        _timeout: Duration,
        _gone: &dyn Fn() -> bool,
    ) -> Option<Vec<MediaAction>> {
        None
    }
    /// Block until the mixer differs from the list `seen`, or `timeout` has passed
    /// (then `Some(None)`). The outer `None`: this PC has no mixer to show.
    /// `gone` as for [`Handler::media_wait`].
    fn mixer_wait(
        &self,
        _phone: Fingerprint,
        _seen: u64,
        _timeout: Duration,
        _gone: &dyn Fn() -> bool,
    ) -> Option<Option<Mixer>> {
        None
    }
    /// Block until the PC plays something other than what `seen` stands for, or `timeout`
    /// has passed (then `Some(None)`). The outer `None`: this PC does not tell.
    /// `gone` as for [`Handler::media_wait`].
    fn song_wait(
        &self,
        _phone: Fingerprint,
        _seen: u64,
        _timeout: Duration,
        _gone: &dyn Fn() -> bool,
    ) -> Option<Option<SongNow>> {
        None
    }
    /// The picture `id`, if the PC still has it.
    fn song_picture(&self, _phone: Fingerprint, _id: &str) -> Option<Picture> {
        None
    }
    /// Block until the downloads are not what `seen` stands for, or `timeout` has passed
    /// (then `Some(None)`). What it gives must fit into a message. The outer `None`: this PC
    /// has none to show. `gone` as for [`Handler::media_wait`].
    fn downloads_wait(
        &self,
        _phone: Fingerprint,
        _seen: u64,
        _timeout: Duration,
        _gone: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsNow>> {
        None
    }
    /// The same in short.
    fn downloads_card(
        &self,
        _phone: Fingerprint,
        _seen: u64,
        _timeout: Duration,
        _gone: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsCard>> {
        None
    }
    /// Have something done with the downloads. `ask` has passed [`DownloadsAsk::check`]. It may
    /// take a minute. What is looked at belongs to this connection. `None` as above.
    fn downloads(
        &self,
        _phone: Fingerprint,
        _connection: u64,
        _ask: DownloadsAsk,
        _gone: &dyn Fn() -> bool,
    ) -> Option<DownloadsAnswer> {
        None
    }
    /// A connection that looked at something has ended: nobody wants to know any more.
    fn downloads_ended(&self, _phone: Fingerprint, _connection: u64) {}
    /// The PC's apps; `Some(None)` when that is still the list `seen`. Must answer
    /// within a few seconds. The outer `None`: this phone may not open apps. The link
    /// makes the list fit.
    fn apps(&self, _phone: Fingerprint, _seen: u64) -> Option<Option<AppList>> {
        None
    }
    /// The pictures of these apps, in this order; it may stop early, but not before
    /// the first. `ids` has at most [`MAX_ICONS`] ids. The link sends as many as fit.
    fn app_icons(&self, _phone: Fingerprint, _ids: &[String]) -> Option<Vec<AppIcon>> {
        None
    }
    /// Start showing the screen to this phone.
    fn screen(&self, _phone: Fingerprint, _ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        Err(ScreenNo::Unavailable)
    }
    /// The sizes a screen can be given, at most [`screen::MAX_SIZES`]. Must answer within a few
    /// seconds. `None`: this phone may not change them, or the PC cannot.
    fn screen_sizes(&self, _phone: Fingerprint, _screen: Option<u32>) -> Option<ScreenSizes> {
        None
    }
    /// Make this phone the controller for games, on its connection `connection` (a later
    /// one has a higher number). This may take a few seconds. The phone can be removed
    /// meanwhile, so whatever gives it something runs through `paired`.
    fn pad(
        &self,
        _phone: Fingerprint,
        _connection: u64,
        _ask: &PadAsk,
        _paired: Paired,
    ) -> Result<Box<dyn PadSeat>, PadNo> {
        Err(PadNo::Failed)
    }
    /// A phone was removed, and nothing more is taken from it: let go of all it holds. Its
    /// connections may take a while to notice, and so may the disk.
    fn phone_removed(&self, _phone: Fingerprint) {}
    /// A phone paired, connected or left.
    fn phones_changed(&self) {}
}

/// Whether `from`, calling `to`, is this PC's Tailscale network.
fn over_tailscale(from: IpAddr, to: IpAddr, away: &[String]) -> bool {
    matches!(from, IpAddr::V4(v4) if discovery::is_tailscale(v4)) && away.contains(&to.to_string())
}

/// A caller from Tailscale that reached this PC's own Tailscale address. The range
/// alone is not enough: internet providers use it too.
fn came_by_tailscale(stream: &TcpStream, from: IpAddr, shared: &Shared) -> bool {
    // Asked for only when the range fits: reading the adapters is not free.
    matches!(from, IpAddr::V4(v4) if discovery::is_tailscale(v4))
        && stream.local_addr().is_ok_and(|to| over_tailscale(from, to.ip(), &shared.handler.away_addresses()))
}

/// Tells the handler when a connection that sent input is over, however it ends.
struct InputUse<'a> {
    handler: &'a dyn Handler,
    phone: Option<Fingerprint>,
    connection: u64,
}

impl Drop for InputUse<'_> {
    fn drop(&mut self) {
        if let Some(phone) = self.phone {
            self.handler.input_ended(phone, self.connection);
        }
    }
}

/// Tells the handler when a connection that looked at something to download is over.
struct Looked<'a> {
    handler: &'a dyn Handler,
    phone: Option<Fingerprint>,
    connection: u64,
}

impl Drop for Looked<'_> {
    fn drop(&mut self) {
        if let Some(phone) = self.phone {
            self.handler.downloads_ended(phone, self.connection);
        }
    }
}

/// Ends the code that a connection was given, and its question, however the connection ends.
struct Invited<'a> {
    door: &'a Door,
    connection: u64,
    any: bool,
}

impl Drop for Invited<'_> {
    fn drop(&mut self) {
        if self.any {
            self.door.ended(self.connection);
        }
    }
}

#[derive(Clone, Copy)]
pub struct ServerOptions {
    pub port: u16,
    /// 0 turns discovery off (tests).
    pub discovery_port: u16,
    /// Listen on this machine only (tests).
    pub loopback_only: bool,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self { port: crate::DEFAULT_PORT, discovery_port: crate::DISCOVERY_PORT, loopback_only: false }
    }
}

struct Live {
    id: u64,
    from: IpAddr,
    phone: Option<Fingerprint>,
    /// Showed the right code and is waiting for the person at the PC.
    asking: bool,
    stream: TcpStream,
}

/// Which waiting connection makes room for a new one from `from`, if any must.
fn victim(waiting: &[(u64, IpAddr)], from: IpAddr) -> Option<u64> {
    let count = |ip: IpAddr| waiting.iter().filter(|(_, a)| *a == ip).count();
    let oldest_of = |ip: IpAddr| waiting.iter().filter(|(_, a)| *a == ip).map(|(id, _)| *id).min();
    if count(from) >= MAX_WAITING_PER_ADDRESS {
        return oldest_of(from);
    }
    if waiting.len() >= MAX_WAITING {
        // From whoever holds the most; among equals, the oldest.
        let busiest = waiting.iter().max_by_key(|(id, a)| (count(*a), u64::MAX - *id))?.1;
        return oldest_of(busiest);
    }
    None
}

/// Connections are counted for as long as Tether runs, not from the start of a listener:
/// the handler goes by which of two is the newer one.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct Shared {
    handler: Arc<dyn Handler>,
    store: Arc<Mutex<PhoneStore>>,
    door: Door,
    port: u16,
    live: Mutex<Vec<Live>>,
    input_gate: RwLock<()>,
    stop: AtomicBool,
    pc: Fingerprint,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

pub struct Server {
    shared: Arc<Shared>,
    port: u16,
    discovery_port: u16,
    accept: Option<JoinHandle<()>>,
    finder: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(
        options: ServerOptions,
        identity: &Identity,
        store: Arc<Mutex<PhoneStore>>,
        handler: Arc<dyn Handler>,
    ) -> Result<Self, String> {
        let config = tls::server_config(identity).map_err(|_| "could not set up encryption".to_string())?;
        let ip = if options.loopback_only { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let listener = TcpListener::bind(SocketAddrV4::new(ip, options.port))
            .or_else(|_| TcpListener::bind(SocketAddrV4::new(ip, 0)))
            .map_err(|e| format!("could not listen: {}", e.kind()))?;
        let port = listener.local_addr().map_err(|e| e.kind().to_string())?.port();
        let shared = Arc::new(Shared {
            handler,
            store,
            door: Door::default(),
            port,
            live: Mutex::new(Vec::new()),
            input_gate: RwLock::new(()),
            stop: AtomicBool::new(false),
            pc: identity.fingerprint(),
        });

        let for_accept = shared.clone();
        let accept = std::thread::Builder::new()
            .name("link-accept".into())
            .spawn(move || accept_loop(listener, config, for_accept))
            .map_err(|e| e.kind().to_string())?;

        let mut discovery_port = 0;
        let mut finder = None;
        if options.discovery_port != 0 {
            match UdpSocket::bind(SocketAddrV4::new(ip, options.discovery_port)) {
                Ok(socket) => {
                    discovery_port = options.discovery_port;
                    let for_finder = shared.clone();
                    finder = std::thread::Builder::new()
                        .name("link-find".into())
                        .spawn(move || discovery_loop(socket, for_finder, port))
                        .ok();
                }
                Err(e) => log::warn!("link: discovery port not available: {}", e.kind()),
            }
        }
        log::info!("link: listening on port {port}");
        Ok(Self { shared, port, discovery_port, accept: Some(accept), finder })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Start accepting one new phone, and return what the QR code must say.
    /// An earlier code stops working, also one that a phone shows, and its question ends.
    pub fn open_pairing(&self, addresses: Vec<Ipv4Addr>) -> Result<PairCode, String> {
        let code = code(&self.shared, addresses)?;
        self.shared.door.open_at_pc(code.secret.clone(), Instant::now());
        log::info!("link: pairing code shown");
        Ok(code)
    }

    /// The code of [`Server::open_pairing`] ends. One that a phone shows does not.
    pub fn close_pairing(&self) {
        self.shared.door.close_at_pc();
    }

    /// Seconds that code still works.
    pub fn pairing_remaining(&self) -> Option<u64> {
        self.shared.door.remaining_at_pc(Instant::now())
    }

    pub fn is_connected(&self, phone: Fingerprint) -> bool {
        lock(&self.shared.live).iter().any(|l| l.phone == Some(phone))
    }

    /// Forget a phone and cut its connections at once.
    pub fn remove_phone(&self, phone: Fingerprint) -> io::Result<bool> {
        let known = lock(&self.shared.store).forget(phone);
        self.shared.door.removed(phone);
        // Wait out any input that was checked before the phone was removed.
        drop(self.shared.input_gate.write().unwrap_or_else(|p| p.into_inner()));
        for live in lock(&self.shared.live).iter().filter(|l| l.phone == Some(phone)) {
            let _ = live.stream.shutdown(Shutdown::Both);
        }
        if known {
            self.shared.handler.phone_removed(phone);
        }
        // It is out by now, however long the disk takes.
        let saved = if known { PhoneStore::save(&self.shared.store) } else { Ok(()) };
        self.shared.handler.phones_changed();
        saved.map(|()| known)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.door.shut();
        for live in lock(&self.shared.live).iter() {
            let _ = live.stream.shutdown(Shutdown::Both);
        }
        // Wake the two blocked threads so they see the flag.
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), Duration::from_secs(1));
        if self.discovery_port != 0 {
            if let Ok(s) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)) {
                let _ = s.send_to(b"stop", (Ipv4Addr::LOCALHOST, self.discovery_port));
            }
        }
        for t in [self.accept.take(), self.finder.take()].into_iter().flatten() {
            let _ = t.join();
        }
        log::info!("link: stopped");
    }
}

fn discovery_loop(socket: UdpSocket, shared: Arc<Shared>, port: u16) {
    let mut buf = [0u8; 64];
    loop {
        let got = socket.recv_from(&mut buf);
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        match got {
            Ok((n, from)) => {
                if let Some(reply) = discovery::answer(&buf[..n], from.ip(), shared.pc, port) {
                    let _ = socket.send_to(&reply, from);
                }
            }
            // Oversized or unreachable datagrams are errors on Windows: carry on,
            // but never spin.
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn accept_loop(listener: TcpListener, config: Arc<ServerConfig>, shared: Arc<Shared>) {
    loop {
        let accepted = listener.accept();
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok((stream, from)) = accepted else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        if !discovery::is_local(from.ip()) && !came_by_tailscale(&stream, from.ip(), &shared) {
            log::warn!("link: refused a caller from outside the home network");
            continue;
        }
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        {
            let mut live = lock(&shared.live);
            let waiting: Vec<(u64, IpAddr)> =
                live.iter().filter(|l| l.phone.is_none() && !l.asking).map(|l| (l.id, l.from)).collect();
            if let Some(old) = victim(&waiting, from.ip()) {
                if let Some(i) = live.iter().position(|l| l.id == old) {
                    let _ = live.remove(i).stream.shutdown(Shutdown::Both);
                }
            }
            let Ok(clone) = stream.try_clone() else { continue };
            live.push(Live { id, from: from.ip(), phone: None, asking: false, stream: clone });
        }
        let shared_conn = shared.clone();
        let config = config.clone();
        let spawned = std::thread::Builder::new().name("link-phone".into()).spawn(move || {
            if let Err(e) = serve(stream, config, &shared_conn, id) {
                log::debug!("link: connection ended: {}", e.kind());
            }
            let was = {
                let mut live = lock(&shared_conn.live);
                let was = live.iter().find(|l| l.id == id).and_then(|l| l.phone);
                live.retain(|l| l.id != id);
                was
            };
            if was.is_some() {
                shared_conn.handler.phones_changed();
            }
        });
        if spawned.is_err() {
            lock(&shared.live).retain(|l| l.id != id);
        }
    }
}

fn serve(stream: TcpStream, config: Arc<ServerConfig>, shared: &Shared, id: u64) -> io::Result<()> {
    stream.set_write_timeout(Some(FIRST_TIMEOUT))?;
    let _ = stream.set_nodelay(true);
    let reached = match stream.local_addr()? {
        SocketAddr::V4(a) => *a.ip(),
        SocketAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
    };
    // The accept loop has checked it already: this is only for what differs.
    let away = stream.peer_addr().is_ok_and(|a| !discovery::is_local(a.ip()));
    let connection = ServerConnection::new(config).map_err(io::Error::other)?;
    let mut tls = StreamOwned::new(connection, Timed::new(stream));

    // One deadline for the handshake and the first message, however slowly the
    // bytes come.
    tls.sock.within(FIRST_TIMEOUT);
    while tls.conn.is_handshaking() {
        tls.conn.complete_io(&mut tls.sock)?;
    }
    let phone = tls
        .conn
        .peer_certificates()
        .and_then(|c| c.first())
        .map(|c| Fingerprint::of(c))
        .ok_or_else(|| io::Error::other("no certificate"))?;

    let mut last_seq = 0u64;
    let mut admitted = false;
    let mut input = InputUse { handler: shared.handler.as_ref(), phone: None, connection: id };
    let mut coming = Parts::default();
    let mut looked = Looked { handler: shared.handler.as_ref(), phone: None, connection: id };
    let mut invited = Invited { door: &shared.door, connection: id, any: false };
    loop {
        let message: Envelope<Request> = frame::read(&mut tls)?;
        if message.seq <= last_seq {
            let _ = reply(&mut tls, message.seq, Response::Refused { why: Refusal::BadMessage });
            return Ok(());
        }
        last_seq = message.seq;

        let paired = lock(&shared.store).is_paired(phone);
        let response = match message.body {
            Request::Pair { secret, name } => {
                // A new phone pairs at home only.
                let result = if away {
                    Err(Refusal::CodeExpired)
                } else {
                    pair(shared, id, phone, &secret, &name, &|| tls.sock.gone())
                };
                // The person may have taken a while to answer.
                tls.sock.within(FIRST_TIMEOUT);
                match result {
                    Ok(()) => {
                        admit(shared, id, phone, &mut tls.sock)?;
                        admitted = true;
                        Response::Info { info: info(shared, reached) }
                    }
                    Err(why) => Response::Refused { why },
                }
            }
            _ if !paired => Response::Refused { why: Refusal::NotPaired },
            body => {
                if !admitted {
                    admit(shared, id, phone, &mut tls.sock)?;
                    admitted = true;
                }
                match body {
                    Request::Hello => Response::Info { info: info(shared, reached) },
                    Request::GetState => Response::State { state: state_for(shared, phone, away) },
                    Request::Run { command } => run(shared, phone, &command, away),
                    Request::Input { events } => {
                        // Held while the input happens, so that "Remove" at the PC
                        // returns only when nothing more of this phone can follow.
                        let _gate = shared.input_gate.read().unwrap_or_else(|p| p.into_inner());
                        if !lock(&shared.store).is_paired(phone) {
                            Response::Refused { why: Refusal::NotPaired }
                        } else if !InputEvent::batch_is_valid(&events) {
                            Response::Refused { why: Refusal::Command(CommandError::Invalid) }
                        } else {
                            if !events.is_empty() {
                                files::touched();
                            }
                            input.phone = Some(phone);
                            match shared.handler.input(phone, id, &events) {
                                Ok(blocked) => Response::Input { blocked },
                                Err(e) => Response::Refused { why: Refusal::Command(e) },
                            }
                        }
                    }
                    Request::Screen { ask } => {
                        let source = if ask.is_valid() {
                            shared.handler.screen(phone, &ask)
                        } else {
                            Err(ScreenNo::Unavailable)
                        };
                        match source {
                            Ok(mut source) => {
                                reply(&mut tls, message.seq, Response::Screen { info: source.info() })?;
                                let _live = Felt::new();
                                // Taken off the list ("Remove"), the socket is shut and this ends.
                                return screen::serve(&mut tls, source.as_mut(), &|| {
                                    shared.stop.load(Ordering::SeqCst)
                                });
                            }
                            Err(why) => Response::NoScreen { why },
                        }
                    }
                    Request::Pad { ask } => {
                        // As for input: once "Remove" at the PC has returned, nothing of
                        // this phone can follow.
                        let paired = |step: &mut dyn FnMut()| {
                            let _gate = shared.input_gate.read().unwrap_or_else(|p| p.into_inner());
                            let paired = lock(&shared.store).is_paired(phone);
                            if paired {
                                step();
                            }
                            paired
                        };
                        let seat = paired(&mut || ()).then(|| shared.handler.pad(phone, id, &ask, &paired));
                        match seat {
                            Some(Ok(seat)) => {
                                reply(&mut tls, message.seq, Response::Pad)?;
                                let _live = Felt::new();
                                return pad::serve(&mut tls, seat, &|step| {
                                    let mut done = Err(PadNo::NotAllowed);
                                    paired(&mut || done = step());
                                    done
                                });
                            }
                            Some(Err(why)) if paired(&mut || ()) => Response::NoPad { why },
                            _ => Response::Refused { why: Refusal::NotPaired },
                        }
                    }
                    Request::Files { up } => match shared.handler.files(phone, up) {
                        Some(work) => {
                            reply(&mut tls, message.seq, Response::Files)?;
                            // Taken off the list ("Remove"), the socket is shut and this ends.
                            return work(&mut FileLine::new(tls.conn, tls.sock.sock)?);
                        }
                        None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                    },
                    Request::Stats => match shared.handler.stats() {
                        Some(stats) => Response::Stats { stats },
                        None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                    },
                    Request::Wait { secs, seen, paused, downloads, camera } => {
                        let timeout = Duration::from_secs(u64::from(secs.min(MAX_WAIT_SECS)));
                        let camera = camera.map(|c| CameraReady { lenses: camera::clean(c.lenses), ..c });
                        let ask = WaitAsk { seen, paused, downloads, camera, away };
                        match shared.handler.wait_all(phone, &ask, timeout, &|| tls.sock.gone()) {
                            Some(Woken { ring, paused, downloads, camera }) => {
                                let downloads = downloads.filter(|_| ask.downloads.is_some());
                                Response::Wait { ring, paused, downloads, camera: camera.filter(|_| may_call(&ask)) }
                            }
                            None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                        }
                    }
                    Request::Camera { call } => match camera_for(shared, phone, call, away) {
                        Ok((info, mut sink)) => {
                            reply(&mut tls, message.seq, Response::Camera { info })?;
                            let _live = Felt::new();
                            // Taken off the list ("Remove"), the socket is shut and this ends.
                            return camera::serve(&mut tls, sink.as_mut(), &|| shared.stop.load(Ordering::SeqCst));
                        }
                        Err(why) => Response::NoCamera { why },
                    },
                    Request::CameraSide { front } => {
                        shared.handler.camera_side(phone, front);
                        Response::State { state: state_for(shared, phone, away) }
                    }
                    Request::CameraNo { call, why } => {
                        shared.handler.camera_no(phone, call, why);
                        Response::Noted
                    }
                    Request::CameraPhoto { call, photo, total } => {
                        match photo_for(shared, phone, (call, photo), total, away) {
                            Ok(sink) => {
                                reply(&mut tls, message.seq, Response::Files)?;
                                // Taken off the list ("Remove"), the socket is shut and this ends.
                                return photo::serve(&mut FileLine::new(tls.conn, tls.sock.sock)?, total, sink);
                            }
                            Err(why) => Response::NoCamera { why },
                        }
                    }
                    Request::MediaReport { media, battery, song } => {
                        shared.handler.battery(phone, battery.filter(|b| b.percent <= 100));
                        if media.volume > 100 {
                            Response::Refused { why: Refusal::Command(CommandError::Invalid) }
                        } else if shared.handler.media_report(phone, media) {
                            shared.handler.phone_song(phone, song.and_then(Song::clean));
                            Response::Media { actions: Vec::new() }
                        } else {
                            Response::Refused { why: Refusal::Command(CommandError::Unavailable) }
                        }
                    }
                    Request::MediaWait { secs } => {
                        let timeout = Duration::from_secs(u64::from(secs.min(MAX_WAIT_SECS)));
                        match shared.handler.media_wait(phone, timeout, &|| tls.sock.gone()) {
                            Some(actions) => Response::Media { actions },
                            None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                        }
                    }
                    Request::MixerWait { secs, seen } => {
                        let timeout = Duration::from_secs(u64::from(secs.min(MAX_MIXER_WAIT_SECS)));
                        match shared.handler.mixer_wait(phone, seen, timeout, &|| tls.sock.gone()) {
                            Some(mixer) => Response::Mixer { mixer },
                            None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                        }
                    }
                    Request::PhonePicture { part } => match coming.add(&part) {
                        Pieces::Bad => Response::Refused { why: Refusal::Command(CommandError::Invalid) },
                        now => {
                            if let Pieces::Whole(picture) = now {
                                shared.handler.phone_picture(phone, picture);
                            }
                            Response::Media { actions: Vec::new() }
                        }
                    },
                    Request::SongWait { secs, seen } => {
                        let timeout = Duration::from_secs(u64::from(secs.min(MAX_SONG_WAIT_SECS)));
                        match shared.handler.song_wait(phone, seen, timeout, &|| tls.sock.gone()) {
                            Some(now) => Response::Song { now },
                            None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                        }
                    }
                    Request::SongPicture { id, from } => {
                        let picture = is_picture_id(&id).then(|| shared.handler.song_picture(phone, &id)).flatten();
                        Response::SongPicture { part: picture.and_then(|p| p.part(from)) }
                    }
                    Request::DownloadsWait { secs, seen } => {
                        let timeout = Duration::from_secs(u64::from(secs.min(MAX_DOWNLOADS_WAIT_SECS)));
                        match shared.handler.downloads_wait(phone, seen, timeout, &|| tls.sock.gone()) {
                            Some(now) => Response::DownloadsNow { now },
                            None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                        }
                    }
                    Request::DownloadsCard { secs, seen } => {
                        let timeout = Duration::from_secs(u64::from(secs.min(MAX_DOWNLOADS_WAIT_SECS)));
                        match shared.handler.downloads_card(phone, seen, timeout, &|| tls.sock.gone()) {
                            Some(now) => Response::DownloadsCard { now },
                            None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                        }
                    }
                    Request::Downloads { ask } => {
                        let answer = match ask.check() {
                            Ok(()) => {
                                if matches!(ask, DownloadsAsk::Look { .. } | DownloadsAsk::LookTorrent { .. }) {
                                    looked.phone = Some(phone);
                                }
                                shared.handler.downloads(phone, id, ask.limited(), &|| tls.sock.gone())
                            }
                            Err(why) => Some(DownloadsAnswer::No { why }),
                        };
                        match answer {
                            Some(answer) => Response::Downloads { answer: answer.fit() },
                            None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                        }
                    }
                    Request::Apps { seen } => match shared.handler.apps(phone, seen) {
                        Some(mut list) => {
                            if let Some(list) = &mut list {
                                list.fit();
                            }
                            Response::Apps { list }
                        }
                        None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                    },
                    Request::AppIcons { ids } => {
                        if ids.len() > MAX_ICONS || !ids.iter().all(|id| is_app_id(id)) {
                            Response::Refused { why: Refusal::Command(CommandError::Invalid) }
                        } else {
                            match shared.handler.app_icons(phone, &ids) {
                                Some(icons) => Response::AppIcons { icons: fit_icons(icons) },
                                None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                            }
                        }
                    }
                    Request::ScreenSizes { screen } => match shared.handler.screen_sizes(phone, screen) {
                        Some(list) => Response::ScreenSizes { list },
                        None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                    },
                    Request::Invite => match invite(shared, id, phone, away) {
                        Ok(code) => {
                            invited.any = true;
                            tls.sock.relax(INVITE_IDLE)?;
                            Response::Invite { code: code.to_text(), secs: CODE_LIFETIME.as_secs() }
                        }
                        Err(why) => Response::NoInvite { why },
                    },
                    Request::InviteWait { secs } => {
                        let timeout = Duration::from_secs(u64::from(secs.min(MAX_INVITE_WAIT_SECS)));
                        Response::InviteNow { now: shared.door.wait(id, timeout, &|| tls.sock.gone()) }
                    }
                    Request::InviteAnswer { id: question, allow } => {
                        Response::InviteNow { now: shared.door.answer(id, question, allow) }
                    }
                    Request::Sync { body } => match shared.handler.sync(phone, body) {
                        Some(body) => Response::Sync { body },
                        None => Response::Refused { why: Refusal::Command(CommandError::Unavailable) },
                    },
                    Request::Pair { .. } => Response::Refused { why: Refusal::BadMessage },
                }
            }
        };
        let last = matches!(
            response,
            Response::Refused {
                why: Refusal::NotPaired
                    | Refusal::BadCode
                    | Refusal::CodeExpired
                    | Refusal::Declined
                    | Refusal::BadMessage
            }
        );
        reply(&mut tls, message.seq, response)?;
        if last {
            tls.conn.send_close_notify();
            let _ = tls.conn.complete_io(&mut tls.sock);
            return Ok(());
        }
    }
}

fn reply(tls: &mut StreamOwned<ServerConnection, Timed>, seq: u64, body: Response) -> io::Result<()> {
    frame::write(tls, &Envelope { seq, body })
}

fn admit(shared: &Shared, id: u64, phone: Fingerprint, sock: &mut Timed) -> io::Result<()> {
    sock.relax(IDLE_TIMEOUT)?;
    {
        let mut live = lock(&shared.live);
        if let Some(l) = live.iter_mut().find(|l| l.id == id) {
            l.phone = Some(phone);
        }
        // A phone that lost its connections silently must not pile them up.
        while live.iter().filter(|l| l.phone == Some(phone)).count() > MAX_PER_PHONE {
            let Some(i) = live.iter().position(|l| l.phone == Some(phone) && l.id != id) else { break };
            let _ = live.remove(i).stream.shutdown(Shutdown::Both);
        }
    }
    shared.handler.phones_changed();
    Ok(())
}

fn state_for(shared: &Shared, phone: Fingerprint, away: bool) -> State {
    let invite = shared.handler.may_invite().then_some(!away);
    let camera_chosen = shared.handler.camera_chosen(phone).and_then(|chosen| {
        let name = lock(&shared.store).phones().iter().find(|p| p.fingerprint == chosen)?.name.clone();
        Some(CameraChosen { here: chosen == phone, name })
    });
    let camera_front = shared.handler.camera_front(phone);
    State { ring: shared.handler.ringing(phone), invite, camera_chosen, camera_front, ..shared.handler.state() }
}

/// Whether the camera of the phone that waits like this may be called, whatever the handler says.
fn may_call(ask: &WaitAsk) -> bool {
    !ask.away && ask.camera.as_ref().is_some_and(|ready| ready.on)
}

/// Where the video of `phone` for call `call` goes.
fn camera_for(
    shared: &Shared,
    phone: Fingerprint,
    call: u64,
    away: bool,
) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
    if away {
        return Err(NoCamera::Home);
    }
    if call == 0 {
        return Err(NoCamera::Gone);
    }
    shared.handler.camera(phone, call)
}

/// Where the photo of `phone` with these numbers goes.
fn photo_for(
    shared: &Shared,
    phone: Fingerprint,
    (call, number): (u64, u64),
    total: u64,
    away: bool,
) -> Result<Box<dyn PhotoSink>, NoCamera> {
    if away {
        return Err(NoCamera::Home);
    }
    if call == 0 || !(1..=photo::MAX_PHOTO).contains(&total) {
        return Err(NoCamera::Gone);
    }
    shared.handler.camera_photo(phone, call, number, total)
}

fn run(shared: &Shared, phone: Fingerprint, command: &Command, away: bool) -> Response {
    let result = if command.is_valid() { shared.handler.run_for(phone, command) } else { Err(CommandError::Invalid) };
    match result {
        Ok(()) => {
            log::info!("link: did {}", name_of(command));
            Response::State { state: state_for(shared, phone, away) }
        }
        Err(e) => {
            log::warn!("link: could not do {}: {e:?}", name_of(command));
            Response::Refused { why: Refusal::Command(e) }
        }
    }
}

/// The command's name only, for the log: no ids or values.
fn name_of(command: &Command) -> &'static str {
    match command {
        Command::Sleep => "sleep",
        Command::Restart => "restart",
        Command::ShutDown => "shut down",
        Command::Lock => "lock",
        Command::StartTimer { .. } => "start timer",
        Command::CancelTimer => "cancel timer",
        Command::SetVolume { .. } => "volume",
        Command::SetMuted { .. } => "mute",
        Command::PlayPause => "play/pause",
        Command::NextTrack => "next track",
        Command::PreviousTrack => "previous track",
        Command::SetOutput { .. } => "sound output",
        Command::SetProjection { .. } => "projection",
        Command::SetLights { .. } => "lights",
        Command::SetScale { .. } => "display scale",
        Command::KeepScale => "keep display scale",
        Command::KeepShape { .. } => "keep monitor shape",
        Command::SetBlack { .. } => "black screens",
        Command::SetTvMode { .. } => "TV mode",
        Command::SetTvSettings { .. } => "TV mode settings",
        Command::SetPhoneAudioPaused { .. } => "phone audio",
        Command::SetAppVolume { .. } => "app volume",
        Command::SetAppMuted { .. } => "app mute",
        Command::SetMicVolume { .. } => "microphone level",
        Command::SetMicMuted { .. } => "microphone mute",
        Command::OpenApp { .. } => "open an app",
    }
}

fn info(shared: &Shared, reached: Ipv4Addr) -> PcInfo {
    let mut away = shared.handler.away_addresses();
    away.truncate(MAX_AWAY);
    PcInfo { protocol: PROTOCOL, pc_name: shared.handler.pc_name(), wake: shared.handler.wake_targets(reached), away }
}

/// What a QR code says, with a new secret in it. It does not work yet.
fn code(shared: &Shared, addresses: Vec<Ipv4Addr>) -> Result<PairCode, String> {
    let secret = pairing::new_secret()?;
    Ok(PairCode { pc: shared.pc, secret, port: shared.port, addresses, pc_name: shared.handler.pc_name() })
}

/// A code for `phone`, which is paired, to show to another device.
fn invite(shared: &Shared, id: u64, phone: Fingerprint, away: bool) -> Result<PairCode, InviteNo> {
    if !shared.handler.may_invite() {
        return Err(InviteNo::Unavailable);
    }
    // A stolen phone must be brought home first, and the new device pairs there only.
    if away {
        return Err(InviteNo::Away);
    }
    if lock(&shared.store).is_full() {
        return Err(InviteNo::Full);
    }
    let addresses = shared.handler.invite_addresses();
    if addresses.is_empty() {
        return Err(InviteNo::Unavailable);
    }
    let code = code(shared, addresses).map_err(|_| InviteNo::Unavailable)?;
    shared.door.open_for(phone, id, code.secret.clone(), Instant::now())?;
    log::info!("link: a paired phone shows a pairing code");
    Ok(code)
}

fn pair(
    shared: &Shared,
    id: u64,
    phone: Fingerprint,
    secret: &str,
    name: &str,
    gone: &dyn Fn() -> bool,
) -> Result<(), Refusal> {
    let (by, _at_pc) = shared.door.claim(secret, Instant::now()).map_err(|no| match no {
        Claim::Wrong => {
            log::warn!("link: wrong pairing secret");
            Refusal::BadCode
        }
        _ => Refusal::CodeExpired,
    })?;
    let settle = |became| {
        if let By::Phone { code, .. } = by {
            shared.door.settle(code, became);
        }
    };
    let name = clean_name(name);
    if lock(&shared.store).is_full_for(phone) {
        log::warn!("link: no room for another device");
        settle(Err(InviteEnd::Full));
        return Err(Refusal::Declined);
    }
    let asking = |yes: bool| {
        if let Some(l) = lock(&shared.live).iter_mut().find(|l| l.id == id) {
            l.asking = yes;
        }
    };
    asking(true);
    let becomes = lock(&shared.store).becomes(phone, &name);
    // Whoever showed the code is asked, and nobody else.
    let allowed = match by {
        By::Pc => shared.handler.approve_pairing_as(&name, becomes.as_deref()),
        By::Phone { code, .. } => shared.door.ask(code, &name, becomes.as_deref(), ANSWER_TIME, gone),
    };
    asking(false);
    if !allowed || shared.stop.load(Ordering::SeqCst) {
        log::info!("link: pairing was not allowed {}", if by == By::Pc { "at the PC" } else { "on the phone" });
        settle(Err(InviteEnd::Declined));
        return Err(Refusal::Declined);
    }
    let added_by = match by {
        By::Pc => None,
        By::Phone { phone: by, .. } => {
            let adder = lock(&shared.store).adder(by);
            if adder.is_none() {
                log::warn!("link: the phone that let another in was removed");
                settle(Err(InviteEnd::Failed));
                return Err(Refusal::Declined);
            }
            adder
        }
    };
    let paired_at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let entry = PairedPhone { fingerprint: phone, name: name.clone(), paired_at, own: None, added_by };
    PhoneStore::add(&shared.store, entry).map_err(|e| {
        log::error!("link: pairing not saved: {}", e.kind());
        settle(Err(InviteEnd::Failed));
        Refusal::Command(CommandError::Failed)
    })?;
    let shown = lock(&shared.store).phones().iter().find(|p| p.fingerprint == phone).map(|p| p.name.clone());
    settle(Ok(shown.unwrap_or(name)));
    log::info!("link: a phone was paired{}", if by == By::Pc { "" } else { " with a paired phone" });
    if by != By::Pc {
        // Nobody at the PC was there for it: its list shows it at once, connected or not.
        shared.handler.phones_changed();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([192, 168, 1, n])
    }

    #[test]
    fn only_tailscale_to_our_own_tailscale_address() {
        let ours = vec!["100.101.102.103".to_string(), "pc.example.ts.net".to_string()];
        let ip = |a: &str| a.parse::<IpAddr>().unwrap();
        assert!(over_tailscale(ip("100.64.1.2"), ip("100.101.102.103"), &ours));
        // A carrier's address, or one reaching another of the PC's addresses.
        assert!(!over_tailscale(ip("100.64.1.2"), ip("192.168.1.10"), &ours));
        assert!(!over_tailscale(ip("100.64.1.2"), ip("100.101.102.103"), &[]));
        assert!(!over_tailscale(ip("8.8.8.8"), ip("100.101.102.103"), &ours));
    }

    struct Pc;

    impl Handler for Pc {
        fn state(&self) -> State {
            State::default()
        }
        fn run(&self, _: &Command) -> Result<(), CommandError> {
            Ok(())
        }
        fn pc_name(&self) -> String {
            "My-PC".into()
        }
        fn wake_targets(&self, _: Ipv4Addr) -> Vec<WakeTarget> {
            Vec::new()
        }
        fn approve_pairing(&self, _: &str) -> bool {
            false
        }
        fn may_invite(&self) -> bool {
            true
        }
        fn invite_addresses(&self) -> Vec<Ipv4Addr> {
            vec![Ipv4Addr::new(192, 168, 1, 10)]
        }
    }

    /// What is worked out for a connection over Tailscale, which a test cannot make.
    #[test]
    fn a_phone_that_is_not_at_home_gets_no_code() {
        let dir = tempfile::tempdir().unwrap();
        let phone = Fingerprint([1; 32]);
        let shared = Shared {
            handler: Arc::new(Pc),
            store: Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json")))),
            door: Door::default(),
            port: 5,
            live: Mutex::default(),
            input_gate: RwLock::new(()),
            stop: AtomicBool::new(false),
            pc: Fingerprint([9; 32]),
        };
        assert_eq!(state_for(&shared, phone, true).invite, Some(false));
        assert_eq!(invite(&shared, 1, phone, true).unwrap_err(), InviteNo::Away);
        // Nothing was opened, and it does not count as one of its codes.
        assert_eq!(shared.door.wait(1, Duration::ZERO, &|| false), over_by(InviteEnd::Replaced));
        assert_eq!(state_for(&shared, phone, false).invite, Some(true));
        for _ in 0..5 {
            let code = invite(&shared, 1, phone, false).unwrap();
            assert_eq!((code.port, code.addresses, code.pc_name.as_str()), (5, Pc.invite_addresses(), "My-PC"));
        }
        // And this is what tells the two apart.
        let ip = |a: &str| a.parse::<IpAddr>().unwrap();
        assert!(discovery::is_local(ip("192.168.1.20")) && !discovery::is_local(ip("100.64.1.2")));
    }

    /// The same for the camera: the address of the caller cannot be made up in a test.
    #[test]
    fn the_camera_is_for_home() {
        struct Nothing;
        impl CameraSink for Nothing {
            fn take(&mut self, _: camera::Packet) -> bool {
                true
            }
            fn say(&mut self) -> Option<Vec<u8>> {
                None
            }
        }
        struct Takes;
        impl Handler for Takes {
            fn state(&self) -> State {
                State::default()
            }
            fn run(&self, _: &Command) -> Result<(), CommandError> {
                Ok(())
            }
            fn pc_name(&self) -> String {
                "My-PC".into()
            }
            fn wake_targets(&self, _: Ipv4Addr) -> Vec<WakeTarget> {
                Vec::new()
            }
            fn approve_pairing(&self, _: &str) -> bool {
                false
            }
            fn camera(&self, _: Fingerprint, _: u64) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
                Ok((CameraInfo::new(camera::LensId::new("0").unwrap(), 720), Box::new(Nothing)))
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let shared = |handler: Arc<dyn Handler>| Shared {
            handler,
            store: Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json")))),
            door: Door::default(),
            port: 5,
            live: Mutex::default(),
            input_gate: RwLock::new(()),
            stop: AtomicBool::new(false),
            pc: Fingerprint([9; 32]),
        };
        let phone = Fingerprint([1; 32]);
        let takes = shared(Arc::new(Takes));
        assert_eq!(camera_for(&takes, phone, 7, true).err(), Some(NoCamera::Home));
        assert_eq!(camera_for(&takes, phone, 0, false).err(), Some(NoCamera::Gone));
        assert!(camera_for(&takes, phone, 7, false).is_ok());
        // Nor is a photo taken from elsewhere, nor one that nobody has asked for.
        let photo = |call, total, away| photo_for(&takes, phone, (call, 1), total, away).err();
        assert_eq!(photo(7, 9, true), Some(NoCamera::Home));
        let most = photo::MAX_PHOTO;
        assert_eq!([photo(0, 9, false), photo(7, 0, false), photo(7, most + 1, false)], [Some(NoCamera::Gone); 3]);
        assert_eq!(photo(7, most, false), Some(NoCamera::Off));
        // A PC that has no camera says so.
        assert_eq!(camera_for(&shared(Arc::new(Pc)), phone, 7, false).err(), Some(NoCamera::Off));

        // And nobody away is called, nor with the switch off, nor an older phone.
        let ask = |on, away| WaitAsk {
            downloads: None,
            seen: 0,
            paused: None,
            camera: Some(CameraReady { on, ..CameraReady::default() }),
            away,
        };
        assert!(may_call(&ask(true, false)));
        assert!(!may_call(&ask(true, true)) && !may_call(&ask(false, false)));
        assert!(!may_call(&WaitAsk { camera: None, ..ask(true, false) }));
    }

    fn over_by(why: InviteEnd) -> crate::types::InviteNow {
        crate::types::InviteNow::Over { why }
    }

    #[test]
    fn a_greedy_address_only_pushes_out_itself() {
        let waiting: Vec<_> = (1..=4).map(|i| (i, ip(66))).chain([(5, ip(10))]).collect();
        assert_eq!(victim(&waiting, ip(66)), Some(1));
        assert_eq!(victim(&waiting, ip(10)), None);
    }

    #[test]
    fn when_full_the_busiest_address_loses_its_oldest() {
        let mut waiting: Vec<(u64, IpAddr)> = vec![(1, ip(10))];
        for i in 2..=MAX_WAITING as u64 {
            waiting.push((i, ip(20 + (i % 8) as u8)));
        }
        let gone = victim(&waiting, ip(200)).unwrap();
        assert_ne!(gone, 1, "the lone connection stays");
    }
}
