//! The phone's clipboard calls against a PC on this machine: the real link and the
//! real sync, both histories in temporary folders, sample text only.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tether_clip::{Arrived, Capture, Content, Device, KeyProtector, Limits, PlaceKind, Store, Tab};
use tether_jni::{api, clip};
use tether_link::server::{FileWork, Handler, Server, ServerOptions};
use tether_link::{Command, CommandError, Fingerprint, Identity, PhoneStore, State, WakeTarget};
use tether_sync::{Hub, Library};

struct PcHistory(Arc<Mutex<Store>>);

impl Library for PcHistory {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        work(&mut self.0.lock().unwrap());
        true
    }
    fn limits(&self) -> Limits {
        Limits { text_days: 30, photo_days: 7, video_days: 7, file_days: 7, max_bytes: 0 }
    }
}

struct Pc(Arc<Hub<PcHistory>>, AtomicBool);

impl Handler for Pc {
    fn state(&self) -> State {
        State { files: self.1.load(Ordering::SeqCst), ..State::default() }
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
    fn sync(&self, phone: Fingerprint, body: Value) -> Option<Value> {
        let now = || std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        Some(self.0.handle(phone, body, now).0)
    }
    fn files(&self, phone: Fingerprint, up: bool) -> Option<FileWork> {
        let hub = self.0.clone();
        Some(Box::new(move |line| hub.lane(phone, up, line, &|_| ())))
    }
}

fn call(request: Value) -> Value {
    serde_json::from_str(&clip::call(&request.to_string())).unwrap()
}

fn good(request: Value) -> Value {
    let answer = call(request.clone());
    assert!(answer.get("ok").is_some(), "{request} -> {answer}");
    answer["ok"].clone()
}

fn list() -> Vec<Value> {
    good(json!({"op":"list","tab":"history","query":"","offset":0,"limit":50}))["items"].as_array().unwrap().clone()
}

#[test]
fn copies_go_both_ways_over_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let phone_dir = dir.path().join("phone");
    let phone_state = dir.path().join("phone-sync.json");

    assert_eq!(call(json!({"op":"clean"}))["error"], "closed");
    let opened = clip::open(phone_dir.to_str().unwrap(), &[7; 32], phone_state.to_str().unwrap());
    assert!(opened.contains("\"ok\""), "{opened}");

