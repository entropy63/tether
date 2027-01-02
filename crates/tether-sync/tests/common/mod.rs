//! A PC and a phone on one machine, each with its own history and clock.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tether_clip::{Capture, Content, Device, Item, KeyProtector, Limits, Store, Tab};
use tether_link::{Fingerprint, LinkError};
use tether_sync::{Channel, Effects, Hub, Library, News, Outcome, Progress, Replica, SyncError};

pub const PHONE: Fingerprint = Fingerprint([1; 32]);
pub const TABLET: Fingerprint = Fingerprint([2; 32]);

pub const START: u64 = 1_800_000_000_000;
pub const DAY: u64 = 86_400_000;

pub const LIMITS: Limits = Limits { text_days: 30, photo_days: 7, video_days: 7, file_days: 7, max_bytes: 0 };

/// The true time; each side sees it through its own wrong clock.
#[derive(Clone, Default)]
pub struct Time {
    passed: Arc<AtomicU64>,
}

impl Time {
    pub fn pass(&self, ms: u64) {
        self.passed.fetch_add(ms, Ordering::SeqCst);
    }

    pub fn now(&self) -> u64 {
        START + self.passed.load(Ordering::SeqCst)
    }
}

pub struct PcLibrary(pub Arc<Mutex<Store>>);

impl Library for PcLibrary {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        work(&mut self.0.lock().unwrap());
        true
    }

    fn limits(&self) -> Limits {
        LIMITS
    }

    fn name_of(&self, who: Fingerprint) -> String {
        format!("Device {}", who.to_hex().trim_start_matches('0').chars().next().unwrap_or('0'))
    }
}

pub struct Pc {
    pub store: Arc<Mutex<Store>>,
    pub hub: Arc<Hub<PcLibrary>>,
    pub effects: Arc<Mutex<Vec<Effects>>>,
}

pub struct Phone {
    pub store: Store,
    pub replica: Replica,
    /// How wrong its clock is, in milliseconds.
    pub skew: AtomicI64,
}

/// `tests/old_rules.rs` runs the same tests as if one side were an older Tether.
pub const OLD: bool = matches!(env!("CARGO_CRATE_NAME").as_bytes(), b"old_rules");

pub fn key(byte: u8) -> Fingerprint {
    Fingerprint([byte; 32])
}

/// Messages handed straight to the PC, with the connection breaking when told to.
pub struct Direct {
    pub who: Fingerprint,
    /// Leaves out what an older Tether does not say. Each side then takes the other for one.
    pub old: bool,
    pub hub: Arc<Hub<PcLibrary>>,
    pub effects: Arc<Mutex<Vec<Effects>>>,
    pub time: Time,
    /// How wrong the clock of the side that answers is.
    pub skew: i64,
    /// Calls left before the connection breaks. `None`: it holds.
    pub left: Option<usize>,
    /// When it breaks, whether the PC still got the message (and the answer is lost).
    pub after: bool,
    pub calls: usize,
}

impl Channel for Direct {
    fn call(&mut self, mut body: Value, _wait: Duration) -> Result<Value, LinkError> {
        if self.old {
            body.as_object_mut().unwrap().remove("rules");
        }
        let breaks = self.left == Some(0);
        if breaks && !self.after {
            return Err(LinkError::Unreachable);
        }
        // What really goes over the link must fit one frame.
        assert!(serde_json::to_vec(&body).unwrap().len() < tether_link::frame::MAX_FRAME - 1024);
        let (time, skew) = (self.time.clone(), self.skew);
        let (reply, effects) = self.hub.handle(self.who, body, move || time.now().saturating_add_signed(skew));
        assert!(serde_json::to_vec(&reply).unwrap().len() < tether_link::frame::MAX_FRAME - 1024);
        self.effects.lock().unwrap().push(effects);
        self.calls += 1;
        if breaks {
            return Err(LinkError::Unreachable);
        }
        if let Some(left) = &mut self.left {
            *left -= 1;
        }
        Ok(reply)
    }
}

pub struct Rig {
    pub dir: tempfile::TempDir,
    pub time: Time,
    pub pc: Pc,
    pub phone: Phone,
}

fn protector() -> KeyProtector {
    KeyProtector::new(&[7; 32])
}

pub fn open(path: PathBuf, device: Device) -> Store {
    let (mut store, report) = Store::open(&path, &protector()).unwrap();
    assert_eq!(report.damaged, 0);
    store.set_device(device);
    store
}

pub fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(open(dir.path().join("pc"), Device::Pc)));
    let hub = Arc::new(Hub::new(PcLibrary(store.clone()), dir.path().join("pc-downloads")));
    let phone = Phone {
        store: open(dir.path().join("phone"), Device::Phone),
        replica: Replica::open(&dir.path().join("phone-sync.json")),
        skew: AtomicI64::new(0),
    };
    Rig { time: Time::default(), pc: Pc { store, hub, effects: Arc::default() }, phone, dir }
}

pub fn text(t: &str) -> Capture {
    Capture { content: Content::Text { text: t.into(), html: None, rtf: None }, private: false }
}

