//! The same calls in plain Rust, so they can be tested on any machine.
//!
//! Every answer is `{"ok": …}` or `{"error": "<code>"}`. The codes are
//! [`LinkError::code`].
//!
//! All calls block on the network: call them off the UI thread.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::Serialize;
use serde_json::json;
use tether_link::client::{self, Closer, LinkError, PcRecord, Ways};
use tether_link::downloads::DownloadsAsk;
use tether_link::song::{Picture, Song};
use tether_link::types::{Battery, InputEvent, InviteNow, PhoneMedia};
use tether_link::{wol, Command, Identity, Session};

type Sessions = Mutex<HashMap<i64, Arc<Mutex<Session>>>>;

fn sessions() -> &'static Sessions {
    static SESSIONS: OnceLock<Sessions> = OnceLock::new();
    SESSIONS.get_or_init(Default::default)
}

pub(crate) fn ok(value: impl Serialize) -> String {
    json!({ "ok": value }).to_string()
}

pub(crate) fn error(code: &str) -> String {
    json!({ "error": code }).to_string()
}

fn answer<T: Serialize>(result: Result<T, LinkError>) -> String {
    match result {
        Ok(v) => ok(v),
        Err(e) => error(e.code()),
    }
}

/// A new key and certificate for this phone, or nothing if it could not be made.
pub fn new_identity() -> Vec<u8> {
    Identity::generate().map(|i| i.to_bytes()).unwrap_or_default()
}

/// `ok` is the record to store: `{pc, name, port, addresses, wake, last}`.
pub fn pair(identity: &[u8], qr: &str, phone_name: &str) -> String {
    let Some(identity) = Identity::from_bytes(identity) else { return error("protocol") };
    answer(client::pair(&identity, qr, phone_name))
}

/// Connect. `ok` is `{handle, record}`: store the record again, it may have a new
/// address, name or network card.
pub fn open(identity: &[u8], record: &str) -> String {
    open_ways(identity, record, Ways::HOME)
}

