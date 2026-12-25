//! The clipboard history and its sync, as the phone app calls it. One history per
//! app. The rules all live in `tether-clip` and `tether-sync`; this only carries
//! them over the Android boundary.
//!
//! Every answer is `{"ok": …}` or `{"error": "<code>"}`, as in [`crate::api`].
//! Nothing that was copied is ever put into an error.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{json, Value};
use tether_clip::{Capture, Content, Device, Item, KeyProtector, Limits, OpenError, Store, Tab};
use tether_sync::{wire, Progress, Replica, SyncError};

use crate::api;

struct Clip {
    store: Store,
    replica: Replica,
}

static CLIP: Mutex<Option<Clip>> = Mutex::new(None);

/// The same clean-up rules as the PC starts with.
const LIMITS: Limits =
    Limits { text_days: 30, photo_days: 7, video_days: 7, file_days: 7, max_bytes: 2048 * 1024 * 1024 };

/// Most rows of the list handed over at once.
const PAGE: usize = 200;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Call {
    Sharing {
        on: bool,
    },
    AddText {
        text: String,
        private: bool,
        #[serde(default)]
        at: u64,
    },
    AddFiles {
        paths: Vec<String>,
        bytes: u64,
        private: bool,
        #[serde(default)]
        at: u64,
    },
    List {
        tab: Tab,
        query: String,
        offset: usize,
        limit: usize,
    },
    Item {
        id: String,
    },
    Content {
        id: String,
    },
    Pin {
        id: String,
    },
    AddSaved {
        title: String,
        text: String,
    },
    Remove {
        id: String,
        tab: Tab,
    },
    Clean,
    Forget,
    Sync {
        handle: i64,
        /// On mobile data: see [`Replica::hold_pictures`].
        #[serde(default)]
        hold_pictures: bool,
    },
    SendNow {
        id: String,
    },
    Wait {
        handle: i64,
        secs: u32,
        /// This app fetches what the PC sends by itself.
        #[serde(default)]
        takes_files: bool,
    },
    Upload {
        handle: i64,
        id: String,
    },
    CancelUpload {
        handle: i64,
        id: String,
    },
    Download {
        handle: i64,
        id: String,
        folder: PathBuf,
        /// Also for files that were here once and are gone.
        #[serde(default)]
        again: bool,
    },
    CancelDownload {
        id: String,
        folder: PathBuf,
    },
    /// As `CancelDownload`, for a file the PC sent: the PC is told.
    RefuseOffer {
        handle: i64,
        id: String,
        folder: PathBuf,
    },
}

fn ok(value: Value) -> String {
    json!({ "ok": value }).to_string()
}

fn error(code: &str) -> String {
    json!({ "error": code }).to_string()
}

fn lock() -> MutexGuard<'static, Option<Clip>> {
    CLIP.lock().unwrap_or_else(|p| p.into_inner())
}

/// 2020-01-01: no copy this app sees was made before it.
const EARLIEST: u64 = 1_577_836_800_000;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Open the history in `dir`. `key` is 32 random bytes that the Android Keystore
/// keeps wrapped. `state_file` remembers how far sync has got.
pub fn open(dir: &str, key: &[u8], state_file: &str) -> String {
    let Ok(key) = <&[u8; 32]>::try_from(key) else { return error("locked") };
    let mut clip = lock();
    match Store::open(Path::new(dir), &KeyProtector::new(key)) {
        Ok((mut store, report)) => {
            store.set_device(Device::Phone);
            // A failed clean-up is tried again later; the history still opens.
            let _ = store.clean(&LIMITS, now());
            *clip = Some(Clip { store, replica: Replica::open(Path::new(state_file)) });
            ok(json!({ "damaged": report.damaged }))
        }
        Err(OpenError::Locked) => error("locked"),
        Err(OpenError::Io(_)) => error("store"),
    }
}

/// Keep a history that can no longer be opened, under another name, so that a new
/// one can start. Nothing is deleted.
pub fn set_aside(dir: &str) -> String {
    *lock() = None;
    match Store::set_aside(Path::new(dir), now()) {
        Ok(()) => ok(Value::Null),
        Err(_) => error("store"),
    }
}

