//! Writes `tests/history-0.14`: a made-up history as Tether 0.14 left it on disk, for the
//! tests of the update. Run once, on the code of 0.14.

use std::path::Path;
use tether_clip::{Capture, Content, Device, KeyProtector, Store, Tab};

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/history-0.14");
    let (mut s, _) = Store::open(&dir, &KeyProtector::new(&[7; 32])).unwrap();
    s.set_device(Device::Phone);
    let words = |t: &str| Capture { content: Content::Text { text: t.into(), html: None, rtf: None }, private: false };
    let at = 1_790_000_000_000;
    let sent = s.add(words("copied and sent"), at).unwrap().id;
    let pinned = s.add(words("copied and saved"), at + 1000).unwrap().id;
    s.pin(&pinned, at + 2000).unwrap();
    let deleted = s.add(words("deleted, and sent"), at + 3000).unwrap().id;
    s.remove(&deleted, Tab::History, at + 4000).unwrap();
    s.add(words(&"long ".repeat(3000)), at + 5000).unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&800u32.to_be_bytes());
    png.extend_from_slice(&600u32.to_be_bytes());
    png.resize(5000, 9);
    let thumb = png[..300].to_vec();
    s.add(Capture { content: Content::Image { png, width: 800, height: 600, thumb }, private: false }, at + 6000)
        .unwrap();
    // Everything so far has reached the PC.
    let all: Vec<_> = s.unsent().into_iter().map(|(rev, id)| (id, rev)).collect();
    s.sent(&all).unwrap();
    s.add(words("copied, not sent"), at + 7000).unwrap();
    s.remove(&sent, Tab::History, at + 8000).unwrap();
}
