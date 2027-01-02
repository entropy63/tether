//! The phone as the PC's camera, over real sockets on this machine, with a pretend PC and a
//! pretend phone. No camera is opened and no picture is one.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tether_link::camera::{
    CameraCall, CameraInfo, CameraNo, CameraReady, CameraSink, CameraStream, CameraView, Can, Lens, LensId, LensKind,
    NoCamera, Packet, PhotoAsk, PhotoNo, Rate, Stands, HERE, PHOTO, SHOWN, STOP, USE, VIEW, WANT_KEY,
};
use tether_link::client::{self, LinkError};
use tether_link::photo::{NotKept, PhotoRefused, PhotoSink, MAX_PHOTO};
use tether_link::server::{Handler, Server, ServerOptions, WaitAsk, Woken};
use tether_link::types::{Request, Response};
use tether_link::{Command, CommandError, Fingerprint, Identity, PhoneStore, Session, State, WakeTarget};

#[path = "../examples/fake-pc-camera/camera.rs"]
mod fake;
use fake::Camera;

struct Pc {
    camera: Arc<Camera>,
    /// Answers every wait at once as if a call stood, whatever the phone said.
    pushy: bool,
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
    fn wait_ring(&self, _: Fingerprint, seen: u64, _: Duration) -> Option<Option<u64>> {
        Some(Some(seen + 1))
    }
    fn wait_ring_or_audio(
        &self,
        _: Fingerprint,
        seen: u64,
        paused: bool,
        _: Duration,
    ) -> Option<(Option<u64>, Option<bool>)> {
        Some((Some(seen + 1), Some(!paused)))
    }
    fn wait_all(&self, phone: Fingerprint, ask: &WaitAsk, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<Woken> {
        if self.pushy {
            return Some(Woken { camera: Some(call_7()), ..Woken::default() });
        }
        if ask.camera.is_none() {
            let (ring, paused) = match ask.paused {
                Some(paused) => self.wait_ring_or_audio(phone, ask.seen, paused, timeout)?,
                None => (self.wait_ring(phone, ask.seen, timeout)?, None),
            };
            return Some(Woken { ring, paused, ..Woken::default() });
        }
        Some(self.camera.wait(phone, ask, timeout, gone))
    }
    fn camera(&self, phone: Fingerprint, call: u64) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
        self.camera.open(phone, call)
    }
    fn camera_front(&self, phone: Fingerprint) -> Option<bool> {
        self.camera.front(phone)
    }
    fn camera_side(&self, phone: Fingerprint, front: bool) {
        self.camera.side(phone, front);
    }
    fn camera_chosen(&self, phone: Fingerprint) -> Option<Fingerprint> {
        self.camera.chosen_for(phone)
    }
    fn camera_no(&self, _: Fingerprint, call: u64, why: CameraNo) {
        self.camera.no(call, why);
    }
    fn camera_photo(&self, _: Fingerprint, call: u64, photo: u64, total: u64) -> Result<Box<dyn PhotoSink>, NoCamera> {
        self.camera.photo(call, photo, total)
    }
}

fn id(text: &str) -> LensId {
    LensId::new(text).unwrap()
}

fn lens(name: &str, front: bool, kind: LensKind, zoom: u16, sizes: &[u16]) -> Lens {
    Lens { id: id(name), front, kind, zoom, least: 100, most: 800, moves: true, sizes: sizes.into(), rates: vec![] }
}

fn rates(all: &[u8]) -> Vec<Rate> {
    all.iter().map(|fps| Rate { fps: *fps, most: 1080 }).collect()
}

/// As of a phone with one camera in front and three at the back.
fn lenses() -> Vec<Lens> {
    vec![
        lens("1", true, LensKind::Front, 100, &[360, 720, 1080]),
        lens("0", false, LensKind::Main, 100, &[360, 540, 720, 1080, 1440, 2160, 4320]),
        lens("2", false, LensKind::Wide, 60, &[720, 1080, 2160]),
        lens("0/5", false, LensKind::Tele, 300, &[540, 1080]),
    ]
}

fn ready(on: bool, seen: u64) -> CameraReady {
    CameraReady { on, seen, tablet: false, lenses: lenses(), can: Can::default() }
}

fn on() -> CameraReady {
    ready(true, 0)
}

/// What a phone of which nothing was chosen sends.
fn first() -> CameraInfo {
    CameraInfo::new(id("1"), 720)
}

fn call_7() -> CameraCall {
    CameraCall::new(7, &first())
}

struct Rig {
    camera: Arc<Camera>,
    /// What the PC noted.
    log: Arc<Mutex<Vec<String>>>,
    store: Arc<Mutex<PhoneStore>>,
    server: Server,
    pc: Fingerprint,
    _dir: tempfile::TempDir,
}

struct Phone {
    identity: Identity,
    record: client::PcRecord,
}

impl Phone {
    fn open(&self) -> Session {
        Session::connect(&self.identity, self.record.pc, self.record.last.unwrap()).unwrap()
    }
    fn wait(&self, secs: u32, ready: CameraReady) -> Option<CameraCall> {
        self.open().wait_all(secs, 0, None, None, Some(ready)).unwrap().camera
    }
    /// Its switch is pressed, as the phone tells it.
    fn turn_on(&self) {
        for on in [false, true] {
            self.open().wait_all(0, 0, None, None, Some(ready(on, 0))).unwrap();
        }
    }
    fn stream(&self, call: u64) -> CameraStream {
        // So that one is chosen; it takes nobody's place.
        self.wait(0, ready(true, call));
        self.open().camera(call).unwrap().unwrap()
    }
}

