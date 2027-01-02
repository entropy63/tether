//! The history from before the update, put back from the phone's settings. In a file of its
//! own, as the bridge has one open history for the whole process. Sample text only.

use std::path::Path;

use serde_json::{json, Value};
use tether_jni::clip;

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for file in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(file.file_name());
        if file.path().is_dir() {
            copy_folder(&file.path(), &target);
        } else {
            std::fs::copy(file.path(), target).unwrap();
        }
    }
}

fn good(request: Value) -> Value {
    let answer: Value = serde_json::from_str(&clip::call(&request.to_string())).unwrap();
    assert!(answer.get("ok").is_some(), "{request} -> {answer}");
    answer["ok"].clone()
}

/// Only Saved: what is old in History is cleaned when it is opened.
fn saved() -> Vec<Value> {
    good(json!({"op":"list","tab":"saved","query":"","offset":0,"limit":50}))["items"].as_array().unwrap().clone()
}

#[test]
fn the_history_from_before_the_update_can_be_put_back() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("history");
    copy_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../tether-clip/tests/history-0.14"), &dir);
    let state = tmp.path().join("sync.json");
    let open = || clip::open(dir.to_str().unwrap(), &[7; 32], state.to_str().unwrap());

    assert_eq!(clip::call(r#"{"op":"go_back"}"#), r#"{"error":"closed"}"#);
    assert_eq!(open(), r#"{"ok":{"damaged":0}}"#);
    let kept = || {
        let kept = good(json!({"op":"copied"}));
        (kept["before"].is_u64(), kept["after"].is_u64())
    };
    assert_eq!(kept(), (true, false));
    let names = || saved().iter().map(|i| i["preview"].clone()).collect::<Vec<Value>>();
    assert_eq!(names(), ["copied and saved"]);
    good(json!({"op":"remove","id":saved()[0]["id"],"tab":"saved"}));
    good(json!({"op":"add_saved","title":"","text":"saved since"}));
    assert_eq!(names(), ["saved since"]);

    good(json!({"op":"go_back"}));
    assert_eq!(clip::call(r#"{"op":"copied"}"#), r#"{"error":"closed"}"#);
    assert_eq!(open(), r#"{"ok":{"damaged":0}}"#);
    assert_eq!(names(), ["copied and saved"]);

    // What was put back was copied as well. Deleted, there is no way back any more.
    // What was there until then is kept as long, or until it is deleted too.
    assert_eq!(kept(), (true, true));
    good(json!({"op":"delete_copy"}));
    assert_eq!(kept(), (false, true));
    assert_eq!(clip::call(r#"{"op":"go_back"}"#), r#"{"error":"gone"}"#);
    good(json!({"op":"delete_copy","after":true}));
    assert_eq!(kept(), (false, false));
    assert_eq!(names(), ["copied and saved"]);
}

#[test]
fn a_new_history_has_nothing_to_put_back() {
    // Without the bridge's one history: only what it stands on.
    let tmp = tempfile::tempdir().unwrap();
    assert!(tether_clip::Store::go_back(&tmp.path().join("history")).is_err());
}
