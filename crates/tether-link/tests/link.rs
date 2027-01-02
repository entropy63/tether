//! The phone side against the PC side over real sockets on this machine, with a
//! fake PC: nothing sleeps, shuts down or changes.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tether_link::client::{self, is_away_address, LinkError, Ways};
use tether_link::screen::{
    self, End, ListedSize, Over, Packet, Screen, ScreenAsk, ScreenInfo, ScreenNo, ScreenSizes, ScreenSource, ShapeNow,
};
use tether_link::server::{Handler, Server, ServerOptions};
use tether_link::types::{
    AppEntry, AppIcon, AppList, Blocked, InputEvent, Key, MediaAction, Mic, Mixer, MixerApp, MouseButton, PhoneMedia,
    Request, Response, Stats, MAX_APPS, MAX_APP_NAME, MAX_ICONS, MAX_ICON_PNG, MAX_INPUT_EVENTS,
};
use tether_link::{Command, CommandError, Fingerprint, Identity, PairCode, PhoneStore, Session, State, WakeTarget};

#[derive(Default)]
struct FakePc {
    ran: Mutex<Vec<Command>>,
    /// The names the person at the PC was asked about.
    asked: Mutex<Vec<String>>,
    synced: Mutex<Vec<Fingerprint>>,
    inputs: Mutex<Vec<InputEvent>>,
    input_ended: Mutex<Vec<Fingerprint>>,
    connections: Mutex<Vec<u64>>,
    ring: Mutex<Option<u64>>,
    media: Mutex<Vec<PhoneMedia>>,
    /// Set when a held media wait sees that its phone has closed.
    left: std::sync::atomic::AtomicBool,
    /// What the watching phone sent back.
    told: Arc<Mutex<Vec<u8>>>,
    /// "Stop" at the PC.
    stop_screen: Arc<std::sync::atomic::AtomicBool>,
    /// Set when the capture was dropped.
    screen_closed: Arc<std::sync::atomic::AtomicBool>,
    /// Why it was, when it was not the PC that ended it.
    screen_over: Arc<Mutex<Vec<Over>>>,
    /// The Start menu; `None`: this phone may not open apps.
    apps: Mutex<Option<AppList>>,
    /// How large each app's picture is, in base64 characters.
    icon_size: Mutex<usize>,
}

/// One picture for every one the phone says it has shown, two to begin with.
struct FakeScreen {
    credit: u32,
    n: u8,
    told: Arc<Mutex<Vec<u8>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    closed: Arc<std::sync::atomic::AtomicBool>,
    over: Arc<Mutex<Vec<Over>>>,
}

impl ScreenSource for FakeScreen {
    fn info(&self) -> ScreenInfo {
        let main = Screen { id: 0, name: "Main screen".into(), width: 2560, height: 1440, primary: true, x: 0, y: 0 };
        ScreenInfo { screens: vec![main], screen: 0, width: 1280, height: 720, fps: 30, shape: None, trial_left: None }
    }
    fn next(&mut self, wait: Duration) -> Option<Packet> {
        if self.stop.load(std::sync::atomic::Ordering::SeqCst) {
            return Some(Packet::End(End::Stopped));
        }
        if self.credit == 0 {
            std::thread::sleep(wait);
            return None;
        }
        self.credit -= 1;
        self.n += 1;
        Some(Packet::Video { key: self.n == 1, data: vec![self.n; 70_000] })
    }
    fn told(&mut self, byte: u8) {
        self.told.lock().unwrap().push(byte);
        if byte == screen::SHOWN {
            self.credit += 1;
        }
    }
    fn over(&mut self, how: Over) {
        self.over.lock().unwrap().push(how);
    }
}

