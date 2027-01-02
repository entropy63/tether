//! The PC's camera as the Android app calls it, against a pretend PC. No camera is opened.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tether_jni::{api, camera};
use tether_link::camera::{
    CameraInfo, CameraNo, CameraReady, CameraSink, NoCamera, MAX_PICTURE, PHOTO, SHOWN, STOP, USE,
};
use tether_link::photo::PhotoSink;
use tether_link::server::{Handler, Server, ServerOptions, WaitAsk, Woken};
use tether_link::{Command, CommandError, Fingerprint, PhoneStore, State, WakeTarget};

#[allow(dead_code)]
#[path = "../../tether-link/examples/fake-pc-camera/camera.rs"]
mod fake;
use fake::Camera;

const DELTA: i32 = 1;
const KEY: i32 = 2;
const LOOK: i32 = 3;
const BEAT: i32 = 4;
const END: i32 = 5;

const LENSES: &str = r#"[
    {"id":"1","front":true,"kind":"front","zoom":100,"least":100,"most":800,"moves":true,"sizes":[720,1080]},
    {"id":"0","front":false,"kind":"main","zoom":100,"least":100,"most":800,"moves":true,"sizes":[720,1080,2160]}]"#;

struct Pc {
    camera: Arc<Camera>,
    /// Takes nothing more once it has a picture.
    stuck: bool,
    /// What the phone last said of its camera.
    heard: Arc<Mutex<Option<CameraReady>>>,
}

/// Holds up the connection with its first picture.
struct Stuck(Box<dyn CameraSink>);

impl CameraSink for Stuck {
    fn take(&mut self, packet: tether_link::camera::Packet) -> bool {
        let taken = self.0.take(packet);
        std::thread::sleep(Duration::from_secs(3));
        taken
    }
    fn say(&mut self) -> Option<Vec<u8>> {
        self.0.say()
    }
}

impl Handler for Pc {
    fn state(&self) -> State {
        State { camera: self.camera.state(), ..State::default() }
    }
    fn run(&self, _: &Command) -> Result<(), CommandError> {
        Ok(())
    }
    fn approve_pairing(&self, _: &str) -> bool {
        true
    }
    fn pc_name(&self) -> String {
        "My-PC".into()
    }
    fn wake_targets(&self, _: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
    fn wait_all(&self, phone: Fingerprint, ask: &WaitAsk, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<Woken> {
        if let Some(ready) = &ask.camera {
            *self.heard.lock().unwrap() = Some(ready.clone());
        }
        let woken = self.camera.wait(phone, ask, timeout, gone);
        Some(Woken { paused: ask.paused, ..woken })
    }
    fn camera(&self, phone: Fingerprint, call: u64) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
        let (info, sink) = self.camera.open(phone, call)?;
        Ok((info, if self.stuck { Box::new(Stuck(sink)) } else { sink }))
    }
    fn camera_chosen(&self, phone: Fingerprint) -> Option<Fingerprint> {
        self.camera.chosen_for(phone)
    }
    fn camera_front(&self, phone: Fingerprint) -> Option<bool> {
        self.camera.front(phone)
    }
    fn camera_side(&self, phone: Fingerprint, front: bool) {
        self.camera.side(phone, front);
    }
    fn camera_no(&self, _: Fingerprint, call: u64, why: CameraNo) {
        self.camera.no(call, why);
    }
    fn camera_photo(&self, _: Fingerprint, call: u64, photo: u64, total: u64) -> Result<Box<dyn PhotoSink>, NoCamera> {
        self.camera.photo(call, photo, total)
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    _server: Server,
    camera: Arc<Camera>,
    log: Arc<Mutex<Vec<String>>>,
    heard: Arc<Mutex<Option<CameraReady>>>,
    phone: Vec<u8>,
    record: String,
}

fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}

fn rig_with(stuck: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let to = log.clone();
    let camera = Camera::new(move |line| to.lock().unwrap().push(line.to_string()));
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("p.json"))));
    let identity = tether_link::Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let heard = Arc::new(Mutex::new(None));
    let handler = Arc::new(Pc { camera: camera.clone(), stuck, heard: heard.clone() });
    let server = Server::start(options, &identity, store, handler).unwrap();
    let qr = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
    let phone = api::new_identity();
    let record = parse(api::pair(&phone, &qr, "S23"))["ok"].to_string();
    Rig { _dir: dir, _server: server, camera, log, heard, phone, record }
}