    // The PC: a real history and hub behind a real link server.
    let (mut pc_store, _) = Store::open(&dir.path().join("pc"), &KeyProtector::new(&[9; 32])).unwrap();
    pc_store.set_device(Device::Pc);
    let pc_store = Arc::new(Mutex::new(pc_store));
    let hub = Hub::new(PcHistory(pc_store.clone()), dir.path().join("in"));
    let pc = Arc::new(Pc(Arc::new(hub), AtomicBool::new(false)));
    let phones = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, phones, pc.clone()).unwrap();

    let me = api::new_identity();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let paired: Value = serde_json::from_str(&api::pair(&me, &code.to_text(), "Test phone")).unwrap();
    let record = paired["ok"].to_string();
    let open: Value = serde_json::from_str(&api::open(&me, &record)).unwrap();
    let handle = open["ok"]["handle"].as_i64().unwrap();

    // One copy on each side, and a password on the phone.
    good(json!({"op":"add_text","text":"from the phone","private":false}));
    good(json!({"op":"add_text","text":"sample password","private":true}));
    let private = list().into_iter().find(|i| i["private"] == true).unwrap();
    assert_eq!(private["preview"], "", "a password's text is not in the list");
    for query in ["sample", "pass"] {
        let found = good(json!({"op":"list","tab":"history","query":query,"offset":0,"limit":5}));
        assert_eq!(found["total"], 0, "a search must not find a password by what is in it");
    }
    let shown = good(json!({"op":"content","id":private["id"]}));
    assert_eq!(shown["text"], "sample password");
    // Clearly after the phone's two copies.
    std::thread::sleep(std::time::Duration::from_millis(20));
    pc_store
        .lock()
        .unwrap()
        .add(
            Capture { content: Content::Text { text: "from the PC".into(), html: None, rtf: None }, private: false },
            std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64,
        )
        .unwrap();

    let outcome = good(json!({"op":"sync","handle":handle}));
    assert!(outcome["changed"].as_u64().unwrap() >= 1);
    let newest = outcome["newest"].as_str().expect("the PC's copy is the newest");
    assert_eq!(good(json!({"op":"content","id":newest}))["text"], "from the PC");
    assert_eq!(list().len(), 3);
    assert_eq!(pc_store.lock().unwrap().list(Tab::History, "", 0, 9).total, 3);

    // What had been sitting on the phone's clipboard for two days is filed under then:
    // it does not pass the newer copies, here or on the PC.
    let then = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64 - 2 * 86_400_000;
    good(json!({"op":"add_text","text":"copied two days ago","private":false,"at":then}));
    assert_eq!(list()[0]["preview"], "from the PC");
    assert_eq!(list()[3]["preview"], "copied two days ago");
    let old = list()[3]["id"].clone();
    good(json!({"op":"remove","id":old,"tab":"history"}));

    // Deleted here, gone there.
    good(json!({"op":"remove","id":private["id"],"tab":"history"}));
    good(json!({"op":"sync","handle":handle}));
    assert_eq!(pc_store.lock().unwrap().list(Tab::History, "", 0, 9).total, 2);

    // The PC takes its time: the list waits for the round, but there is something to show.
    let meanwhile = |tab: &str| good(json!({"op":"meanwhile","tab":tab}));
    assert!(meanwhile("history").is_null());
    let before = list();
    let busy = pc_store.lock().unwrap();
    let round = std::thread::spawn(move || good(json!({"op":"sync","handle":handle})));
    while meanwhile("history").is_null() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(meanwhile("history"), json!({"total": before.len(), "items": before}));
    assert_eq!(meanwhile("saved"), json!({"total": 0, "items": []}));
    drop(busy);
    round.join().unwrap();
    assert!(meanwhile("history").is_null());

    // Saved texts.
    good(json!({"op":"add_saved","title":"Address","text":"1 Sample Street"}));
    let saved = good(json!({"op":"list","tab":"saved","query":"addr","offset":0,"limit":5}));
    assert_eq!(saved["total"], 1);

    // A big picture stays here until the PC asks for it. The PC asks by the name between
    // devices; the app hears its own id, and what it uploads or stops goes by that.
    let picture = |fill: u8| {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&800u32.to_be_bytes());
        png.extend_from_slice(&600u32.to_be_bytes());
        png.resize(11 * 1024 * 1024, fill);
        png
    };
    let png = picture(7);
    let added: Value = serde_json::from_str(&clip::add_image(png.clone(), Vec::new(), false, 0)).unwrap();
    let id = added["ok"]["id"].clone();
    good(json!({"op":"sync","handle":handle}));
    let there = pc_store.lock().unwrap().list(Tab::History, "", 0, 1).items.remove(0);
    assert!(there.away);
    let asked = [Identity::from_bytes(&me).unwrap().fingerprint()];
    for stop in [true, false] {
        assert!(pc.0.want(&there.id, &asked));
        let wanted = good(json!({"op":"wait","handle":handle,"secs":1}))["wanted"].clone();
        assert_eq!(wanted, json!([id]));
        if stop {
            good(json!({"op":"cancel_upload","handle":handle,"id":id}));
            assert!(pc_store.lock().unwrap().item(&there.id).unwrap().away);
            continue;
        }
        while good(json!({"op":"upload","handle":handle,"id":id}))["state"] != "done" {}
    }
    assert_eq!(
        pc_store.lock().unwrap().content(&there.id).unwrap(),
        Content::Image { png, width: 800, height: 600, thumb: Vec::new() }
    );
    good(json!({"op":"remove","id":id,"tab":"history"}));

    // Copied on a tablet, which the PC heard of: here it has the tablet's name, and is
    // not of this phone. What is of the PC, or of this phone, says so as before.
    let (mut tablet, _) = Store::open(&dir.path().join("tablet"), &KeyProtector::new(&[8; 32])).unwrap();
    tablet.set_device(Device::Phone);
    tablet.set_here("Tab S8", PlaceKind::Tablet);
    let words = Content::Text { text: "from the tablet".into(), html: None, rtf: None };
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
    tablet.add(Capture { content: words.clone(), private: false }, now).unwrap();
    tablet.settle(&|at| at, false).unwrap();
    let (_, told) = tablet.news(&tablet.list(Tab::History, "", 0, 1).items[0].id).unwrap().unwrap();
    pc_store.lock().unwrap().merge(told, Arrived::Full(words), now).unwrap();
    good(json!({"op":"sync","handle":handle}));
    let of = |preview: &str| list().into_iter().find(|i| i["preview"] == preview).unwrap();
    let from = |row: &Value| (row["from"].clone(), row["from_phone"].clone());
    assert_eq!(from(&of("from the tablet")), (json!("Tab S8"), json!(false)));
    assert_eq!(from(&of("from the PC")), (Value::Null, json!(false)));
    assert_eq!(from(&of("from the phone")), (Value::Null, json!(true)));
    good(json!({"op":"remove","id":of("from the tablet")["id"],"tab":"history"}));

    // A file each way, on connections of their own; while one is under way the history answers.
    let sent = dir.path().join("sent.bin");
    std::fs::write(&sent, vec![7; 30_000_000]).unwrap();
    let connect = || {
        let open: Value = serde_json::from_str(&api::open(&me, &record)).unwrap();
        open["ok"]["handle"].as_i64().unwrap()
    };
    let own = |handle: i64, up: bool| good(json!({"op":"files_open","handle":handle,"up":up}))["own"].clone();
    let older = connect();
    assert_eq!(own(older, false), false);
    assert_eq!(call(json!({"op":"sync","handle":older}))["error"], "unreachable", "an older PC: closed again");
    pc.1.store(true, Ordering::SeqCst);

    let paths = vec![sent.to_str().unwrap().to_owned()];
    let copied = Capture { content: Content::Files { paths, bytes: 30_000_000 }, private: false };
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
    let id = pc_store.lock().unwrap().add(copied, now).unwrap().id;
    good(json!({"op":"sync","handle":handle}));
    let (down, folder) = (connect(), dir.path().join("phone-in").join(&id));
    assert_eq!(own(down, false), true);
    let steps = |ask: Value| loop {
        let moved = good(ask.clone());
        for one in moved.as_array().unwrap() {
            assert_eq!(one["id"], id.as_str());
            if one["state"] != "going" {
                return one.clone();
            }
            assert!(one["done"].as_u64().unwrap() <= one["total"].as_u64().unwrap());
        }
        good(json!({"op":"clean"}));
    };
    let done = steps(json!({"op":"files_fetch","handle":down,"items":[{"id":id,"folder":folder}]}));
    assert_eq!(done["state"], "done");
    assert!(done["note"].as_str().unwrap().starts_with("files: 1 from the PC, 30.0 MB in "), "{done}");
    assert_eq!(std::fs::read(folder.join("sent.bin")).unwrap().len(), 30_000_000);
    // Big pictures on such connections, one each way: each side has its own id for them.
    let mine: Value = serde_json::from_str(&clip::add_image(picture(8), Vec::new(), false, 0)).unwrap();
    let mine = mine["ok"]["id"].as_str().unwrap().to_owned();
    let theirs = Content::Image { png: picture(9), width: 800, height: 600, thumb: Vec::new() };
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
    pc_store.lock().unwrap().add(Capture { content: theirs, private: false }, now).unwrap();
    good(json!({"op":"sync","handle":handle}));
    let pictures: Vec<Value> = list().into_iter().filter(|i| i["kind"] == "photo").collect();
    let theirs = pictures.iter().find(|i| i["id"] != mine.as_str()).unwrap()["id"].as_str().unwrap().to_owned();
    let on = |handle: i64, op: &str, ask: Value, id: &str| loop {
        let moved = good(json!({"op":op,"handle":handle,(if op == "files_give" { "ids" } else { "items" }):[ask]}));
        for one in moved.as_array().unwrap() {
            assert_eq!(one["id"], id, "the app hears its own id");
            if one["state"] != "going" {
                return one["state"].clone();
            }
        }
    };
    let folder = dir.path().join("phone-in").join(&theirs);
    assert_eq!(on(down, "files_fetch", json!({"id":theirs,"folder":folder}), &theirs), "done");
    assert!(clip::image(&theirs) == picture(9));
    let there = pc_store.lock().unwrap().list(Tab::History, "", 0, 9).items;
    let there = there.into_iter().find(|i| i.away && i.from_phone).unwrap().id;
    assert!(pc.0.want(&there, &asked));
    let up = connect();
    assert_eq!(own(up, true), true);
    let wanted = good(json!({"op":"wait","handle":handle,"secs":1}))["wanted"].clone();
    assert_eq!(wanted, json!([mine]));
    assert_eq!(on(up, "files_give", json!(mine), &mine), "done");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while pc_store.lock().unwrap().item(&there).unwrap().away {
        assert!(std::time::Instant::now() < end, "it is kept beside the connection");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    api::close(up);
    for id in [&mine, &theirs] {
        good(json!({"op":"remove","id":id,"tab":"history"}));
    }
    // The wrong way round: refused, and closed.
    assert_eq!(call(json!({"op":"files_give","handle":down,"ids":[id]}))["error"], "protocol");
    assert_eq!(call(json!({"op":"files_fetch","handle":down,"items":[]}))["error"], "unreachable");
    // Cut from another thread, as when the network changes.
    let down = connect();
    assert_eq!(own(down, false), true);
    api::cut(down);
    assert_eq!(call(json!({"op":"files_fetch","handle":down,"items":[]}))["error"], "unreachable");
    good(json!({"op":"remove","id":id,"tab":"history"}));
    good(json!({"op":"sync","handle":handle}));
    let text = list().into_iter().find(|i| i["preview"] == "from the PC").unwrap();
    assert_eq!(list()[0]["id"], text["id"]);

    // The switch on the PC: the phone is told, and the connection stays good.
    pc.0.set_on(false);
    assert_eq!(call(json!({"op":"sync","handle":handle}))["error"], "off");
    pc.0.set_on(true);
    good(json!({"op":"sync","handle":handle}));

    // No PC: an error, and nothing is lost.
    drop(server);
    assert_eq!(call(json!({"op":"sync","handle":handle}))["error"], "unreachable");
    good(json!({"op":"add_text","text":"copied while the PC was off","private":false}));
    assert_eq!(list().len(), 3);

    // Errors never carry what was copied.
    assert_eq!(call(json!({"op":"add_text","text":"","private":true}))["error"], "invalid");
    assert_eq!(clip::call("{\"op\":\"nonsense\",\"text\":\"secret\"}"), "{\"error\":\"invalid\"}");
}
