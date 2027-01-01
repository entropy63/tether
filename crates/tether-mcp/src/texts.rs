//! What of the clipboard history Claude may read: words only, never a picture or a file,
//! and never what a password manager marked as private. Nothing here changes the history.

use serde_json::{json, Value as Json};
use tether_clip::{Content, Item, Kind, Store, Tab};

/// Longest text that is handed on, in characters.
pub const MAX_TEXT: usize = 20_000;
/// How many entries are looked through at a time.
const STEP: usize = 100;

fn may_read(item: &Item) -> bool {
    item.kind == Kind::Text && !item.private
}

/// The newest texts with `text` in them, then the saved ones that are in no history any more.
pub fn search(store: &Store, text: &str, most: usize, now_ms: u64) -> Vec<Json> {
    let mut found: Vec<Item> = Vec::new();
    for tab in [Tab::History, Tab::Saved] {
        let mut offset = 0;
        while found.len() < most {
            let page = store.list(tab, text, offset, STEP);
            for item in page.items.into_iter().filter(may_read) {
                if found.len() < most && found.iter().all(|f| f.id != item.id) {
                    found.push(item);
                }
            }
            offset += STEP;
            if offset >= page.total {
                break;
            }
        }
    }
    found.into_iter().map(|item| entry(item, now_ms)).collect()
}

fn entry(item: Item, now_ms: u64) -> Json {
    let mut entry = json!({
        "id": item.id,
        // At most 300 characters, on one line.
        "beginning": item.preview,
        "copied_minutes_ago": now_ms.saturating_sub(item.copied_ms) / 60_000,
        "copied_on": if item.from_phone { "phone" } else { "pc" },
    });
    if let Some(title) = item.title {
        entry["title"] = title.into();
    }
    entry
}

/// One text in full, as far as it is not longer than [`MAX_TEXT`].
pub fn read(store: &Store, id: &str) -> Result<Json, &'static str> {
    const GONE: &str = "There is no such text in the clipboard history. search_clipboard lists the texts.";
    let item = store.item(id).filter(may_read).ok_or(GONE)?;
    if item.away {
        return Err("This text is still on the phone.");
    }
    let Ok(Content::Text { text, .. }) = store.content(id) else { return Err("This text could not be read.") };
    let short: String = text.chars().take(MAX_TEXT).collect();
    let whole = short.len() == text.len();
    Ok(json!({ "text": short, "whole": whole }))
}
