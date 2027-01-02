//! Pretend phones as the PC's camera, over real sockets on this machine: from the app that
//! opens the camera to its pictures. No camera and no video is real.

mod common;
#[path = "common/gopeed.rs"]
mod gopeed;

use std::net::Ipv4Addr;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use gopeed::{row, Pretend, EXE};
use tether_control::camera::{CameraHooks, CameraRoom, Feed, NoPhoto, Saved};
use tether_control::downloads::DownloadTimes;
use tether_frames::{Say, Size, Words};
use tether_link::camera::{
    CameraKept, CameraNo, CameraReady, CameraStream, Can, Lens, LensId, LensKind, NoCamera, Packet, PhotoAsk, PhotoNo,
    Rate, PHOTO, USE, VIEW, WANT_KEY,
};
use tether_link::client::{self, LinkError};
use tether_link::photo::{NotKept, PhotoRefused};
use tether_link::{Identity, Session};

#[derive(Clone, Default)]
struct Heard {
    kept: Arc<Mutex<Vec<CameraKept>>>,
    changes: Arc<Mutex<u32>>,
}

impl CameraHooks for Heard {
    fn keep(&self, kept: &CameraKept) {
        self.kept.lock().unwrap().push(kept.clone());
    }
    fn changed(&self) {
        *self.changes.lock().unwrap() += 1;
    }
}

#[derive(Debug, PartialEq)]
enum Got {
    Look(u8),
    Picture(bool, usize),
    Show(Option<Words>),
}

struct App(Mutex<Sender<Got>>);

impl Feed for App {
    fn look(&self, turn: u8) {
        let _ = self.0.lock().unwrap().send(Got::Look(turn));
    }
    fn picture(&self, key: bool, data: &[u8]) {
        let _ = self.0.lock().unwrap().send(Got::Picture(key, data.len()));
    }
    fn show(&self, say: Option<Say>) {
        let _ = self.0.lock().unwrap().send(Got::Show(say.map(|say| say.words)));
    }
    fn lines(&self) -> u16 {
        1080
    }
}

fn app() -> (Arc<App>, Receiver<Got>) {
    let (to, from) = channel();
    (Arc::new(App(Mutex::new(to))), from)
}

fn until(from: &Receiver<Got>, what: &Got) {
    while from.recv_timeout(Duration::from_secs(6)).unwrap_or_else(|_| panic!("no {what:?}")) != *what {}
}

struct Pc {
    rig: Rig,
    room: Arc<CameraRoom>,
    heard: Heard,
}

fn pc() -> Pc {
    let heard = Heard::default();
    let room = CameraRoom::new(CameraKept::default(), heard.clone()).unwrap();
    room.allow(true);
    let camera = room.clone();
    let rig = rig_built(FakeMachine::default(), |options| options.camera = Some(camera));
    Pc { rig, room, heard }
}

fn ready(seen: u64) -> CameraReady {
    let lens = |id: &str, front, kind, zoom| Lens {
        id: LensId::new(id).unwrap(),
        front,
        kind,
        zoom,
        least: 100,
        most: 800,
        moves: true,
        sizes: vec![360, 720, 1080],
        rates: [15, 24, 30, 60].map(|fps| Rate { fps, most: 720 }).into(),
    };
    let lenses = vec![lens("1", true, LensKind::Front, 100), lens("0", false, LensKind::Main, 100)];
    CameraReady { on: true, seen, lenses, ..CameraReady::default() }
}

/// The call the phone hears of within a few seconds.
fn called(session: &mut Session, seen: u64) -> u64 {
    session.wait_all(6, 0, None, None, Some(ready(seen))).unwrap().camera.expect("no call").call
}

