//! The whole way, all in one program but for the second process: an app opens the camera part (the
//! DLL's own code, nothing is registered), Tether calls a pretend phone over a real connection, and
//! what the phone sends comes out at the app. No window, no camera, no sound.
#![cfg(windows)]

mod common;
#[path = "../../tether-control/tests/common/mod.rs"]
mod control;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::clip;
use control::{rig_built, wait_until, FakeMachine, Rig};
use tether_control::camera::{
    Asks, CameraPart, Chosen, Ended, Feed, Folder, Heard, Hears, Host, Microphone, Place, Reel, SetupNo, Source, Space,
    Studio, Times, Wishes, PHONE_LATE, PICTURE_LATE, RATE,
};
use tether_control::film::ThisPc;
use tether_frames::{test_picture, Ask, Offer, Say, Size, Words, FAST, FPS};
use tether_link::camera::{
    bitrate, CameraKept, CameraNo, CameraReady, CameraStream, Can, Lens, LensId, LensKind, Packet, SHOWN,
};
use tether_link::Session;
use tether_win::camera::{
    draw_words, serve_camera, Address, Child, Hearing, Listener, Used, Who, ATTR_MOST, ATTR_OWNER, ATTR_PIPE,
    ATTR_RATE, CLSID,
};
use windows::core::{IUnknown, Interface, GUID, HSTRING};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoInitializeEx, IClassFactory, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

const ROLE: &str = "TETHER_TEST_WEBCAM_CHILD";
const LONG: Duration = Duration::from_secs(20);
const SIZE: Size = Size::P720;
/// What an app takes here, if nothing else is said.
const USUAL: Ask = Ask { size: SIZE, fps: FPS };

/// Not a test of its own: the second process.
#[test]
fn the_second_process() {
    if std::env::var_os(ROLE).is_some() {
        std::process::exit(serve_camera());
    }
}

// ---- The PC

struct Second(Child);

impl Feed for Second {
    fn look(&self, turn: u8) {
        self.0.look(turn);
    }
    fn picture(&self, key: bool, data: &[u8]) {
        self.0.picture(key, data);
    }
    fn show(&self, say: Option<Say>) {
        self.0.show(say);
    }
    fn preview(&self, after: u32) -> Option<(u32, Vec<u8>)> {
        self.0.preview(after)
    }

    fn lines(&self) -> u16 {
        self.0.lines()
    }
}

/// Windows, without a camera in it: only the pipe is real.
#[derive(Clone, Default)]
struct Windows {
    address: Arc<Mutex<Option<Address>>>,
    turns: Arc<Mutex<Option<u32>>>,
    /// Second processes that were started, and that have ended.
    begun: Arc<AtomicU32>,
    over: Arc<AtomicU32>,
    folder: Arc<Temporary>,
    sound: Arc<Mutex<Source>>,
    /// Of the pretend microphone, while it is open.
    hears: Arc<Mutex<Option<Hears>>>,
    disk: Arc<Disk>,
}

/// Nothing gets to it while it stands still.
#[derive(Default)]
struct Disk(Mutex<bool>, Condvar);

impl Disk {
    fn stands(&self, still: bool) {
        *self.0.lock().unwrap() = still;
        self.1.notify_all();
    }
}

struct File(Arc<Disk>, Box<dyn Reel>);

impl Reel for File {
    fn add(&mut self, data: &[u8]) -> std::io::Result<()> {
        drop(self.0 .1.wait_while(self.0 .0.lock().unwrap(), |still| *still).unwrap());
        self.1.add(data)
    }
    fn sync(&mut self) -> std::io::Result<()> {
        self.1.sync()
    }
    fn patch(&mut self, at: u64, data: &[u8]) -> std::io::Result<()> {
        self.1.patch(at, data)
    }
    fn cut(&mut self, length: u64) -> std::io::Result<()> {
        self.1.cut(length)
    }
}

/// This PC, but for its disk.
struct Shop(Arc<Disk>);

impl Studio for Shop {
    fn space(&self, folder: &std::path::Path) -> Option<Space> {
        ThisPc.space(folder)
    }
    fn awake(&self, _: Box<dyn Fn() + Send + Sync>) -> Box<dyn std::any::Any> {
        Box::new(())
    }
    fn create(&self, path: &std::path::Path) -> std::io::Result<Box<dyn Reel>> {
        Ok(Box::new(File(self.0.clone(), ThisPc.create(path)?)))
    }
}

struct Listens(Arc<Mutex<Option<Hears>>>);

impl Microphone for Listens {
    fn shift(&self, _: i64) {}
}

impl Drop for Listens {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

/// For recordings.
struct Temporary(tempfile::TempDir);

impl Default for Temporary {
    fn default() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
}

impl Temporary {
    fn path(&self) -> &std::path::Path {
        self.0.path()
    }
}

fn second_process() -> std::io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--exact", "the_second_process", "--nocapture", "--quiet"]).env(ROLE, "1");
    Ok(command)
}

