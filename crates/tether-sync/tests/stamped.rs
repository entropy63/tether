//! What the PC says to a partner that knows stamps, and to one that does not.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use common::*;
use serde_json::{json, Value};
use tether_clip::{content_hash, Capture, Device, Limits, Store, Tab};
use tether_link::LinkError;
use tether_sync::{Channel, Hub, Library};

fn ask(rig: &Rig, mut body: Value, rules: Option<u32>) -> Value {
    body["v"] = json!(1);
    body["now"] = json!(rig.time.now());
    if let Some(rules) = rules {
        body["rules"] = json!(rules);
    }
    let time = rig.time.clone();
    rig.pc.hub.handle(key(2), body, move || time.now()).0
}

fn change(words: &str, count: u64, on: bool) -> Value {
    let hash = content_hash(&text(words).content);
    json!({"id": hash, "kind": "text", "private": false, "created": START,
        "history": {"on": on, "at": START, "stamp": {"c": count, "d": 7}}, "saved": null, "title": null,
        "from_phone": true, "from": {"id": 7, "name": "", "kind": "tablet"},
        "body": {"type": "text", "hash": hash, "len": words.len(), "text": words}})
}

#[test]
fn an_older_partner_gets_the_same_answers_as_before() {
    let mut rig = rig();
    let id = rig.copy_pc(text("a"));
    let epoch = rig.pc().epoch().to_owned();
    let hello = ask(&rig, json!({"op": "hello"}), None);
    assert_eq!(hello, json!({"now": rig.time.now(), "re": "hello", "epoch": epoch}));
    let page = ask(&rig, json!({"op": "pull", "epoch": epoch, "cursor": 0}), None);
    let item = &page["changes"][0];
    assert_eq!(item["id"], id.as_str());
    assert!(item["history"].get("stamp").is_none() && item.get("from").is_none() && item.get("home").is_none());
}

#[test]
fn both_say_which_rules_they_know() {
    let mut rig = rig();
    rig.copy_pc(text("a"));
    let hello = ask(&rig, json!({"op": "hello"}), Some(2));
    assert_eq!(hello["rules"], 2);
    assert_eq!(hello["epoch"], format!("2-{}", rig.pc().epoch()));
    // One from the future gets what this PC knows.
    assert_eq!(ask(&rig, json!({"op": "hello"}), Some(9))["rules"], 2);
    // An epoch from before the update is another one: everything is compared.
    let plain = rig.pc().epoch().to_owned();
    let page = ask(&rig, json!({"op": "pull", "epoch": plain, "cursor": u64::MAX / 2}), Some(2));
    assert_eq!(page["changes"][0]["id"], content_hash(&text("a").content));
}

#[test]
fn what_is_known_is_not_told_again() {
    let rig = rig();
    let first = ask(&rig, json!({"op": "push", "changes": [change("a", START, true)]}), Some(2));
    assert_eq!(first["done"].as_array().unwrap().len(), 1);
    let state = || {
        let pc = rig.pc();
        (pc.sync_rev(), pc.len())
    };
    let before = state();
    assert_eq!(before.1, 1);
    for _ in 0..3 {
        ask(&rig, json!({"op": "push", "changes": [change("a", START, true)]}), Some(2));
        ask(&rig, json!({"op": "push", "changes": [change("a", START - 5, false)]}), Some(2));
    }
    assert_eq!(state(), before, "the same act, and an older one");
    ask(&rig, json!({"op": "push", "changes": [change("a", START + 1, false)]}), Some(2));
    assert_eq!(rig.pc().len(), 0);
}

#[test]
fn a_change_that_breaks_the_rules_is_dropped() {
    let rig = rig();
    let mut no_stamp = change("a", START, true);
    no_stamp["history"].as_object_mut().unwrap().remove("stamp");
    let mut other_name = change("a", START, true);
    other_name["id"] = json!("0".repeat(64));
    let too_high = change("a", (1 << 53) + 1, true);
    for bad in [no_stamp, other_name, too_high] {
        let reply = ask(&rig, json!({"op": "push", "changes": [bad]}), Some(2));
        assert_eq!(reply["re"], "pushed");
        assert_eq!(rig.pc().len(), 0);
    }
}

