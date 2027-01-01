//! The gamepad as the Android app calls it, against a pretend PC.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tether_jni::{api, pad};
use tether_link::pad::{PadReply, PadSeat, PadState, LOCKED};
use tether_link::server::{Handler, Paired, Server, ServerOptions};
use tether_link::types::{PadAsk, PadNo};
use tether_link::{Command, CommandError, Fingerprint, PhoneStore, State, WakeTarget};

#[derive(Default)]
struct Pc {
    got: Mutex<Vec<PadState>>,
    ends: Mutex<Vec<&'static str>>,
    no: Mutex<Option<PadNo>>,
    stuck: AtomicBool,
}

struct Seat(Arc<Pc>);

impl PadSeat for Seat {
    fn set(&mut self, state: &PadState) -> Result<PadReply, PadNo> {
        while self.0.stuck.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.0.got.lock().unwrap().push(*state);
        Ok(PadReply { large: 255, small: 128, flags: LOCKED, ..PadReply::default() })
    }
    fn quiet(&mut self) -> Result<bool, PadNo> {
        Ok(true)
    }
    fn leave(self: Box<Self>) {
        self.0.ends.lock().unwrap().push("leave");
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.ends.lock().unwrap().push("over");
    }
}

struct Fake(Arc<Pc>);

impl Handler for Fake {
    fn state(&self) -> State {
        State { gamepad: true, ..State::default() }
    }
    fn run(&self, _: &Command) -> Result<(), CommandError> {
        Ok(())
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn wake_targets(&self, _: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
    fn pad(&self, _: Fingerprint, _: u64, _: &PadAsk, _: Paired) -> Result<Box<dyn PadSeat>, PadNo> {
        match *self.0.no.lock().unwrap() {
            Some(why) => Err(why),
            None => Ok(Box::new(Seat(self.0.clone()))),
        }
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    _server: Server,
    pc: Arc<Pc>,
    phone: Vec<u8>,
    record: String,
}

fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Pc::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("p.json"))));
    let identity = tether_link::Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store, Arc::new(Fake(pc.clone()))).unwrap();
    let qr = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
    let phone = api::new_identity();
    let record = parse(api::pair(&phone, &qr, "S23"))["ok"].to_string();
    Rig { _dir: dir, _server: server, pc, phone, record }
}

impl Rig {
    fn open(&self) -> i64 {
        parse(api::open(&self.phone, &self.record))["ok"]["handle"].as_i64().unwrap()
    }
    fn pad(&self) -> i64 {
        let handle = self.open();
        assert_eq!(pad::start(handle, "{}"), r#"{"ok":null}"#);
        handle
    }
    fn got(&self) -> usize {
        self.pc.got.lock().unwrap().len()
    }
}

fn until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
        std::thread::sleep(Duration::from_millis(2));
    }
}

const NOT_SENT: i64 = 1 << 48;
const PC_LOCKED: i64 = 1 << 49;

