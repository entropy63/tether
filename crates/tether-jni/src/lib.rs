//! The Android boundary. Every call takes and returns plain data: bytes for the
//! identity, JSON text for everything else. The JSON forms are in [`api`].

pub mod api;
pub mod camera;
pub mod clip;
pub mod pad;
pub mod screen;

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jbyteArray, jint, jlong, jstring};
use jni::JNIEnv;
use tether_link::client::Ways;

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn bytes(env: &mut JNIEnv, a: &JByteArray) -> Vec<u8> {
    env.convert_byte_array(a).unwrap_or_default()
}

fn out(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

// Names follow Kotlin's `app.tether.phone.core.Native`.

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_newIdentity(env: JNIEnv, _class: JClass) -> jbyteArray {
    let made = api::new_identity();
    env.byte_array_from_slice(&made).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_pair(
    mut env: JNIEnv,
    _class: JClass,
    identity: JByteArray,
    qr: JString,
    phone_name: JString,
) -> jstring {
    let identity = bytes(&mut env, &identity);
    let (qr, phone_name) = (text(&mut env, &qr), text(&mut env, &phone_name));
    let result = api::pair(&identity, &qr, &phone_name);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_open(
    mut env: JNIEnv,
    _class: JClass,
    identity: JByteArray,
    record: JString,
    home: jboolean,
    away: jboolean,
    typed: JString,
) -> jstring {
    let identity = bytes(&mut env, &identity);
    let (record, typed) = (text(&mut env, &record), text(&mut env, &typed));
    let ways = Ways { home: home != 0, away: away != 0, typed: &typed };
    let result = api::open_ways(&identity, &record, ways);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_state(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let result = api::state(handle);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_run(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    command: JString,
) -> jstring {
    let command = text(&mut env, &command);
    let result = api::run(handle, &command);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_input(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    events: JString,
) -> jstring {
    let events = zeroize::Zeroizing::new(text(&mut env, &events));
    let result = api::input(handle, &events);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_stats(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let result = api::stats(handle);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_waitRing(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
    seen: jlong,
) -> jstring {
    let result = api::wait(handle, secs.max(0) as u32, seen.max(0) as u64);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_waitWatching(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
    seen: jlong,
    paused: jboolean,
) -> jstring {
    let result = api::wait_watching(handle, secs.max(0) as u32, seen.max(0) as u64, paused != 0);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_downloadsWait(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
    seen: jlong,
) -> jstring {
    // As in `mixerWait`: the number may be any 64 bits.
    let result = api::downloads_wait(handle, secs.max(0) as u32, seen as u64);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_downloadsCard(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
    seen: jlong,
) -> jstring {
    let result = api::downloads_card(handle, secs.max(0) as u32, seen as u64);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_downloads(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    ask: JString,
) -> jstring {
    // There may be a password in it.
    let ask = zeroize::Zeroizing::new(text(&mut env, &ask));
    let result = api::downloads(handle, &ask);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_downloadsTorrent(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    torrent: JByteArray,
) -> jstring {
    let torrent = bytes(&mut env, &torrent);
    let result = api::downloads_torrent(handle, &torrent);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_mediaReport(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    media: JString,
) -> jstring {
    let media = text(&mut env, &media);
    let result = api::media_report(handle, &media);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_mediaWait(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
) -> jstring {
    let result = api::media_wait(handle, secs.max(0) as u32);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_invite(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let result = api::invite(handle);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_inviteWait(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
) -> jstring {
    let result = api::invite_wait(handle, secs.max(0) as u32);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_inviteAnswer(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: jlong,
    allow: jboolean,
) -> jstring {
    let result = api::invite_answer(handle, id, allow != 0);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_mixerWait(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
    seen: jlong,
) -> jstring {
    // The PC's number for a list is any 64 bits; Java only holds them.
    let result = api::mixer_wait(handle, secs.max(0) as u32, seen as u64);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_songWait(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
    seen: jlong,
) -> jstring {
    // As in `mixerWait`: the number may be any 64 bits.
    let result = api::song_wait(handle, secs.max(0) as u32, seen as u64);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_songPicture(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: JString,
) -> jbyteArray {
    let id = text(&mut env, &id);
    let jpeg = api::song_picture(handle, &id);
    env.byte_array_from_slice(&jpeg).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_phonePicture(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    jpeg: JByteArray,
) -> jstring {
    let jpeg = bytes(&mut env, &jpeg);
    let result = api::phone_picture(handle, &jpeg);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_apps(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    seen: jlong,
) -> jstring {
    // As in `mixerWait`: the number may be any 64 bits.
    let result = api::apps(handle, seen as u64);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_appIcons(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    ids: JString,
) -> jstring {
    let ids = text(&mut env, &ids);
    let result = api::app_icons(handle, &ids);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_screenSizes(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    screen: jint,
) -> jstring {
    let result = api::screen_sizes(handle, screen);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cut(_env: JNIEnv, _class: JClass, handle: jlong) {
    api::cut(handle);
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_close(_env: JNIEnv, _class: JClass, handle: jlong) {
    api::close(handle);
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_wake(
    mut env: JNIEnv,
    _class: JClass,
    record: JString,
) -> jstring {
    let record = text(&mut env, &record);
    let result = api::wake(&record);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_clipOpen(
    mut env: JNIEnv,
    _class: JClass,
    dir: JString,
    key: JByteArray,
    state_file: JString,
) -> jstring {
    let (dir, state_file) = (text(&mut env, &dir), text(&mut env, &state_file));
    let key = zeroize::Zeroizing::new(bytes(&mut env, &key));
    let result = clip::open(&dir, &key, &state_file);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_clipSetAside(
    mut env: JNIEnv,
    _class: JClass,
    dir: JString,
) -> jstring {
    let dir = text(&mut env, &dir);
    let result = clip::set_aside(&dir);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_clipCall(
    mut env: JNIEnv,
    _class: JClass,
    request: JString,
) -> jstring {
    let request = text(&mut env, &request);
    let result = clip::call(&request);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_clipAddImage(
    mut env: JNIEnv,
    _class: JClass,
    png: JByteArray,
    thumb: JByteArray,
    private: jboolean,
    at: jlong,
) -> jstring {
    let (png, thumb) = (bytes(&mut env, &png), bytes(&mut env, &thumb));
    let result = clip::add_image(png, thumb, private != 0, at.max(0) as u64);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_clipImage(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
) -> jbyteArray {
    let id = text(&mut env, &id);
    let data = clip::image(&id);
    env.byte_array_from_slice(&data).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_clipThumb(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
) -> jbyteArray {
    let id = text(&mut env, &id);
    let data = clip::thumb(&id);
    env.byte_array_from_slice(&data).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_screenStart(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    ask: JString,
) -> jstring {
    let ask = text(&mut env, &ask);
    let result = screen::start(handle, &ask);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_screenNext(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jbyteArray {
    let packet = screen::next(handle);
    env.byte_array_from_slice(&packet).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_screenKey(_env: JNIEnv, _class: JClass, handle: jlong) {
    screen::want_key(handle);
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_padStart(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    ask: JString,
) -> jstring {
    let ask = text(&mut env, &ask);
    let result = pad::start(handle, &ask);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_padSend(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    keys: jint,
    sticks: jlong,
) -> jlong {
    pad::send(handle, keys, sticks)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_waitAll(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
    seen: jlong,
    // Below 0 these three are not said.
    paused: jint,
    downloads: jlong,
    camera: jint,
    camera_seen: jlong,
    lenses: JString,
) -> jstring {
    let lenses = text(&mut env, &lenses);
    let (secs, seen) = (secs.max(0) as u32, seen.max(0) as u64);
    let result = camera::wait_all(handle, secs, seen, paused, downloads, camera, camera_seen, &lenses);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cameraStart(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    call: jlong,
) -> jstring {
    let result = camera::start(handle, call);
    out(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cameraUse(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    out(&mut env, camera::using(handle))
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cameraPhoto(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    out(&mut env, camera::photo(handle))
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cameraSendPhoto(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    call: jlong,
    photo: jlong,
    jpeg: JByteArray,
) -> jstring {
    let jpeg = bytes(&mut env, &jpeg);
    out(&mut env, camera::send_photo(handle, call, photo, &jpeg))
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cameraSide(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    front: jboolean,
) -> jstring {
    out(&mut env, camera::side(handle, front != 0))
}

/// Null: it is over.
#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cameraSwap(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    kind: jint,
    data: JByteArray,
    size: jint,
) -> jbyteArray {
    let said = part(&mut env, &data, size).and_then(|body| camera::swap(handle, kind, &body));
    let Some(said) = said else {
        // Also when it was the array that could not be: then nothing was sent.
        api::close(handle);
        return std::ptr::null_mut();
    };
    env.byte_array_from_slice(&said).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// The first `size` bytes of an array that may be longer.
fn part(env: &mut JNIEnv, data: &JByteArray, size: jint) -> Option<Vec<u8>> {
    let have = usize::try_from(env.get_array_length(data).ok()?).ok()?;
    let mut body = vec![0; camera::body_size(size, have)?];
    env.get_byte_array_region(data, 0, &mut body).ok()?;
    Some(body.into_iter().map(|b: i8| b as u8).collect())
}

#[no_mangle]
pub extern "system" fn Java_app_tether_phone_core_Native_cameraNo(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    call: jlong,
    why: JString,
) -> jstring {
    let why = text(&mut env, &why);
    let result = camera::no(handle, call, &why);
    out(&mut env, result)
}