impl Drop for FakeScreen {
    fn drop(&mut self) {
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Handler for FakePc {
    fn screen(&self, _phone: Fingerprint, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        if ask.height == 1080 {
            return Err(ScreenNo::Off);
        }
        Ok(Box::new(FakeScreen {
            credit: 2,
            n: 0,
            told: self.told.clone(),
            stop: self.stop_screen.clone(),
            over: self.screen_over.clone(),
            closed: self.screen_closed.clone(),
        }))
    }
    fn state(&self) -> State {
        let volume = self.ran.lock().unwrap().iter().rev().find_map(|c| match c {
            Command::SetVolume { percent } => Some(*percent),
            _ => None,
        });
        State { volume: Some(volume.unwrap_or(50)), ..State::default() }
    }
    fn run(&self, command: &Command) -> Result<(), CommandError> {
        if matches!(command, Command::SetLights { .. }) {
            return Err(CommandError::Unavailable);
        }
        self.ran.lock().unwrap().push(command.clone());
        Ok(())
    }
    fn approve_pairing(&self, name: &str) -> bool {
        self.asked.lock().unwrap().push(name.into());
        name != "not this one"
    }
    fn sync(&self, phone: Fingerprint, body: Value) -> Option<Value> {
        if body == json!("no sync") {
            return None;
        }
        // Longer than a normal reply may take.
        if body == json!("wait") {
            std::thread::sleep(Duration::from_secs(9));
        }
        self.synced.lock().unwrap().push(phone);
        Some(json!({ "echo": body }))
    }
    fn input(
        &self,
        _phone: Fingerprint,
        connection: u64,
        events: &[InputEvent],
    ) -> Result<Option<Blocked>, CommandError> {
        self.connections.lock().unwrap().push(connection);
        self.inputs.lock().unwrap().extend_from_slice(events);
        Ok(events.iter().any(|e| matches!(e, InputEvent::Key { key: Key::Escape })).then_some(Blocked::LockScreen))
    }
    fn input_ended(&self, phone: Fingerprint, connection: u64) {
        assert_eq!(self.connections.lock().unwrap().last(), Some(&connection));
        self.input_ended.lock().unwrap().push(phone);
    }
    fn stats(&self) -> Option<Stats> {
        Some(Stats { cpu_percent: Some(12), disk_name: Some("C:".into()), ..Stats::default() })
    }
    fn ringing(&self, _phone: Fingerprint) -> Option<u64> {
        *self.ring.lock().unwrap()
    }
    fn wait_ring(&self, _phone: Fingerprint, seen: u64, timeout: Duration) -> Option<Option<u64>> {
        let until = std::time::Instant::now() + timeout;
        loop {
            let ring = self.ring.lock().unwrap().filter(|id| *id != seen);
            if ring.is_some() || std::time::Instant::now() >= until {
                return Some(ring);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn media_report(&self, _phone: Fingerprint, media: PhoneMedia) -> bool {
        self.media.lock().unwrap().push(media);
        true
    }
    fn media_wait(&self, _phone: Fingerprint, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<Vec<MediaAction>> {
        // A long wait is held until the phone closes.
        if timeout > Duration::from_secs(60) {
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while std::time::Instant::now() < until && !gone() {
                std::thread::sleep(Duration::from_millis(20));
            }
            self.left.store(gone(), std::sync::atomic::Ordering::SeqCst);
            return Some(Vec::new());
        }
        Some(vec![
            MediaAction::PlayPause,
            MediaAction::SetVolume { percent: 35 },
            MediaAction::SetMuted { muted: true },
        ])
    }
    fn mixer_wait(
        &self,
        _phone: Fingerprint,
        seen: u64,
        _timeout: Duration,
        _gone: &dyn Fn() -> bool,
    ) -> Option<Option<Mixer>> {
        let app = |name: &str| MixerApp { id: "a1".into(), name: name.into(), volume: 80, ..MixerApp::default() };
        Some((seen != 7).then(|| Mixer { rev: 7, apps: vec![app("Spotify\n\u{202e}")] }))
    }
    fn apps(&self, _phone: Fingerprint, seen: u64) -> Option<Option<AppList>> {
        self.apps.lock().unwrap().clone().map(|list| (list.rev != seen).then_some(list))
    }
    fn app_icons(&self, _phone: Fingerprint, ids: &[String]) -> Option<Vec<AppIcon>> {
        let list = self.apps.lock().unwrap().clone()?;
        let png = "A".repeat(*self.icon_size.lock().unwrap());
        let icon = |id: &String| list.apps.iter().any(|a| a.id == *id).then(|| png.clone());
        Some(ids.iter().map(|id| AppIcon { id: id.clone(), png: icon(id) }).collect())
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        vec![WakeTarget { mac: "aa:bb:cc:dd:ee:ff".into(), broadcast: "192.168.1.255".into() }]
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    pc: Arc<FakePc>,
    store: Arc<Mutex<PhoneStore>>,
    server: Server,
    identity: Identity,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(FakePc::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store.clone(), pc.clone()).unwrap();
    Rig { _dir: dir, pc, store, server, identity }
}

impl Rig {
    fn code(&self) -> PairCode {
        self.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap()
    }
    fn address(&self) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, self.server.port()))
    }
}

#[test]
fn pair_then_control() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "Galaxy S23 Ultra").unwrap();
    assert_eq!(record.name, "Test-PC");
    assert_eq!(record.wake[0].mac, "aa:bb:cc:dd:ee:ff");
    assert_eq!(rig.store.lock().unwrap().phones()[0].name, "Galaxy S23 Ultra");

    let mut session = Session::open(&phone, &record).unwrap();
    assert_eq!(session.info().unwrap().pc_name, "Test-PC");
    assert_eq!(session.run(Command::SetVolume { percent: 30 }).unwrap().volume, Some(30));
    assert_eq!(session.state().unwrap().volume, Some(30));
    session.run(Command::Lock).unwrap();
    assert_eq!(*rig.pc.ran.lock().unwrap(), vec![Command::SetVolume { percent: 30 }, Command::Lock]);
}

#[test]
fn an_unpaired_phone_can_do_nothing() {
    let rig = rig();
    let stranger = Identity::generate().unwrap();
    for request in [Request::Hello, Request::GetState, Request::Run { command: Command::ShutDown }] {
        let mut session = Session::connect(&stranger, rig.identity.fingerprint(), rig.address()).unwrap();
        assert_eq!(session.request(request).unwrap_err(), LinkError::NotPaired);
        // and the connection is closed, not left open for guessing
        assert_eq!(session.state().unwrap_err(), LinkError::Unreachable);
    }
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn a_ninth_device_is_refused_without_a_question() {
    let rig = rig();
    let devices: Vec<Identity> = (0..9).map(|_| Identity::generate().unwrap()).collect();
    for (n, device) in devices[..8].iter().enumerate() {
        client::pair(device, &rig.code().to_text(), &format!("Device {n}")).unwrap();
    }
    let refused = client::pair(&devices[8], &rig.code().to_text(), "Ninth").unwrap_err();
    assert!(matches!(refused, LinkError::Declined), "{refused:?}");
    assert_eq!(rig.pc.asked.lock().unwrap().len(), 8);
    assert!(rig.store.lock().unwrap().is_paired(devices[0].fingerprint()));
    // One of the eight that lost its record of this PC can pair again.
    client::pair(&devices[3], &rig.code().to_text(), "Device 3").unwrap();
}

#[test]
fn pairing_needs_a_shown_code_and_the_right_secret() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let pair = |secret: &str| {
        let mut s = Session::connect(&phone, rig.identity.fingerprint(), rig.address()).unwrap();
        s.request(Request::Pair { secret: secret.into(), name: "x".into() }).map(|_| ())
    };
    // no code shown
    assert_eq!(pair("anything").unwrap_err(), LinkError::CodeExpired);
    let code = rig.code();
    assert_eq!(pair("wrong").unwrap_err(), LinkError::BadCode);
    rig.server.close_pairing();
    assert_eq!(pair(&code.secret).unwrap_err(), LinkError::CodeExpired);
    assert!(rig.store.lock().unwrap().phones().is_empty());
}

#[test]
fn a_code_works_once() {
    let rig = rig();
    let text = rig.code().to_text();
    client::pair(&Identity::generate().unwrap(), &text, "first").unwrap();
    let second = client::pair(&Identity::generate().unwrap(), &text, "second");
    assert_eq!(second.unwrap_err(), LinkError::CodeExpired);
    assert_eq!(rig.store.lock().unwrap().phones().len(), 1);
}

#[test]
fn the_person_at_the_pc_can_say_no() {
    let rig = rig();
    let text = rig.code().to_text();
    let phone = Identity::generate().unwrap();
    assert_eq!(client::pair(&phone, &text, "not this one").unwrap_err(), LinkError::Declined);
    assert!(rig.store.lock().unwrap().phones().is_empty());
    // the code is used up all the same
    assert_eq!(client::pair(&phone, &text, "x").unwrap_err(), LinkError::CodeExpired);
}

#[test]
fn a_trickling_caller_is_cut_off() {
    let rig = rig();
    let mut slow = TcpStream::connect(rig.address()).unwrap();
    // The start of a TLS record, one byte at a time, for longer than the limit.
    let started = std::time::Instant::now();
    let mut bytes = [0x16u8, 0x03, 0x01, 0x40, 0x00].into_iter().chain(std::iter::repeat(0));
    let cut = loop {
        std::thread::sleep(Duration::from_secs(1));
        if slow.write_all(&[bytes.next().unwrap()]).is_err() {
            break true;
        }
        if started.elapsed() > Duration::from_secs(16) {
            break false;
        }
    };
    assert!(cut, "still connected after {:?}", started.elapsed());
}

#[test]
fn the_phone_refuses_a_different_pc() {
    let rig = rig();
    let other = Identity::generate().unwrap();
    let phone = Identity::generate().unwrap();
    let result = Session::connect(&phone, other.fingerprint(), rig.address());
    assert_eq!(result.err(), Some(LinkError::WrongPc));
}

#[test]
fn removing_a_phone_cuts_it_off_at_once() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    session.state().unwrap();
    assert!(rig.server.is_connected(phone.fingerprint()));
    assert!(rig.server.remove_phone(phone.fingerprint()).unwrap());
    assert!(session.run(Command::Sleep).is_err());
    let mut again = Session::open(&phone, &record).unwrap();
    assert_eq!(again.state().unwrap_err(), LinkError::NotPaired);
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn out_of_range_and_unavailable_commands_are_refused() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    let invalid = LinkError::Command(CommandError::Invalid);
    assert_eq!(session.run(Command::SetVolume { percent: 101 }).unwrap_err(), invalid);
    assert_eq!(session.run(Command::SetMicVolume { percent: 101 }).unwrap_err(), invalid);
    let zero = Command::StartTimer { minutes: 0, then: tether_link::TimerAction::Sleep };
    assert_eq!(session.run(zero).unwrap_err(), invalid);
    assert_eq!(
        session.run(Command::SetLights { on: true }).unwrap_err(),
        LinkError::Command(CommandError::Unavailable)
    );
    // a refused command does not end the connection
    session.state().unwrap();
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn text_that_is_not_tls_gets_nothing_and_the_server_carries_on() {
    let rig = rig();
    let mut raw = TcpStream::connect(rig.address()).unwrap();
    raw.write_all(b"GET /shutdown HTTP/1.1\r\n\r\n").unwrap();
    raw.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut got = Vec::new();
    let _ = raw.read_to_end(&mut got);
    assert!(got.len() < 16, "at most a TLS alert");
    let phone = Identity::generate().unwrap();
    client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn idle_strangers_cannot_lock_the_paired_phone_out() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let _strangers: Vec<_> = (0..20).map(|_| TcpStream::connect(rig.address()).unwrap()).collect();
    let mut session = Session::open(&phone, &record).unwrap();
    session.state().unwrap();
}

#[test]
fn discovery_finds_a_pc_that_moved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let discovery_port = 40000 + (std::process::id() % 20000) as u16;
    let options = ServerOptions { port: 0, discovery_port, loopback_only: true };
    let server = Server::start(options, &identity, store, Arc::new(FakePc::default())).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let mut record = client::pair(&phone, &code.to_text(), "p").unwrap();
    // The stored address and port are now wrong.
    record.port = 1;
    record.last = Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 1)));
    let mut session = Session::open_via(&phone, &record, Ways::HOME, &[Ipv4Addr::LOCALHOST], discovery_port).unwrap();
    assert_eq!(session.address.port(), server.port());
    session.state().unwrap();
}

