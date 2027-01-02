//! Writes `tests/history-0.21`: a made-up history of a PC as Tether 0.21.0 left it on disk,
//! for the tests of the update. Run once, on the code of 0.21.0.

use serde_json::{json, Value};
use std::path::Path;
use tether_clip::{Arrived, Capture, Content, Device, KeyProtector, Policy, Store, Tab};

const AT: u64 = 1_790_000_000_000;

fn words(text: &str) -> Content {
    Content::Text { text: text.into(), html: None, rtf: None }
}

fn picture(fill: u8) -> Content {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&800u32.to_be_bytes());
    png.extend_from_slice(&600u32.to_be_bytes());
    png.resize(5000, fill);
    let thumb = png[..300].to_vec();
    Content::Image { png, width: 800, height: 600, thumb }
}

/// What the phone said, as it came over the link.
fn from_phone(id: char, at: u64, body: Value) -> Value {
    json!({ "id": id.to_string().repeat(32), "kind": "text", "private": false, "created": at,
        "history": { "on": true, "at": at }, "saved": { "on": false, "at": 0 }, "title": null,
        "from_phone": true, "body": body })
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/history-0.21");
    let (mut s, _) = Store::open(&dir, &KeyProtector::new(&[7; 32])).unwrap();
    s.set_device(Device::Pc);
    let open = |text| Capture { content: words(text), private: false };

    // From the phone: a text, and a file that is still there.
    let content = words("from the phone");
    let hash = tether_clip::content_hash(&content);
    let change = from_phone('a', AT, json!({ "type": "text", "hash": hash, "len": 14, "text": "from the phone" }));
    s.apply(serde_json::from_value(change).unwrap(), Arrived::Full(content), Policy::Newer, AT).unwrap();
    let files = json!({ "type": "files", "files": [{ "name": "holiday.pdf", "size": 2_000_000 }] });
    let mut change = from_phone('b', AT + 1000, files);
    change["kind"] = json!("file");
    let away = Arrived::Away { thumb: Vec::new(), home: Some("01".repeat(32)) };
    s.apply(serde_json::from_value(change).unwrap(), away, Policy::Newer, AT + 1000).unwrap();

    // Of the PC itself.
    s.add_saved("Greeting", "kept with a title", AT + 2000).unwrap();
    s.add(Capture { content: words("a made-up secret"), private: true }, AT + 3000).unwrap();
    let photo = s.add(Capture { content: picture(9), private: false }, AT + 4000).unwrap().id;
    s.set_seen(&photo, "words in the picture", AT + 4500).unwrap();
    let deleted = s.add(open("deleted"), AT + 5000).unwrap().id;
    s.remove(&deleted, Tab::History, AT + 6000).unwrap();
    // Deleted, and copied again under another id.
    let again = s.add(open("copied again"), AT + 7000).unwrap().id;
    s.remove(&again, Tab::History, AT + 8000).unwrap();
    s.add(open("copied again"), AT + 9000).unwrap();
    // Copied with sync off: it never leaves this PC.
    s.set_sharing(false);
    s.add(open("only here"), AT + 10_000).unwrap();
}