/// A picture copied on the phone, as PNG, with a small PNG for the list.
pub fn add_image(png: Vec<u8>, thumb: Vec<u8>, private: bool, at: u64) -> String {
    if png.len() as u64 > wire::MAX_IMAGE {
        return error("too_big");
    }
    let Some(content) = wire::picture(png, thumb) else { return error("invalid") };
    with(|clip| added(&mut clip.store, content, private, at))
}

/// The full PNG of a picture item, or nothing.
pub fn image(id: &str) -> Vec<u8> {
    match lock().as_ref().and_then(|c| c.store.content(id).ok()) {
        Some(Content::Image { png, .. }) => png,
        _ => Vec::new(),
    }
}

/// The small preview of a picture item, or nothing.
pub fn thumb(id: &str) -> Vec<u8> {
    lock().as_ref().and_then(|c| c.store.thumb(id)).unwrap_or_default()
}

fn with(work: impl FnOnce(&mut Clip) -> String) -> String {
    match lock().as_mut() {
        Some(clip) => work(clip),
        None => error("closed"),
    }
}

/// `at` is when the copy was made, 0 for just now. Something that has sat on the
/// clipboard since yesterday must not pass for the newest copy of the two devices.
fn added(store: &mut Store, content: Content, private: bool, at: u64) -> String {
    let now = now();
    // A time that cannot be right (none, or a clock that was never set) is taken as now.
    let at = if at < EARLIEST || at > now { now } else { at };
    match store.add(Capture { content, private }, at) {
        Ok(added) => ok(json!({ "id": added.id, "repeated": added.repeated })),
        Err(_) => error("store"),
    }
}

/// A row of the list. The start of a private text is not handed out with it.
fn row(item: &Item) -> Value {
    json!({
        "id": item.id,
        "kind": item.kind,
        "private": item.private,
        "saved": item.saved,
        "title": item.title,
        "created": item.created_ms,
        "copied": item.copied_ms,
        "size": item.size,
        "preview": if item.private { "" } else { item.preview.as_str() },
        "width": item.width,
        "height": item.height,
        "file_count": item.file_count,
        "file_bytes": item.file_bytes,
        "from_phone": item.from_phone,
        "away": item.away,
        "has_thumb": item.thumb.is_some(),
    })
}

/// A private item is found by the name it was given, never by what it holds: a
/// search that narrowed letter by letter would spell out a password shown as dots.
fn list(store: &Store, tab: Tab, query: &str, offset: usize, limit: usize) -> String {
    let wanted = query.to_lowercase();
    let found = |item: &Item| {
        wanted.is_empty()
            || !item.private
            || item.title.as_ref().is_some_and(|title| title.to_lowercase().contains(&wanted))
    };
    let all = store.list(tab, query, 0, usize::MAX);
    let hits: Vec<&Item> = all.items.iter().filter(|item| found(item)).collect();
    let items: Vec<Value> = hits.iter().skip(offset).take(limit).map(|item| row(item)).collect();
    ok(json!({ "total": hits.len(), "items": items }))
}

fn done<T>(result: std::io::Result<T>) -> String {
    match result {
        Ok(_) => ok(Value::Null),
        Err(_) => error("store"),
    }
}

fn progress(step: Result<Progress, SyncError>) -> Result<Value, SyncError> {
    Ok(match step? {
        Progress::Going { done, total } => json!({ "state": "going", "done": done, "total": total }),
        Progress::Done => json!({ "state": "done" }),
        Progress::Cancelled => json!({ "state": "cancelled" }),
        Progress::Gone => json!({ "state": "gone" }),
    })
}

fn sync_code(e: SyncError) -> &'static str {
    match e {
        SyncError::Link(e) => e.code(),
        SyncError::Refused(why) => match why {
            wire::Why::Off => "off",
            wire::Why::Gone => "gone",
            wire::Why::Full => "full",
            wire::Why::Cancelled => "cancelled",
            wire::Why::Version => "protocol",
            wire::Why::Bad => "invalid",
        },
        SyncError::Protocol => "protocol",
        SyncError::Store(_) => "store",
    }
}

