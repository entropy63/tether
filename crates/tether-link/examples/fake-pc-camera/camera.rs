//! The camera side of a pretend PC, for `fake-pc.rs` and for the tests of `tether-link` and
//! `tether-jni`. It calls when it is told to, and notes in words what comes: of a picture
//! only how large it is.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tether_link::camera::{
    CameraCall, CameraInfo, CameraNo, CameraPhones, CameraSink, CameraView, LensId, NoCamera, Packet, PhotoAsk, Stands,
    Told, WANT_KEY,
};
use tether_link::photo::{NotKept, PhotoSink};
use tether_link::server::{WaitAsk, Woken};
use tether_link::Fingerprint;

pub struct Camera {
    now: Mutex<Now>,
    changed: Condvar,
    note: Box<dyn Fn(&str) + Send + Sync>,
}

struct Now {
    /// The switch on the PC.
    on: bool,
    /// The call that stands, and the lines of the pictures that the app has opened.
    call: Option<(u64, u16)>,
    last: u64,
    /// The connection that carries the video: only the newest one counts.
    line: u64,
    says: Vec<u8>,
    /// Asked for, and not yet come.
    photo: Option<PhotoAsk>,
    /// A phone that can is to send its sound too.
    sound: bool,
    phones: CameraPhones,
}

impl Now {
    /// A call that stands goes to the newly chosen phone under a new number: the one before
    /// may be chosen again at once, and has heard the old number.
    fn choose(&mut self, what: impl FnOnce(&mut CameraPhones) -> bool) {
        let before = self.phones.chosen();
        if what(&mut self.phones) && before.is_some() && before != self.phones.chosen() {
            if let Some((call, _)) = &mut self.call {
                self.last += 1;
                *call = self.last;
            }
        }
    }

    /// What `phone` is to send, if it is the chosen one.
    fn wanted(&self, phone: Fingerprint) -> Option<(u64, CameraInfo)> {
        let (call, app) = self.call.filter(|_| self.phones.chosen() == Some(phone))?;
        let sound = self.sound && self.phones.can(phone).is_some_and(|can| can.sound);
        Some((call, CameraInfo { sound, ..self.phones.info(phone, app, 60)? }))
    }
}