#[test]
fn a_repeated_message_number_is_refused() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    session.run(Command::Lock).unwrap();
    session.repeat_last_number();
    assert_eq!(session.run(Command::Lock).unwrap_err(), LinkError::Protocol);
    assert_eq!(rig.pc.ran.lock().unwrap().len(), 1);
}

#[test]
fn a_paired_phone_can_sync_and_wait_for_the_answer() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    let answer = session.sync(json!({ "since": 4 }), Duration::ZERO).unwrap();
    assert_eq!(answer, json!({ "echo": { "since": 4 } }));
    let held = session.sync(json!("wait"), Duration::from_secs(5)).unwrap();
    assert_eq!(held, json!({ "echo": "wait" }));
    let none = session.sync(json!("no sync"), Duration::ZERO);
    assert_eq!(none.unwrap_err(), LinkError::Command(CommandError::Unavailable));
    // and the connection still works
    session.state().unwrap();
    assert_eq!(*rig.pc.synced.lock().unwrap(), vec![phone.fingerprint(); 2]);
}

#[test]
fn an_unpaired_phone_cannot_sync() {
    let rig = rig();
    let stranger = Identity::generate().unwrap();
    let mut session = Session::connect(&stranger, rig.identity.fingerprint(), rig.address()).unwrap();
    assert_eq!(session.sync(json!({}), Duration::ZERO).unwrap_err(), LinkError::NotPaired);
    assert!(rig.pc.synced.lock().unwrap().is_empty());
}