#[test]
fn the_pc_names_a_device_that_does_not_know_its_name() {
    let rig = rig();
    ask(&rig, json!({"op": "push", "changes": [change("a", START, true)]}), Some(2));
    let from = rig.pc().list(tether_clip::Tab::History, "", 0, 1).items[0].from.clone().unwrap();
    assert_eq!((from.name.as_str(), from.kind), ("Device 2", tether_clip::PlaceKind::Tablet));
}

fn delete_pc(rig: &mut Rig, id: &str) {
    rig.time.pass(1000);
    let now = rig.time.now();
    rig.pc().remove(id, Tab::History, now).unwrap();
}

/// What is in History on the PC and on the phone.
fn both(rig: &Rig) -> [Vec<String>; 2] {
    [previews(&rig.pc(), Tab::History), previews(&rig.phone.store, Tab::History)]
}

fn all(words: &[&str]) -> [Vec<String>; 2] {
    let words: Vec<String> = words.iter().map(|w| (*w).into()).collect();
    [words.clone(), words]
}

/// Files go by their id: the new copy says nothing about the old one.
#[test]
fn a_file_deleted_and_copied_again_is_there_once() {
    let mut rig = rig();
    let file = write(rig.dir.path(), "a.pdf", b"abc");
    let id = rig.copy_pc(files(std::slice::from_ref(&file)));
    rig.sync();
    delete_pc(&mut rig, &id);
    rig.copy_pc(files(&[file]));
    rig.sync();
    assert_eq!(both(&rig), all(&["a.pdf"]));
}

/// The new copy stays on the PC for good, so it does not stand for the deletion.
#[test]
fn a_deletion_is_told_though_the_same_was_copied_while_sync_was_off() {
    let mut rig = rig();
    let id = rig.copy_pc(text("a made-up secret"));
    rig.sync();
    delete_pc(&mut rig, &id);
    rig.pc().set_sharing(false);
    rig.copy_pc(text("a made-up secret"));
    rig.pc().set_sharing(true);
    rig.copy_pc(text("other"));
    rig.sync();
    assert_eq!(both(&rig), [vec!["other".to_owned(), "a made-up secret".into()], vec!["other".into()]]);
}

#[test]
fn a_file_can_be_deleted_twice() {
    let mut rig = rig();
    let file = write(rig.dir.path(), "a.pdf", b"abc");
    let id = rig.copy_pc(files(std::slice::from_ref(&file)));
    delete_pc(&mut rig, &id);
    rig.sync();
    let id = rig.copy_pc(files(&[file]));
    rig.sync();
    assert_eq!(both(&rig), all(&["a.pdf"]));
    delete_pc(&mut rig, &id);
    rig.sync();
    assert_eq!(both(&rig), all(&[]));
}

#[test]
fn a_file_can_be_deleted_twice_on_the_phone() {
    let mut rig = rig();
    let file = write(rig.dir.path(), "a.pdf", b"abc");
    // The first time before the PC has heard of it.
    for told in [false, true] {
        let id = rig.copy_phone(files(std::slice::from_ref(&file)));
        if told {
            rig.sync();
            assert_eq!(both(&rig), all(&["a.pdf"]));
        }
        rig.time.pass(1000);
        let now = rig.phone_now();
        rig.phone.store.remove(&id, Tab::History, now).unwrap();
        rig.sync();
        assert_eq!(both(&rig), all(&[]));
    }
}

/// Sync is switched off and on again after the content was sent, before it is stored.
struct Forgets {
    link: Direct,
    pushes: usize,
}

impl Channel for Forgets {
    fn call(&mut self, body: Value, wait: Duration) -> Result<Value, LinkError> {
        if body["op"] == "push" {
            self.pushes += 1;
            if self.pushes == 2 {
                self.link.hub.set_on(false);
                self.link.hub.set_on(true);
            }
        }
        self.link.call(body, wait)
    }
}

#[test]
fn a_picture_that_got_lost_on_the_way_is_sent_again() {
    let mut rig = rig();
    rig.copy_phone(image(50_000, 3));
    let mut link = Forgets { link: rig.channel(), pushes: 0 };
    rig.sync_over(&mut link).unwrap();
    assert_eq!(rig.pc().len(), 0, "the PC asked for it a second time");
    rig.sync();
    assert_eq!(rig.pc().len(), 1);
    rig.assert_same();
    let mut link = rig.channel();
    rig.sync_over(&mut link).unwrap();
    assert_eq!(link.calls, 2, "then it is quiet");
}