impl Windows {
    /// One more second process, until `ended` is called.
    fn counts(&self, ended: Ended) -> Ended {
        self.begun.fetch_add(1, SeqCst);
        let over = self.over.clone();
        Box::new(move |well, lived| {
            over.fetch_add(1, SeqCst);
            ended(well, lived);
        })
    }
}

struct Pipe(Listener, Arc<Mutex<Option<u32>>>);

impl Drop for Pipe {
    fn drop(&mut self) {
        *self.1.lock().unwrap() = Some(self.0.turns());
    }
}

impl Place for Windows {
    type Camera = Pipe;

    fn part(&self) -> CameraPart {
        CameraPart::Now
    }
    fn add(&self) -> Result<(), SetupNo> {
        Err(SetupNo::Failed)
    }
    fn remove(&self) -> Result<bool, SetupNo> {
        Err(SetupNo::Failed)
    }
    fn make(&self, _offer: Offer, host: &Arc<Host<Self>>) -> Result<Pipe, String> {
        let (host, count) = (Arc::downgrade(host), self.clone());
        let used = move |used: Used| {
            let Some(host) = host.upgrade() else { return };
            host.used(used.ask, |asks, ended| {
                Child::start(second_process()?, used, asks, count.counts(ended)).map(Second)
            });
        };
        let (listener, address) = Listener::start(Who::Me, Box::new(used)).map_err(|e| e.to_string())?;
        *self.address.lock().unwrap() = Some(address);
        Ok(Pipe(listener, self.turns.clone()))
    }
    fn card(&self) -> bool {
        false
    }
    fn keep_switch(&self, _on: bool) -> Result<(), String> {
        Ok(())
    }
    fn keep(&self, _kept: &CameraKept) {}
    fn changed(&self) {}
    fn watch(&self, asks: Asks, ended: Ended) -> std::io::Result<Arc<dyn Feed>> {
        Ok(Arc::new(Second(Child::watch(second_process()?, asks, self.counts(ended))?)))
    }
    fn wishes(&self) -> Wishes {
        let usual = self.folder.path().join("Tether");
        Wishes { videos: Folder { chosen: None, usual }, sound: *self.sound.lock().unwrap(), ..Wishes::default() }
    }
    fn studio(&self) -> Arc<dyn Studio> {
        Arc::new(Shop(self.disk.clone()))
    }
    fn microphone(&self, hears: Hears) -> Box<dyn Microphone> {
        *self.hears.lock().unwrap() = Some(hears);
        Box::new(Listens(self.hears.clone()))
    }
    fn chosen_microphone(&self) -> Chosen {
        Chosen::default()
    }
}

struct Pc {
    windows: Windows,
    host: Arc<Host<Windows>>,
    rig: Rig,
}

impl Pc {
    fn new() -> Self {
        let windows = Windows::default();
        let host = Host::new(CameraKept::default(), windows.clone(), Times::default()).unwrap();
        host.start(true);
        wait_until(|| windows.address.lock().unwrap().is_some());
        let room = host.room.clone();
        let rig = rig_built(FakeMachine::default(), |options| options.camera = Some(room));
        Pc { windows, host, rig }
    }

    fn app(&self) -> App {
        self.app_with(USUAL)
    }

    fn app_with(&self, takes: Ask) -> App {
        App::open(self.windows.address.lock().unwrap().as_ref().unwrap(), takes)
    }

    /// A phone at home, whose camera may be used.
    fn phone(&mut self) -> Session {
        let mut waits = self.rig.connect();
        waits.wait_all(0, 0, None, None, Some(ready())).unwrap();
        waits
    }

    /// The number of second processes now.
    fn seconds(&self) -> u32 {
        self.windows.begun.load(SeqCst) - self.windows.over.load(SeqCst)
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        self.host.stop();
    }
}

fn ready() -> CameraReady {
    let lens = Lens {
        id: LensId::new("0").unwrap(),
        front: false,
        kind: LensKind::Main,
        zoom: 100,
        least: 100,
        most: 800,
        moves: true,
        sizes: vec![720],
        rates: Vec::new(),
    };
    let can = Can { times: true, sound: true, ..Can::default() };
    CameraReady { on: true, lenses: vec![lens], can, ..CameraReady::default() }
}

fn called(session: &mut Session, seen: u64) -> u64 {
    let told = session.wait_all(15, 0, None, None, Some(CameraReady { seen, ..ready() })).unwrap().camera;
    told.expect("no call").call
}

// ---- The app