#[test]
fn what_is_synced_never_shows_in_debug_text() {
    let request = Request::Sync { body: json!("hunter2") };
    let response = Response::Sync { body: json!("hunter2") };
    assert_eq!(format!("{request:?} {response:?}"), "Sync Sync");
}

#[test]
fn dropping_the_server_stops_listening() {
    let rig = rig();
    let address = rig.address();
    drop(rig.server);
    let after = TcpStream::connect_timeout(&address, Duration::from_millis(500));
    assert!(after.is_err());
}

fn paired(rig: &Rig) -> (Identity, client::PcRecord) {
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "phone").unwrap();
    (phone, record)
}

fn until(what: impl Fn() -> bool) -> bool {
    (0..100).any(|_| {
        what() || {
            std::thread::sleep(Duration::from_millis(50));
            false
        }
    })
}

#[test]
fn input_reaches_the_pc_and_ends_with_the_connection() {
    let rig = rig();
    let (phone, record) = paired(&rig);
    let mut other = Session::open(&phone, &record).unwrap();
    other.info().unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    let events = vec![
        InputEvent::Move { dx: 4, dy: -2, over: None },
        InputEvent::Button { button: MouseButton::Left, down: true },
        InputEvent::Text { text: "Sample ١٢ مرحبا 👋".into() },
    ];
    assert_eq!(session.input(events.clone()).unwrap(), None);
    assert_eq!(session.input(Vec::new()).unwrap(), None);
    assert_eq!(session.input(vec![InputEvent::Key { key: Key::Escape }]).unwrap(), Some(Blocked::LockScreen));
    assert_eq!(rig.pc.inputs.lock().unwrap()[..3], events[..]);
    // A connection that never sent input ends without a word about it.
    drop(other);
    assert!(rig.pc.input_ended.lock().unwrap().is_empty());
    drop(session);
    assert!(until(|| *rig.pc.input_ended.lock().unwrap() == [phone.fingerprint()]));
}

#[test]
fn removing_a_phone_ends_its_input() {
    let rig = rig();
    let (phone, record) = paired(&rig);
    let mut session = Session::open(&phone, &record).unwrap();
    session.input(vec![InputEvent::Button { button: MouseButton::Left, down: true }]).unwrap();
    rig.server.remove_phone(phone.fingerprint()).unwrap();
    assert_eq!(
        session.input(vec![InputEvent::Click { button: MouseButton::Left }]).unwrap_err(),
        LinkError::Unreachable
    );
    assert_eq!(rig.pc.inputs.lock().unwrap().len(), 1, "nothing gets in after the removal");
    // Windows does not wake a read that is already waiting when the socket is shut
    // down, so the connection is over once the phone lets go of it.
    drop(session);
    assert!(until(|| *rig.pc.input_ended.lock().unwrap() == [phone.fingerprint()]));
}

#[test]
fn bad_replayed_and_unpaired_input_is_refused() {
    let rig = rig();
    let (phone, record) = paired(&rig);
    let mut session = Session::open(&phone, &record).unwrap();
    for bad in [
        vec![InputEvent::Move { dx: 100_000, dy: 0, over: None }],
        vec![InputEvent::Move { dx: i32::MIN, dy: 0, over: None }],
        vec![InputEvent::Move { dx: 1, dy: 0, over: Some(1_001) }],
        vec![InputEvent::Scroll { dy: -100_000 }],
        vec![InputEvent::Text { text: "a\nb".into() }],
        vec![InputEvent::Text { text: "\u{1b}[2J".into() }],
        vec![InputEvent::Text { text: String::new() }],
        vec![InputEvent::Text { text: "x".repeat(600) }],
        vec![InputEvent::Text { text: "x".repeat(300) }, InputEvent::Text { text: "y".repeat(300) }],
        vec![InputEvent::Move { dx: 1, dy: 1, over: None }; MAX_INPUT_EVENTS + 1],
    ] {
        assert_eq!(session.input(bad).unwrap_err(), LinkError::Command(CommandError::Invalid));
    }
    assert!(rig.pc.inputs.lock().unwrap().is_empty());

    session.input(vec![InputEvent::Click { button: MouseButton::Left }]).unwrap();
    session.repeat_last_number();
    let again = session.input(vec![InputEvent::Click { button: MouseButton::Left }]);
    assert_eq!(again.unwrap_err(), LinkError::Protocol);
    assert_eq!(rig.pc.inputs.lock().unwrap().len(), 1);

    let stranger = Identity::generate().unwrap();
    let mut session = Session::connect(&stranger, rig.identity.fingerprint(), rig.address()).unwrap();
    let typed = session.input(vec![InputEvent::Text { text: "no".into() }]);
    assert_eq!(typed.unwrap_err(), LinkError::NotPaired);
    assert_eq!(rig.pc.inputs.lock().unwrap().len(), 1);
}

#[test]
fn stats_are_read_when_asked() {
    let rig = rig();
    let (phone, record) = paired(&rig);
    let mut session = Session::open(&phone, &record).unwrap();
    assert_eq!(session.stats().unwrap().cpu_percent, Some(12));
}

#[test]
fn a_call_reaches_a_waiting_phone_once() {
    let rig = rig();
    let (phone, record) = paired(&rig);
    let mut session = Session::open(&phone, &record).unwrap();
    assert_eq!(session.wait(0, 0).unwrap(), None);
    assert_eq!(session.state().unwrap().ring, None);
    let pc = rig.pc.clone();
    let later = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        *pc.ring.lock().unwrap() = Some(7);
    });
    assert_eq!(session.wait(30, 0).unwrap(), Some(7));
    later.join().unwrap();
    assert_eq!(session.state().unwrap().ring, Some(7));
    // Already rung for this one.
    assert_eq!(session.wait(0, 7).unwrap(), None);
}