/// The PC's history. The tablet's message gets as far as asking for it, and waits there: at
/// the second time, as the first is for the rules.
struct Waits {
    store: Arc<Mutex<Store>>,
    asked: AtomicUsize,
    there: SyncSender<()>,
    go: Mutex<Receiver<()>>,
}

impl Library for Waits {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        if thread::current().name() == Some("tablet") && self.asked.fetch_add(1, SeqCst) == 1 {
            self.there.send(()).unwrap();
            self.go.lock().unwrap().recv().unwrap();
        }
        work(&mut self.store.lock().unwrap());
        true
    }
    fn limits(&self) -> Limits {
        LIMITS
    }
}

/// The phone's line. While its content is on the PC, the tablet tells something too.
struct Meanwhile {
    hub: Arc<Hub<Waits>>,
    there: Receiver<()>,
    go: SyncSender<()>,
    pushes: usize,
}

impl Channel for Meanwhile {
    fn call(&mut self, body: Value, _: Duration) -> Result<Value, LinkError> {
        self.pushes += usize::from(body["op"] == "push");
        if body["op"] != "push" || self.pushes != 2 {
            return Ok(self.hub.handle(PHONE, body, || START).0);
        }
        let hub = self.hub.clone();
        let words = json!({"v": 1, "rules": 2, "now": START, "op": "push", "changes": [change("a", START, true)]});
        let tablet = move || drop(hub.handle(TABLET, words, || START));
        let tablet = thread::Builder::new().name("tablet".into()).spawn(tablet).unwrap();
        self.there.recv().unwrap();
        let reply = self.hub.handle(PHONE, body, || START).0;
        self.go.send(()).unwrap();
        tablet.join().unwrap();
        Ok(reply)
    }
}

#[test]
fn what_one_device_tells_does_not_take_the_picture_of_another() {
    let mut rig = rig();
    rig.copy_phone(image(50_000, 3));
    let (there, is_there) = sync_channel(1);
    let (go, goes) = sync_channel(1);
    let library = Waits { store: rig.pc.store.clone(), asked: AtomicUsize::new(0), there, go: Mutex::new(goes) };
    let hub = Arc::new(Hub::new(library, rig.dir.path().join("arriving")));
    let mut link = Meanwhile { hub, there: is_there, go, pushes: 0 };
    rig.sync_over(&mut link).unwrap();
    assert_eq!(link.pushes, 2);
    assert_eq!(rig.pc().len(), 2, "the tablet's words and the picture, in the first round");
}

/// The other device comes to have the same text in Saved: that it was copied here stays here.
#[test]
fn a_copy_with_sync_off_is_not_told_when_the_same_is_saved_elsewhere() {
    for (old, on_the_pc) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut rig = rig();
        let now = rig.time.now();
        let words = "a made-up secret";
        if on_the_pc {
            rig.pc().set_sharing(false);
            rig.copy_pc(text(words));
            rig.pc().set_sharing(true);
            rig.phone.store.add_saved("", words, now).unwrap();
        } else {
            rig.phone.store.set_sharing(false);
            rig.copy_phone(text(words));
            rig.phone.store.set_sharing(true);
            rig.pc().add_saved("", words, now).unwrap();
        }
        for _ in 0..2 {
            let mut link = Direct { old, ..rig.channel() };
            rig.sync_over(&mut link).unwrap();
        }
        let mut in_history = both(&rig);
        if !on_the_pc {
            in_history.reverse();
        }
        assert_eq!(in_history, [vec![words.to_owned()], vec![]], "old rules {old}, copied on the PC {on_the_pc}");
        assert_eq!(previews(&rig.pc(), Tab::Saved), [words]);
        assert_eq!(previews(&rig.phone.store, Tab::Saved), [words]);
    }
}

fn hidden(rig: &Rig) -> [Vec<bool>; 2] {
    [&rig.pc(), &rig.phone.store].map(|s| s.list(Tab::History, "", 0, 9).items.iter().map(|i| i.private).collect())
}