/// An app that shows the camera: it asks for so many pictures a second and looks at each.
struct App {
    takes: Ask,
    came: Receiver<(Instant, Vec<u8>)>,
    ends: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl App {
    fn open(at: &Address, takes: Ask) -> Self {
        let (suffix, owner) = (HSTRING::from(&at.suffix), HSTRING::from(&at.owner));
        let (to, came) = channel();
        let ends = Arc::new(AtomicBool::new(false));
        let end = ends.clone();
        let thread = std::thread::spawn(move || {
            // SAFETY: plain calls of COM and Media Foundation, in the order Microsoft gives.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
                let mut factory = std::ptr::null_mut();
                tether_camera::DllGetClassObject(&CLSID, &IClassFactory::IID, &mut factory).ok().unwrap();
                let activate: IMFActivate = IClassFactory::from_raw(factory).CreateInstance(None).unwrap();
                activate.SetString(&ATTR_PIPE, &suffix).unwrap();
                activate.SetString(&ATTR_OWNER, &owner).unwrap();
                activate.SetUINT32(&ATTR_MOST, takes.size.height() as u32).unwrap();
                activate.SetUINT32(&ATTR_RATE, takes.fps.into()).unwrap();
                let source: IMFMediaSource = activate.ActivateObject().unwrap();
                let descriptor = source.CreatePresentationDescriptor().unwrap();
                let offer = Offer { most: takes.size, fast: takes.fps == FAST };
                let format = offer.formats().iter().position(|f| (f.size, f.fps) == (takes.size, takes.fps)).unwrap();
                let (mut chosen, mut stream) = (Default::default(), None);
                descriptor.GetStreamDescriptorByIndex(0, &mut chosen, &mut stream).unwrap();
                let types = stream.unwrap().GetMediaTypeHandler().unwrap();
                types.SetCurrentMediaType(&types.GetMediaTypeByIndex(format as u32).unwrap()).unwrap();
                source.Start(&descriptor, &GUID::zeroed(), &PROPVARIANT::default()).unwrap();
                let object = |event: &IMFMediaEvent| IUnknown::try_from(&event.GetValue().unwrap()).unwrap();
                let stream: IMFMediaStream = loop {
                    let event = source.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)).unwrap();
                    if event.GetType().unwrap() == MENewStream.0 as u32 {
                        break object(&event).cast().unwrap();
                    }
                };
                let apart = Duration::from_secs(1) / u32::from(takes.fps);
                while !end.load(SeqCst) {
                    let next = Instant::now() + apart;
                    stream.RequestSample(None).unwrap();
                    let sample: IMFSample = loop {
                        let event = stream.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)).unwrap();
                        if event.GetType().unwrap() == MEMediaSample.0 as u32 {
                            break object(&event).cast().unwrap();
                        }
                    };
                    let buffer = sample.ConvertToContiguousBuffer().unwrap();
                    let (mut from, mut length) = (std::ptr::null_mut(), 0);
                    buffer.Lock(&mut from, None, Some(&mut length)).unwrap();
                    let picture = std::slice::from_raw_parts(from, length as usize).to_vec();
                    buffer.Unlock().unwrap();
                    if to.send((Instant::now(), picture)).is_err() {
                        break;
                    }
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
                source.Shutdown().unwrap();
            }
        });
        App { takes, came, ends, thread: Some(thread) }
    }

    /// Until it shows these words, in the app's own size. When.
    fn says(&self, words: Words) -> Instant {
        let wanted = draw_words(Say { words, tablet: false }, self.takes.size);
        self.until(|picture| picture == wanted).unwrap_or_else(|| panic!("the app never saw {words:?}"))
    }

    fn until(&self, right: impl Fn(&[u8]) -> bool) -> Option<Instant> {
        let end = Instant::now() + LONG;
        loop {
            let (at, picture) = self.came.recv_timeout(end.saturating_duration_since(Instant::now())).ok()?;
            if right(&picture) {
                return Some(at);
            }
        }
    }

    /// Until the test picture with this number, or a later one of `most`, is there.
    fn shows(&self, number: u32, most: u32) -> Instant {
        self.until(|picture| which(self.takes.size, picture, most).is_some_and(|n| n >= number))
            .unwrap_or_else(|| panic!("the app never saw picture {number}"))
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.ends.store(true, SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// After so many the test picture is as the first one again.
fn round(size: Size) -> u32 {
    size.width() as u32 / 8
}

/// The number of a test picture, if it is one of the first `most` of a [`round`]. Nine rows are
/// enough, two of them through what moves.
fn which(size: Size, picture: &[u8], most: u32) -> Option<u32> {
    static ALL: Mutex<BTreeMap<Size, Vec<Vec<u8>>>> = Mutex::new(BTreeMap::new());
    let some = |picture: &[u8]| -> Vec<u8> {
        picture[..size.width() * size.height()]
            .chunks(size.width())
            .step_by(size.height() / 9)
            .flat_map(|row| row.iter().step_by(8).copied())
            .collect()
    };
    let most = most.min(round(size));
    let mut all = ALL.lock().unwrap();
    let all = all.entry(size).or_default();
    for number in all.len() as u32..most {
        all.push(some(&test_picture(size, number)));
    }
    let picture = some(picture);
    let far = |n: u32| {
        let apart: u64 = all[n as usize].iter().zip(&picture).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        apart as f64 / picture.len() as f64
    };
    let best = (0..most).min_by(|a, b| far(*a).total_cmp(&far(*b)))?;
    (far(best) < 4.0).then_some(best)
}

// ---- Turned on by hand

/// How it is to be turned, and each picture with its time.
type Film = (u32, Vec<(Duration, Vec<u8>)>);

/// A film as Windows' own player reads it.
fn film(path: &std::path::Path) -> windows::core::Result<Film> {
    // SAFETY: plain calls of Media Foundation, in the order Microsoft gives.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let turn = reader.GetNativeMediaType(stream, 0)?.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0);
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        reader.SetCurrentMediaType(stream, None, &wanted)?;
        let mut all = Vec::new();
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut from, mut length) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut from, None, Some(&mut length))?;
                let picture = std::slice::from_raw_parts(from, length as usize).to_vec();
                buffer.Unlock()?;
                all.push((Duration::from_nanos(time as u64 * 100), picture));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok((turn, all));
            }
        }
    }
}

