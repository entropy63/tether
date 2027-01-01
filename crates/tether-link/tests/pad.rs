//! The gamepad over real sockets on this machine, with a pretend PC that only writes
//! down what it was given.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tether_link::client::{self, LinkError, PadStream};
use tether_link::pad::{self, PadFrame, PadReply, PadSeat, PadState, LEAVE};
use tether_link::server::{Handler, Paired, Server, ServerOptions};
use tether_link::types::{Blocked, InputEvent, PadAsk, PadNo, Request, Response};
use tether_link::{Command, CommandError, Fingerprint, Identity, PhoneStore, Session, State, WakeTarget};

#[derive(Default)]
struct Pc {
    got: Mutex<Vec<PadState>>,
    /// "quiet", "leave" and "lost", with the moment.
    told: Mutex<Vec<(&'static str, Instant)>>,
    asked: Mutex<Vec<(Fingerprint, u64)>>,
    no: Mutex<Option<PadNo>>,
    /// The right was taken away.
    barred: AtomicBool,
    /// While set, giving it a state does not return.
    stuck: AtomicBool,
    /// The PC cannot say yes yet; and whether the phone was still paired when it could.
    busy: AtomicBool,
    still: Mutex<Option<bool>>,
    /// How often letting go is refused before it is taken.
    refuses: AtomicU32,
    inputs: AtomicU32,
    removed: Mutex<Vec<Fingerprint>>,
}

struct Seat(Arc<Pc>);

impl PadSeat for Seat {
    fn set(&mut self, state: &PadState) -> Result<PadReply, PadNo> {
        while self.0.stuck.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        if self.0.barred.load(Ordering::SeqCst) {
            return Err(PadNo::NotAllowed);
        }
        self.0.got.lock().unwrap().push(*state);
        Ok(PadReply { large: state.lt, small: state.rt, flags: u8::from(state.buttons == 1), ..PadReply::default() })
    }
    fn quiet(&mut self) -> Result<bool, PadNo> {
        if self.0.barred.load(Ordering::SeqCst) {
            return Err(PadNo::NotAllowed);
        }
        self.0.note("quiet");
        // Only this thread counts it down.
        let left = self.0.refuses.load(Ordering::SeqCst);
        self.0.refuses.store(left.saturating_sub(1), Ordering::SeqCst);
        Ok(left == 0)
    }
    fn leave(self: Box<Self>) {
        self.0.note("leave");
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.note("lost");
    }
}

impl Pc {
    fn note(&self, what: &'static str) {
        self.told.lock().unwrap().push((what, Instant::now()));
    }
    fn told(&self) -> Vec<&'static str> {
        self.told.lock().unwrap().iter().map(|t| t.0).collect()
    }
    fn count(&self) -> usize {
        self.got.lock().unwrap().len()
    }
}

struct FakePc(Arc<Pc>);

impl Handler for FakePc {
    fn state(&self) -> State {
        State::default()
    }
    fn run(&self, _command: &Command) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
    fn input(
        &self,
        _phone: Fingerprint,
        _connection: u64,
        _events: &[InputEvent],
    ) -> Result<Option<Blocked>, CommandError> {
        self.0.inputs.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    }
    fn phone_removed(&self, phone: Fingerprint) {
        self.0.removed.lock().unwrap().push(phone);
    }
    fn pad(
        &self,
        phone: Fingerprint,
        connection: u64,
        _ask: &PadAsk,
        paired: Paired,
    ) -> Result<Box<dyn PadSeat>, PadNo> {
        self.0.asked.lock().unwrap().push((phone, connection));
        let start = Instant::now();
        while self.0.busy.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut ran = false;
        let still = paired(&mut || ran = true);
        assert_eq!(ran, still);
        *self.0.still.lock().unwrap() = Some(still);
        match *self.0.no.lock().unwrap() {
            Some(why) => Err(why),
            None => Ok(Box::new(Seat(self.0.clone()))),
        }
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    pc: Arc<Pc>,
    store: Arc<Mutex<PhoneStore>>,
    server: Server,
    identity: Identity,
    phone: Identity,
    record: client::PcRecord,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Pc::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let identity = Identity::generate().unwrap();
    let server = Server::start(options, &identity, store.clone(), Arc::new(FakePc(pc.clone()))).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&phone, &code.to_text(), "phone").unwrap();
    Rig { _dir: dir, pc, store, server, identity, phone, record }
}