impl Camera {
    pub fn new(note: impl Fn(&str) + Send + Sync + 'static) -> Arc<Self> {
        let (says, phones) = (Vec::new(), CameraPhones::default());
        let now = Now { on: true, call: None, last: 0, line: 0, says, photo: None, sound: false, phones };
        Arc::new(Self { now: Mutex::new(now), changed: Condvar::new(), note: Box::new(note) })
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn change<T>(&self, what: impl FnOnce(&mut Now) -> T) -> T {
        let out = what(&mut self.now());
        self.changed.notify_all();
        out
    }

    /// An app wants the camera, with pictures of so many lines. The number of the call, which
    /// nobody hears while the switch on the PC is off.
    pub fn call(&self, app: u16) -> u64 {
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        self.change(|now| {
            now.last = millis.max(now.last + 1);
            now.call = now.on.then_some((now.last, app));
            now.last
        })
    }

    /// The app has let go of it.
    pub fn end(&self) {
        self.change(|now| {
            now.call = None;
            now.phones.off();
        });
    }

    /// The switch on the PC. Off also ends the call.
    pub fn turn(&self, on: bool) {
        self.change(|now| now.on = on);
        if !on {
            self.end();
        }
    }

    /// The phone that is connected is to send a picture that stands on its own.
    pub fn want_key(&self) {
        self.change(|now| now.says.push(WANT_KEY));
    }

    /// From now on it is to send its sound too, if it can, or no more.
    pub fn sound(&self, on: bool) {
        self.change(|now| now.sound = on);
    }

    /// It is to take this photo. `false`: no call stands, or it cannot.
    pub fn take_photo(&self, photo: u64) -> bool {
        self.change(|now| {
            let can = now.phones.chosen().and_then(|phone| now.phones.can(phone)).is_some_and(|can| can.photo);
            let Some((call, _)) = now.call.filter(|_| can) else { return false };
            let ask = PhotoAsk { photo, call };
            now.says.extend(ask.to_bytes());
            now.photo = Some(ask);
            true
        })
    }

    /// The person changes what the chosen phone is to send, by this. An app goes on.
    pub fn set(&self, what: impl FnOnce(&mut CameraPhones, Fingerprint) -> bool) {
        self.change(|now| now.phones.chosen().map(|phone| what(&mut now.phones, phone)));
    }

    /// The person chose that on the phone.
    pub fn side(&self, phone: Fingerprint, front: bool) {
        self.change(|now| now.phones.use_side(phone, front));
    }

    /// To the other side, with the lens last used there.
    pub fn flip(&self) {
        self.set(|phones, phone| phones.use_side(phone, phones.front(phone) == Some(false)));
    }

    /// The person picks another phone on the PC. An app that uses the camera goes on.
    pub fn pick(&self, phone: Fingerprint) {
        self.change(|now| now.choose(|phones| phones.pick(phone)));
    }

    /// It was removed from Tether.
    pub fn forget(&self, phone: Fingerprint) {
        self.change(|now| now.choose(|phones| phones.forget(phone)));
    }

    /// How the chosen one stands.
    pub fn stands(&self) -> Option<Stands> {
        self.now().phones.stands(Instant::now())
    }

    // What the PC's `Handler` hands over.

    pub fn state(&self) -> Option<bool> {
        Some(self.now().on)
    }

    pub fn chosen_for(&self, phone: Fingerprint) -> Option<Fingerprint> {
        self.now().phones.chosen_for(phone)
    }

    pub fn front(&self, phone: Fingerprint) -> Option<bool> {
        self.now().phones.front(phone)
    }

    /// Rings nobody and knows no pause.
    pub fn wait(&self, phone: Fingerprint, ask: &WaitAsk, timeout: Duration, gone: &dyn Fn() -> bool) -> Woken {
        let until = Instant::now() + timeout;
        let mut now = self.now();
        if ask.away {
            drop(now);
            std::thread::sleep(timeout);
            return Woken::default();
        }
        // It may be the chosen one from now on.
        now.choose(|phones| phones.comes(phone, ask.camera.as_ref()));
        self.changed.notify_all();
        let camera = loop {
            let call = now.wanted(phone).map(|(call, info)| CameraCall::new(call, &info));
            let news = ask.camera.as_ref().and_then(|ready| ready.news(call));
            let left = until.saturating_duration_since(Instant::now());
            if news.is_some() || left.is_zero() {
                break news;
            }
            // Only looked at while a call stands: until then it does not matter.
            if now.call.is_some() && gone() {
                break None;
            }
            // So that the PC soon knows that the chosen one is away.
            let step = if now.call.is_some() { Duration::from_millis(200) } else { left };
            now = self.changed.wait_timeout(now, left.min(step)).unwrap_or_else(|p| p.into_inner()).0;
        };
        now.phones.goes(phone, Instant::now());
        Woken { camera, ..Woken::default() }
    }

    pub fn open(
        self: &Arc<Self>,
        phone: Fingerprint,
        call: u64,
    ) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
        let mut now = self.now();
        if !now.on {
            return Err(NoCamera::Off);
        }
        now.call.filter(|(standing, _)| *standing == call).ok_or(NoCamera::Gone)?;
        let (_, info) = now.wanted(phone).ok_or(NoCamera::Taken)?;
        now.line += 1;
        now.says.clear();
        let line = now.line;
        drop(now);
        self.changed.notify_all();
        (self.note)(&format!("open {call} {} {}", info.lens.as_str(), info.height));
        Ok((info, Box::new(Line { pc: self.clone(), phone, call, line, told: Told::new(info) })))
    }

    /// One that holds fewer bytes than are to come is a disk that is full. Only its size is noted, and how it began.
    pub fn photo(self: &Arc<Self>, call: u64, photo: u64, total: u64) -> Result<Box<dyn PhotoSink>, NoCamera> {
        self.change(|now| now.photo.take_if(|ask| *ask == PhotoAsk { photo, call })).ok_or(NoCamera::Gone)?;
        Ok(Box::new(Photo { pc: self.clone(), photo, total, has: Vec::new(), kept: false }))
    }

    pub fn no(&self, call: u64, why: CameraNo) {
        (self.note)(&format!("no {call} {}", word(why)));
    }
}

/// Steers the camera with files in a folder, for a test in another language. What each
/// does is at the top of `fake-pc.rs`.
pub struct Files {
    folder: PathBuf,
    on: bool,
    /// The app that holds the camera: the lines of its pictures.
    app: Option<u16>,
}

impl Files {
    pub fn new(folder: &Path) -> Self {
        Self { folder: folder.into(), on: true, app: None }
    }