#[test]
fn what_was_typed_is_never_printed() {
    let event = InputEvent::Text { text: "hunter2".into() };
    let request = Request::Input { events: vec![event.clone()] };
    assert!(!format!("{event:?} {request:?}").contains("hunter2"));
}

fn connected(rig: &Rig) -> Session {
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "Galaxy S23 Ultra").unwrap();
    Session::open(&phone, &record).unwrap()
}

#[test]
fn the_phones_sound_is_reported_and_controlled() {
    let rig = rig();
    let mut session = connected(&rig);
    let media = PhoneMedia { volume: 40, muted: false, playing: true };
    session.media_report(media).unwrap();
    assert_eq!(*rig.pc.media.lock().unwrap(), vec![media]);
    assert_eq!(
        session.media_wait(5).unwrap(),
        vec![MediaAction::PlayPause, MediaAction::SetVolume { percent: 35 }, MediaAction::SetMuted { muted: true }]
    );
    // Out of bounds is refused and not handed on.
    let loud = PhoneMedia { volume: 101, ..media };
    assert_eq!(session.media_report(loud).unwrap_err(), LinkError::Command(CommandError::Invalid));
    assert_eq!(rig.pc.media.lock().unwrap().len(), 1);
}

#[test]
fn the_mixer_is_listed_and_changed() {
    let rig = rig();
    let mut session = connected(&rig);
    let mixer = session.mixer_wait(5, 0).unwrap().unwrap();
    assert_eq!((mixer.rev, mixer.apps.len()), (7, 1));
    // A name from the PC is made fit to show.
    assert_eq!(mixer.apps[0].name, "Spotify");
    assert_eq!(session.mixer_wait(5, 7).unwrap(), None);

    session.run(Command::SetAppVolume { id: "a1".into(), percent: 40 }).unwrap();
    session.run(Command::SetAppMuted { id: "a1".into(), muted: true }).unwrap();
    for bad in [
        Command::SetAppVolume { id: String::new(), percent: 40 },
        Command::SetAppVolume { id: "a1".into(), percent: 101 },
        Command::SetAppMuted { id: "x".repeat(201), muted: true },
    ] {
        assert_eq!(session.run(bad).unwrap_err(), LinkError::Command(CommandError::Invalid));
    }
    assert_eq!(rig.pc.ran.lock().unwrap().len(), 2);
}