impl Rig {
    fn open(&self) -> Session {
        Session::open(&self.phone, &self.record).unwrap()
    }
    fn pad(&self) -> PadStream {
        self.open().pad(PadAsk::default()).unwrap().unwrap()
    }
    fn pair(&self, phone: &Identity) -> Result<client::PcRecord, LinkError> {
        let code = self.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
        client::pair(phone, &code.to_text(), "phone")
    }
    /// The disk that the list of phones is on, from now on.
    fn disk(&self) -> Arc<Disk> {
        let disk = Arc::new(Disk::default());
        let for_store = disk.clone();
        self.store.lock().unwrap().on_write(move || for_store.write());
        disk
    }
    /// Another phone plays and moves the mouse.
    fn plays_on(&self, pad: &mut PadStream, session: &mut Session) {
        let (states, inputs) = (self.pc.count(), self.pc.inputs.load(Ordering::SeqCst));
        pad.send(&pressed(0x1000)).unwrap();
        until(|| self.pc.count() == states + 1);
        session.input(Vec::new()).unwrap();
        assert_eq!(self.pc.inputs.load(Ordering::SeqCst), inputs + 1);
    }
    /// The list as Tether would find it after a start.
    fn on_disk(&self) -> Vec<Fingerprint> {
        let list = PhoneStore::load(self._dir.path().join("phones.json"));
        list.phones().iter().map(|p| p.fingerprint).collect()
    }
}

/// A disk that is busy for as long as it is held.
#[derive(Default)]
struct Disk {
    held: AtomicBool,
    full: AtomicBool,
    asked: AtomicU32,
}

impl Disk {
    fn write(&self) -> std::io::Result<()> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let start = Instant::now();
        while self.held.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(2));
        }
        if self.full.load(Ordering::SeqCst) {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
    /// `change` is about to write, and does not get on until [`Disk::free`].
    fn holds(&self, change: impl FnOnce()) {
        self.held.store(true, Ordering::SeqCst);
        change();
        until(|| self.asked.load(Ordering::SeqCst) > 0);
    }
    fn free(&self) {
        self.held.store(false, Ordering::SeqCst);
    }
}

