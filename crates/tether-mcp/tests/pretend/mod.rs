//! A pretend PC and phone behind the real controller, for the tests and for
//! `examples/pretend-tether.rs`. Nothing sleeps, sounds, rings or is read for real, and
//! nothing listens on a network.

#![allow(dead_code)]

#[path = "../../../tether-control/tests/common/mod.rs"]
pub mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use common::{FakeApp, FakeMachine};
use tether_clip::{Capture, Content, Protector, Store};
use tether_control::{Controller, SoundSession};
use tether_link::Fingerprint;
use tether_mcp::work::{Around, PhoneNow, Work};

pub const NOW: u64 = 1_800_000_000_000;
pub const PHONE: Fingerprint = Fingerprint([7; 32]);

/// Stands in for the Windows sign-in that the real history is sealed to.
struct Plain;

impl Protector for Plain {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }
    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        Ok(sealed.to_vec())
    }
}

#[derive(Default)]
pub struct App {
    pub phone: Option<PhoneNow>,
    pub connected: Vec<(Fingerprint, String)>,
    pub sync: bool,
    /// How long after `NOW` it is.
    pub later_ms: u64,
    pub sent: Vec<PathBuf>,
    pub own: Vec<PathBuf>,
    pub store: Option<Store>,
}

#[derive(Clone, Default)]
pub struct FakeAround(pub Arc<Mutex<App>>);

impl Around for FakeAround {
    fn phone(&self) -> Option<PhoneNow> {
        self.0.lock().unwrap().phone.clone()
    }
    fn connected(&self) -> Vec<(Fingerprint, String)> {
        self.0.lock().unwrap().connected.clone()
    }
    fn sync_on(&self) -> bool {
        self.0.lock().unwrap().sync
    }
    fn send_file(&self, path: &Path) -> Result<bool, String> {
        self.0.lock().unwrap().sent.push(path.into());
        Ok(true)
    }
    fn own_folders(&self) -> Vec<PathBuf> {
        self.0.lock().unwrap().own.clone()
    }
    fn history(&self, look: &mut dyn FnMut(&Store)) -> bool {
        self.0.lock().unwrap().store.as_ref().map(look).is_some()
    }
    fn now_ms(&self) -> u64 {
        NOW + self.0.lock().unwrap().later_ms
    }
}

pub struct Pretend {
    pub pc: FakeMachine,
    pub hooks: FakeApp,
    pub controller: Arc<Controller<FakeMachine>>,
    pub app: FakeAround,
    /// The controller's clock: it stands still until it is set.
    pub clock: Arc<Mutex<SystemTime>>,
    pub dir: tempfile::TempDir,
}

/// With a phone that is connected.
pub fn pretend(pc: FakeMachine) -> Pretend {
    let dir = tempfile::Builder::new().prefix("tether").tempdir().unwrap();
    let now = Arc::new(Mutex::new(SystemTime::UNIX_EPOCH + Duration::from_millis(NOW)));
    let mut options = common::options(&now);
    options.power_delay = Duration::from_millis(20);
    options.pickup_wait = Duration::from_millis(400);
    let hooks = FakeApp::default();
    let controller = Controller::with_options(pc.clone(), hooks.clone(), dir.path().join("control.json"), options);
    let app = FakeAround::default();
    {
        let mut app = app.0.lock().unwrap();
        app.phone = Some(PhoneNow { name: "Phone".into(), connected: true, battery: Some(80), ..Default::default() });
        app.connected = vec![(PHONE, "Phone".into())];
        app.sync = true;
    }
    Pretend { pc, hooks, controller: Arc::new(controller), app, clock: now, dir }
}

impl Pretend {
    pub fn work(&self) -> Work<FakeMachine, FakeAround> {
        Work::new(self.controller.clone(), self.app.clone())
    }

    /// The folder for the test's files as Windows writes it, without a short name in it.
    pub fn folder(&self) -> PathBuf {
        let real = std::fs::canonicalize(self.dir.path()).unwrap();
        PathBuf::from(real.to_str().unwrap().trim_start_matches(r"\\?\"))
    }

    /// A history of its own with these texts, the last one the newest.
    pub fn copied(&self, texts: &[Content]) {
        let (mut store, _) = Store::open(&self.dir.path().join("clips"), &Plain).unwrap();
        for (i, content) in texts.iter().enumerate() {
            let at = NOW - (texts.len() - i) as u64 * 60_000;
            store.add(Capture { content: content.clone(), private: false }, at).unwrap();
        }
        self.app.0.lock().unwrap().store = Some(store);
    }

    pub fn store(&self) -> Store {
        Store::open(&self.dir.path().join("clips"), &Plain).unwrap().0
    }
}

pub fn text(t: &str) -> Content {
    Content::Text { text: t.into(), html: None, rtf: None }
}

pub fn sound(app: &str) -> SoundSession {
    SoundSession { app: app.into(), name: app.into(), volume: 100, muted: false, playing: true, system: false }
}
