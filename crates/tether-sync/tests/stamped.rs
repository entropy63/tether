//! What the PC says to a partner that knows stamps, and to one that does not.

mod common;

use common::*;
use serde_json::{json, Value};
use tether_clip::content_hash;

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