fn rig() -> Rig {
    rig_with(false)
}

impl Rig {
    fn open(&self) -> i64 {
        parse(api::open(&self.phone, &self.record))["ok"]["handle"].as_i64().unwrap()
    }
    /// A handle that carries the video of a new call.
    fn stream(&self) -> i64 {
        let call = self.camera.call(720);
        let handle = self.open();
        // Its switch is on, so it is the chosen one.
        api::close({
            let waiting = self.open();
            camera::wait_all(waiting, 0, 0, -1, -1, 1, call as i64, LENSES);
            waiting
        });
        assert!(parse(camera::start(handle, call as i64))["ok"].is_object());
        handle
    }
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

/// Beats until the PC has said `wanted` so many times.
fn hear(handle: i64, wanted: u8, times: usize) {
    let (start, mut heard) = (Instant::now(), 0);
    while heard < times {
        assert!(start.elapsed() < Duration::from_secs(1), "heard it {heard} times");
        let said = camera::swap(handle, BEAT, &[]).expect("it is not over");
        heard += said.iter().filter(|b| **b == wanted).count();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_call_and_a_picture_go_over() {
    let rig = rig();
    let waiting = rig.open();
    assert_eq!(parse(api::state(waiting))["ok"]["camera"], true);
    let call = rig.camera.call(720);
    let size = json!({"call": call, "width": 1280, "height": 720, "fps": 30, "lens": "1"});
    let wait =
        |paused, ready, seen: u64| parse(camera::wait_all(waiting, 0, 0, paused, -1, ready, seen as i64, LENSES));
    assert_eq!(wait(-1, 1, 0), json!({"ok": {"ring": null, "paused": null, "downloads": null, "camera": size}}));
    assert_eq!(wait(1, 1, call), json!({"ok": {"ring": null, "paused": true, "downloads": null, "camera": null}}));
    assert_eq!(wait(0, 0, 0), json!({"ok": {"ring": null, "paused": false, "downloads": null, "camera": null}}));
    assert_eq!(wait(-1, -1, 0)["ok"]["camera"], Value::Null, "it did not speak of a camera");

    assert_eq!(wait(-1, 1, 0)["ok"]["camera"]["call"], call);
    let handle = rig.open();
    assert_eq!(
        parse(camera::start(handle, call as i64)),
        json!({"ok": {"lens": "1", "width": 1280, "height": 720, "fps": 30, "bitrate": 4_000_000,
            "zoom": 100, "x": 0, "y": 0}})
    );
    assert!(camera::swap(handle, LOOK, &[1, 1, 0]).is_some());
    assert!(camera::swap(handle, KEY, &[7; 5000]).is_some());
    assert!(camera::swap(handle, DELTA, &[7; 10]).is_some());
    hear(handle, SHOWN, 2);
    let open = format!("open {call} 1 720");
    assert_eq!(rig.log(), [&open, "look 1 true 0", "picture true 5000", "picture false 10"]);
    // "Back" is pressed on the phone.
    let asking = rig.open();
    assert_eq!(parse(camera::side(asking, false))["ok"]["camera_front"], false);
    assert_eq!(camera::using(asking), r#"{"error":"unreachable"}"#, "it carries no video");
    api::close(asking);
    hear(handle, USE, 1);
    assert_eq!(
        parse(camera::using(handle)),
        json!({"ok": {"lens": "0", "width": 1280, "height": 720, "fps": 30, "bitrate": 4_000_000,
            "zoom": 100, "x": 0, "y": 0}})
    );
    // It is the video now and nothing else.
    assert_eq!(api::state(handle), r#"{"error":"unreachable"}"#);

    // The PC ends it: its word first, and only then it is over.
    rig.camera.end();
    hear(handle, STOP, 1);
    assert_eq!(camera::swap(handle, BEAT, &[]), None);
    // And the waiting connection tells the end as well.
    assert_eq!(wait(-1, 1, call)["ok"]["camera"]["call"], 0);
    api::close(waiting);
}

#[test]
fn the_switch_and_the_tablet_are_one_number() {
    let rig = rig();
    let handle = rig.open();
    for (ready, on, tablet) in [(0, false, false), (1, true, false), (2, false, true), (3, true, true)] {
        camera::wait_all(handle, 0, 0, -1, -1, ready, 5, "[]");
        assert_eq!(
            *rig.heard.lock().unwrap(),
            Some(CameraReady { on, seen: 5, tablet, ..CameraReady::default() }),
            "{ready}"
        );
    }
    camera::wait_all(handle, 0, 0, -1, -1, 1 + 4 + 8, 0, "[]");
    let can = rig.heard.lock().unwrap().clone().unwrap().can;
    assert_eq!(serde_json::to_value(can).unwrap(), json!(["photo", "times"]));
    camera::wait_all(handle, 0, 0, -1, -1, 2 + 16, 0, "[]");
    assert_eq!(serde_json::to_value(rig.heard.lock().unwrap().clone().unwrap().can).unwrap(), json!(["sound"]));
    camera::wait_all(handle, 0, 0, -1, -1, 1 + 32, 0, "[]");
    assert_eq!(serde_json::to_value(rig.heard.lock().unwrap().clone().unwrap().can).unwrap(), json!(["mute"]));
    *rig.heard.lock().unwrap() = None;
    camera::wait_all(handle, 0, 0, -1, -1, -1, 5, "");
    assert_eq!(*rig.heard.lock().unwrap(), None);
    assert_eq!(parse(api::state(handle))["ok"].get("camera_chosen"), None, "it speaks of no camera now");
    camera::wait_all(handle, 0, 0, -1, -1, 3, 0, LENSES);
    let heard = rig.heard.lock().unwrap().clone().unwrap().lenses;
    assert_eq!(serde_json::to_value(heard).unwrap(), serde_json::from_str::<Value>(LENSES).unwrap());
    for odd in ["", "{}", "null", r#"[{"id":"0"}]"#, &LENSES.replace("\"1\"", "\"a name that is too long\"")] {
        assert_eq!(camera::wait_all(handle, 0, 0, -1, -1, 1, 0, odd), r#"{"error":"invalid"}"#, "{odd}");
    }
    assert_eq!(parse(api::state(handle))["ok"]["camera_chosen"], json!({"here": true, "name": "S23"}));
    api::close(handle);
}

#[test]
fn the_phone_ends_it() {
    let rig = rig();
    let handle = rig.stream();
    assert!(camera::swap(handle, END, b"s").is_some());
    api::close(handle);
    assert_eq!(camera::swap(handle, BEAT, &[]), None);
    let start = Instant::now();
    while rig.log().len() < 3 && start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rig.log()[1..], ["end stopped", "closed"]);
}

/// The array that Kotlin sends from is used again and again, and may be longer than what is in it.
#[test]
fn a_size_beyond_the_data_is_refused() {
    assert_eq!(camera::body_size(10, 10), Some(10));
    assert_eq!(camera::body_size(0, 10), Some(0));
    for (size, have) in [(11, 10), (-1, 10), (i32::MIN, 0), (MAX_PICTURE as i32 + 1, MAX_PICTURE + 1)] {
        assert_eq!(camera::body_size(size, have), None, "{size} of {have}");
    }
}

#[test]
fn an_unknown_kind_or_reason_is_refused() {
    let rig = rig();
    for (kind, body) in
        [(9, &[][..]), (0, &[]), (-1, &[]), (256 + BEAT, &[]), (KEY, &[]), (LOOK, &[4, 0, 0]), (LOOK, &[0, 0])]
    {
        let handle = rig.stream();
        assert_eq!(camera::swap(handle, kind, body), None, "kind {kind}");
        assert_eq!(camera::swap(handle, BEAT, &[]), None, "nothing goes on after that");
    }
    let sent: Vec<_> = rig.log().into_iter().filter(|l| !l.starts_with("open") && l != "closed").collect();
    assert_eq!(sent, [""; 0], "nothing was sent");

    let handle = rig.open();
    for why in ["tired", "", "Off"] {
        assert_eq!(camera::no(handle, 7, why), r#"{"error":"invalid"}"#, "{why}");
    }
    assert_eq!(camera::no(handle, -7, "off"), r#"{"error":"invalid"}"#);
    for why in ["off", "touch", "in_use", "stopped", "too_hot", "failed"] {
        assert_eq!(camera::no(handle, 7, why), r#"{"ok":null}"#, "{why}");
    }
    // The last of the connections above may be noted as closed only now.
    let said: Vec<_> = rig.log().into_iter().filter(|l| l.starts_with("no ")).collect();
    assert_eq!(said, ["no 7 off", "no 7 touch", "no 7 in_use", "no 7 stopped", "no 7 too_hot", "no 7 failed"]);
    api::close(handle);
}

#[test]
fn every_refusal_has_its_code() {
    let rig = rig();
    let refused = |call: u64, code: &str| {
        let handle = rig.open();
        assert_eq!(parse(camera::start(handle, call as i64)), json!({ "error": code }));
        assert_eq!(api::state(handle), r#"{"error":"unreachable"}"#, "the handle is used up");
    };
    refused(7, "camera_gone");
    let call = rig.camera.call(720);
    refused(call - 1, "camera_gone");
    rig.camera.turn(false);
    refused(call, "camera_off");
    for (why, code) in [(NoCamera::Taken, "camera_taken"), (NoCamera::Home, "camera_home")] {
        assert_eq!(camera::code(why), code);
    }
    assert_eq!(camera::start(-5, 7), r#"{"error":"unreachable"}"#);
    assert_eq!(camera::start(rig.open(), -7), r#"{"error":"invalid"}"#);
}

#[test]
fn cut_ends_a_swap_from_another_thread() {
    let rig = rig_with(true);
    let handle = rig.stream();
    let (sent, told) = std::sync::mpsc::channel();
    let sender = std::thread::spawn(move || {
        let picture = vec![7; MAX_PICTURE];
        // Until no more fits between here and there.
        while camera::swap(handle, KEY, &picture).is_some() {
            let _ = sent.send(Instant::now());
        }
        Instant::now()
    });
    // It hangs: nothing has gone over for a while.
    while told.recv_timeout(Duration::from_millis(500)).is_ok() {}
    assert!(!sender.is_finished(), "it did not hang");
    let cut = Instant::now();
    api::cut(handle);
    let over = sender.join().unwrap();
    assert!(over.saturating_duration_since(cut) < Duration::from_millis(200), "{:?}", over - cut);
}

#[test]
fn a_photo_goes_over_a_handle_of_its_own() {
    let rig = rig();
    let (call, waiting) = (rig.camera.call(720), rig.open());
    camera::wait_all(waiting, 0, 0, -1, -1, 1 + 4, call as i64, LENSES);
    let handle = rig.open();
    assert!(parse(camera::start(handle, call as i64))["ok"].is_object());
    assert_eq!(camera::photo(handle), r#"{"ok":null}"#);
    assert!(rig.camera.take_photo(3));
    hear(handle, PHOTO, 1);
    assert_eq!(parse(camera::photo(handle)), json!({"ok": {"photo": 3, "call": call}}));
    assert_eq!(camera::photo(handle), r#"{"ok":null}"#, "once");

    let send = |photo, jpeg: &[u8]| {
        let own = rig.open();
        let said = camera::send_photo(own, call as i64, photo, jpeg);
        assert_eq!(api::state(own), r#"{"error":"unreachable"}"#, "the handle is gone");
        said
    };
    assert_eq!(send(-1, b"a"), r#"{"error":"invalid"}"#);
    assert_eq!(send(4, b"a"), r#"{"error":"camera_gone"}"#);
    assert_eq!(send(3, &[1; 700_000]), r#"{"ok":null}"#);
    assert!(rig.camera.take_photo(999));
    assert_eq!(send(999, &[1; 700_000]), r#"{"error":"photo_space"}"#);
    assert!(rig.log().iter().any(|line| line.starts_with("photo 3 700000 ")), "{:?}", rig.log());
    // The video has gone on meanwhile.
    assert!(camera::swap(handle, BEAT, &[]).is_some());
    for handle in [handle, waiting] {
        api::close(handle);
    }
}
