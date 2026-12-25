//! A pretend PC with a clipboard history, for testing the phone app's sync: a real
//! history and hub behind a real link server on this machine only.
//!
//!     cargo run -p tether-jni --example fake-sync-pc -- <folder>
//!
//! It writes the pairing code to `<folder>/qr.txt` and its history to
//! `<folder>/history.json`, and acts on files put into the folder:
//! `copy.txt` (a text copied on the PC), `copy-file.txt` (the path of a file copied
//! on the PC), `want.txt` (Transfer pressed for this item id) and `off` (the "Sync
//! with phone" switch is off while it exists).

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value};
use tether_clip::{Capture, Content, Device, KeyProtector, Limits, Store, Tab};
use tether_link::server::{Handler, Server, ServerOptions};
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

struct Pc(Arc<Hub<History>>);

fn now() -> u64 {
    UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64)
}

impl Handler for Pc {
    fn state(&self) -> State {
        State::default()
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
    fn sync(&self, _phone: Fingerprint, body: Value) -> Option<Value> {
        Some(self.0.handle(body, now).0)
    }
}

/// Read and remove a command file, once it has something in it.
fn take(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok().filter(|t| !t.is_empty())?;
    std::fs::remove_file(path).ok()?;
    Some(text)
}

fn put(folder: &Path, name: &str, text: &str) {
    let part = folder.join(format!("{name}.tmp"));
    std::fs::write(&part, text).expect("write");
    std::fs::rename(&part, folder.join(name)).expect("rename");
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("folder"));
    std::fs::create_dir_all(&folder).expect("folder");
    let (mut store, _) = Store::open(&folder.join("history"), &KeyProtector::new(&[9; 32])).expect("history");
    store.set_device(Device::Pc);
    let store = Arc::new(Mutex::new(store));
    let hub = Arc::new(Hub::new(History(store.clone()), folder.join("in")));
    let phones = Arc::new(Mutex::new(PhoneStore::load(folder.join("phones.json"))));
    let identity = Identity::generate().expect("identity");
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, phones, Arc::new(Pc(hub.clone()))).expect("server");
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).expect("code");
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
            hub.want(&id);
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