/// When its sound becomes loud, as Windows' own player hears it. `None`: it has no sound.
fn beep(path: &std::path::Path) -> Option<Duration> {
    // SAFETY: as for the pictures.
    let read = || unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
        let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        wanted.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        reader.SetCurrentMediaType(stream, None, &wanted)?;
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut from, mut length) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut from, None, Some(&mut length))?;
                let samples = std::slice::from_raw_parts(from.cast::<i16>(), length as usize / 2);
                let loud = samples.iter().position(|s| s.unsigned_abs() > 4000);
                buffer.Unlock()?;
                if let Some(at) = loud {
                    let time = Duration::from_nanos(time as u64 * 100);
                    return Ok(time + Duration::from_secs(1) * at as u32 / RATE as u32);
                }
            }
            assert!(flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 == 0, "nothing is to be heard");
        }
    };
    let read: windows::core::Result<Duration> = read();
    read.ok()
}

/// Where the boxes of a file end.
fn boxes(file: &[u8]) -> Vec<(usize, [u8; 4])> {
    let (mut at, mut ends) = (0, Vec::new());
    while let Some(head) = file.get(at..at + 8) {
        at += u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
        ends.push((at, head[4..].try_into().unwrap()));
    }
    ends
}

/// No app has the camera open. Words are all there is to see, but the way is the whole one.
#[test]
fn by_hand_the_pages_see_it_and_nothing_stays_when_they_do_not_look() {
    let mut pc = Pc::new();
    let mut waits = pc.phone();
    pc.host.by_hand(true).unwrap();
    let call = called(&mut waits, 0);
    let _stream = pc.rig.connect().camera(call).unwrap().unwrap();
    assert_eq!(pc.seconds(), 0, "nobody looks");
    let (mut number, jpeg) = pc.host.preview(0).expect("no preview");
    assert!(jpeg.starts_with(&[0xFF, 0xD8]));
    // The words may come twice at the beginning.
    if let Some((again, same)) = pc.host.preview(number) {
        assert!(same == jpeg);
        number = again;
    }
    assert!(pc.host.preview(number).is_none());
    assert_eq!(pc.seconds(), 1);
    wait_until(|| pc.seconds() == 0);
    assert!(pc.host.room.using() && pc.host.preview(number).is_some());
    pc.host.by_hand(false).unwrap();
    assert!(pc.host.preview(0).is_none());
    assert_eq!(called(&mut waits, call), 0, "the phone hears of it");
}

