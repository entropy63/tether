//! The phone as the PC's camera: the wait that also hears the PC's call, and a connection made
//! like any other that is turned into the video. See `docs/camera.md`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde_json::json;
use tether_link::camera::{
    self, CameraNo, CameraReady, CameraStream, Can, Lens, NoCamera, Packet, PhotoAsk, MAX_PICTURE,
};
use tether_link::photo::{NotKept, PhotoRefused, MAX_PHOTO};

use crate::api;

type Streams = Mutex<HashMap<i64, Arc<Mutex<CameraStream>>>>;

/// Held only to look a handle up.
fn streams() -> &'static Streams {
    static STREAMS: OnceLock<Streams> = OnceLock::new();
    STREAMS.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// As [`api::wait`], for all that the PC calls a phone for. `paused`: 0 no, 1 yes, below 0 not
/// said. `downloads`: the last `mark`, 0 for none, below 0 not said. `ready`: below 0 not said,
/// else 1 if the switch of its camera is on, 2 more if it is a tablet, and for what it [`Can`] 4 more for
/// photos, 8 for times, 16 for sound and 32 for a microphone that is not allowed. `camera_seen` is the last
/// call it knows, 0 for none. `lenses`: a JSON list of [`Lens`]. `ok` is `{"ring":…,"paused":…,
/// "downloads":{"mark":…,"count":1},"camera":{"call":7,"width":1280,"height":720,"fps":30,"lens":"0"}}`, each null when it was not that; `call` 0: none any more. With
/// `"steady":true` the lens is to be held at `fps`.
#[allow(clippy::too_many_arguments)]
pub fn wait_all(
    handle: i64,
    secs: u32,
    seen: u64,
    paused: i32,
    downloads: i64,
    ready: i32,
    camera_seen: i64,
    lenses: &str,
) -> String {
    let said = |n: i32| (n >= 0).then_some(n != 0);
    let camera = if ready < 0 {
        None
    } else {
        // Checked here, so that a fault is not taken for a PC that hangs up.
        let Ok(lenses) = serde_json::from_str::<Vec<Lens>>(lenses) else { return api::error("invalid") };
        let has = |bit: i32| ready & bit != 0;
        let can = Can { photo: has(4), times: has(8), sound: has(16), mute: has(32) };
        let (on, tablet, seen) = (has(1), has(2), camera_seen.max(0) as u64);
        Some(CameraReady { on, seen, tablet, lenses: camera::clean(lenses), can })
    };
    api::with(handle, |s| {
        s.wait_all(secs, seen, said(paused), u64::try_from(downloads).ok(), camera)
            .map(|w| json!({ "ring": w.ring, "paused": w.paused, "downloads": w.downloads, "camera": w.camera }))
    })
}

/// Turn the session `handle` into the video for call `call`. `ok` is the PC's `CameraInfo`;
/// the handle then only takes [`swap`], `close` and `cut`.
pub fn start(handle: i64, call: i64) -> String {
    let Ok(call) = u64::try_from(call) else { return api::error("invalid") };
    let Some(session) = api::take(handle) else { return api::error("unreachable") };
    let answer = match session.camera(call) {
        Ok(Ok(stream)) => {
            let info = stream.info();
            lock(streams()).insert(handle, Arc::new(Mutex::new(stream)));
            if api::is_open(handle) {
                return api::ok(info);
            }
            // Closed while the PC was answering: nobody would ever close this one.
            api::error("unreachable")
        }
        Ok(Err(no)) => api::error(code(no)),
        Err(e) => api::error(e.code()),
    };
    api::close(handle);
    answer
}

pub fn code(no: NoCamera) -> &'static str {
    match no {
        NoCamera::Off => "camera_off",
        NoCamera::Taken => "camera_taken",
        NoCamera::Home => "camera_home",
        NoCamera::Gone => "camera_gone",
    }
}

/// How much to take of an array of `have` bytes when `size` of them are meant. `None`: that
/// cannot be.
pub fn body_size(size: i32, have: usize) -> Option<usize> {
    usize::try_from(size).ok().filter(|size| *size <= have.min(MAX_PICTURE))
}

/// Send one packet, its kind and body as on the wire, and return what the PC has said
/// meanwhile, often nothing. Waits only while the network takes nothing. `None`: it is over,
/// also after a packet that cannot be, of which nothing is sent.
pub fn swap(handle: i64, kind: i32, body: &[u8]) -> Option<Vec<u8>> {
    let stream = lock(streams()).get(&handle).cloned()?;
    let packet = u8::try_from(kind).ok().and_then(|kind| Packet::from_parts(kind, body));
    let said = packet.and_then(|packet| lock(&stream).swap(&packet).ok());
    if said.is_none() {
        api::close(handle);
    }
    said
}

/// What is to be sent now, as the PC said last. To be asked after it has said `u`.
pub fn using(handle: i64) -> String {
    match lock(streams()).get(&handle).cloned() {
        Some(stream) => api::ok(lock(&stream).info()),
        None => api::error("unreachable"),
    }
}

/// The photo that the PC has asked for, once: `{"photo":3,"call":7}`, or null. To be asked after it has said `f`.
pub fn photo(handle: i64) -> String {
    match lock(streams()).get(&handle).cloned() {
        Some(stream) => api::ok(lock(&stream).photo()),
        None => api::error("unreachable"),
    }
}

/// Send the photo `photo` of call `call` over the session `handle`, which is made for it and gone after it.
/// Returns once the PC has kept it: `ok` is null. Errors: as of [`start`], `photo_space` or `photo_disk` when the
/// PC could not keep it, `unreachable` when it broke off.
pub fn send_photo(handle: i64, call: i64, photo: i64, jpeg: &[u8]) -> String {
    let Some(session) = api::take(handle) else { return api::error("unreachable") };
    let answer = match (u64::try_from(call), u64::try_from(photo)) {
        (Ok(call), Ok(photo)) if jpeg.len() as u64 <= MAX_PHOTO => {
            match session.camera_photo(PhotoAsk { photo, call }, jpeg) {
                Ok(Ok(())) => api::ok(()),
                Ok(Err(PhotoRefused::Camera(no))) => api::error(code(no)),
                Ok(Err(PhotoRefused::Disk(NotKept::Space))) => api::error("photo_space"),
                Ok(Err(PhotoRefused::Disk(NotKept::Disk))) => api::error("photo_disk"),
                Err(e) => api::error(e.code()),
            }
        }
        _ => api::error("invalid"),
    };
    api::close(handle);
    answer
}

/// The person chose the front or the back camera on the phone. `ok` is the state after that.
pub fn side(handle: i64, front: bool) -> String {
    api::with(handle, |s| s.camera_side(front))
}

/// Tell the PC why there is no video for call `call`: `off`, `touch`, `in_use`, `stopped`,
/// `too_hot` or `failed`. `ok` is null. The session goes on.
pub fn no(handle: i64, call: i64, why: &str) -> String {
    // Read by hand: as JSON any word would do, since the PC takes those of a later phone.
    let why = match why {
        "off" => CameraNo::Off,
        "touch" => CameraNo::Touch,
        "in_use" => CameraNo::InUse,
        "stopped" => CameraNo::Stopped,
        "too_hot" => CameraNo::TooHot,
        "failed" => CameraNo::Failed,
        _ => return api::error("invalid"),
    };
    let Ok(call) = u64::try_from(call) else { return api::error("invalid") };
    api::with(handle, |s| s.camera_no(call, why))
}

pub(crate) fn forget(handle: i64) {
    let gone = lock(streams()).remove(&handle);
    // After the list is free again: closing may take a moment.
    drop(gone);
}