/// What the PC says until `word` is among it.
fn says(stream: &mut CameraStream, word: u8) {
    let start = Instant::now();
    while !stream.swap(&Packet::Beat).unwrap().contains(&word) {
        assert!(start.elapsed() < Duration::from_secs(3), "never said {}", word as char);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn picture(key: bool, bytes: usize) -> Packet {
    Packet::Picture { key, data: vec![7; bytes] }
}

#[test]
fn from_the_app_to_the_phone_and_back() {
    let mut pc = pc();
    assert_eq!(pc.rig.session.state().unwrap().camera, Some(true));
    let phone = pc.rig.phone.fingerprint();
    let mut waits = pc.rig.connect();
    let waiting = std::thread::spawn(move || (called(&mut waits, 0), waits));
    wait_until(|| pc.room.page(pc.rig.store.lock().unwrap().phones(), true).chosen == Some(phone));
    assert_eq!(pc.heard.kept.lock().unwrap().last().unwrap().chosen, Some(phone));
    let state = pc.rig.session.state().unwrap();
    assert!(state.camera_chosen.is_some_and(|c| c.here) && state.camera_front == Some(true));

    let (feed, sees) = app();
    let start = Instant::now();
    let id = pc.room.open(Size::P720, feed);
    assert_eq!(sees.recv().unwrap(), Got::Look(0));
    assert_eq!(sees.recv().unwrap(), Got::Show(Some(Words::Starting)));
    let (call, mut waits) = waiting.join().unwrap();
    assert!(start.elapsed() < Duration::from_millis(800), "a wait hears at once: {:?}", start.elapsed());

    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    assert_eq!((stream.info().lens, stream.info().height), (LensId::new("1").unwrap(), 720));
    stream.swap(&Packet::Look { turn: 1, front: true, warm: 0 }).unwrap();
    stream.swap(&picture(true, 3000)).unwrap();
    until(&sees, &Got::Look(1));
    until(&sees, &Got::Picture(true, 3000));
    until(&sees, &Got::Show(None));

    // What the person does on the PC.
    let id_of = |text: &str| LensId::new(text).unwrap();
    assert_eq!((stream.info().fps, stream.info().steady, pc.room.rate()), (30, true, 30));
    for (rate, sent) in [(15, (15, true)), (0, (30, false)), (24, (24, true))] {
        pc.room.use_rate(phone, rate);
        says(&mut stream, USE);
        assert_eq!(((stream.info().fps, stream.info().steady), pc.room.rate()), (sent, sent.0));
    }
    // 60: smaller pictures are chosen, but this app takes only 30.
    pc.room.use_height(phone, 1080);
    pc.room.use_rate(phone, 60);
    says(&mut stream, USE);
    assert_eq!((pc.room.rate(), pc.room.quality(), stream.info().height, stream.info().fps), (60, 720, 720, 30));
    wait_until(|| pc.heard.kept.lock().unwrap().last().is_some_and(|k| k.devices[0].rates.len() == 1));
    pc.room.use_side(phone, false);
    says(&mut stream, USE);
    assert_eq!(stream.info().lens, id_of("0"));
    pc.room.zoom(phone, 300);
    says(&mut stream, VIEW);
    pc.room.drag(phone, -0.25, 0.0, true);
    says(&mut stream, VIEW);
    // Upright: what is further right on the picture is further up for the lens.
    let view = stream.info().view;
    assert!(view.zoom == 300 && view.x == 0 && view.y < 0, "{view:?}");
    pc.room.middle(phone);
    says(&mut stream, VIEW);
    assert_eq!(stream.info().view.y, 0);
    // Of another device that they saw on the page a moment ago.
    pc.room.zoom(Identity::generate().unwrap().fingerprint(), 700);
    pc.room.want_key();
    says(&mut stream, WANT_KEY);
    assert_eq!(stream.info().view.zoom, 300);

    // A second app joins in the middle: it gets how things stand, and a picture to begin with.
    stream.swap(&picture(false, 10)).unwrap();
    until(&sees, &Got::Picture(false, 10));
    let (feed, other) = app();
    let second = pc.room.open(Size::P1080, feed);
    assert_eq!(other.recv().unwrap(), Got::Look(1));
    says(&mut stream, WANT_KEY);
    stream.swap(&picture(true, 20)).unwrap();
    until(&other, &Got::Picture(true, 20));
    until(&sees, &Got::Picture(true, 20));

    pc.room.close(second);
    pc.room.close(id);
    assert!(!pc.room.using());
    // The phone hears that it is over, on this connection and on its wait.
    let start = Instant::now();
    while stream.swap(&Packet::Beat).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(6));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(start.elapsed() > Duration::from_secs(2), "one that comes back soon finds the camera on");
    assert_eq!(called(&mut waits, call), 0);
}

#[test]
fn the_rate_is_that_of_the_pictures_that_come() {
    let pc = pc();
    let mut waits = pc.rig.connect();
    let waiting = std::thread::spawn(move || (called(&mut waits, 0), waits));
    wait_until(|| pc.room.page(pc.rig.store.lock().unwrap().phones(), true).chosen.is_some());
    let (feed, _sees) = app();
    let id = pc.room.open(Size::P720, feed);
    let (call, _waits) = waiting.join().unwrap();
    assert_eq!(pc.room.coming(), None);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    let start = Instant::now();
    for i in 0..30 {
        stream.swap(&picture(i == 0, 3000)).unwrap();
        std::thread::sleep((Duration::from_millis(50) * (i + 1)).saturating_sub(start.elapsed()));
    }
    let (rate, lines) = pc.room.coming().expect("it is live");
    assert!((17..=22).contains(&rate) && lines == 1080, "{rate} {lines}");
    pc.room.close(id);
    assert_eq!(pc.room.coming(), None);
}

#[test]
fn a_reason_reaches_the_app_and_the_page() {
    let mut pc = pc();
    let store = pc.rig.store.clone();
    let room = pc.room.clone();
    let page = move || room.page(store.lock().unwrap().phones(), false);
    pc.rig.session.wait_all(0, 0, None, None, Some(ready(0))).unwrap();
    let (feed, sees) = app();
    pc.room.open(Size::P720, feed);
    let call = called(&mut pc.rig.session, 0);
    pc.rig.session.camera_no(call, CameraNo::InUse).unwrap();
    until(&sees, &Got::Show(Some(Words::InUse)));
    assert_eq!(page().sees.as_deref(), Some("Your phone's camera is in use"));
    // It is free again.
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    stream.swap(&picture(true, 5)).unwrap();
    until(&sees, &Got::Show(None));
    assert_eq!((page().sees, page().devices[0].stands), (None, "on"));
    // The cable is cut.
    drop(stream);
    until(&sees, &Got::Show(Some(Words::Reconnecting)));
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    stream.swap(&Packet::End(CameraNo::Stopped)).unwrap();
    until(&sees, &Got::Show(Some(Words::Off)));
    // The switch on the PC.
    pc.room.allow(false);
    until(&sees, &Got::Show(Some(Words::OffHere)));
    assert_eq!(pc.rig.connect().camera(call).unwrap().err(), Some(NoCamera::Off));
    assert_eq!(pc.rig.session.state().unwrap().camera, Some(false));
}

/// Another phone is chosen while an app looks, and then that one is removed from Tether.
#[test]
fn the_choice_moves_the_camera() {
    let mut pc = pc();
    let tablet = Identity::generate().unwrap();
    let code = pc.rig.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&tablet, &code.to_text(), "Tablet").unwrap();
    let mut other = Session::open(&tablet, &record).unwrap();
    pc.rig.session.wait_all(0, 0, None, None, Some(ready(0))).unwrap();
    other.wait_all(0, 0, None, None, Some(CameraReady { tablet: true, ..ready(0) })).unwrap();
    let (feed, sees) = app();
    pc.room.open(Size::P720, feed);
    let call = called(&mut pc.rig.session, 0);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    stream.swap(&picture(true, 5)).unwrap();
    until(&sees, &Got::Show(None));

    pc.room.choose(tablet.fingerprint());
    let next = called(&mut other, 0);
    assert!(next > call);
    assert_eq!(called(&mut pc.rig.session, call), 0, "it is not the camera any more");
    let start = Instant::now();
    while stream.swap(&Packet::Beat).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut stream = Session::open(&tablet, &record).unwrap().camera(next).unwrap().unwrap();
    stream.swap(&picture(true, 6)).unwrap();
    until(&sees, &Got::Picture(true, 6));

    assert!(pc.rig.server.remove_phone(tablet.fingerprint()).unwrap());
    pc.rig.controller.forget_phone(tablet.fingerprint());
    assert_eq!(pc.heard.kept.lock().unwrap().last().map(|k| k.devices.len()), Some(1));
}