fn until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(15), "it did not happen");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether the stream ends while the phone goes on sending, as it does 20 times a second.
fn ends(pad: &mut PadStream) -> LinkError {
    let start = Instant::now();
    loop {
        if let Err(e) = pad.send(&PadState::default()) {
            return e;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "it goes on");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn pressed(buttons: u16) -> PadState {
    PadState { buttons, ..PadState::default() }
}

#[test]
fn the_names_on_the_wire() {
    let ask = serde_json::to_value(Request::Pad { ask: PadAsk::default() }).unwrap();
    assert_eq!(ask, json!({"type": "pad", "ask": {}}));
    // Room for later: more, or nothing at all, is still a question.
    for text in [r#"{"type":"pad"}"#, r#"{"type":"pad","ask":{"kind":"ds4"}}"#] {
        assert!(matches!(serde_json::from_str(text).unwrap(), Request::Pad { .. }), "{text}");
    }
    assert_eq!(serde_json::to_value(Response::Pad).unwrap(), json!({"type": "pad"}));
    for (why, name) in [
        (PadNo::NoDriver, "no_driver"),
        (PadNo::DriverOff, "driver_off"),
        (PadNo::DriverOld, "driver_old"),
        (PadNo::Taken, "taken"),
        (PadNo::NotAllowed, "not_allowed"),
        (PadNo::Failed, "failed"),
    ] {
        let said = json!({"type": "no_pad", "why": name});
        assert_eq!(serde_json::to_value(Response::NoPad { why }).unwrap(), said);
        assert_eq!(serde_json::from_value::<Response>(said).unwrap(), Response::NoPad { why });
    }
    let newer: Response = serde_json::from_str(r#"{"type":"no_pad","why":"on_fire"}"#).unwrap();
    assert_eq!(newer, Response::NoPad { why: PadNo::Unknown });
}

#[test]
fn an_older_pc_has_no_gamepad() {
    assert!(!serde_json::from_str::<State>(r#"{"volume":50,"input":true,"apps":true}"#).unwrap().gamepad);
    assert_eq!(serde_json::to_value(State { gamepad: true, ..State::default() }).unwrap()["gamepad"], json!(true));
}

#[test]
fn what_is_pressed_reaches_the_pc_and_the_rumble_comes_back() {
    let rig = rig();
    let mut pad = rig.pad();
    let state = PadState { buttons: 0x1001, lt: 200, rt: 9, lx: i16::MIN, ly: i16::MAX, rx: -1, ry: 1 };
    let first = pad.send(&state).unwrap();
    assert!(first.sent);
    assert_eq!((first.large, first.small, first.unanswered, first.delay_us), (0, 0, 1, 0));
    until(|| rig.pc.count() == 1);
    assert_eq!(rig.pc.got.lock().unwrap()[0], state);
    std::thread::sleep(Duration::from_millis(30));
    let next = pad.send(&pressed(1)).unwrap();
    assert_eq!((next.large, next.small, next.flags, next.unanswered), (200, 9, 0, 1));
    assert!(next.delay_us > 0);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(pad.send(&PadState::default()).unwrap().flags, pad::LOCKED);
    let asked = rig.pc.asked.lock().unwrap();
    assert_eq!((asked.len(), asked[0].0), (1, rig.phone.fingerprint()));
}

#[test]
fn a_refusal_says_why() {
    let rig = rig();
    for why in [PadNo::NoDriver, PadNo::DriverOff, PadNo::DriverOld, PadNo::Taken, PadNo::NotAllowed, PadNo::Failed] {
        *rig.pc.no.lock().unwrap() = Some(why);
        assert_eq!(rig.open().pad(PadAsk::default()).unwrap().err(), Some(why));
    }
    assert!(rig.pc.told().is_empty());
}

#[test]
fn a_frame_cut_at_every_byte_is_still_one_frame() {
    let rig = rig();
    let mut pad = rig.pad();
    for cut in 1..PadFrame::SIZE {
        let state = PadState { buttons: 0x1000, lx: cut as i16, ..PadState::default() };
        let bytes = PadFrame { count: cut as u32, state }.to_bytes();
        pad.send_raw(&bytes[..cut]).unwrap();
        std::thread::sleep(Duration::from_millis(3));
        assert_eq!(rig.pc.count(), cut - 1, "half of it is not one");
        pad.send_raw(&bytes[cut..]).unwrap();
        until(|| rig.pc.count() == cut);
        assert_eq!(rig.pc.got.lock().unwrap()[cut - 1], state);
    }
    // Several in one go.
    let more: Vec<u8> =
        (16..20).flat_map(|count| PadFrame { count, state: pressed(count as u16) }.to_bytes()).collect();
    pad.send_raw(&more).unwrap();
    until(|| rig.pc.count() == 19);
    assert_eq!(rig.pc.got.lock().unwrap()[15..], [16, 17, 18, 19].map(pressed));
}

#[test]
fn a_wrong_number_closes_the_connection() {
    for wrong in [0, 2, 1 << 31, u32::MAX] {
        let rig = rig();
        let mut pad = rig.pad();
        pad.send_raw(&PadFrame { count: wrong, state: pressed(1) }.to_bytes()).unwrap();
        until(|| rig.pc.told() == ["lost"]);
        assert_eq!(rig.pc.count(), 0);
    }
    // The same one again.
    let rig = rig();
    let mut pad = rig.pad();
    let frame = PadFrame { count: 1, state: pressed(1) }.to_bytes();
    pad.send_raw(&frame).unwrap();
    pad.send_raw(&frame).unwrap();
    until(|| rig.pc.told() == ["lost"]);
    assert_eq!(rig.pc.count(), 1);
}

#[test]
fn more_than_250_in_a_second_closes_the_connection() {
    let rig = rig();
    let mut pad = rig.pad();
    let frames = |from: u32, n: u32| -> Vec<u8> {
        (from..from + n).flat_map(|count| PadFrame { count, state: PadState::default() }.to_bytes()).collect()
    };
    pad.send_raw(&frames(1, pad::MOST_A_SECOND as u32)).unwrap();
    until(|| rig.pc.count() == pad::MOST_A_SECOND);
    std::thread::sleep(Duration::from_millis(1100));
    assert!(!rig.pc.told().contains(&"lost"), "as many as allowed are fine");
    let _ = pad.send_raw(&frames(251, pad::MOST_A_SECOND as u32 + 1));
    until(|| rig.pc.told().last() == Some(&"lost"));
    assert_eq!(rig.pc.count(), 2 * pad::MOST_A_SECOND);
}

/// How long after `start` it was told to let go, and that it was.
fn quiet_after(rig: &Rig, start: Instant) -> Duration {
    until(|| rig.pc.told().contains(&"quiet"));
    let told = rig.pc.told.lock().unwrap();
    told.iter().find(|t| t.0 == "quiet").unwrap().1 - start
}

#[test]
fn silence_lets_go_after_half_a_second_and_the_pad_goes_on_after_it() {
    let rig = rig();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    let after = quiet_after(&rig, Instant::now());
    println!("let go after {after:?}");
    assert!(after > Duration::from_millis(440) && after < Duration::from_millis(800), "{after:?}");
    pad.send(&pressed(0x2000)).unwrap();
    until(|| rig.pc.count() == 2);
    assert!(!rig.pc.told().contains(&"lost"));
}

#[test]
fn half_a_frame_does_not_keep_a_button_down() {
    let rig = rig();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    let start = Instant::now();
    let bytes = PadFrame { count: 2, state: pressed(0x1000) }.to_bytes();
    // A byte now and then is not a message either.
    for byte in &bytes[..8] {
        std::thread::sleep(Duration::from_millis(100));
        pad.send_raw(&[*byte]).unwrap();
    }
    let after = quiet_after(&rig, start);
    assert!(after > Duration::from_millis(440) && after < Duration::from_millis(800), "{after:?}");
    assert_eq!(rig.pc.count(), 1);
}

#[test]
fn letting_go_is_repeated_until_the_driver_takes_it() {
    let rig = rig();
    rig.pc.refuses.store(3, Ordering::SeqCst);
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    until(|| rig.pc.told().len() >= 4);
    let told = rig.pc.told.lock().unwrap();
    assert!(told[3].1 - told[0].1 < Duration::from_millis(450), "soon, not every half second");
}

#[test]
fn ten_seconds_of_silence_end_it() {
    let rig = rig();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    let start = Instant::now();
    until(|| rig.pc.told().contains(&"lost"));
    assert!((Duration::from_millis(9_800)..Duration::from_millis(11_000)).contains(&start.elapsed()));
}

#[test]
fn leaving_takes_it_out_at_once_and_is_not_a_state() {
    for _ in 0..30 {
        let rig = rig();
        let mut pad = rig.pad();
        pad.send(&pressed(0x1000)).unwrap();
        // Answers that nobody reads must not cost the PC the last word.
        std::thread::sleep(Duration::from_millis(5));
        pad.send(&pressed(LEAVE)).unwrap();
        drop(pad);
        until(|| rig.pc.told().contains(&"lost"));
        assert_eq!(rig.pc.told(), ["leave", "lost"]);
        assert_eq!(*rig.pc.got.lock().unwrap(), [pressed(0x1000)]);
    }
}

#[test]
fn a_link_that_goes_is_not_leaving() {
    let rig = rig();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    until(|| rig.pc.count() == 1);
    drop(pad);
    until(|| rig.pc.told() == ["lost"]);
}

/// Who sits at the gamepad outlives the listener, and the newer connection has the higher
/// number.
#[test]
fn the_numbers_go_on_when_the_pc_listens_again() {
    let mut rig = rig();
    drop(rig.pad());
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let handler = Arc::new(FakePc(rig.pc.clone()));
    rig.server = Server::start(options, &rig.identity, rig.store.clone(), handler).unwrap();
    let address = (Ipv4Addr::LOCALHOST, rig.server.port()).into();
    let session = Session::connect(&rig.phone, rig.identity.fingerprint(), address).unwrap();
    drop(session.pad(PadAsk::default()).unwrap().unwrap());
    let asked: Vec<u64> = rig.pc.asked.lock().unwrap().iter().map(|a| a.1).collect();
    assert!(asked.len() == 2 && asked[1] > asked[0], "{asked:?}");
}

#[test]
fn a_forgotten_phone_is_out_in_the_middle_of_a_game() {
    let rig = rig();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    until(|| rig.pc.count() == 1);
    rig.server.remove_phone(rig.phone.fingerprint()).unwrap();
    let before = rig.pc.count();
    ends(&mut pad);
    assert_eq!(rig.pc.count(), before, "nothing gets in after the removal");
    until(|| rig.pc.told().contains(&"lost"));
    let again = Session::open(&rig.phone, &rig.record).and_then(|s| s.pad(PadAsk::default()));
    assert_eq!(again.err(), Some(LinkError::NotPaired));
    assert_eq!(rig.pc.asked.lock().unwrap().len(), 1);
}

#[test]
fn a_phone_is_removed_while_the_pc_is_still_getting_ready() {
    let rig = rig();
    rig.pc.busy.store(true, Ordering::SeqCst);
    let session = rig.open();
    let asking = std::thread::spawn(move || session.pad(PadAsk::default()));
    until(|| rig.pc.asked.lock().unwrap().len() == 1);
    rig.server.remove_phone(rig.phone.fingerprint()).unwrap();
    assert!(rig.pc.still.lock().unwrap().is_none(), "it does not wait for that");
    rig.pc.busy.store(false, Ordering::SeqCst);
    until(|| rig.pc.still.lock().unwrap().is_some());
    assert_eq!(*rig.pc.still.lock().unwrap(), Some(false), "the PC is told before it gives anything");
    let mut pad = asking.join().unwrap().and_then(|p| p.map_err(|_| LinkError::NotPaired));
    if let Ok(pad) = &mut pad {
        ends(pad);
    }
    assert_eq!(rig.pc.count(), 0);
}

/// What arrived before the removal but was not looked at yet stays outside, although it is
/// already past the socket that the removal closes.
#[test]
fn what_a_forgotten_phone_had_on_the_way_does_not_get_in() {
    let rig = rig();
    let mut pad = rig.pad();
    rig.pc.stuck.store(true, Ordering::SeqCst);
    let frames: Vec<u8> = (1..=8).flat_map(|n| PadFrame { count: n, state: pressed(n as u16) }.to_bytes()).collect();
    pad.send_raw(&frames).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    std::thread::scope(|s| {
        let removing = s.spawn(|| rig.server.remove_phone(rig.phone.fingerprint()).unwrap());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!removing.is_finished(), "it waits for the frame that was already let in");
        rig.pc.stuck.store(false, Ordering::SeqCst);
        removing.join().unwrap();
    });
    until(|| rig.pc.told().contains(&"lost"));
    assert_eq!(*rig.pc.got.lock().unwrap(), [pressed(1)]);
    assert_eq!(rig.pc.told(), ["leave", "lost"]);
}

/// A held button would stay down for as long as the disk takes.
#[test]
fn others_play_on_while_a_removal_is_written() {
    let rig = rig();
    let gone = Identity::generate().unwrap();
    let record = rig.pair(&gone).unwrap();
    let mut theirs = Session::open(&gone, &record).unwrap();
    theirs.input(Vec::new()).unwrap();
    let _their_pad = Session::open(&gone, &record).unwrap().pad(PadAsk::default()).unwrap().unwrap();
    let (mut pad, mut session) = (rig.pad(), rig.open());
    let disk = rig.disk();
    std::thread::scope(|s| {
        let mut removing = None;
        disk.holds(|| removing = Some(s.spawn(|| rig.server.remove_phone(gone.fingerprint()))));
        let removing = removing.unwrap();
        rig.plays_on(&mut pad, &mut session);
        // The one that goes is out before the disk knows it, and the PC hears of it so that
        // nothing stays held. The phone need not say anything more.
        assert_eq!(*rig.pc.removed.lock().unwrap(), [gone.fingerprint()]);
        until(|| rig.pc.told().contains(&"lost"));
        assert!(theirs.state().is_err());
        let again = Session::open(&gone, &record).and_then(|mut s| s.state());
        assert_eq!(again.err(), Some(LinkError::NotPaired));
        assert!(!removing.is_finished(), "and it was not written yet");
        assert_eq!(rig.on_disk().len(), 2);
        disk.free();
        assert!(removing.join().unwrap().unwrap());
    });
    assert_eq!(rig.on_disk(), [rig.phone.fingerprint()]);
}

#[test]
fn others_play_on_while_a_pairing_is_written() {
    let rig = rig();
    let new = Identity::generate().unwrap();
    let (mut pad, mut session) = (rig.pad(), rig.open());
    let disk = rig.disk();
    std::thread::scope(|s| {
        let mut pairing = None;
        disk.holds(|| pairing = Some(s.spawn(|| rig.pair(&new))));
        let pairing = pairing.unwrap();
        rig.plays_on(&mut pad, &mut session);
        // It counts, and is told so, when it is on the disk.
        let early = Session::open(&new, &rig.record).and_then(|mut s| s.state());
        assert_eq!(early.err(), Some(LinkError::NotPaired));
        assert!(!pairing.is_finished());
        disk.free();
        pairing.join().unwrap().unwrap();
    });
    assert_eq!(rig.on_disk(), [rig.phone.fingerprint(), new.fingerprint()]);
    Session::open(&new, &rig.record).unwrap().state().unwrap();
}

#[test]
fn the_right_taken_away_ends_it_also_while_nothing_is_sent() {
    let rig = rig();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    until(|| rig.pc.count() == 1);
    rig.pc.barred.store(true, Ordering::SeqCst);
    ends(&mut pad);
    until(|| rig.pc.told().contains(&"lost"));
    assert_eq!(rig.pc.told(), ["leave", "lost"]);

    rig.pc.barred.store(false, Ordering::SeqCst);
    rig.pc.told.lock().unwrap().clear();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    until(|| rig.pc.count() == 2);
    rig.pc.barred.store(true, Ordering::SeqCst);
    until(|| rig.pc.told().contains(&"lost"));
    assert_eq!(rig.pc.told(), ["leave", "lost"]);
}

#[test]
fn with_eight_unanswered_nothing_is_sent_and_nothing_waits() {
    let rig = rig();
    let mut pad = rig.pad();
    rig.pc.stuck.store(true, Ordering::SeqCst);
    for n in 1..=pad::MOST_UNANSWERED {
        let sent = pad.send(&pressed(u16::from(n))).unwrap();
        assert_eq!((sent.sent, sent.unanswered), (true, n));
    }
    for _ in 0..50 {
        let start = Instant::now();
        let sent = pad.send(&pressed(0x4000)).unwrap();
        assert!(start.elapsed() < Duration::from_millis(100));
        assert_eq!((sent.sent, sent.unanswered), (false, pad::MOST_UNANSWERED));
    }
    rig.pc.stuck.store(false, Ordering::SeqCst);
    until(|| rig.pc.count() == usize::from(pad::MOST_UNANSWERED));
    std::thread::sleep(Duration::from_millis(50));
    let sent = pad.send(&pressed(0x8000)).unwrap();
    assert_eq!((sent.sent, sent.unanswered), (true, 1));
    assert!(sent.delay_us > 0);
    until(|| rig.pc.count() == 9);
    assert!(!rig.pc.got.lock().unwrap().contains(&pressed(0x4000)));
}

#[test]
fn stopping_tether_ends_it() {
    let rig = rig();
    let mut pad = rig.pad();
    pad.send(&pressed(0x1000)).unwrap();
    drop(rig.server);
    ends(&mut pad);
    until(|| rig.pc.told().contains(&"lost"));
}

/// Measured, not judged: `cargo test -p tether-link --test pad -- --ignored --nocapture`.
#[test]
#[ignore = "takes 10 seconds and only prints"]
fn how_long_an_answer_takes_on_this_machine() {
    let rig = rig();
    let mut pad = rig.pad();
    let mut waits = Vec::new();
    for n in 0..1250u16 {
        let start = Instant::now();
        pad.send(&pressed(n & 0x7ff)).unwrap();
        while pad.answers().unwrap() > 0 {
            std::hint::spin_loop();
        }
        waits.push(start.elapsed());
        std::thread::sleep(Duration::from_millis(8).saturating_sub(start.elapsed()));
    }
    waits.sort();
    println!("p50 {:?}, p99 {:?}, most {:?}", waits[625], waits[1237], waits[1249]);
}