#[test]
fn what_is_pressed_goes_over_and_the_answer_is_one_number() {
    let rig = rig();
    let handle = rig.open();
    assert_eq!(parse(api::state(handle))["ok"]["gamepad"], json!(true));
    assert_eq!(pad::start(handle, "{}"), r#"{"ok":null}"#);
    // As Kotlin packs them: buttons, lt, rt; then lx, ly, rx, ry from the top.
    let keys = 0xf3ff_u32 << 16 | 0xff << 8 | 0x01;
    let sticks = 0x8000_7fff_ffff_0001_u64;
    let first = pad::send(handle, keys as i32, sticks as i64);
    assert_eq!(first, 1 << 16, "one is unanswered, and nothing is known yet");
    until(|| rig.got() == 1);
    let state = PadState { buttons: 0xf3ff, lt: 255, rt: 1, lx: i16::MIN, ly: i16::MAX, rx: -1, ry: 1 };
    assert_eq!(rig.pc.got.lock().unwrap()[0], state);
    std::thread::sleep(Duration::from_millis(30));
    let next = pad::send(handle, 0, 0);
    assert_eq!((next & 0xff, next >> 8 & 0xff, next >> 16 & 0xff), (255, 128, 1));
    assert!((1..5_000_000).contains(&(next >> 24 & 0xff_ffff)), "{next:#x}");
    assert_eq!((next & NOT_SENT, next & PC_LOCKED, next >> 50), (0, PC_LOCKED, 0));
    until(|| rig.got() == 2);
    assert_eq!(rig.pc.got.lock().unwrap()[1], PadState::default());
    api::close(handle);
}

#[test]
fn every_refusal_has_its_code() {
    let rig = rig();
    for (why, code) in [
        (PadNo::NoDriver, "pad_no_driver"),
        (PadNo::DriverOff, "pad_driver_off"),
        (PadNo::DriverOld, "pad_driver_old"),
        (PadNo::Taken, "pad_taken"),
        (PadNo::NotAllowed, "pad_not_allowed"),
        (PadNo::Failed, "pad_failed"),
        (PadNo::Unknown, "pad_failed"),
    ] {
        *rig.pc.no.lock().unwrap() = Some(why);
        let handle = rig.open();
        assert_eq!(parse(pad::start(handle, "{}")), json!({ "error": code }));
        assert_eq!(parse(api::state(handle))["error"], "unreachable", "the handle is used up");
        assert!(pad::send(handle, 0, 0) < 0);
    }
    assert_eq!(parse(pad::start(rig.open(), "nonsense"))["error"], "invalid");
    assert_eq!(parse(pad::start(-1, "{}"))["error"], "unreachable");
}

#[test]
fn a_dead_handle_is_below_zero() {
    assert!(pad::send(0, 0, 0) < 0);
    let rig = rig();
    // A connection that is no gamepad.
    let plain = rig.open();
    assert!(pad::send(plain, 0, 0) < 0);
    assert!(parse(api::state(plain)).get("ok").is_some(), "and is not harmed by it");
    let handle = rig.pad();
    assert!(pad::send(handle, 0, 0) >= 0);
    api::close(handle);
    assert!(pad::send(handle, 0, 0) < 0);
}

#[test]
fn cut_from_another_thread_ends_it() {
    let rig = rig();
    let handle = rig.pad();
    let playing = std::thread::spawn(move || {
        let start = Instant::now();
        while pad::send(handle, 1 << 16, 0) >= 0 {
            assert!(start.elapsed() < Duration::from_secs(5), "it goes on");
            std::thread::sleep(Duration::from_millis(8));
        }
    });
    until(|| rig.got() > 5);
    api::cut(handle);
    playing.join().unwrap();
    until(|| *rig.pc.ends.lock().unwrap() == ["over"]);
}

#[test]
fn closing_the_page_leaves_however_the_handle_is_let_go() {
    for (n, end) in [api::close as fn(i64), api::cut].into_iter().cycle().take(20).enumerate() {
        let rig = rig();
        let handle = rig.pad();
        for _ in 0..4 {
            assert!(pad::send(handle, 1 << 16, 0) >= 0);
        }
        std::thread::sleep(Duration::from_millis(3));
        assert!(pad::send(handle, 0x0800 << 16, 0) >= 0);
        let start = Instant::now();
        end(handle);
        assert!(start.elapsed() < Duration::from_secs(1));
        until(|| rig.pc.ends.lock().unwrap().len() == 2);
        assert_eq!(*rig.pc.ends.lock().unwrap(), ["leave", "over"], "{n}");
    }
}

#[test]
fn a_pc_that_hangs_never_holds_up_the_phone() {
    let rig = rig();
    let handle = rig.pad();
    rig.pc.stuck.store(true, Ordering::SeqCst);
    let start = Instant::now();
    for n in 1..=8 {
        assert_eq!(pad::send(handle, n << 16, 0), i64::from(n) << 16);
    }
    for _ in 0..200 {
        assert_eq!(pad::send(handle, 9 << 16, 0), NOT_SENT | 8 << 16);
    }
    assert!(start.elapsed() < Duration::from_secs(1));
    // Nor does another handle wait for this one.
    let other = rig.open();
    assert!(parse(api::state(other)).get("ok").is_some());
    api::cut(handle);
    rig.pc.stuck.store(false, Ordering::SeqCst);
}