/// One connection waits for a call, the pause, the downloads and the camera, and hears each at once.
#[test]
fn one_wait_hears_of_everything() {
    let room = CameraRoom::new(CameraKept::default(), Heard::default()).unwrap();
    room.allow(true);
    let gopeed = Pretend::default();
    gopeed.put(row("a", "a.zip", "downloading"));
    let machine = FakeMachine::default();
    machine.pc().gopeed = Some(Arc::new(gopeed.clone()));
    let camera = room.clone();
    let rig = rig_built(machine, |options| {
        options.camera = Some(camera);
        options.downloads = DownloadTimes { signal: Duration::from_millis(100), ..DownloadTimes::default() };
    });
    *rig.app.paused.lock().unwrap() = Some(false);
    rig.controller.downloads().unwrap().set(true, Some(EXE.into()));
    let woken = rig.connect().wait_all(5, 0, Some(false), Some(0), Some(ready(0))).unwrap();
    let (mut mark, mut call, mut ring) = (woken.downloads.unwrap().mark, 0, 0);

    let phone = rig.phone.fingerprint();
    let (feed, _sees) = app();
    for what in ["download", "camera", "ring", "pause"] {
        let mut waits = rig.connect();
        let waiting = std::thread::spawn(move || {
            (waits.wait_all(20, ring, Some(false), Some(mark), Some(ready(call))).unwrap(), Instant::now())
        });
        std::thread::sleep(Duration::from_millis(150));
        assert!(!waiting.is_finished(), "{what}: nothing is new yet");
        let start = Instant::now();
        match what {
            "download" => gopeed.set("a", "state", "finished".into()),
            "camera" => drop(room.open(Size::P720, feed.clone())),
            "ring" => {
                let controller = rig.controller.clone();
                std::thread::spawn(move || controller.ring(phone));
            }
            _ => *rig.app.paused.lock().unwrap() = Some(true),
        }
        let (woken, at) = waiting.join().unwrap();
        assert!(at - start < Duration::from_millis(1500), "{what}: {:?}", at - start);
        let done = woken.downloads.unwrap();
        let news = (done.count, woken.camera.is_some(), woken.ring.is_some(), woken.paused);
        let wanted = match what {
            "download" => (1, false, false, Some(false)),
            "camera" => (0, true, false, Some(false)),
            "ring" => (0, false, true, Some(false)),
            _ => (0, false, false, Some(true)),
        };
        assert_eq!(news, wanted, "{what}");
        mark = done.mark;
        call = woken.camera.map_or(call, |c| c.call);
        ring = woken.ring.unwrap_or(ring);
    }
}