#[test]
#[ignore = "decodes video: only when the PC is free"]
fn what_is_recorded_plays_in_windows() {
    let mut pc = Pc::new();
    let mut waits = pc.phone();
    pc.host.record(true).unwrap();
    let call = called(&mut waits, 0);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    stream.swap(&Packet::Look { turn: 1, front: false, warm: 0 }).unwrap();
    // Two films after each other, as if the phone had been asked for a picture that stands on its own.
    const HALF: u32 = 50;
    let video = [0, HALF].map(|from| clip(SIZE, 8_000_000, (from..from + HALF).map(|n| test_picture(SIZE, n))));
    let start = Instant::now();
    for (i, data) in video.iter().flatten().enumerate() {
        // By the phone's clock they are even, whenever they come.
        stream.swap(&Packet::Time(7_000_000 + i as u64 * 33_333)).unwrap();
        stream.swap(&Packet::Picture { key: (i as u32).is_multiple_of(HALF), data: data.clone() }).unwrap();
        std::thread::sleep((Duration::from_secs(1) * (i as u32 + 1) / 30).saturating_sub(start.elapsed()));
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(pc.seconds(), 0, "nothing is decoded for it");
    let folder = pc.windows.folder.path().join("Tether");
    let part = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
    let grew = std::fs::read(part).unwrap();
    pc.host.record(false).unwrap();

    let whole = pc.host.path(1).unwrap();
    let (turn, pictures) = film(&whole).unwrap();
    assert_eq!((turn, pictures.len() as u32), (90, 2 * HALF));
    for (i, (time, picture)) in (0..).zip(&pictures) {
        let apart = common::apart(picture, &test_picture(SIZE, i), SIZE);
        assert!(apart < 4.0, "{i}: {apart}");
        let due = Duration::from_secs(1) * i / 30;
        assert!(time.abs_diff(due) < Duration::from_millis(1), "{i}: {time:?}");
    }

    // The power failed: at the end of each box, and in the middle of the next one. Without Tether having
    // looked at it, it plays as far as it is whole.
    let ends = boxes(&grew);
    let cut = folder.join("cut.mp4");
    let mut last = 0;
    for (i, (end, name)) in ends.iter().enumerate().skip(4) {
        for end in [*end, ends.get(i + 1).map_or(*end, |(next, _)| (end + next) / 2)] {
            std::fs::write(&cut, &grew[..end]).unwrap();
            let played = film(&cut).map(|(_, pictures)| pictures.len());
            println!("cut at {end}, after {}: {played:?}", String::from_utf8_lossy(name));
            let many = played.unwrap();
            assert!(many >= last && many > 0);
            last = many;
        }
    }
    assert!(last as u32 >= 2 * HALF - 30, "{last}");
}

/// Something flashes and beeps at the same moment, before the phone and in the room of the PC.
#[test]
#[ignore = "decodes video: only when the PC is free"]
fn a_beep_and_a_flash_come_together() {
    const MANY: u32 = 90;
    const FLASH: u32 = 45;
    const TICK: Duration = Duration::from_millis(10);
    let grey = |light: u8| {
        let mut picture = vec![128; SIZE.width() * SIZE.height() * 3 / 2];
        picture[..SIZE.width() * SIZE.height()].fill(light);
        picture
    };
    let video = clip(SIZE, 4_000_000, (0..MANY).map(|n| grey(if (FLASH..FLASH + 3).contains(&n) { 235 } else { 16 })));
    let taken = |n: u32| Duration::from_secs(1) * n / 30;
    let way = Duration::from_micros(PICTURE_LATE as u64);
    for source in [Source::Phone, Source::Pc, Source::None] {
        let mut pc = Pc::new();
        *pc.windows.sound.lock().unwrap() = source;
        let mut waits = pc.phone();
        pc.host.record(true).unwrap();
        let call = called(&mut waits, 0);
        let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
        assert_eq!(stream.info().sound, source == Source::Phone);
        // The same encoder for both. The phone's is late, and its clock another one.
        let mut hearing = Hearing::new().unwrap();
        let begun = Instant::now() + Duration::from_millis(50);
        let by_phone = |at: Duration| 7_000_000 + at.as_micros() as u64;
        let late = Duration::from_micros(PHONE_LATE as u64 * 1_000_000 / RATE);
        let mut next = 0;
        for tick in 0.. {
            let now = TICK * tick;
            std::thread::sleep((begun + now).saturating_duration_since(Instant::now()));
            // Sound is here after 50 ms, pictures not before twice that.
            if let Some(heard) = now.checked_sub(Duration::from_millis(50)) {
                let first = heard.as_micros() as u64 * RATE / 1_000_000;
                let beeps = (taken(FLASH)..taken(FLASH + 3)).contains(&heard);
                let tone = |i: u64| if beeps { ((i as f64 * 0.13).sin() * 12_000.0) as i16 } else { 0 };
                let samples: Vec<i16> = (first..first + RATE / 100).map(tone).collect();
                for sound in hearing.hears(&samples, begun + heard, 0).unwrap() {
                    if let Some(hears) = &*pc.windows.hears.lock().unwrap() {
                        hears(Ok(Heard { at: sound.at, shifted: 0, data: sound.data.clone() }));
                    }
                    let time = by_phone(sound.at - begun + late);
                    stream.swap(&Packet::Sound { time, data: sound.data }).unwrap();
                }
            }
            // Wi-Fi: some are later.
            if now >= taken(next) + way + Duration::from_millis(u64::from(next % 4) * 8) {
                stream.swap(&Packet::Time(by_phone(taken(next)))).unwrap();
                stream.swap(&Packet::Picture { key: next == 0, data: video[next as usize].clone() }).unwrap();
                next += 1;
            }
            if next == MANY {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
        let folder = pc.windows.folder.path().join("Tether");
        let part = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
        let grew = std::fs::read(part).unwrap();
        pc.host.record(false).unwrap();
        assert!(pc.windows.hears.lock().unwrap().is_none());

        // The whole one, and one that was cut off when the power failed.
        let cut = folder.join("cut.mp4");
        std::fs::write(&cut, &grew).unwrap();
        for path in [pc.host.path(1).unwrap(), cut] {
            let (_, pictures) = film(&path).unwrap();
            let flash = pictures.iter().find(|(_, picture)| picture[SIZE.width() * 300] > 120).expect("no flash").0;
            let beep = beep(&path);
            println!("{source:?}: {} pictures, the flash at {flash:?}, the beep at {beep:?}", pictures.len());
            assert!(flash.abs_diff(taken(FLASH)) < Duration::from_millis(1));
            assert_eq!(beep.is_some(), source != Source::None);
            assert!(beep.is_none_or(|beep| beep.abs_diff(flash) < Duration::from_millis(40)));
        }
    }
}

#[test]
#[ignore = "decodes video: only when the PC is free"]
fn a_call_goes_on_beside_a_disk_that_stands_still() {
    let mut pc = Pc::new();
    let clip = video(SIZE, 90);
    let mut phone = pc.phone();
    let app = pc.app();
    app.says(Words::Starting);
    let call = called(&mut phone, 0);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    pc.windows.disk.stands(true);
    pc.host.record(true).unwrap();
    let sending = std::thread::spawn(move || (play(&mut stream, &clip, FPS), stream));
    let (mut late, _stream) = lateness(&app, sending, 90);
    late.sort_by_key(|(_, late)| *late);
    println!("nine of ten within {:?}", late[late.len() * 9 / 10].1);
    assert!(late.len() > 75 && late[late.len() * 9 / 10].1 < Duration::from_millis(200), "{}", late.len());
    // Nothing of it was written. Now it goes again, and all of it is there.
    let part = std::fs::read_dir(pc.windows.folder.path().join("Tether")).unwrap().next().unwrap().unwrap();
    assert_eq!(part.metadata().unwrap().len(), 0);
    pc.windows.disk.stands(false);
    pc.host.record(false).unwrap();
    let many = film(&pc.host.path(1).unwrap()).unwrap().1.len();
    assert!(many > 75, "{many}");
}

// ---- Without video

#[test]
fn each_way_to_fail_has_its_words() {
    let mut pc = Pc::new();
    // No phone has ever said that it can.
    let app = pc.app();
    app.says(Words::NotSetUp);
    let mut phone = pc.phone();
    app.says(Words::Starting);
    let mut seen = called(&mut phone, 0);
    for (no, words) in [
        (CameraNo::InUse, Words::InUse),
        (CameraNo::Touch, Words::Tap),
        (CameraNo::TooHot, Words::TooHot),
        (CameraNo::Failed, Words::Failed),
        (CameraNo::Off, Words::Off),
    ] {
        pc.rig.session.camera_no(seen, no).unwrap();
        app.says(words);
    }
    drop(app);
    wait_until(|| !pc.host.room.using());

    // Another app, and now the phone says nothing at all.
    assert_eq!(called(&mut phone, seen), 0, "that call is over");
    let app = pc.app();
    let opened = Instant::now();
    seen = called(&mut phone, 0);
    assert!(opened.elapsed() < Duration::from_secs(2), "{:?}", opened.elapsed());
    app.says(Words::NotReachable);
    // And then it does, and hangs up with its own words.
    let mut stream = pc.rig.connect().camera(seen).unwrap().unwrap();
    stream.swap(&Packet::End(CameraNo::Stopped)).unwrap();
    app.says(Words::Off);
    pc.host.switch(false, false).unwrap();
    app.says(Words::OffHere);
}

#[test]
fn after_the_app_nothing_is_left() {
    let mut pc = Pc::new();
    let mut phone = pc.phone();
    assert_eq!(pc.seconds(), 0);
    let (one, two) = (pc.app(), pc.app());
    let call = called(&mut phone, 0);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    for app in [&one, &two] {
        app.says(Words::Starting);
    }
    assert_eq!(pc.seconds(), 2);
    // The popup sees what an app gets.
    let (_, jpeg) = pc.host.room.preview(0).expect("no preview");
    assert!(jpeg.starts_with(&[0xFF, 0xD8]));
    drop(one);
    wait_until(|| pc.seconds() == 1);
    assert!(pc.host.room.using() && stream.swap(&Packet::Beat).is_ok(), "the other one still looks");
    drop(two);
    wait_until(|| pc.seconds() == 0 && !pc.host.room.using());
    assert!(pc.host.room.preview(0).is_none());
    let begun = Instant::now();
    while stream.swap(&Packet::Beat).is_ok() {
        assert!(begun.elapsed() < Duration::from_secs(10), "the phone's camera stays on");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(called(&mut phone, call), 0);
}

/// Of this program, in user and kernel.
fn busy() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [made, ended, kernel, user] = &mut times;
    // SAFETY: fills the four times.
    unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user) }.unwrap();
    let ticks = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Duration::from_nanos((ticks(&times[2]) + ticks(&times[3])) * 100)
}

#[test]
#[ignore = "takes a minute, and only says something when it runs alone"]
fn idle_for_a_minute() {
    let mut pc = Pc::new();
    let mut waits = pc.rig.connect();
    // As the phone does it: one question that stays open.
    let waiting = std::thread::spawn(move || waits.wait_all(70, 0, None, None, Some(ready())).unwrap().camera);
    pc.rig.session.state().unwrap();
    std::thread::sleep(Duration::from_secs(3));
    let (turns, before) = (pc.host.room.turns(), busy());
    std::thread::sleep(Duration::from_secs(60));
    let used = busy() - before;
    println!("60 s of waiting: {used:?} of processor time");
    assert_eq!(pc.host.room.turns(), turns);
    assert!(used < Duration::from_millis(20), "{used:?}");
    assert_eq!(waiting.join().unwrap(), None);
    pc.host.stop();
    // Only its end wakes the pipe's thread.
    assert!(pc.windows.turns.lock().unwrap().is_some_and(|turns| turns <= 2));
}

// ---- With video

/// So often there is a picture that stands on its own.
const PART: u32 = 15;

/// The phone's video: the test picture.
fn video(size: Size, many: u32) -> Vec<Vec<u8>> {
    let bits = bitrate(size.height() as u16);
    let part = |from: u32| clip(size, bits, (from..(from + PART).min(many)).map(|n| test_picture(size, n)));
    (0..many).step_by(PART as usize).flat_map(part).collect()
}

/// The number of a picture, and when it went.
type Sent = (u32, Instant);

/// Sends it as `docs/camera.md` tells the phone to, so many a second: with two fifths of a second on
/// the way it leaves some out, and goes on with one that stands on its own. When each went.
fn play(stream: &mut CameraStream, video: &[Vec<u8>], fps: u16) -> Vec<Sent> {
    let most = usize::from(fps) * 2 / 5;
    let (begun, mut sent) = (Instant::now(), Vec::new());
    let (mut on_the_way, mut leans) = (0, true);
    for (i, data) in video.iter().enumerate() {
        std::thread::sleep(
            (begun + Duration::from_secs(1) * i as u32 / u32::from(fps)).saturating_duration_since(Instant::now()),
        );
        let key = (i as u32).is_multiple_of(PART);
        leans = (leans && !key) || on_the_way >= most;
        let packet = if leans { Packet::Beat } else { Packet::Picture { key, data: data.clone() } };
        if !leans {
            sent.push((i as u32, Instant::now()));
            on_the_way += 1;
        }
        on_the_way -= stream.swap(&packet).unwrap().iter().filter(|said| **said == SHOWN).count();
    }
    sent
}

/// What the app gets until it is over and a little longer: how late each picture was. They are looked at
/// afterwards, because that takes longer than there is time between two.
fn lateness(
    app: &App,
    sending: JoinHandle<(Vec<Sent>, CameraStream)>,
    many: u32,
) -> (Vec<(u32, Duration)>, CameraStream) {
    let mut came = Vec::new();
    let mut end = None;
    while end.is_none_or(|end| Instant::now() < end) {
        came.extend(app.came.recv_timeout(Duration::from_millis(100)));
        if end.is_none() && sending.is_finished() {
            end = Some(Instant::now() + Duration::from_secs(4));
        }
    }
    let (sent, stream) = sending.join().unwrap();
    let mut late: Vec<(u32, Duration)> = Vec::new();
    for (at, picture) in came {
        let Some(number) = which(app.takes.size, &picture, many) else { continue };
        // Of those that look like it, the last one that had gone by then.
        let same = |n: u32| n % round(app.takes.size) == number;
        let Some((number, went)) = sent.iter().rfind(|(n, went)| same(*n) && *went < at) else { continue };
        if late.iter().all(|(had, _)| had != number) {
            late.push((*number, at - *went));
        }
    }
    println!("{} pictures went, {} came", sent.len(), late.len());
    (late, stream)
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn from_the_app_to_the_phone_and_back() {
    let mut pc = Pc::new();
    let clip = Arc::new(video(SIZE, 90));
    let mut phone = pc.phone();
    let app = pc.app();
    app.says(Words::Starting);
    let call = called(&mut phone, 0);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    let all = clip.clone();
    let sending = std::thread::spawn(move || (play(&mut stream, &all, FPS), stream));
    let (mut late, stream) = lateness(&app, sending, 90);
    println!("the first one is there after {:?}", late.first().expect("no video").1);
    assert!(late.len() > 75, "{}", late.len());
    late.sort_by_key(|(_, late)| *late);
    let (half, most) = (late[late.len() / 2].1, late[late.len() * 9 / 10].1);
    println!("half of them within {half:?}, nine of ten within {most:?}");
    assert!(most < Duration::from_millis(200));

    // The Wi-Fi goes: words, and then the video again without the app doing anything.
    drop(stream);
    app.says(Words::Reconnecting);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    play(&mut stream, &clip, FPS);
    app.shows(60, 90);
}

/// 30 beside 60, in both sizes that count: how many of the phone's pictures come to the app in a
/// second, and how late.
#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn sixty_a_second_beside_thirty() {
    for (size, fps) in [(SIZE, FPS), (SIZE, FAST), (Size::P1080, FPS), (Size::P1080, FAST)] {
        // Eight seconds, so that a look at the processor from outside says something.
        let many = u32::from(fps) * 8;
        let clip = video(size, many);
        let mut pc = Pc::new();
        let mut phone = pc.phone();
        let app = pc.app_with(Ask { size, fps });
        let call = called(&mut phone, 0);
        let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
        let begun = Instant::now();
        let sending = std::thread::spawn(move || (play(&mut stream, &clip, fps), stream));
        let (mut late, _stream) = lateness(&app, sending, many);
        late.sort_by_key(|(_, late)| *late);
        let (half, most) = (late[late.len() / 2].1, late[late.len() * 9 / 10].1);
        let a_second = late.len() as f64 / 8.0;
        println!(
            "NUMBERS {}p {fps}: {a_second:.1} a second at the app, half within {half:?}, nine of ten within {most:?} ({:?})",
            size.height(),
            begun.elapsed()
        );
        assert!(a_second > f64::from(fps) * 0.9, "{a_second}");
        assert!(most < Duration::from_millis(100), "{most:?}");
    }
}

/// One app takes 60 and the phone sends them; the one that took 30 gets every second one.
#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn an_app_with_thirty_beside_one_with_sixty() {
    let mut pc = Pc::new();
    let clip = video(SIZE, 240);
    let mut phone = pc.phone();
    let (fast, slow) = (pc.app_with(Ask { size: SIZE, fps: FAST }), pc.app());
    let call = called(&mut phone, 0);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    let sending = std::thread::spawn(move || (play(&mut stream, &clip, FAST), stream));
    let (all, _stream) = lateness(&fast, sending, 240);
    let mut some: Vec<u32> = Vec::new();
    for (_, picture) in slow.came.try_iter() {
        let Some(number) = which(SIZE, &picture, 240) else { continue };
        let last = some.last().copied().unwrap_or(0);
        let number = last / round(SIZE) * round(SIZE) + number;
        let number = if number < last { number + round(SIZE) } else { number };
        if some.last() != Some(&number) {
            some.push(number);
        }
    }
    // After the first second, in which it learns how many come.
    some.retain(|n| *n >= 60);
    let two_apart = some.windows(2).filter(|two| two[1] - two[0] == 2).count();
    println!("{} came to the one with 60, {} to the other, {two_apart} of them two apart", all.len(), some.len());
    assert!(all.len() > 210 && (80..100).contains(&some.len()) && two_apart * 10 > some.len() * 8, "{some:?}");
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn two_apps_get_one_phones_video() {
    let mut pc = Pc::new();
    let clip = video(SIZE, 40);
    let mut phone = pc.phone();
    let (one, two) = (pc.app(), pc.app());
    let call = called(&mut phone, 0);
    let mut stream = pc.rig.connect().camera(call).unwrap().unwrap();
    play(&mut stream, &clip, FPS);
    for app in [&one, &two] {
        app.shows(30, 40);
    }
    // A preview is made of what comes while somebody asks: of video that stands still there is none.
    let sending = std::thread::spawn(move || (play(&mut stream, &clip, FPS), stream));
    let (_, jpeg) = pc.host.room.preview(0).expect("no preview");
    assert!(jpeg.len() > 2_000);
    let _stream = sending.join().unwrap();
    assert_eq!(called_now(&mut phone), Some(call));
}

fn called_now(session: &mut Session) -> Option<u64> {
    session.wait_all(0, 0, None, None, Some(ready())).unwrap().camera.map(|told| told.call)
}

/// What the line cannot carry makes the phone send fewer, and never lets the delay grow.
#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn a_slow_network_means_fewer_pictures() {
    let mut pc = Pc::new();
    let clip = video(SIZE, 90);
    let bytes: usize = clip.iter().map(Vec::len).sum();
    let mut phone = pc.phone();
    let app = pc.app();
    let call = called(&mut phone, 0);
    let pc_at = SocketAddr::from((Ipv4Addr::LOCALHOST, pc.rig.server.port()));
    // A third of what the video has in a second.
    let slow = slow_line(pc_at, bytes / 3 / 3);
    let mut stream = Session::connect(&pc.rig.phone, pc.rig.pc_key, slow).unwrap().camera(call).unwrap().unwrap();
    let sending = std::thread::spawn(move || (play(&mut stream, &clip, FPS), stream));
    let (late, _stream) = lateness(&app, sending, 90);
    let most = late.iter().map(|(_, late)| *late).max().expect("no video");
    println!("the latest came after {most:?}");
    assert!((15..75).contains(&late.len()), "{}", late.len());
    // Twelve pictures at a third of the speed, and the large one in front. Without the rule it would be
    // six seconds at the end, and more with every second.
    assert!(most < Duration::from_millis(2_500), "{most:?}");
}

/// Carries so many bytes a second to `to`, and all of what comes back.
fn slow_line(to: SocketAddr, a_second: usize) -> SocketAddr {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let at = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (phone, _) = listener.accept().unwrap();
        let pc = TcpStream::connect(to).unwrap();
        let _ = pc.set_nodelay(true);
        let (mut back_from, mut back_to) = (pc.try_clone().unwrap(), phone.try_clone().unwrap());
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut back_from, &mut back_to);
            let _ = back_to.shutdown(Shutdown::Both);
        });
        let (mut from, mut to, mut some) = (phone, pc, vec![0; (a_second / 50).max(1)]);
        while let Ok(length) = from.read(&mut some) {
            if length == 0 || to.write_all(&some[..length]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1) * length as u32 / a_second as u32);
        }
        let _ = to.shutdown(Shutdown::Both);
    });
    at
}