/// As [`open`], over the ways the phone's networks allow.
pub fn open_ways(identity: &[u8], record: &str, ways: Ways) -> String {
    let (Some(identity), Ok(mut record)) = (Identity::from_bytes(identity), serde_json::from_str::<PcRecord>(record))
    else {
        return error("protocol");
    };
    let connect = || -> Result<(Session, PcRecord), LinkError> {
        let mut session = Session::open_ways(&identity, &record, ways)?;
        let info = session.info()?;
        record.name = info.pc_name;
        if !info.wake.is_empty() {
            record.wake = info.wake;
        }
        // An empty list may only mean Tailscale is off for now: the last one is kept.
        if !info.away.is_empty() {
            record.away = info.away;
        }
        record.last = Some(session.address);
        Ok((session, record))
    };
    match connect() {
        Ok((session, record)) => {
            static NEXT: AtomicI64 = AtomicI64::new(1);
            let handle = NEXT.fetch_add(1, Ordering::SeqCst);
            if let Some(closer) = session.closer() {
                lock(closers()).insert(handle, closer);
            }
            lock(sessions()).insert(handle, Arc::new(Mutex::new(session)));
            ok(json!({ "handle": handle, "record": record }))
        }
        Err(e) => error(e.code()),
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Run `what` on a session, and drop the session if the connection is gone.
fn with<T: Serialize>(handle: i64, what: impl FnOnce(&mut Session) -> Result<T, LinkError>) -> String {
    let Some(session) = lock(sessions()).get(&handle).cloned() else { return error("unreachable") };
    let result = what(&mut lock(&session));
    if matches!(result, Err(LinkError::Unreachable | LinkError::NotPaired | LinkError::Protocol)) {
        close(handle);
    }
    answer(result)
}

/// Run `what` on a session for the clipboard. A connection that answered with a
/// broken link is dropped; the next round opens a new one.
pub(crate) fn with_session(handle: i64, what: impl FnOnce(&mut Session) -> String) -> String {
    let Some(session) = lock(sessions()).get(&handle).cloned() else { return error("unreachable") };
    let answer = what(&mut lock(&session));
    if ["unreachable", "not_paired", "protocol"].iter().any(|code| answer == error(code)) {
        close(handle);
    }
    answer
}

/// `ok` is the PC's state.
pub fn state(handle: i64) -> String {
    with(handle, Session::state)
}

/// `command` is such as `{"do":"set_volume","percent":30}`. `ok` is the new state.
pub fn run(handle: i64, command: &str) -> String {
    let Ok(command) = serde_json::from_str::<Command>(command) else { return error("invalid") };
    with(handle, |s| s.run(command))
}

/// `events` is such as `[{"do":"move","dx":3,"dy":-1}]`; empty only says "still
/// here". `ok` is `{"blocked": null | "admin_window" | "lock_screen"}`.
pub fn input(handle: i64, events: &str) -> String {
    // The parse error could quote what was typed, so it is dropped.
    let Ok(events) = serde_json::from_str::<Vec<InputEvent>>(events) else { return error("invalid") };
    with(handle, |s| s.input(events).map(|blocked| json!({ "blocked": blocked })))
}

/// `ok` is one reading of the PC.
pub fn stats(handle: i64) -> String {
    with(handle, Session::stats)
}

/// Blocks up to `secs` seconds. `ok` is `{"ring": null | number}`.
pub fn wait(handle: i64, secs: u32, seen: u64) -> String {
    with(handle, |s| s.wait(secs, seen).map(|ring| json!({ "ring": ring })))
}

/// As [`wait`], answered also when the PC's phone audio pause is no longer `paused`.
/// Only for a PC whose state says `audio_watch`.
pub fn wait_watching(handle: i64, secs: u32, seen: u64, paused: bool) -> String {
    with(handle, |s| {
        s.wait_watching(secs, seen, paused).map(|(ring, paused)| json!({ "ring": ring, "paused": paused }))
    })
}

/// As [`wait`] and, with `paused`, [`wait_watching`], answered also when a download has finished
/// since `downloads`, the last `mark` (0: none). `ok` is
/// `{"ring":…,"paused":…,"downloads":{"mark":…,"count":1}}`; `downloads` is null while they are
/// switched off on the PC. Only for a PC whose state has `downloads`.
pub fn wait_news(handle: i64, secs: u32, seen: u64, paused: Option<bool>, downloads: u64) -> String {
    with(handle, |s| {
        s.wait_news(secs, seen, paused, downloads)
            .map(|n| json!({ "ring": n.ring, "paused": n.paused, "downloads": n.downloads }))
    })
}

/// Blocks up to `secs` seconds. `ok` is the PC's downloads once they are not what `seen` stands
/// for, or `null` when nothing changed. See `docs/downloads.md` for this and the next three.
/// Only for a PC whose state has `downloads`.
pub fn downloads_wait(handle: i64, secs: u32, seen: u64) -> String {
    with(handle, |s| s.downloads_wait(secs, seen))
}

/// The same in short, for Home.
pub fn downloads_card(handle: i64, secs: u32, seen: u64) -> String {
    with(handle, |s| s.downloads_card(secs, seen))
}

/// `ask` is such as `{"do":"pause","id":"V1StGXR8_Z5jdHi6B-myT"}`. `ok` is such as
/// `{"is":"row","row":{…}}` or `{"is":"no","why":"wrong_state"}`.
pub fn downloads(handle: i64, ask: &str) -> String {
    // The parse error could quote the link or the password, so it is dropped.
    let Ok(ask) = serde_json::from_str::<DownloadsAsk>(ask) else { return error("invalid") };
    with(handle, |s| s.downloads(ask))
}

/// Have the PC look at this torrent file, of at most 4 MB. `ok` is `{"is":"look","look":…}` or
/// as above.
pub fn downloads_torrent(handle: i64, torrent: &[u8]) -> String {
    with(handle, |s| s.downloads_torrent(torrent))
}

/// Tell the PC what the phone's media is doing. `media` is
/// `{"volume":40,"muted":false,"playing":true}`, with the battery in it if known:
/// `"battery":{"percent":80,"charging":false}`, and with what plays if the PC may know:
/// `"song":{"title":…,"artist":…,…}` as in [`Song`]. `ok` is `null`.
pub fn media_report(handle: i64, media: &str) -> String {
    #[derive(serde::Deserialize)]
    struct Report {
        battery: Option<Battery>,
        song: Option<Song>,
    }
    let (Ok(sound), Ok(report)) = (serde_json::from_str::<PhoneMedia>(media), serde_json::from_str::<Report>(media))
    else {
        return error("invalid");
    };
    with(handle, |s| s.report_song(sound, report.battery, report.song))
}

/// Give the PC the picture of that song, a JPEG of at most 100,000 bytes. Only when it has
/// asked for it with `song_picture`. `ok` is `null`.
pub fn phone_picture(handle: i64, jpeg: &[u8]) -> String {
    let Some(picture) = Picture::new(jpeg) else { return error("invalid") };
    with(handle, |s| s.phone_picture(&picture))
}

/// Blocks up to `secs` seconds. `ok` is `{"rev":…,"song":{…}|null}` once the PC plays
/// something other than what `seen` stands for, or `null` when nothing changed. Only for a PC
/// whose state says `song`.
pub fn song_wait(handle: i64, secs: u32, seen: u64) -> String {
    with(handle, |s| s.song_wait(secs, seen))
}

/// The picture of that song as a JPEG. Empty: the PC has it no more, or cannot be reached,
/// which the next call then says.
pub fn song_picture(handle: i64, id: &str) -> Vec<u8> {
    let mut jpeg = Vec::new();
    with(handle, |s| {
        jpeg = s.song_picture(id)?.map(|p| p.jpeg().to_vec()).unwrap_or_default();
        Ok(())
    });
    jpeg
}

/// Blocks up to `secs` seconds. `ok` is a list such as `[{"do":"play_pause"}]`.
pub fn media_wait(handle: i64, secs: u32) -> String {
    with(handle, |s| s.media_wait(secs))
}

/// `ok` is a code to add another device with, `{is: "shown", code, secs}`, or why there is
/// none, `{is: "no", why}`. The code is a secret, and ends with this session.
pub fn invite(handle: i64) -> String {
    with(handle, |s| {
        Ok(match s.invite()? {
            Ok((code, secs)) => json!({ "is": "shown", "code": code.to_text(), "secs": secs }),
            Err(why) => json!({ "is": "no", "why": why }),
        })
    })
}

/// Blocks up to `secs` seconds. `ok` is how that code stands: see [`InviteNow`].
pub fn invite_wait(handle: i64, secs: u32) -> String {
    with(handle, |s| s.invite_wait(secs))
}

/// Let the device of question `id` in, or not. `ok` is as for [`invite_wait`].
pub fn invite_answer(handle: i64, id: i64, allow: bool) -> String {
    let id = u64::try_from(id).unwrap_or(0);
    with(handle, |s| -> Result<InviteNow, LinkError> { s.invite_answer(id, allow) })
}

/// Blocks up to `secs` seconds. `ok` is the PC's volume mixer once it differs from
/// the list `seen`, or `null` when nothing changed. Needs PC 0.8.0.
pub fn mixer_wait(handle: i64, secs: u32, seen: u64) -> String {
    with(handle, |s| s.mixer_wait(secs, seen))
}

/// `ok` is `{"rev":8123,"apps":[{"id":…,"name":…,"stamp":…}]}`, or `null` when that is
/// still the list `seen`. Only for a PC whose state says `apps`.
pub fn apps(handle: i64, seen: u64) -> String {
    with(handle, |s| s.apps(seen))
}

/// `ids` is such as `["9f2c51d07a3be846"]`, at most 12. `ok` is a list such as
/// `[{"id":"9f2c51d07a3be846","png":"<base64>"}]`, `png` null without a picture. There may
/// be fewer than asked for: ask again for the rest.
pub fn app_icons(handle: i64, ids: &str) -> String {
    let Ok(ids) = serde_json::from_str::<Vec<String>>(ids) else { return error("invalid") };
    with(handle, |s| s.app_icons(ids))
}

/// `screen` as in the state of the picture, below 0 for the main one. `ok` is
/// `{"sizes":[{"width":2560,"height":1440,"rate":240,"saved":true,"own":true}]}`, or
/// `{"sizes":[],"why":"duplicated"}`. Only for a PC whose state says `pc_size`.
pub fn screen_sizes(handle: i64, screen: i32) -> String {
    with(handle, |s| s.screen_sizes(u32::try_from(screen).ok()))
}

pub fn close(handle: i64) {
    lock(sessions()).remove(&handle);
    lock(closers()).remove(&handle);
    crate::screen::forget(handle);
    crate::pad::forget(handle);
}

/// The session itself, when nothing else is using it, to make something else of. Its
/// closer stays, so that `cut` still ends it.
pub(crate) fn take(handle: i64) -> Option<Session> {
    let session = lock(sessions()).remove(&handle)?;
    Arc::try_unwrap(session).ok().map(|s| s.into_inner().unwrap_or_else(|p| p.into_inner()))
}

/// Not closed yet, also when it has become something else.
pub(crate) fn is_open(handle: i64) -> bool {
    lock(closers()).contains_key(&handle)
}

/// As [`close`], but also from under a call that is still waiting for the PC: the
/// connection is shut, so the PC knows at once that nobody is there. A closed gamepad page
/// says so itself, which must not be cut off.
pub fn cut(handle: i64) {
    if !crate::pad::left(handle) {
        if let Some(closer) = lock(closers()).get(&handle) {
            closer.close();
        }
    }
    close(handle);
}

/// Kept apart from the sessions, which a waiting call holds locked.
fn closers() -> &'static Mutex<HashMap<i64, Closer>> {
    static CLOSERS: OnceLock<Mutex<HashMap<i64, Closer>>> = OnceLock::new();
    CLOSERS.get_or_init(Mutex::default)
}

/// Send the wake packet to the PC in `record`.
pub fn wake(record: &str) -> String {
    let Ok(record) = serde_json::from_str::<PcRecord>(record) else { return error("protocol") };
    match wol::wake(&record.wake) {
        Ok(()) => ok(()),
        Err(_) => error("unreachable"),
    }
}