#[test]
fn nothing_wakes_while_no_app_looks() {
    let mut pc = pc();
    let mut waits = pc.rig.connect();
    let waiting = std::thread::spawn(move || waits.wait_all(3, 0, None, None, Some(ready(0))).unwrap().camera);
    wait_until(|| pc.room.page(pc.rig.store.lock().unwrap().phones(), true).controls.is_some());
    std::thread::sleep(Duration::from_millis(300));
    let (turns, changes) = (pc.room.turns(), *pc.heard.changes.lock().unwrap());
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!((pc.room.turns(), *pc.heard.changes.lock().unwrap()), (turns, changes));
    assert_eq!(waiting.join().unwrap(), None);
    assert!(pc.rig.session.state().is_ok());
}

#[test]
fn a_pc_without_a_camera_says_so() {
    let mut rig = rig();
    assert_eq!(rig.session.state().unwrap().camera, None);
    assert_eq!(rig.session.wait_all(0, 0, None, None, Some(ready(0))).unwrap().camera, None);
    assert_eq!(rig.session.camera(5).unwrap().err(), Some(NoCamera::Off));
}

/// A phone that can take photos sends its video, and somebody sees it.
fn sending(can: Can) -> (Pc, CameraStream, u64, Receiver<Got>) {
    let pc = pc();
    let (feed, sees) = app();
    pc.room.open(Size::P720, feed);
    let ask = CameraReady { can, ..ready(0) };
    let mut waits = pc.rig.connect();
    let call = waits.wait_all(6, 0, None, None, Some(ask)).unwrap().camera.expect("no call").call;
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    stream.swap(&picture(true, 30)).unwrap();
    until(&sees, &Got::Show(None));
    (pc, stream, call, sees)
}