/// Private on one device is private on all, whoever copies it again in the clear. One round
/// is enough.
#[test]
fn what_is_private_on_one_device_hides_what_comes_in_the_clear() {
    for on_the_pc in [true, false] {
        let mut rig = rig();
        let secret = || Capture { private: true, ..text("made-up secret") };
        let id = rig.copy_pc(secret());
        rig.sync();
        rig.sync();
        // Forgotten on one device with the item, and copied again.
        if on_the_pc {
            delete_pc(&mut rig, &id);
            rig.copy_pc(text("made-up secret"));
        } else {
            let id = rig.on_phone(&id);
            rig.time.pass(1000);
            let now = rig.phone_now();
            rig.phone.store.remove(&id, Tab::History, now).unwrap();
            rig.copy_phone(text("made-up secret"));
        }
        rig.sync();
        assert_eq!(hidden(&rig), [[true], [true]], "copied on the PC: {on_the_pc}");
        let mut link = rig.channel();
        rig.sync_over(&mut link).unwrap();
        assert_eq!(link.calls, 2, "then it is quiet");
    }
}

/// What came stays when the connection breaks before the PC heard that it is private. The next
/// round tells it.
#[test]
fn that_something_is_private_is_told_later_if_it_must() {
    let mut rig = rig();
    let id = rig.copy_pc(Capture { private: true, ..text("made-up secret") });
    rig.sync();
    delete_pc(&mut rig, &id);
    rig.copy_pc(text("made-up secret"));
    let mut link = rig.channel();
    link.left = Some(2);
    assert_eq!(rig.sync_over(&mut link).unwrap().changed, 1);
    assert_eq!(hidden(&rig), [[false], [true]]);
    rig.sync();
    assert_eq!(hidden(&rig), [[true], [true]]);
}

/// What a copy made with sync off says about a thing the others have, is only that it is
/// private.
#[test]
fn private_is_told_though_it_was_copied_with_sync_off() {
    for on_the_pc in [true, false] {
        let mut rig = rig();
        rig.copy_pc(text("made-up secret"));
        rig.sync();
        let secret = Capture { private: true, ..text("made-up secret") };
        if on_the_pc {
            rig.pc().set_sharing(false);
            rig.copy_pc(secret);
            rig.pc().set_sharing(true);
        } else {
            rig.phone.store.set_sharing(false);
            rig.copy_phone(secret);
            rig.phone.store.set_sharing(true);
        }
        rig.sync();
        assert_eq!(hidden(&rig), [[true], [true]], "copied on the PC: {on_the_pc}");
    }
}

/// Saved with sync off, its title is nobody's business either.
#[test]
fn the_title_of_what_is_saved_only_here_is_not_told() {
    let mut rig = rig();
    rig.pc().set_sharing(false);
    let now = rig.time.now();
    rig.pc().add_saved("my bank", "x", now).unwrap();
    rig.pc().set_sharing(true);
    rig.copy_phone(text("x"));
    rig.sync();
    rig.sync();
    let pc = rig.pc();
    let told: Vec<_> = pc.news_after(0).iter().map(|(_, id)| pc.news(id).unwrap().unwrap().1).collect();
    assert_eq!(told.iter().map(|c| (c.saved.is_some(), c.title.clone())).collect::<Vec<_>>(), [(false, None)]);
    let old: Vec<_> = pc.changes_after(0).iter().map(|(_, id)| pc.change(id).unwrap().unwrap().1).collect();
    assert_eq!(old.iter().map(|c| (c.saved.is_some(), c.title.clone())).collect::<Vec<_>>(), [(false, None)]);
    assert_eq!(previews(&pc, Tab::Saved), ["x"]);
}

/// Wherever the connection breaks, no file of the history stays open, and the next rounds
/// bring both in step.
#[test]
fn a_broken_round_holds_no_file() {
    for left in 0..8 {
        let mut rig = rig();
        for i in 0..5 {
            rig.copy_pc(image(50_000, i));
            rig.copy_phone(text(&format!("t{i}")));
        }
        let mut link = rig.channel();
        link.left = Some(left);
        let _ = rig.sync_over(&mut link);
        // Windows lets no folder go in which a file is open.
        for name in ["phone", "pc"] {
            let dir = rig.dir.path().join(name);
            std::fs::rename(&dir, dir.with_extension("moved")).unwrap();
            std::fs::rename(dir.with_extension("moved"), &dir).unwrap();
        }
        rig.phone.store = open(rig.dir.path().join("elsewhere"), Device::Phone);
        rig.phone.store = open(rig.dir.path().join("phone"), Device::Phone);
        rig.sync();
        rig.sync();
        rig.assert_same();
    }
}
