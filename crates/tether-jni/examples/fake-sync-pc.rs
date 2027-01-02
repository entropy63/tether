//! A pretend PC with a clipboard history, for testing the phone app's sync: a real
//! history and hub behind a real link server on this machine only.
//!
//!     cargo run -p tether-jni --example fake-sync-pc -- <folder> [addresses in the code]
//!
//! The address is 127.0.0.1 unless given, commas between several (10.0.2.2 is this
//! machine as an emulator sees it).
//! `<folder>/requests.txt` counts the sync requests that have come in.
//! It writes the pairing code to `<folder>/qr.txt` and its history to
//! `<folder>/history.json`, and acts on files put into the folder:
//! `copy.txt` (a text copied on the PC), `copy-file.txt` (the path of a file copied
//! on the PC), `want.txt` (Transfer pressed for this item id), `off` (the "Sync
//! with phone" switch is off while it exists) and `ring` (a number: "Find my phone"
//! was pressed, once for each new number).
//! Mouse and keyboard from the phone are written to `<folder>/input.log`, one JSON
//! line for each event and `ended` when its connection closes. Test data only.

use std::io::Write;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde_json::{json, Value};
use tether_clip::{Capture, Content, Device, KeyProtector, Limits, Store, Tab};
use tether_link::server::{FileWork, Handler, Server, ServerOptions};
use tether_link::types::{Blocked, InputEvent, Stats, Usage};
use tether_link::{Command, CommandError, Fingerprint, Identity, PhoneStore, State, WakeTarget};
use tether_sync::{Hub, Library};

struct History(Arc<Mutex<Store>>);

impl Library for History {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        work(&mut self.0.lock().unwrap());
        true
    }
    fn limits(&self) -> Limits {
        Limits { text_days: 30, photo_days: 7, video_days: 7, file_days: 7, max_bytes: 0 }
    }
}

struct Pc {
    hub: Arc<Hub<History>>,
    folder: PathBuf,
    requests: AtomicU64,
}

fn now() -> u64 {
    UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64)
}

impl Handler for Pc {
    fn state(&self) -> State {
        State {
            input: true,
            stats: true,
            modifiers: true,
            smooth: true,
            middle: true,
            p1440: true,
            files: !self.folder.join("old").exists(),
            ..State::default()
        }
    }
    fn input(
        &self,
        _phone: Fingerprint,
        _connection: u64,
        events: &[InputEvent],
    ) -> Result<Option<Blocked>, CommandError> {
        for event in events {
            self.note(&serde_json::to_string(event).map_err(|_| CommandError::Failed)?);
        }
        Ok(self.folder.join("locked").exists().then_some(Blocked::LockScreen))
    }
    fn input_ended(&self, _phone: Fingerprint, _connection: u64) {
        self.note("ended");
    }
    fn stats(&self) -> Option<Stats> {
        const GB: u64 = 1024 * 1024 * 1024;
        Some(Stats {
            cpu_percent: Some(12),
            cpu_mhz: Some(3_800),
            cpu_celsius: None,
            memory: Some(Usage { used: 114 * GB / 10, total: 32 * GB }),
            gpu_name: Some("RTX".into()),
            gpu_percent: Some(41),
            gpu_celsius: Some(58),
            disk: Some(Usage { used: 305 * GB, total: 500 * GB }),
            disk_name: Some("C:".into()),
            net_down: Some(2_200_000),
            net_up: Some(300_000),
            uptime_secs: Some(5 * 3600 + 12 * 60),
            ..Stats::default()
        })
    }
    fn ringing(&self, _phone: Fingerprint) -> Option<u64> {
        std::fs::read_to_string(self.folder.join("ring")).ok()?.trim().parse().ok()
    }
    fn wait_ring(&self, phone: Fingerprint, seen: u64, timeout: Duration) -> Option<Option<u64>> {
        let until = Instant::now() + timeout;
        loop {
            let ring = self.ringing(phone).filter(|id| *id != seen);
            if ring.is_some() || Instant::now() >= until {
                return Some(ring);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn run(&self, _command: &Command) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn files(&self, phone: Fingerprint, up: bool) -> Option<FileWork> {
        self.note(if up { "files up" } else { "files down" });
        let hub = self.hub.clone();
        Some(Box::new(move |line| hub.lane(phone, up, line, &|_| ())))
    }
    fn sync(&self, phone: Fingerprint, body: Value) -> Option<Value> {
        let asked = self.requests.fetch_add(1, Ordering::Relaxed) + 1;
        put(&self.folder, "requests.txt", &asked.to_string());
        Some(self.hub.handle(phone, body, now).0)
    }
}

impl Pc {
    fn note(&self, line: &str) {
        let file = std::fs::OpenOptions::new().create(true).append(true).open(self.folder.join("input.log"));
        if let Ok(mut file) = file {
            let _ = writeln!(file, "{line}");
        }
    }
}

/// Read and remove a command file, once it has something in it.
fn take(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok().filter(|t| !t.is_empty())?;
    std::fs::remove_file(path).ok()?;
    Some(text)
}

fn put(folder: &Path, name: &str, text: &str) {
    let part = folder.join(format!("{name}.{:?}.tmp", std::thread::current().id()));
    std::fs::write(&part, text).expect("write");
    std::fs::rename(&part, folder.join(name)).expect("rename");
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("folder"));
    let addresses: Vec<Ipv4Addr> = std::env::args()
        .nth(2)
        .map_or(vec![Ipv4Addr::LOCALHOST], |list| list.split(',').map(|a| a.parse().expect("address")).collect());
    std::fs::create_dir_all(&folder).expect("folder");
    let (mut store, _) = Store::open(&folder.join("history"), &KeyProtector::new(&[9; 32])).expect("history");
    store.set_device(Device::Pc);
    let store = Arc::new(Mutex::new(store));
    let hub = Arc::new(Hub::new(History(store.clone()), folder.join("in")));
    let phones = Arc::new(Mutex::new(PhoneStore::load(folder.join("phones.json"))));
    let identity = Identity::generate().expect("identity");
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(
        options,
        &identity,
        phones.clone(),
        Arc::new(Pc { hub: hub.clone(), folder: folder.clone(), requests: AtomicU64::new(0) }),
    )
    .expect("server");
    let code = server.open_pairing(addresses).expect("code");
    put(&folder, "qr.txt", &code.to_text());

    let mut on = true;
    loop {
        let add = |content: Content| {
            store.lock().unwrap().add(Capture { content, private: false }, now()).expect("add");
            hub.changed();
        };
        if let Some(text) = take(&folder.join("copy.txt")) {
            add(Content::Text { text, html: None, rtf: None });
        }
        if let Some(path) = take(&folder.join("copy-file.txt")) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            add(Content::Files { paths: vec![path], bytes });
        }
        if let Some(id) = take(&folder.join("want.txt")) {
            let paired: Vec<_> = phones.lock().unwrap().phones().iter().map(|p| p.fingerprint).collect();
            hub.want(&id, &paired);
        }
        if on == folder.join("off").exists() {
            on = !on;
            hub.set_on(on);
        }
        let rows: Vec<Value> = store
            .lock()
            .unwrap()
            .list(Tab::History, "", 0, 50)
            .items
            .iter()
            .map(|i| {
                json!({ "id": i.id, "kind": i.kind, "preview": i.preview, "from_phone": i.from_phone, "away": i.away })
            })
            .collect();
        put(&folder, "history.json", &Value::from(rows).to_string());
        std::thread::sleep(Duration::from_millis(100));
    }
}