const ABLE: Can = Can { photo: true, times: true, sound: false, mute: false };

/// What begins like a photo and is none.
fn made_up(bytes: usize) -> Vec<u8> {
    let mut photo: Vec<u8> = (0..bytes).map(|n| (n / 7) as u8).collect();
    photo[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
    photo
}

fn names(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<_> =
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// Presses the button, and lets the phone do `answer` once it has heard of it.
fn press<T>(
    pc: &Pc,
    stream: &mut CameraStream,
    folder: &std::path::Path,
    answer: impl FnOnce(PhotoAsk, &mut CameraStream) -> T,
) -> (Result<Saved, NoPhoto>, T) {
    std::thread::scope(|scope| {
        let pressed = scope.spawn(|| pc.room.photo(folder));
        says(stream, PHOTO);
        let answered = answer(stream.photo().unwrap(), stream);
        // The video goes on meanwhile, and carries what the phone has to say of it.
        while !pressed.is_finished() {
            stream.swap(&picture(false, 30)).unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        (pressed.join().unwrap(), answered)
    })
}

#[test]
fn a_photo_lies_in_its_folder() {
    let (pc, mut stream, call, _sees) = sending(ABLE);
    assert_eq!(pc.room.can_photo(), Some(true));
    assert!(stream.info().times);
    let dir = tempfile::tempdir().unwrap();
    // Made when it is needed. What a crash left behind goes, what is not ours stays.
    let folder = dir.path().join("Pictures").join("Tether");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["Photo 2026-12-31 10.00.00.jpg.part", "Photo of a cat.jpg", "other.jpg.part"] {
        std::fs::write(folder.join(name), "x").unwrap();
    }
    let photo = made_up(5_000_000);
    let (saved, sent) = press(&pc, &mut stream, &folder, |ask, _| {
        assert_eq!(ask.call, call);
        // A second press in the meantime.
        let again = Instant::now();
        assert_eq!(pc.room.photo(&folder), Err(NoPhoto::Busy));
        assert!(again.elapsed() < Duration::from_millis(200));
        let other = PhotoAsk { photo: ask.photo + 1, ..ask };
        assert_eq!(pc.rig.connect().camera_photo(other, &photo), Ok(Err(PhotoRefused::Camera(NoCamera::Gone))));
        pc.rig.connect().camera_photo(ask, &photo)
    });
    assert_eq!(sent, Ok(Ok(())));
    let saved = saved.unwrap();
    assert!(std::fs::read(&saved.path).unwrap() == photo);
    assert_eq!(saved.thumb, None, "it is no real picture");
    let name = saved.path.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("Photo 20") && name.ends_with(".jpg") && name.len() == 29, "{name}");
    assert_eq!(names(&folder), [name, "Photo of a cat.jpg", "other.jpg.part"]);

    // Once more at once: in the same second it is "(2)", and the first one stays as it is.
    let small = made_up(9);
    let (next, _) = press(&pc, &mut stream, &folder, |ask, _| pc.rig.connect().camera_photo(ask, &small));
    assert!(next.unwrap().path != saved.path && std::fs::read(&saved.path).unwrap() == photo);
}

#[test]
fn no_photo_is_said_and_leaves_nothing() {
    let (pc, mut stream, _, _sees) = sending(ABLE);
    let dir = tempfile::tempdir().unwrap();
    for (why, no) in
        [(PhotoNo::Failed, NoPhoto::Failed), (PhotoNo::Lost, NoPhoto::Lost), (PhotoNo::Busy, NoPhoto::Busy)]
    {
        let (saved, ()) = press(&pc, &mut stream, dir.path(), |PhotoAsk { photo, .. }, stream| {
            // Of an earlier one: nothing.
            stream.swap(&Packet::NoPhoto { photo: photo + 9, why: PhotoNo::Lost }).unwrap();
            stream.swap(&Packet::NoPhoto { photo, why }).unwrap();
        });
        assert_eq!(saved, Err(no));
    }
    // It breaks off in the middle.
    let large = made_up(60_000_000);
    let (saved, sent) = press(&pc, &mut stream, dir.path(), |ask, _| {
        let session = pc.rig.connect();
        let closer = session.closer().unwrap();
        std::thread::scope(|scope| {
            let sending = scope.spawn(|| session.camera_photo(ask, &large));
            wait_until(|| !names(dir.path()).is_empty());
            closer.close();
            sending.join().unwrap()
        })
    });
    assert_eq!((saved, sent), (Err(NoPhoto::Lost), Err(LinkError::Unreachable)));
    // Not a picture.
    let (saved, sent) =
        press(&pc, &mut stream, dir.path(), |ask, _| pc.rig.connect().camera_photo(ask, b"MZ a program"));
    assert_eq!((saved, sent), (Err(NoPhoto::Failed), Ok(Err(PhotoRefused::Disk(NotKept::Disk)))));
    assert_eq!(names(dir.path()), [""; 0]);
    // The folder cannot be: a file has its name.
    let taken = dir.path().join("file");
    std::fs::write(&taken, "x").unwrap();
    let (saved, _) = press(&pc, &mut stream, &taken, |ask, _| pc.rig.connect().camera_photo(ask, &large[..9]));
    assert_eq!(saved, Err(NoPhoto::Folder));
    // And the next one is there as if nothing had been.
    let (saved, _) = press(&pc, &mut stream, dir.path(), |ask, _| pc.rig.connect().camera_photo(ask, &large[..9]));
    assert!(saved.is_ok());
}

#[test]
fn a_photo_needs_a_phone_that_can_and_its_video() {
    let dir = tempfile::tempdir().unwrap();
    let (old, mut stream, ..) = sending(Can::default());
    assert_eq!((old.room.can_photo(), old.room.photo(dir.path())), (Some(false), Err(NoPhoto::OldPhone)));
    assert!(!stream.info().times);
    for _ in 0..20 {
        assert!(!stream.swap(&Packet::Beat).unwrap().contains(&PHOTO), "an older one never hears of it");
        std::thread::sleep(Duration::from_millis(10));
    }
    let none = pc();
    assert_eq!((none.room.can_photo(), none.room.photo(dir.path())), (None, Err(NoPhoto::NoVideo)));

    // Turned off before it came.
    let (pc, mut stream, call, _sees) = sending(ABLE);
    let began = Instant::now();
    let pressed = std::thread::scope(|scope| {
        let pressed = scope.spawn(|| pc.room.photo(dir.path()));
        says(&mut stream, PHOTO);
        pc.room.allow(false);
        pressed.join().unwrap()
    });
    assert!(pressed == Err(NoPhoto::Ended) && began.elapsed() < Duration::from_secs(1));
    let late = pc.rig.connect().camera_photo(PhotoAsk { photo: 1, call }, &made_up(9));
    assert_eq!(late, Ok(Err(PhotoRefused::Camera(NoCamera::Gone))));
    assert_eq!(names(dir.path()), [""; 0]);
}