#[test]
fn old_and_new_understand_each_other() {
    // An older PC says nothing about the new things, which reads as "cannot".
    let old: State = serde_json::from_str(r#"{"volume":50,"input":true}"#).unwrap();
    assert!(!old.phone_sound && !old.mixer && !old.smooth && !old.middle && !old.p1440);
    let new = serde_json::to_value(State { smooth: true, middle: true, p1440: true, ..State::default() }).unwrap();
    assert!([&new["smooth"], &new["middle"], &new["p1440"]].iter().all(|v| **v == json!(true)));
    // A move says how long it took only when it is asked to; the names are the phone's too.
    for (said, event) in [
        (json!({"do": "move", "dx": 1, "dy": 2}), InputEvent::Move { dx: 1, dy: 2, over: None }),
        (json!({"do": "move", "dx": 1, "dy": 2, "over": 180}), InputEvent::Move { dx: 1, dy: 2, over: Some(180) }),
        (json!({"do": "click", "button": "middle"}), InputEvent::Click { button: MouseButton::Middle }),
    ] {
        assert_eq!(serde_json::to_value(&event).unwrap(), said);
        assert!(serde_json::from_value::<InputEvent>(said).unwrap() == event);
    }
    // A newer PC may know actions this phone does not: they are passed over.
    let newer: Response =
        serde_json::from_str(r#"{"type":"media","actions":[{"do":"seek","secs":5},{"do":"next"}]}"#).unwrap();
    assert_eq!(newer, Response::Media { actions: vec![MediaAction::Unknown, MediaAction::Next] });
}

#[test]
fn the_microphone_goes_over_under_these_names() {
    for (said, command) in [
        (json!({"do": "set_mic_volume", "percent": 40}), Command::SetMicVolume { percent: 40 }),
        (json!({"do": "set_mic_muted", "muted": true}), Command::SetMicMuted { muted: true }),
    ] {
        assert_eq!(serde_json::to_value(&command).unwrap(), said);
        assert_eq!(serde_json::from_value::<Command>(said).unwrap(), command);
    }
    for (said, mic) in
        [(json!({"volume": 70, "muted": false}), Some(Mic { volume: 70, muted: false })), (json!(null), None)]
    {
        let state = State { mic, ..State::default() };
        let sent = serde_json::to_value(&state).unwrap();
        assert_eq!(sent["mic"], said);
        assert_eq!(serde_json::from_value::<State>(sent).unwrap(), state);
    }
    // An older PC does not speak of it, nor of the shape of a tablet that stands.
    let older = r#"{"volume":50,"match_shape":true}"#;
    assert_eq!(serde_json::from_str::<State>(older).unwrap().match_upright, None);
    assert_eq!(serde_json::from_str::<State>(r#"{"volume":50}"#).unwrap().mic, None);
    assert!(Command::SetMicVolume { percent: 100 }.is_valid());
    assert!(!Command::SetMicVolume { percent: 101 }.is_valid());
}

fn app(n: usize, name: &str) -> AppEntry {
    AppEntry { id: format!("{n:016x}"), name: name.into(), stamp: 514_229 }
}

#[test]
fn the_apps_go_over_under_these_names() {
    let request = |r: Request| serde_json::to_value(r).unwrap();
    assert_eq!(request(Request::Apps { seen: 0 }), json!({"type": "apps", "seen": 0}));
    let ids = vec!["9f2c51d07a3be846".to_string()];
    assert_eq!(request(Request::AppIcons { ids }), json!({"type": "app_icons", "ids": ["9f2c51d07a3be846"]}));

    let calculator = AppEntry { id: "9f2c51d07a3be846".into(), name: "Calculator".into(), stamp: 514_229 };
    let icon = |png: Option<&str>| AppIcon { id: "9f2c51d07a3be846".into(), png: png.map(Into::into) };
    for (said, response) in [
        (
            json!({"type": "apps", "list": {"rev": 8123, "apps": [
                {"id": "9f2c51d07a3be846", "name": "Calculator", "stamp": 514229}]}}),
            Response::Apps { list: Some(AppList { rev: 8123, apps: vec![calculator] }) },
        ),
        (json!({"type": "apps", "list": null}), Response::Apps { list: None }),
        (
            json!({"type": "app_icons", "icons": [{"id": "9f2c51d07a3be846", "png": "AAAA"}]}),
            Response::AppIcons { icons: vec![icon(Some("AAAA"))] },
        ),
        (
            json!({"type": "app_icons", "icons": [{"id": "9f2c51d07a3be846", "png": null}]}),
            Response::AppIcons { icons: vec![icon(None)] },
        ),
    ] {
        assert_eq!(serde_json::to_value(&response).unwrap(), said);
        assert!(serde_json::from_value::<Response>(said).unwrap() == response);
    }

    let said = json!({"do": "open_app", "id": "9f2c51d07a3be846"});
    let open = Command::OpenApp { id: "9f2c51d07a3be846".into() };
    assert_eq!(serde_json::to_value(&open).unwrap(), said);
    assert_eq!(serde_json::from_value::<Command>(said).unwrap(), open);
    assert!(open.is_valid());
    // Never a path, an address or a name: only what an id looks like.
    for bad in ["", "calc.exe", "9F2C51D07A3BE846", "9f2c51d07a3be84", "9f2c51d07a3be8460", "https://a.test/x"] {
        assert!(!Command::OpenApp { id: bad.into() }.is_valid(), "{bad}");
    }

    // An older PC does not speak of it, and an older phone does not mind it.
    assert!(!serde_json::from_str::<State>(r#"{"volume":50}"#).unwrap().apps);
    assert_eq!(serde_json::to_value(State { apps: true, ..State::default() }).unwrap()["apps"], json!(true));
    let newer = json!({"type": "apps", "list": {"rev": 1, "apps": [
        {"id": "9f2c51d07a3be846", "name": "Calculator", "stamp": 1, "kind": "store"}]}});
    assert!(serde_json::from_value::<Response>(newer).is_ok());
}

#[test]
fn the_names_of_apps_are_never_printed() {
    let list = AppList { rev: 1, apps: vec![app(1, "Secret Diary")] };
    let icon = AppIcon { id: "0000000000000001".into(), png: Some("c2VjcmV0".into()) };
    let printed = format!(
        "{list:?} {:?} {icon:?} {:?} {:?}",
        list.apps[0],
        Response::Apps { list: Some(list.clone()) },
        Response::AppIcons { icons: vec![icon.clone()] },
    );
    assert!(!printed.contains("Diary") && !printed.contains("c2VjcmV0"), "{printed}");
}

#[test]
fn the_apps_are_listed_and_opened() {
    let rig = rig();
    let mut session = connected(&rig);
    // Without the right, all three are refused and the connection stays.
    let unavailable = LinkError::Command(CommandError::Unavailable);
    assert_eq!(session.apps(0).unwrap_err(), unavailable);
    assert_eq!(session.app_icons(vec![app(1, "").id]).unwrap_err(), unavailable);

    // A name from the PC is made fit to show.
    let list = AppList { rev: 7, apps: vec![app(1, "Calculator"), app(2, "Paint\n\u{202e}")] };
    *rig.pc.apps.lock().unwrap() = Some(list);
    let got = session.apps(0).unwrap().unwrap();
    assert_eq!((got.rev, got.apps), (7, vec![app(1, "Calculator"), app(2, "Paint")]));
    assert_eq!(session.apps(7).unwrap(), None);

    session.run(Command::OpenApp { id: app(1, "").id }).unwrap();
    let bad = session.run(Command::OpenApp { id: r"C:\Windows\notepad.exe".into() });
    assert_eq!(bad.unwrap_err(), LinkError::Command(CommandError::Invalid));
    assert_eq!(rig.pc.ran.lock().unwrap().len(), 1);
}

#[test]
fn the_longest_list_fits_in_one_message() {
    let rig = rig();
    let mut session = connected(&rig);
    // The worst names there can be: 64 characters of 4 bytes, and of ones JSON writes as two.
    for worst in ["\u{1f600}".repeat(64), "\"".repeat(64), "\\\u{1f600}".repeat(40)] {
        let mut apps: Vec<AppEntry> = (0..500).map(|n| app(n, &worst)).collect();
        apps.iter_mut().for_each(|a| a.stamp = u32::MAX);
        apps[3].name = "Calculator".into();
        *rig.pc.apps.lock().unwrap() = Some(AppList { rev: u64::MAX, apps });
        let got = session.apps(0).unwrap().unwrap();
        assert_eq!(got.apps.len(), MAX_APPS, "names get shorter, no app is lost");
        assert_eq!(got.apps[3].name, "Calculator", "only the long ones get shorter");
        for (n, a) in got.apps.iter().enumerate().filter(|(n, _)| *n != 3) {
            assert_eq!(a.id, app(n, "").id);
            assert!(worst.starts_with(&a.name) && a.name.chars().count() >= 20, "{}", a.name.len());
        }
    }
    // As long as they fit, names stay whole.
    let whole = "n".repeat(MAX_APP_NAME);
    *rig.pc.apps.lock().unwrap() = Some(AppList { rev: 1, apps: (0..400).map(|n| app(n, &whole)).collect() });
    assert!(session.apps(0).unwrap().unwrap().apps.iter().all(|a| a.name == whole));
}

#[test]
fn icons_come_as_many_at_a_time_as_fit() {
    let rig = rig();
    let mut session = connected(&rig);
    *rig.pc.apps.lock().unwrap() = Some(AppList { rev: 7, apps: (0..12).map(|n| app(n, "a")).collect() });
    let ids: Vec<String> = (0..MAX_ICONS).map(|n| app(n, "").id).collect();
    for (size, fit) in [(1000, 12), (8000, 8), (30_000, 2), (MAX_ICON_PNG.div_ceil(3) * 4, 1)] {
        *rig.pc.icon_size.lock().unwrap() = size;
        let got = session.app_icons(ids.clone()).unwrap();
        assert_eq!(got.len(), fit, "of {size}");
        for (icon, id) in got.iter().zip(&ids) {
            assert_eq!((&icon.id, icon.png.as_ref().map(String::len)), (id, Some(size)));
        }
    }
    // One that can never fit is none, so that the phone still gets on.
    *rig.pc.icon_size.lock().unwrap() = 70_000;
    assert_eq!(session.app_icons(ids[..1].to_vec()).unwrap(), vec![AppIcon { id: ids[0].clone(), png: None }]);
    // One that is not there is none, too.
    *rig.pc.icon_size.lock().unwrap() = 1000;
    assert_eq!(session.app_icons(vec![app(99, "").id]).unwrap()[0].png, None);
    assert_eq!(session.app_icons(Vec::new()).unwrap(), Vec::new());

    let refused = LinkError::Command(CommandError::Invalid);
    assert_eq!(session.app_icons(vec![ids[0].clone(); 13]).unwrap_err(), refused);
    assert_eq!(session.app_icons(vec![r"C:\secret.txt".into()]).unwrap_err(), refused);
}

#[test]
fn a_held_wait_notices_that_the_phone_closed() {
    let rig = rig();
    let mut session = connected(&rig);
    let closer = session.closer().unwrap();
    let waiting = std::thread::spawn(move || session.media_wait(120));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!rig.pc.left.load(std::sync::atomic::Ordering::SeqCst), "still there");
    let started = std::time::Instant::now();
    closer.close();
    while !rig.pc.left.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(started.elapsed() < Duration::from_secs(3), "the PC did not notice");
        std::thread::sleep(Duration::from_millis(10));
    }
    // The phone runs Android, where closing ends its own wait at once. Windows does not wake
    // a read that is already waiting, so there it ends with the PC's last answer instead.
    let ended = waiting.join().unwrap();
    assert!(cfg!(windows) || ended.is_err(), "the phone's own wait ends too");
}

#[test]
fn the_screen_is_sent_as_fast_as_the_phone_shows_it() {
    use std::sync::atomic::Ordering;
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "Phone").unwrap();
    let ask = ScreenAsk { screen: None, height: 720, fps: 30, shape: None, size: None, over: None };

    let off = Session::open(&phone, &record).unwrap().watch(ScreenAsk { height: 1080, ..ask }).unwrap();
    assert!(matches!(off, Err(ScreenNo::Off)));
    let tall = Session::open(&phone, &record).unwrap().watch(ScreenAsk { height: 1440, ..ask }).unwrap();
    assert!(tall.is_ok());

    let mut video = Session::open(&phone, &record).unwrap().watch(ask).unwrap().ok().unwrap();
    assert_eq!(video.info.width, 1280);
    let picture = |video: &mut client::ScreenStream| loop {
        match video.next_packet().unwrap() {
            Packet::Video { data, .. } => break data[0],
            Packet::Beat => video.tell(screen::HERE).unwrap(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(picture(&mut video), 1);
    assert_eq!(picture(&mut video), 2);
    // Nothing more until one has been shown: then only a sign of life.
    assert_eq!(video.next_packet().unwrap(), Packet::Beat);
    video.tell(screen::SHOWN).unwrap();
    assert_eq!(picture(&mut video), 3);
    assert_eq!(*rig.pc.told.lock().unwrap(), vec![screen::SHOWN]);

    rig.pc.stop_screen.store(true, Ordering::SeqCst);
    loop {
        match video.next_packet().unwrap() {
            Packet::End(End::Stopped) => break,
            Packet::Beat => {}
            other => panic!("{other:?}"),
        }
    }
    for _ in 0..100 {
        if rig.pc.screen_closed.load(Ordering::SeqCst) {
            // Only what the source does not know of itself is said to it.
            assert_eq!(*rig.pc.screen_over.lock().unwrap(), vec![]);
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the capture was left running");
}

#[test]
fn a_phone_that_leaves_ends_the_capture() {
    use std::sync::atomic::Ordering;
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "Phone").unwrap();
    let ask = ScreenAsk { screen: None, height: 720, fps: 30, shape: None, size: None, over: None };
    let video = Session::open(&phone, &record).unwrap().watch(ask).unwrap().ok().unwrap();
    drop(video);
    for _ in 0..200 {
        if rig.pc.screen_closed.load(Ordering::SeqCst) {
            assert_eq!(*rig.pc.screen_over.lock().unwrap(), vec![Over::Closed]);
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the capture was left running");
}

/// The same pretend PC at a second address, which can be taken away: it passes
/// bytes on to the real one.
struct SecondAddress {
    stop: Arc<std::sync::atomic::AtomicBool>,
    open: Arc<Mutex<Vec<TcpStream>>>,
}

impl SecondAddress {
    const IP: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);

    fn up(port: u16) -> Self {
        let listener = std::net::TcpListener::bind((Self::IP, port)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let open: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
        let (stopped, held) = (stop.clone(), open.clone());
        std::thread::spawn(move || {
            while !stopped.load(std::sync::atomic::Ordering::SeqCst) {
                let Ok((near, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                near.set_nonblocking(false).unwrap();
                let far = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
                for (mut from, mut to) in [
                    (near.try_clone().unwrap(), far.try_clone().unwrap()),
                    (far.try_clone().unwrap(), near.try_clone().unwrap()),
                ] {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut to);
                        let _ = to.shutdown(std::net::Shutdown::Both);
                    });
                }
                held.lock().unwrap().extend([near, far]);
            }
        });
        Self { stop, open }
    }

    /// The network goes: nothing answers, and what was open is cut.
    fn down(self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        for s in self.open.lock().unwrap().iter() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        // Let the listener close.
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_away_address_is_used_when_home_does_not_answer_and_left_when_it_does() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let mut record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let port = record.port;
    let second = SecondAddress::up(port);
    // No discovery in these: the ask list is empty.
    let open = |record: &tether_link::client::PcRecord, home, away, typed: &str| {
        Session::open_via(&phone, record, Ways { home, away, typed }, &[], 1)
    };

    // Both answer: home comes first.
    record.away = vec![SecondAddress::IP.to_string()];
    let session = open(&record, true, true, "").unwrap();
    assert_eq!(session.address.ip(), Ipv4Addr::LOCALHOST);

    // Away from home the home address is not tried at all. (Loopback passes for
    // both kinds here, so what was reached last is forgotten first.)
    record.last = None;
    let session = open(&record, false, true, "").unwrap();
    assert_eq!(session.address.ip(), SecondAddress::IP);

    // The home address has gone dead: the away one takes over.
    record.addresses = vec![Ipv4Addr::new(127, 0, 0, 3)];
    record.last = None;
    let mut session = open(&record, true, true, "").unwrap();
    assert_eq!(session.address.ip(), SecondAddress::IP);
    session.state().unwrap();
    assert_eq!(open(&record, true, false, "").err(), Some(LinkError::Unreachable));

    // An address entered by hand works like one the PC named.
    record.away = Vec::new();
    assert_eq!(open(&record, false, true, "").err(), Some(LinkError::Unreachable));
    let session_typed = open(&record, false, true, " 127.0.0.2 ").unwrap();
    assert_eq!(session_typed.address.ip(), SecondAddress::IP);

    // That network vanishes under an open connection, and then comes back.
    second.down();
    assert_eq!(session.state().unwrap_err(), LinkError::Unreachable);
    assert_eq!(open(&record, false, true, "127.0.0.2").err(), Some(LinkError::Unreachable));
    let _second = SecondAddress::up(port);
    open(&record, false, true, "127.0.0.2").unwrap().state().unwrap();
}

#[test]
fn another_pc_at_the_away_address_is_refused() {
    let (mine, other) = (rig(), rig());
    let phone = Identity::generate().unwrap();
    let mut record = client::pair(&phone, &mine.code().to_text(), "p").unwrap();
    record.port = other.address().port();
    record.last = None;
    let ways = Ways { home: false, away: true, typed: "127.0.0.1" };
    assert_eq!(Session::open_via(&phone, &record, ways, &[], 1).err(), Some(LinkError::WrongPc));
}

#[test]
fn only_tailscale_addresses_and_host_names_are_taken() {
    for ok in ["100.64.0.1", "100.101.102.103", "my-pc", "my-pc.tail1234.ts.net", "my-pc.tail1234.ts.net."] {
        assert!(is_away_address(ok), "{ok}");
    }
    for bad in
        ["", "192.168.1.2", "8.8.8.8", "100.200.0.1", "100.64.0", "12345", "a b", "pc:80", "http://pc", "-pc", "a..b"]
    {
        assert!(!is_away_address(bad), "{bad}");
    }
}

#[test]
fn the_sizes_of_a_screen_go_over_under_these_names() {
    let request = |r: Request| serde_json::to_value(r).unwrap();
    assert_eq!(request(Request::ScreenSizes { screen: None }), json!({"type": "screen_sizes", "screen": null}));
    assert_eq!(request(Request::ScreenSizes { screen: Some(1) }), json!({"type": "screen_sizes", "screen": 1}));
    let size = ListedSize { width: 2560, height: 1440, rate: 240, saved: true, own: false };
    for (said, list) in [
        (
            json!({"sizes": [{"width": 2560, "height": 1440, "rate": 240, "saved": true, "own": false}]}),
            ScreenSizes { sizes: vec![size], why: None },
        ),
        (json!({"sizes": [], "why": "duplicated"}), ScreenSizes { sizes: vec![], why: Some(ShapeNow::Duplicated) }),
        (json!({"sizes": [], "why": "turned"}), ScreenSizes { sizes: vec![], why: Some(ShapeNow::Turned) }),
        (json!({"sizes": [], "why": "waiting"}), ScreenSizes { sizes: vec![], why: Some(ShapeNow::Waiting) }),
        (json!({"sizes": [], "why": "overtaken"}), ScreenSizes { sizes: vec![], why: Some(ShapeNow::Overtaken) }),
    ] {
        let said = json!({"type": "screen_sizes", "list": said});
        assert_eq!(serde_json::to_value(Response::ScreenSizes { list: list.clone() }).unwrap(), said);
        assert!(serde_json::from_value::<Response>(said).unwrap() == Response::ScreenSizes { list });
    }
    // An older PC does not speak of it, nor of the shape of a tablet that stands.
    let older = r#"{"volume":50,"match_shape":true}"#;
    assert_eq!(serde_json::from_str::<State>(older).unwrap().match_upright, None);
    assert_eq!(serde_json::from_str::<State>(r#"{"volume":50}"#).unwrap().pc_size, None);
}
