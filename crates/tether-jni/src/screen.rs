//! Watching the PC's screen: a connection made like any other is turned into the
//! video stream, and read a packet at a time.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde_json::json;
use tether_link::client::ScreenStream;
use tether_link::screen::{self, End, Notice, Packet, ScreenAsk, ScreenNo};

use crate::api;

type Streams = Mutex<HashMap<i64, Arc<Mutex<ScreenStream>>>>;

fn streams() -> &'static Streams {
    static STREAMS: OnceLock<Streams> = OnceLock::new();
    STREAMS.get_or_init(Default::default)
}

/// Streams whose decoder needs a picture to start from.
fn keys() -> &'static Mutex<HashSet<i64>> {
    static KEYS: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();
    KEYS.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Turn the session `handle` into the video. `ask` is
/// `{"screen":null,"height":720,"fps":30}`. `ok` is the PC's `ScreenInfo`; the
/// handle then only takes [`next`], [`want_key`] and `cut`.
pub fn start(handle: i64, ask: &str) -> String {
    let Ok(ask) = serde_json::from_str::<ScreenAsk>(ask) else { return api::error("invalid") };
    let Some(session) = api::take(handle) else { return api::error("unreachable") };
    let answer = match session.watch(ask) {
        Ok(Ok(stream)) => {
            let info = stream.info.clone();
            lock(streams()).insert(handle, Arc::new(Mutex::new(stream)));
            return json!({ "ok": info }).to_string();
        }
        Ok(Err(no)) => api::error(match no {
            ScreenNo::Off => "screen_off",
            ScreenNo::Unavailable => "screen_unavailable",
            ScreenNo::Failed => "screen_failed",
        }),
        Err(e) => api::error(e.code()),
    };
    api::close(handle);
    answer
}

/// The next packet as one byte of kind and the body; empty once the stream is over.
/// Blocks up to [`screen::SILENCE`]. Kinds: 1 picture, 2 picture that stands on its
/// own, 3 notice (`h` hidden, `v` visible), 4 nothing new, 5 the end (`s` stopped at
/// the PC, `f` failed, `b` nothing to see), 6 the sizes changed (JSON), 8 pointer (x and y in 65535ths,
/// big-endian; empty when it is not on this screen).
pub fn next(handle: i64) -> Vec<u8> {
    let Some(stream) = lock(streams()).get(&handle).cloned() else { return Vec::new() };
    let mut stream = lock(&stream);
    let Ok(packet) = stream.next_packet() else {
        api::close(handle);
        return Vec::new();
    };
    let video = matches!(packet, Packet::Video { .. });
    let out = match packet {
        Packet::Video { key, data } => {
            let mut out = Vec::with_capacity(data.len() + 1);
            out.push(if key { 2 } else { 1 });
            out.extend_from_slice(&data);
            out
        }
        Packet::Notice(n) => vec![3, if n == Notice::Hidden { b'h' } else { b'v' }],
        Packet::Beat => vec![4],
        Packet::End(e) => vec![
            5,
            match e {
                End::Stopped => b's',
                End::Failed => b'f',
                End::Blind => b'b',
            },
        ],
        Packet::Info(info) => {
            let mut out = vec![6];
            out.extend(serde_json::to_vec(&info).unwrap_or_default());
            out
        }
        Packet::Pointer(at) => {
            let mut out = vec![8];
            if let Some((x, y)) = at {
                out.extend(x.to_be_bytes());
                out.extend(y.to_be_bytes());
            }
            out
        }
        Packet::No(_) => vec![5, b'f'],
    };
    // One answer for every packet: it also says the phone is still there.
    let mut answers = Vec::with_capacity(2);
    if lock(keys()).remove(&handle) {
        answers.push(screen::WANT_KEY);
    }
    answers.push(if video { screen::SHOWN } else { screen::HERE });
    for byte in answers {
        if stream.tell(byte).is_err() {
            break;
        }
    }
    out
}

/// Ask for a picture that stands on its own, with the next answer.
pub fn want_key(handle: i64) {
    if lock(streams()).contains_key(&handle) {
        lock(keys()).insert(handle);
    }
}

pub(crate) fn forget(handle: i64) {
    lock(streams()).remove(&handle);
    lock(keys()).remove(&handle);
}