fn synced(result: Result<Value, SyncError>) -> String {
    match result {
        Ok(value) => ok(value),
        Err(e) => error(sync_code(e)),
    }
}

/// Do one thing; `request` is such as `{"op":"list","tab":"history",…}`.
pub fn call(request: &str) -> String {
    let Ok(call) = serde_json::from_str::<Call>(request) else { return error("invalid") };
    match call {
        Call::Sharing { on } => with(|c| {
            c.store.set_sharing(on);
            ok(Value::Null)
        }),
        Call::AddText { text, private, at } => {
            if text.is_empty() {
                return error("invalid");
            }
            let Some(content) = wire::text(text.into_bytes()) else { return error("too_big") };
            with(|c| added(&mut c.store, content, private, at))
        }
        Call::AddFiles { paths, bytes, private, at } => {
            if paths.is_empty() {
                return error("invalid");
            }
            with(|c| added(&mut c.store, Content::Files { paths, bytes }, private, at))
        }
        Call::List { tab, query, offset, limit } => with(|c| list(&c.store, tab, &query, offset, limit.min(PAGE))),
        Call::Item { id } => with(|c| ok(c.store.item(&id).as_ref().map_or(Value::Null, row))),
        Call::Content { id } => with(|c| match c.store.content(&id) {
            Ok(Content::Text { text, .. }) => ok(json!({ "type": "text", "text": text })),
            Ok(Content::Image { width, height, .. }) => {
                ok(json!({ "type": "image", "width": width, "height": height }))
            }
            Ok(Content::Files { paths, .. }) => ok(json!({ "type": "files", "paths": paths })),
            Err(_) => error("gone"),
        }),
        Call::Pin { id } => with(|c| done(c.store.pin(&id, now()))),
        Call::AddSaved { title, text } => with(|c| done(c.store.add_saved(&title, &text, now()))),
        Call::Remove { id, tab } => with(|c| done(c.store.remove(&id, tab, now()))),
        Call::Clean => with(|c| done(c.store.clean(&LIMITS, now()))),
        Call::Forget => with(|c| done(c.replica.forget())),
        Call::SendNow { id } => with(|c| {
            c.replica.send_now(&id);
            ok(Value::Null)
        }),
        Call::Sync { handle, hold_pictures } => api::with_session(handle, |session| {
            with(|c| {
                c.replica.hold_pictures(hold_pictures);
                synced(
                    c.replica
                        .sync(&mut c.store, session, &LIMITS, &now)
                        .map(|o| json!({ "changed": o.changed, "newest": o.newest })),
                )
            })
        }),
        Call::Wait { handle, secs, takes_files } => {
            // Taken first and on its own: the history stays usable during the wait.
            let Some(waiter) = lock().as_ref().map(|c| c.replica.waiter()) else { return error("closed") };
            api::with_session(handle, |session| {
                let waiter = if takes_files { waiter.taking_files() } else { waiter };
                synced(
                    waiter
                        .wait(session, secs, &now)
                        .map(|n| json!({ "changes": n.changes, "wanted": n.wanted, "offered": n.offered })),
                )
            })
        }
        Call::Upload { handle, id } => api::with_session(handle, |session| {
            with(|c| synced(progress(c.replica.upload_step(&c.store, session, &id, &now))))
        }),
        Call::CancelUpload { handle, id } => api::with_session(handle, |session| {
            with(|c| synced(c.replica.cancel_upload(session, &id, &now).map(|()| Value::Null)))
        }),
        Call::Download { handle, id, folder, again } => api::with_session(handle, |session| {
            with(|c| {
                let step = if again {
                    c.replica.download_again_step(&mut c.store, session, &id, &folder, &now)
                } else {
                    c.replica.download_step(&mut c.store, session, &id, &folder, &now)
                };
                synced(progress(step))
            })
        }),
        Call::RefuseOffer { handle, id, folder } => api::with_session(handle, |session| {
            with(|c| synced(c.replica.refuse_offer(session, &id, &folder, &now).map(|()| Value::Null)))
        }),
        Call::CancelDownload { id, folder } => with(|c| {
            c.replica.cancel_download(&id, &folder);
            ok(Value::Null)
        }),
    }
}