/// A PNG as far as sync looks: the header with its size, then filler.
pub fn png(width: u32, height: u32, len: usize, fill: u8) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.resize(len.max(out.len()), fill);
    out
}

pub fn image(len: usize, fill: u8) -> Capture {
    let content =
        Content::Image { png: png(800, 600, len, fill), width: 800, height: 600, thumb: png(88, 66, 300, fill) };
    Capture { content, private: false }
}

pub fn files(paths: &[PathBuf]) -> Capture {
    let bytes = paths.iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum();
    let paths = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    Capture { content: Content::Files { paths, bytes }, private: false }
}

/// Both tabs as text, so that two sides can be compared. Times are left out.
pub fn picture_of(store: &Store) -> Vec<String> {
    let line = |tab: &str, i: &Item| {
        format!(
            "{tab} {} {:?} private={} title={:?} from_phone={} {}",
            store.name_of(&i.id),
            i.kind,
            i.private,
            i.title,
            i.from_phone,
            i.preview
        )
    };
    let mut out: Vec<String> = Vec::new();
    out.extend(store.list(Tab::History, "", 0, 100_000).items.iter().map(|i| line("history", i)));
    out.extend(store.list(Tab::Saved, "", 0, 100_000).items.iter().map(|i| line("saved", i)));
    out.sort();
    out
}

pub fn previews(store: &Store, tab: Tab) -> Vec<String> {
    store.list(tab, "", 0, 100_000).items.into_iter().map(|i| i.preview).collect()
}

impl Rig {
    pub fn pc(&self) -> std::sync::MutexGuard<'_, Store> {
        self.pc.store.lock().unwrap()
    }

    /// The id on the phone of an item of the PC. Under the old rules they were the same.
    pub fn on_phone(&self, id: &str) -> String {
        let name = self.pc().name_of(id);
        self.phone.store.by_name(&name).unwrap_or_else(|| id.to_owned())
    }

    /// The id on the PC of an item of the phone.
    pub fn on_pc(&self, id: &str) -> String {
        let name = self.phone.store.name_of(id);
        self.pc().by_name(&name).unwrap_or_else(|| id.to_owned())
    }

    pub fn phone_now(&self) -> u64 {
        self.time.now().saturating_add_signed(self.phone.skew.load(Ordering::SeqCst))
    }

    /// A moment passes, then something is copied on the PC.
    pub fn copy_pc(&mut self, what: Capture) -> String {
        self.time.pass(1000);
        let id = self.pc().add(what, self.time.now()).unwrap().id;
        self.pc.hub.changed();
        id
    }

    pub fn copy_phone(&mut self, what: Capture) -> String {
        self.time.pass(1000);
        let now = self.phone_now();
        self.phone.store.add(what, now).unwrap().id
    }

    pub fn channel(&self) -> Direct {
        self.channel_of(PHONE)
    }

    pub fn channel_of(&self, who: Fingerprint) -> Direct {
        Direct {
            who,
            old: OLD,
            hub: self.pc.hub.clone(),
            effects: self.pc.effects.clone(),
            time: self.time.clone(),
            skew: 0,
            left: None,
            after: false,
            calls: 0,
        }
    }

    pub fn sync_over(&mut self, link: &mut dyn Channel) -> Result<Outcome, SyncError> {
        let time = self.time.clone();
        let skew = self.phone.skew.load(Ordering::SeqCst);
        let clock = move || time.now().saturating_add_signed(skew);
        self.phone.replica.sync(&mut self.phone.store, link, &LIMITS, &clock)
    }

    pub fn sync(&mut self) -> Outcome {
        let mut link = self.channel();
        self.sync_over(&mut link).unwrap()
    }

    pub fn assert_same(&self) {
        assert_eq!(picture_of(&self.pc()), picture_of(&self.phone.store));
    }
}

pub fn bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add((i >> 11) as u8).wrapping_add(seed)).collect()
}

pub fn write(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, data).unwrap();
    path
}

pub fn leftovers(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".part")).collect()
}

pub fn upload(rig: &mut Rig, link: &mut dyn Channel, id: &str) -> Result<Progress, SyncError> {
    let time = rig.time.clone();
    let clock = move || time.now();
    rig.phone.replica.upload_step(&rig.phone.store, link, id, &clock)
}

pub fn download(rig: &mut Rig, link: &mut dyn Channel, id: &str, folder: &Path) -> Result<Progress, SyncError> {
    let time = rig.time.clone();
    let clock = move || time.now();
    rig.phone.replica.download_step(&mut rig.phone.store, link, id, folder, &clock)
}

pub fn wait(rig: &mut Rig, link: &mut dyn Channel, takes_files: bool) -> News {
    let time = rig.time.clone();
    let clock = move || time.now();
    let waiter = rig.phone.replica.waiter();
    let waiter = if takes_files { waiter.taking_files() } else { waiter };
    waiter.wait(link, 0, &clock).unwrap()
}

pub fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for file in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(file.file_name());
        if file.path().is_dir() {
            copy_folder(&file.path(), &target);
        } else {
            fs::copy(file.path(), target).unwrap();
        }
    }
}