fn rig_with(pushy: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let to = log.clone();
    let camera = Camera::new(move |line| to.lock().unwrap().push(line.to_string()));
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let handler = Arc::new(Pc { camera: camera.clone(), pushy });
    let server = Server::start(options, &identity, store.clone(), handler).unwrap();
    Rig { camera, log, store, server, pc: identity.fingerprint(), _dir: dir }
}

fn rig() -> Rig {
    rig_with(false)
}

impl Rig {
    fn phone(&self) -> Phone {
        let qr = self.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
        let identity = Identity::generate().unwrap();
        let record = client::pair(&identity, &qr, "Phone").unwrap();
        Phone { identity, record }
    }
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    /// What the PC has noted, once it is so many lines.
    fn logged(&self, lines: usize) -> Vec<String> {
        until(Duration::from_secs(5), || self.log().len() >= lines);
        self.log()
    }
}

fn until(time: Duration, what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < time, "it did not happen");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Beats until the PC has said all of `wanted`, in any order; everything it said.
fn hear(stream: &mut CameraStream, wanted: &[u8], time: Duration) -> Vec<u8> {
    let (start, mut heard) = (Instant::now(), Vec::new());
    while !wanted.iter().all(|byte| heard.contains(byte)) {
        assert!(start.elapsed() < time, "heard only {heard:?}");
        heard.extend(stream.swap(&Packet::Beat).unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
    heard
}

/// Beats until the connection is over.
fn over(stream: &mut CameraStream) -> io::Error {
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(5), "it goes on");
        if let Err(e) = stream.swap(&Packet::Beat) {
            return e;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn picture(key: bool, size: usize) -> Packet {
    Packet::Picture { key, data: vec![7; size] }
}

#[test]
fn old_and_new_understand_each_other() {
    // An older PC says nothing of a camera, and a PC that has none sends what it always sent.
    assert_eq!(serde_json::from_str::<State>(r#"{"volume":50}"#).unwrap().camera, None);
    assert!(!serde_json::to_string(&State::default()).unwrap().contains("camera"));
    for (camera, said) in [(Some(false), json!(false)), (Some(true), json!(true))] {
        let state = State { camera, ..State::default() };
        let sent = serde_json::to_value(&state).unwrap();
        assert_eq!(sent["camera"], said);
        assert_eq!(serde_json::from_value::<State>(sent).unwrap(), state);
    }
    // A phone that does not use it asks letter for letter as before.
    let wait = |paused, camera| {
        serde_json::to_string(&Request::Wait { secs: 5, seen: 0, paused, downloads: None, camera }).unwrap()
    };
    assert_eq!(wait(None, None), r#"{"type":"wait","secs":5,"seen":0}"#);
    assert_eq!(wait(Some(true), None), r#"{"type":"wait","secs":5,"seen":0,"paused":true}"#);
    let bare = CameraReady { on: true, ..CameraReady::default() };
    assert_eq!(wait(None, Some(bare.clone())), r#"{"type":"wait","secs":5,"seen":0,"camera":{"on":true,"seen":0}}"#);
    let told = CameraReady { on: true, lenses: lenses().split_off(3), ..CameraReady::default() };
    assert_eq!(
        wait(None, Some(told)),
        concat!(
            r#"{"type":"wait","secs":5,"seen":0,"camera":{"on":true,"seen":0,"lenses":["#,
            r#"{"id":"0/5","front":false,"kind":"tele","zoom":300,"least":100,"most":800,"moves":true,"sizes":[540,1080]}]}}"#
        )
    );
    assert_eq!(
        wait(None, Some(CameraReady { on: true, tablet: true, ..CameraReady::default() })),
        r#"{"type":"wait","secs":5,"seen":0,"camera":{"on":true,"seen":0,"tablet":true}}"#
    );
    assert_eq!(serde_json::from_str::<CameraReady>(r#"{"on":true,"seen":0}"#).unwrap(), bare);
    // What a phone can do is a list, so that a later one may have more.
    let can = Can { photo: true, times: true, sound: true, mute: false };
    assert_eq!(
        wait(None, Some(CameraReady { on: true, can, ..CameraReady::default() })),
        r#"{"type":"wait","secs":5,"seen":0,"camera":{"on":true,"seen":0,"can":["photo","times","sound"]}}"#
    );
    let later: CameraReady = serde_json::from_str(r#"{"on":true,"seen":0,"can":["fly","times"]}"#).unwrap();
    assert_eq!(later.can, Can { times: true, ..Can::default() });
    // No sound because the person does not want it is not the same as no sound because the phone is too old.
    let mute: CameraReady = serde_json::from_str(r#"{"on":true,"seen":0,"can":["mute"]}"#).unwrap();
    assert_eq!(mute.can, Can { mute: true, ..Can::default() });
    let Request::Wait { paused: None, camera: None, .. } =
        serde_json::from_str(r#"{"type":"wait","secs":5,"seen":0}"#).unwrap()
    else {
        panic!("an older phone");
    };
    // And is answered as before.
    let answer = |camera| {
        serde_json::to_string(&Response::Wait { ring: Some(3), paused: None, downloads: None, camera }).unwrap()
    };
    assert_eq!(answer(None), r#"{"type":"wait","ring":3,"paused":null}"#);
    assert_eq!(
        answer(Some(call_7())),
        r#"{"type":"wait","ring":3,"paused":null,"camera":{"call":7,"width":1280,"height":720,"fps":30,"lens":"1"}}"#
    );
    let old: Response = serde_json::from_str(r#"{"type":"wait","ring":null}"#).unwrap();
    assert_eq!(old, Response::Wait { ring: None, paused: None, downloads: None, camera: None });

    let request = |r: Request| serde_json::to_value(r).unwrap();
    assert_eq!(request(Request::Camera { call: 7 }), json!({"type": "camera", "call": 7}));
    assert_eq!(request(Request::CameraSide { front: true }), json!({"type": "camera_side", "front": true}));
    assert_eq!(
        request(Request::CameraNo { call: 7, why: CameraNo::InUse }),
        json!({"type": "camera_no", "call": 7, "why": "in_use"})
    );
    assert_eq!(
        request(Request::CameraPhoto { call: 7, photo: 3, total: 9 }),
        json!({"type": "camera_photo", "call": 7, "photo": 3, "total": 9})
    );
    let info = first();
    for (said, response) in [
        (
            json!({"type": "camera", "info": {"lens": "1", "width": 1280, "height": 720, "fps": 30, "bitrate": 4_000_000,
                "zoom": 100, "x": 0, "y": 0}}),
            Response::Camera { info },
        ),
        (json!({"type": "no_camera", "why": "taken"}), Response::NoCamera { why: NoCamera::Taken }),
        (json!({"type": "noted"}), Response::Noted),
    ] {
        assert_eq!(serde_json::to_value(&response).unwrap(), said);
        assert!(serde_json::from_value::<Response>(said).unwrap() == response);
    }
    // A rate is said only where the lens has told of some.
    let rates = Lens { rates: rates(&[15, 60]), ..lens("1", true, LensKind::Front, 100, &[720]) };
    let said = serde_json::to_string(&rates).unwrap();
    assert!(said.ends_with(r#""sizes":[720],"rates":[{"fps":15,"most":1080},{"fps":60,"most":1080}]}"#), "{said}");
    let held = info.held(15);
    assert_eq!(
        serde_json::to_value(Response::Camera { info: held }).unwrap(),
        json!({"type": "camera", "info": {"lens": "1", "width": 1280, "height": 720, "fps": 15, "steady": true,
            "bitrate": 2_400_000, "zoom": 100, "x": 0, "y": 0}})
    );
    assert_eq!(
        serde_json::to_string(&CameraCall::new(7, &held)).unwrap(),
        r#"{"call":7,"width":1280,"height":720,"fps":15,"steady":true,"lens":"1"}"#
    );
    // Words of a later version.
    assert_eq!(serde_json::from_str::<LensKind>(r#""fisheye""#).unwrap(), LensKind::Other);
    assert_eq!(serde_json::from_str::<CameraNo>(r#""on_fire""#).unwrap(), CameraNo::Failed);
    assert_eq!(serde_json::from_str::<NoCamera>(r#""on_fire""#).unwrap(), NoCamera::Gone);
}

#[test]
fn an_older_phone_waits_as_before() {
    let rig = rig();
    let phone = rig.phone();
    rig.camera.call(720);
    let mut session = phone.open();
    assert_eq!(session.wait(5, 2), Ok(Some(3)));
    assert_eq!(session.wait_watching(5, 2, true), Ok((Some(3), Some(false))));
    let woken = session.wait_all(5, 2, Some(true), None, None).unwrap();
    assert_eq!(woken, Woken { ring: Some(3), paused: Some(false), ..Woken::default() });
}

#[test]
fn a_phone_is_called_and_sends_its_camera() {
    let rig = rig();
    let phone = rig.phone();
    assert_eq!(phone.open().state().unwrap().camera, Some(true));
    let (camera, calling) = (rig.camera.clone(), Duration::from_millis(200));
    let caller = std::thread::spawn(move || {
        std::thread::sleep(calling);
        camera.call(720)
    });
    let asked = Instant::now();
    let called = phone.wait(10, on()).unwrap();
    assert!((calling..Duration::from_secs(2)).contains(&asked.elapsed()), "{:?}", asked.elapsed());
    let call = caller.join().unwrap();
    assert_eq!(called, CameraCall { call, ..call_7() });

    let mut stream = phone.stream(call);
    assert_eq!(stream.info(), first());
    let sent =
        [Packet::Look { turn: 3, front: true, warm: 0 }, picture(true, 70_000), picture(false, 9), picture(false, 1)];
    let mut heard = Vec::new();
    for packet in &sent {
        heard.extend(stream.swap(packet).unwrap());
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        heard.extend(stream.swap(&Packet::Beat).unwrap());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(heard.iter().filter(|b| **b == SHOWN).count(), 3, "{heard:?}");
    assert!(heard.contains(&HERE), "the PC says that it is there: {heard:?}");
    let open = format!("open {call} 1 720");
    assert_eq!(rig.log(), [&open, "look 3 true 0", "picture true 70000", "picture false 9", "picture false 1"]);
}

#[test]
fn a_call_and_its_end_are_each_told_once() {
    let rig = rig();
    let phone = rig.phone();
    let call = rig.camera.call(1080);
    let known = ready(true, call);
    assert_eq!(phone.wait(10, on()), Some(CameraCall { call, ..call_7() }), "not more than was chosen");
    assert_eq!(phone.wait(0, known.clone()), None);
    rig.camera.end();
    assert_eq!(phone.wait(10, known), Some(CameraCall::default()));
    assert_eq!(phone.wait(0, on()), None);
    assert_eq!(phone.open().camera(call).unwrap().err(), Some(NoCamera::Gone));
}

/// Whatever the PC's part of the app says, the link does not pass it on.
#[test]
fn a_phone_with_its_switch_off_is_never_called() {
    let rig = rig_with(true);
    let phone = rig.phone();
    assert_eq!(phone.wait(5, on()), Some(call_7()));
    assert_eq!(phone.wait(5, ready(false, 0)), None);
    assert_eq!(phone.open().wait_all(5, 0, None, None, None).unwrap().camera, None);
}

#[test]
fn with_the_switch_on_the_pc_off_nothing_is_taken() {
    let rig = rig();
    let phone = rig.phone();
    let call = rig.camera.call(720);
    let mut stream = phone.stream(call);
    rig.camera.turn(false);
    assert!(hear(&mut stream, &[STOP], Duration::from_millis(500)).ends_with(&[STOP]));
    assert_eq!(phone.open().state().unwrap().camera, Some(false));
    assert_eq!(phone.open().camera(call).unwrap().err(), Some(NoCamera::Off));
    assert_eq!(phone.wait(0, on()), None);
}

/// The rate from the first call on, and another one in the middle of it.
#[test]
fn the_rate_is_told_to_a_phone_that_has_some() {
    let rig = rig();
    let phone = rig.phone();
    let has = |seen| {
        let lenses = lenses().into_iter().map(|l| Lens { rates: rates(&[15, 24, 30, 60, 90]), ..l }).collect();
        CameraReady { lenses, ..ready(true, seen) }
    };
    phone.wait(0, has(0));
    let choose = |rate| rig.camera.set(|phones, one| phones.use_rate(one, id("1"), rate));
    choose(24);
    let call = rig.camera.call(720);
    assert_eq!(phone.wait(10, has(0)), Some(CameraCall { call, fps: 24, steady: true, ..call_7() }));
    let mut stream = phone.open().camera(call).unwrap().unwrap();
    assert_eq!(stream.info(), first().held(24));
    for (rate, info) in [(15, first().held(15)), (0, first()), (60, first().held(60)), (30, first().held(30))] {
        choose(rate);
        hear(&mut stream, &[USE], Duration::from_millis(500));
        assert_eq!(stream.info(), info);
    }
}

#[test]
fn the_pc_can_ask_for_things() {
    let rig = rig();
    let phone = rig.phone();
    let mut stream = phone.stream(rig.camera.call(720));
    rig.camera.want_key();
    rig.camera.flip();
    hear(&mut stream, &[WANT_KEY, USE], Duration::from_millis(500));
    assert_eq!(stream.info(), CameraInfo::new(id("0"), 720));
}

/// Lens and quality, from both sides, while an app uses the camera and sees only its own size.
#[test]
fn lens_and_quality_change_in_the_middle_of_it() {
    let rig = rig();
    let phone = rig.phone();
    let (rig, phone) = (&rig, &phone);
    let mut stream = phone.stream(rig.camera.call(1440));
    let mut told = |change: &dyn Fn()| {
        change();
        let heard = hear(&mut stream, &[USE], Duration::from_millis(500));
        assert_eq!(heard.iter().filter(|b| **b == USE).count(), 1);
        (stream.info().lens, stream.info().height, stream.info().bitrate)
    };
    let quality = |lens: LensId, height| move || rig.camera.set(|phones, one| phones.use_height(one, lens, height));
    let (front, main, wide) = (id("1"), id("0"), id("2"));
    assert_eq!(told(&quality(front, 1080)), (front, 1080, 8_000_000));
    assert_eq!(told(&|| rig.camera.set(|phones, one| phones.use_lens(one, wide))), (wide, 720, 4_000_000));
    // The app has opened 1440, so nothing sharper is sent; this lens then has only 1080.
    assert_eq!(told(&quality(wide, 2160)), (wide, 1080, 8_000_000));
    // On the phone "Front" and "Back" are pressed: the lens and its quality of before.
    let side = |front| move || drop(phone.open().camera_side(front).unwrap());
    assert_eq!(told(&side(true)), (front, 1080, 8_000_000));
    assert_eq!(told(&side(false)), (wide, 1080, 8_000_000));
    assert_eq!(told(&|| rig.camera.set(|phones, one| phones.use_lens(one, main))), (main, 720, 4_000_000));
    assert_eq!(told(&quality(main, 2160)), (main, 1440, 14_000_000));
}

/// The picture is dragged: no new picture to begin with, no new call, and only the newest counts.
#[test]
fn zoom_and_place_reach_the_phone_while_it_sends() {
    let rig = rig();
    let phone = rig.phone();
    let call = rig.camera.call(720);
    let mut stream = phone.stream(call);
    let look = |zoom, x| {
        rig.camera.set(|phones, one| {
            phones.look(one, CameraView { zoom, x, y: 0 });
            false
        });
    };
    let (start, mut heard) = (Instant::now(), Vec::new());
    while start.elapsed() < Duration::from_millis(500) {
        look(300, start.elapsed().as_millis() as i16);
        heard.extend(stream.swap(&picture(false, 100)).unwrap());
        std::thread::sleep(Duration::from_millis(2));
    }
    look(300, 777);
    while stream.info().view.x != 777 {
        assert!(start.elapsed() < Duration::from_secs(2));
        heard.extend(stream.swap(&Packet::Beat).unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
    let views = heard.iter().filter(|b| **b == VIEW).count();
    assert!((4..=13).contains(&views), "{views}");
    assert!(!heard.contains(&USE) && !heard.contains(&WANT_KEY));
    // Dialled anew, it begins where it was; the next app does not.
    assert_eq!(phone.stream(call).info().view, CameraView { zoom: 300, x: 777, y: 0 });
    rig.camera.end();
    assert_eq!(phone.stream(rig.camera.call(720)).info().view, CameraView::default());
}

#[test]
fn front_or_back_is_one_value_on_both_sides() {
    let rig = rig();
    let phone = rig.phone();
    let mut session = phone.open();
    let front = |session: &mut Session| session.state().unwrap().camera_front;
    assert_eq!(front(&mut session), None, "it has told of no lens yet");
    phone.turn_on();
    assert_eq!(front(&mut session), Some(true));
    assert_eq!(session.camera_side(false).unwrap().camera_front, Some(false));
    rig.camera.flip();
    assert_eq!(front(&mut session), Some(true));
    // One that has no camera at the back.
    let mut one = on();
    one.lenses.truncate(1);
    phone.wait(0, one);
    assert_eq!(session.camera_side(false).unwrap().camera_front, Some(true));
}

#[test]
fn a_phone_without_a_lens_is_not_called() {
    let rig = rig();
    let phone = rig.phone();
    let call = rig.camera.call(720);
    let none = CameraReady { on: true, ..CameraReady::default() };
    assert_eq!(phone.wait(0, none), None);
    assert_eq!(rig.camera.stands(), Some(Stands::Cannot));
    assert_eq!(phone.wait(0, on()).map(|c| c.call), Some(call));
}

/// However much a phone tells, only so much is kept.
#[test]
fn a_phone_cannot_tell_too_much() {
    let rig = rig();
    let phone = rig.phone();
    let many = (0..40).map(|i| lens(&format!("{i}"), false, LensKind::Other, 100, &[360, 720, 721, 0, u16::MAX]));
    phone.wait(0, CameraReady { on: true, lenses: many.collect(), ..CameraReady::default() });
    rig.camera.set(|phones, one| {
        let lenses = &phones.device(one).unwrap().lenses;
        assert_eq!(lenses.len(), 8);
        assert!(lenses.iter().all(|l| l.sizes == [360, 720]));
        false
    });
}

#[test]
fn the_pc_ends_it() {
    let rig = rig();
    let phone = rig.phone();
    let mut stream = phone.stream(rig.camera.call(720));
    stream.swap(&picture(true, 5000)).unwrap();
    rig.logged(2);
    rig.camera.end();
    let heard = hear(&mut stream, &[STOP], Duration::from_millis(500));
    assert_eq!(heard.last(), Some(&STOP), "{heard:?}");
    assert_eq!(stream.swap(&picture(false, 10)).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(rig.logged(3)[2..], ["closed"]);
}

/// Also when the phone has more on the way than the PC has read.
#[test]
fn the_end_is_heard_in_the_middle_of_pictures() {
    let rig = rig();
    let phone = rig.phone();
    let mut stream = phone.stream(rig.camera.call(720));
    let ending = {
        let camera = rig.camera.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            camera.end();
        })
    };
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(5));
        if stream.swap(&picture(false, 60_000)).expect("the word before the end").contains(&STOP) {
            break;
        }
        // As fast as a camera could ever be.
        std::thread::sleep(Duration::from_millis(1));
    }
    ending.join().unwrap();
}

#[test]
fn the_phone_ends_it_with_a_reason() {
    let rig = rig();
    let phone = rig.phone();
    let call = rig.camera.call(720);
    let mut stream = phone.stream(call);
    // Answers the phone has not read must not lose its last word.
    for _ in 0..3 {
        stream.swap(&picture(true, 3000)).unwrap();
    }
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    stream.swap(&Packet::End(CameraNo::TooHot)).unwrap();
    assert!(start.elapsed() < Duration::from_millis(500), "{:?}", start.elapsed());
    assert!(stream.swap(&Packet::Beat).is_err());
    drop(stream);
    assert_eq!(rig.logged(6)[4..], ["end too_hot", "closed"]);
}

#[test]
fn a_phone_that_just_goes_is_noticed() {
    let rig = rig();
    let phone = rig.phone();
    let stream = phone.stream(rig.camera.call(720));
    drop(stream);
    assert_eq!(rig.logged(2)[1..], ["closed"]);
}

#[test]
fn silence_ends_it_after_four_seconds() {
    let rig = rig();
    let phone = rig.phone();
    let _stream = phone.stream(rig.camera.call(720));
    let start = Instant::now();
    until(Duration::from_secs(8), || rig.log().last().is_some_and(|l| l == "closed"));
    let took = start.elapsed();
    assert!((Duration::from_secs(4)..Duration::from_millis(5500)).contains(&took), "{took:?}");
}

#[test]
fn odd_bytes_end_it() {
    let rig = rig();
    let phone = rig.phone();
    let call = rig.camera.call(720);
    for odd in [[0, 64, 0, 1, 2], [0, 0, 0, 0, 1], [0, 0, 0, 0, 9]] {
        rig.log.lock().unwrap().clear();
        let mut stream = phone.stream(call);
        stream.send_raw(&odd).unwrap();
        over(&mut stream);
        assert_eq!(rig.logged(2), [format!("open {call} 1 720"), "closed".into()], "{odd:?}");
    }
}

#[test]
fn nothing_the_pc_would_refuse_is_sent() {
    let rig = rig();
    let phone = rig.phone();
    let mut stream = phone.stream(rig.camera.call(720));
    for odd in [
        picture(true, 0),
        picture(true, tether_link::camera::MAX_PICTURE + 1),
        Packet::Look { turn: 4, front: true, warm: 0 },
        Packet::Look { turn: 0, front: true, warm: 3 },
    ] {
        assert_eq!(stream.swap(&odd).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{odd:?}");
    }
    let largest = picture(true, tether_link::camera::MAX_PICTURE);
    stream.swap(&largest).unwrap();
    assert_eq!(rig.logged(2)[1], "picture true 4194304");
}

#[test]
fn an_unpaired_phone_gets_no_camera() {
    let rig = rig();
    rig.camera.call(720);
    let address: SocketAddr = (Ipv4Addr::LOCALHOST, rig.server.port()).into();
    let stranger = || Session::connect(&Identity::generate().unwrap(), rig.pc, address).unwrap();
    assert_eq!(stranger().camera(7).err(), Some(LinkError::NotPaired));
    assert_eq!(stranger().camera_no(7, CameraNo::Off), Err(LinkError::NotPaired));
    assert_eq!(stranger().wait_all(5, 0, None, None, Some(on())).err(), Some(LinkError::NotPaired));
    assert_eq!(rig.log(), [""; 0]);
}

#[test]
fn no_is_told() {
    let rig = rig();
    let phone = rig.phone();
    let mut session = phone.open();
    session.camera_no(7, CameraNo::Touch).unwrap();
    // The same connection goes on.
    session.camera_no(7, CameraNo::Off).unwrap();
    assert_eq!(rig.log(), ["no 7 touch", "no 7 off"]);
}

#[test]
fn only_the_chosen_phone_is_called() {
    let rig = rig();
    let (phone, tablet) = (rig.phone(), rig.phone());
    phone.turn_on();
    tablet.turn_on();
    let call = rig.camera.call(720);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| phone.wait(1, on()));
        assert_eq!(tablet.wait(10, on()).map(|c| c.call), Some(call), "turned on last");
        let _stream = tablet.stream(call);
        assert_eq!(waiting.join().unwrap(), None);
        assert_eq!(phone.open().camera(call).unwrap().err(), Some(NoCamera::Taken));
    });
    // Switched off there, no other camera goes on in its place.
    assert_eq!(tablet.wait(0, ready(false, call)), None);
    assert_eq!(rig.camera.stands(), Some(Stands::Off));
    assert_eq!(phone.wait(1, on()), None);
    // And it is called again once it is on.
    assert_eq!(tablet.wait(10, on()).map(|c| c.call), Some(call));
}

/// A phone that has heard the call waits on, up to two minutes, for its end. If it leaves, the
/// PC knows that soon, and nobody else is called.
#[test]
fn a_chosen_phone_that_has_gone_is_away_and_nobody_else_is_called() {
    let rig = rig();
    let (phone, tablet) = (rig.phone(), rig.phone());
    phone.turn_on();
    tablet.turn_on();
    let call = rig.camera.call(720);
    let mut session = tablet.open();
    assert_eq!(session.wait_all(10, 0, None, None, Some(on())).unwrap().camera.map(|c| c.call), Some(call));
    assert_eq!(rig.camera.stands(), Some(Stands::Ready));
    let closer = session.closer().unwrap();
    let left = Instant::now();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(move || session.wait_all(15, 0, None, None, Some(ready(true, call))));
        std::thread::sleep(Duration::from_millis(200));
        closer.close();
        // An error, or on Windows perhaps the PC's last answer: nobody hears it any more.
        let _ = waiting.join().unwrap();
    });
    until(Duration::from_secs(6), || rig.camera.stands() == Some(Stands::Away));
    assert!(left.elapsed() < Duration::from_secs(6), "{:?}", left.elapsed());
    assert_eq!(phone.wait(1, on()), None);
    assert_eq!(tablet.wait(10, on()).map(|c| c.call), Some(call), "it is back");
}

#[test]
fn each_device_hears_which_one_is_the_camera() {
    let rig = rig();
    let (phone, tablet) = (rig.phone(), rig.phone());
    let first = rig.store.lock().unwrap().phones()[0].fingerprint;
    PhoneStore::rename(&rig.store, first, "My phone").unwrap();
    let chosen = |one: &Phone| {
        let state = serde_json::to_value(one.open().state().unwrap()).unwrap();
        state.get("camera_chosen").cloned()
    };
    phone.turn_on();
    assert_eq!(chosen(&phone), Some(json!({"here": true, "name": "My phone"})));
    // It has not spoken of a camera, as an older one: it hears nothing of it.
    assert_eq!(chosen(&tablet), None);
    tablet.wait(0, CameraReady { tablet: true, ..ready(false, 0) });
    assert_eq!(chosen(&tablet), Some(json!({"here": false, "name": "My phone"})));
    // "Use this tablet", with the switch on or off before: the same words, off and then on.
    tablet.turn_on();
    assert_eq!(chosen(&tablet).unwrap()["here"], true);
    assert_eq!(chosen(&phone).unwrap()["here"], false);
    phone.turn_on();
    assert_eq!(chosen(&phone).unwrap()["here"], true);
    // And what an app's command is answered with says it too.
    assert_eq!(phone.open().run(Command::PlayPause).unwrap().camera_chosen.map(|c| c.here), Some(true));
}

#[test]
fn another_phone_is_picked_while_an_app_uses_the_camera() {
    let rig = rig();
    let (phone, tablet) = (rig.phone(), rig.phone());
    phone.turn_on();
    let call = rig.camera.call(720);
    let mut old = phone.stream(call);
    // On the tablet the switch is pressed.
    tablet.turn_on();
    hear(&mut old, &[STOP], Duration::from_millis(500));
    let knows = ready(true, call);
    assert_eq!(phone.wait(10, knows.clone()), Some(CameraCall::default()));
    let second = tablet.wait(10, on()).unwrap();
    assert_ne!(second.call, call);
    assert_eq!(phone.open().camera(call).unwrap().err(), Some(NoCamera::Gone));
    assert_eq!(phone.open().camera(second.call).unwrap().err(), Some(NoCamera::Taken));
    let mut new = tablet.stream(second.call);
    new.swap(&picture(true, 10)).unwrap();
    hear(&mut new, &[SHOWN], Duration::from_millis(500));

    // And back on the PC, before the phone has heard that the first call was over.
    let phones: Vec<_> = rig.store.lock().unwrap().phones().iter().map(|p| p.fingerprint).collect();
    rig.camera.pick(phones[0]);
    hear(&mut new, &[STOP], Duration::from_millis(500));
    let third = phone.wait(10, knows.clone()).unwrap();
    assert!(third.call > second.call, "a number it has not heard");
    let mut again = phone.stream(third.call);

    // Removed from Tether, the only other one that is on takes over.
    rig.camera.forget(phones[0]);
    hear(&mut again, &[STOP], Duration::from_millis(500));
    assert!(tablet.wait(10, on()).unwrap().call > third.call);
}

#[test]
fn a_new_connection_takes_the_place_of_the_old_one() {
    let rig = rig();
    let phone = rig.phone();
    let call = rig.camera.call(720);
    let mut old = phone.stream(call);
    let mut new = phone.stream(call);
    hear(&mut old, &[STOP], Duration::from_millis(500));
    new.swap(&picture(true, 10)).unwrap();
    hear(&mut new, &[SHOWN], Duration::from_millis(500));
}

#[test]
fn removing_the_phone_ends_it() {
    let rig = rig();
    let phone = rig.phone();
    let mut stream = phone.stream(rig.camera.call(720));
    let id = rig.store.lock().unwrap().phones()[0].fingerprint;
    assert!(rig.server.remove_phone(id).unwrap());
    over(&mut stream);
    assert_eq!(rig.logged(2)[1..], ["closed"]);
}

/// How a test of the phone app steers `fake-pc.rs`.
#[test]
fn the_pretend_pc_does_what_its_folder_says() {
    let rig = rig();
    let phone = rig.phone();
    let folder = tempfile::tempdir().unwrap();
    let mut files = fake::Files::new(folder.path());
    let file = |name: &str| folder.path().join(name);
    let make = |name: &str| drop(std::fs::File::create(file(name)).unwrap());
    files.look(&rig.camera);
    assert_eq!(phone.wait(0, on()), None);
    make("camera-call");
    files.look(&rig.camera);
    let call = phone.wait(5, on()).unwrap();
    assert_eq!((call.width, call.height), (1280, 720));
    // It goes on being the same call.
    files.look(&rig.camera);
    assert_eq!(phone.wait(5, on()), Some(call));
    let mut stream = phone.stream(call.call);
    for (name, text, byte) in [
        ("camera-key", "", WANT_KEY),
        ("camera-flip", "", USE),
        ("camera-lens", "0/5\n", USE),
        // The one that was unknown changes nothing.
        ("camera-lens", "9", HERE),
        ("camera-quality", "540", HERE),
        // This phone cannot.
        ("camera-auto", "", HERE),
        ("camera-view", "250 -1000 5\n", VIEW),
    ] {
        std::fs::write(file(name), text).unwrap();
        files.look(&rig.camera);
        assert!(!file(name).exists());
        hear(&mut stream, &[byte], Duration::from_secs(1));
    }
    let view = CameraView { zoom: 250, x: -1000, y: 5 };
    assert_eq!(stream.info(), CameraInfo { view, ..CameraInfo::new(id("0/5"), 540) });
    make("camera-off");
    files.look(&rig.camera);
    hear(&mut stream, &[STOP], Duration::from_secs(1));
    assert_eq!(phone.open().state().unwrap().camera, Some(false));
    std::fs::remove_file(file("camera-off")).unwrap();
    files.look(&rig.camera);
    assert!(phone.wait(5, on()).unwrap().call > call.call, "called anew");
    std::fs::remove_file(file("camera-call")).unwrap();
    files.look(&rig.camera);
    assert_eq!(phone.wait(0, on()), None);
    std::fs::write(file("camera-call"), "360").unwrap();
    files.look(&rig.camera);
    assert_eq!(phone.wait(5, on()).unwrap().height, 540, "the smallest of that lens");
}

/// A PC that has shut the connection without a word, or is gone.
#[test]
fn the_phone_notices_a_silent_pc() {
    let rig = rig();
    let phone = rig.phone();
    let mut stream = phone.stream(rig.camera.call(720));
    drop(rig.server);
    over(&mut stream);
}

/// As of a phone that can do all of it.
fn able(seen: u64) -> CameraReady {
    CameraReady { can: Can { photo: true, times: true, sound: true, mute: false }, ..ready(true, seen) }
}

fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(u32::from(*byte)))
}

#[test]
fn a_time_goes_with_its_picture_and_only_to_a_pc_that_asks() {
    let rig = rig();
    let phone = rig.phone();
    phone.wait(0, able(0));
    let call = rig.camera.call(720);
    let mut stream = phone.open().camera(call).unwrap().unwrap();
    assert_eq!(stream.info(), CameraInfo { times: true, ..first() });
    // The picture of 5 was left out.
    let sound = Packet::Sound { time: 9, data: vec![1; 300] };
    for packet in [Packet::Time(5), Packet::Time(40), picture(true, 9), picture(false, 8), sound.clone()] {
        stream.swap(&packet).unwrap();
    }
    stream.swap(&Packet::End(CameraNo::Off)).unwrap();
    let open = format!("open {call} 1 720");
    // No sound was asked for.
    assert_eq!(rig.logged(6), [&open, "time 40", "picture true 9", "picture false 8", "end off", "closed"]);

    // A phone that says nothing of times is asked as before, and its own are not sent.
    let old = rig_with(false);
    let phone = old.phone();
    let call = old.camera.call(720);
    let mut stream = phone.stream(call);
    assert_eq!(stream.info(), first());
    assert!(!old.camera.take_photo(1), "nor is it asked for a photo");
    for packet in [Packet::Time(5), picture(true, 9), sound, Packet::End(CameraNo::Off)] {
        stream.swap(&packet).unwrap();
    }
    assert_eq!(old.logged(4)[1..], ["picture true 9", "end off", "closed"]);
}

#[test]
fn sound_comes_from_when_it_is_asked_for_until_it_is_not() {
    let rig = rig();
    let phone = rig.phone();
    phone.wait(0, able(0));
    let call = rig.camera.call(720);
    let mut stream = phone.open().camera(call).unwrap().unwrap();
    rig.camera.sound(true);
    hear(&mut stream, &[VIEW], Duration::from_secs(1));
    assert_eq!(stream.info(), CameraInfo { times: true, sound: true, ..first() });
    for (time, size) in [(5, 300), (21_338, 340), (40_000, 0)] {
        stream.swap(&Packet::Sound { time, data: vec![1; size] }).unwrap();
    }
    rig.camera.sound(false);
    hear(&mut stream, &[VIEW], Duration::from_secs(1));
    for packet in [Packet::Sound { time: 60_000, data: vec![1; 300] }, Packet::End(CameraNo::Off)] {
        stream.swap(&packet).unwrap();
    }
    assert_eq!(rig.logged(6)[1..], ["sound 5 300", "sound 21338 340", "sound 40000 0", "end off", "closed"]);
}

#[test]
fn a_photo_comes_beside_the_video() {
    let rig = rig();
    let phone = rig.phone();
    phone.wait(0, able(0));
    let call = rig.camera.call(720);
    let mut stream = phone.open().camera(call).unwrap().unwrap();
    assert!(rig.camera.take_photo(3));
    hear(&mut stream, &[PHOTO], Duration::from_secs(1));
    let ask = PhotoAsk { photo: 3, call };
    assert_eq!((stream.photo(), stream.photo()), (Some(ask), None), "told once");

    // Larger than all that may be on its way, and of no round length.
    let photo: Vec<u8> = (0..9_000_001u32).map(|n| (n * 7 / 5) as u8).collect();
    let sent = std::thread::scope(|scope| {
        let sending = scope.spawn(|| phone.open().camera_photo(ask, &photo));
        while !sending.is_finished() {
            stream.swap(&picture(false, 20_000)).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        sending.join().unwrap()
    });
    assert_eq!(sent, Ok(Ok(())));
    assert!(rig.log().contains(&format!("photo 3 9000001 {}", sum(&photo))), "{:?}", rig.log().last());

    // Once only, and no other number, nor one that is too large.
    let gone = Ok(Err(PhotoRefused::Camera(NoCamera::Gone)));
    assert_eq!(phone.open().camera_photo(ask, b"again"), gone);
    assert!(rig.camera.take_photo(4));
    assert_eq!(phone.open().camera_photo(PhotoAsk { photo: 5, call }, b"odd"), gone);
    assert_eq!(phone.open().camera_photo(PhotoAsk { photo: 4, call }, &vec![0; MAX_PHOTO as usize + 1]), gone);
    assert_eq!(phone.open().camera_photo(PhotoAsk { photo: 4, call }, b"x"), Ok(Ok(())));

    stream.swap(&Packet::NoPhoto { photo: 6, why: PhotoNo::Busy }).unwrap();
    until(Duration::from_secs(1), || rig.log().last().unwrap() == "no photo 6 Busy");
}

#[test]
fn a_photo_that_cannot_be_kept_or_breaks_off_is_no_photo() {
    let rig = rig();
    let phone = rig.phone();
    phone.wait(0, able(0));
    let call = rig.camera.call(720);
    assert!(rig.camera.take_photo(999));
    let full = phone.open().camera_photo(PhotoAsk { photo: 999, call }, &[7; 3_000_000]);
    assert_eq!(full, Ok(Err(PhotoRefused::Disk(NotKept::Space))));
    assert_eq!(rig.logged(1), ["photo 999 lost"]);

    // Nobody sends such a large one in the time that is given here.
    assert!(rig.camera.take_photo(8));
    let session = phone.open();
    let closer = session.closer().unwrap();
    let photo = vec![7; MAX_PHOTO as usize];
    let sent = std::thread::scope(|scope| {
        let sending = scope.spawn(|| session.camera_photo(PhotoAsk { photo: 8, call }, &photo));
        std::thread::sleep(Duration::from_millis(20));
        closer.close();
        sending.join().unwrap()
    });
    assert_eq!(sent, Err(LinkError::Unreachable));
    assert_eq!(rig.logged(2)[1], "photo 8 lost");
}