    /// Do what the files say now.
    pub fn look(&mut self, camera: &Camera) {
        let there = |name: &str| self.folder.join(name).exists();
        let on = !there("camera-off");
        let call = std::fs::read_to_string(self.folder.join("camera-call")).ok();
        let app = call.filter(|_| on).map(|lines| lines.trim().parse().unwrap_or(720));
        if on != self.on {
            self.on = on;
            camera.turn(on);
        }
        if app != self.app {
            self.app = app;
            match app {
                Some(app) => drop(camera.call(app)),
                None => camera.end(),
            }
        }
        // Once for each time the file is made.
        let once = |name: &str| {
            let path = self.folder.join(name);
            let text = std::fs::read_to_string(&path).ok()?;
            // Still open where it is written: the next time.
            std::fs::remove_file(path).ok().map(|()| text.trim().to_string())
        };
        if once("camera-key").is_some() {
            camera.want_key();
        }
        if let Some(photo) = once("camera-photo").and_then(|text| text.parse().ok()) {
            camera.take_photo(photo);
        }
        if let Some(on) = once("camera-sound") {
            camera.sound(on != "0");
        }
        if once("camera-flip").is_some() {
            camera.flip();
        }
        if let Some(lens) = once("camera-lens").and_then(|id| LensId::new(&id)) {
            camera.set(|phones, phone| phones.use_lens(phone, lens));
        }
        if let Some(on) = once("camera-auto") {
            camera.set(|phones, phone| phones.use_auto(phone, on != "0"));
        }
        if let Some(text) = once("camera-view") {
            let mut numbers = text.split_whitespace().map(|n| n.parse().unwrap_or(0i16));
            let mut next = || numbers.next().unwrap_or(0);
            let view = CameraView { zoom: next().unsigned_abs(), x: next(), y: next() };
            camera.set(|phones, phone| {
                phones.look(phone, view);
                false
            });
        }
        if let Some(height) = once("camera-quality").and_then(|text| text.parse().ok()) {
            camera.set(|phones, phone| {
                let lens = phones.device(phone).and_then(|d| d.lens()).map(|l| l.id);
                lens.is_some_and(|lens| phones.use_height(phone, lens, height))
            });
        }
        if let Some(rate) = once("camera-rate").and_then(|text| text.parse().ok()) {
            camera.set(|phones, phone| {
                let lens = phones.device(phone).and_then(|d| d.lens()).map(|l| l.id);
                lens.is_some_and(|lens| phones.use_rate(phone, lens, rate))
            });
        }
    }
}

fn word(why: CameraNo) -> String {
    serde_json::to_value(why).ok().and_then(|v| v.as_str().map(Into::into)).unwrap_or_default()
}

/// A photo while it comes. The number 999 stands for a disk that is full.
struct Photo {
    pc: Arc<Camera>,
    photo: u64,
    total: u64,
    has: Vec<u8>,
    kept: bool,
}

impl PhotoSink for Photo {
    fn piece(&mut self, bytes: &[u8]) -> Result<(), NotKept> {
        self.has.extend_from_slice(bytes);
        if self.photo == 999 {
            Err(NotKept::Space)
        } else {
            Ok(())
        }
    }

    fn keep(mut self: Box<Self>) -> Result<(), NotKept> {
        assert_eq!(self.has.len() as u64, self.total);
        let sum = self.has.iter().fold(0u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(u32::from(*byte)));
        (self.pc.note)(&format!("photo {} {} {sum}", self.photo, self.total));
        self.kept = true;
        Ok(())
    }
}

impl Drop for Photo {
    fn drop(&mut self) {
        if !self.kept {
            (self.pc.note)(&format!("photo {} lost", self.photo));
        }
    }
}

/// One connection that carries the video.
struct Line {
    pc: Arc<Camera>,
    phone: Fingerprint,
    call: u64,
    line: u64,
    told: Told,
}

impl CameraSink for Line {
    fn take(&mut self, packet: Packet) -> bool {
        match packet {
            Packet::Picture { key, data } => (self.pc.note)(&format!("picture {key} {}", data.len())),
            Packet::Look { turn, front, warm } => (self.pc.note)(&format!("look {turn} {front} {warm}")),
            // The link keeps those to itself.
            Packet::Beat => {}
            Packet::End(why) => (self.pc.note)(&format!("end {}", word(why))),
            Packet::Time(time) => (self.pc.note)(&format!("time {time}")),
            Packet::Sound { time, data } => (self.pc.note)(&format!("sound {time} {}", data.len())),
            Packet::NoPhoto { photo, why } => (self.pc.note)(&format!("no photo {photo} {why:?}")),
        }
        true
    }

    fn say(&mut self) -> Option<Vec<u8>> {
        let mut now = self.pc.now();
        let (_, info) = now.wanted(self.phone).filter(|(call, _)| now.line == self.line && *call == self.call)?;
        let mut says = std::mem::take(&mut now.says);
        says.extend(self.told.say(info, Instant::now()));
        Some(says)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        (self.pc.note)("closed");
    }
}
