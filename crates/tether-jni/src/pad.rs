//! The phone as the PC's controller: a connection made like any other is turned into the
//! stream of [`tether_link::pad`]. Every number goes over as a number, so that nothing is
//! allocated for a message.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use tether_link::client::{PadSent, PadStream};
use tether_link::pad::{PadState, LOCKED};
use tether_link::types::{PadAsk, PadNo};

use crate::api;

/// The stream is over.
const ENDED: i64 = -1;

type Pads = Mutex<HashMap<i64, Arc<Mutex<PadStream>>>>;

/// Held only to look a handle up. A stream's own lock is held only while sending, which
/// never waits for the PC.
fn pads() -> &'static Pads {
    static PADS: OnceLock<Pads> = OnceLock::new();
    PADS.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// `keys` is the buttons, the left trigger and the right one, from the top; `sticks` is
/// lx, ly, rx and ry, 16 bits each.
fn unpack(keys: i32, sticks: i64) -> PadState {
    let axis = |from: u32| (sticks >> from) as i16;
    PadState {
        buttons: (keys >> 16) as u16,
        lt: (keys >> 8) as u8,
        rt: keys as u8,
        lx: axis(48),
        ly: axis(32),
        rx: axis(16),
        ry: axis(0),
    }
}

/// Bits 0-7 large motor, 8-15 small, 16-23 unanswered, 24-47 delay in microseconds, 48 not
/// sent, 49 the PC is locked.
fn pack(sent: &PadSent) -> i64 {
    i64::from(sent.large)
        | i64::from(sent.small) << 8
        | i64::from(sent.unanswered) << 16
        | i64::from(sent.delay_us.min(0xff_ffff)) << 24
        | i64::from(!sent.sent) << 48
        | i64::from(sent.flags & LOCKED != 0) << 49
}

/// Turn the session `handle` into the gamepad. `ask` is `{}`. `ok` is `null`; the handle
/// then only takes [`send`], `close` and `cut`.
pub fn start(handle: i64, ask: &str) -> String {
    let Ok(ask) = serde_json::from_str::<PadAsk>(ask) else { return api::error("invalid") };
    let Some(session) = api::take(handle) else { return api::error("unreachable") };
    let answer = match session.pad(ask) {
        Ok(Ok(stream)) => {
            lock(pads()).insert(handle, Arc::new(Mutex::new(stream)));
            if api::is_open(handle) {
                return api::ok(());
            }
            // Closed while the PC was answering: nobody would ever close this one.
            api::error("unreachable")
        }
        Ok(Err(no)) => api::error(match no {
            PadNo::NoDriver => "pad_no_driver",
            PadNo::DriverOff => "pad_driver_off",
            PadNo::DriverOld => "pad_driver_old",
            PadNo::Taken => "pad_taken",
            PadNo::NotAllowed => "pad_not_allowed",
            PadNo::Failed | PadNo::Unknown => "pad_failed",
        }),
        Err(e) => api::error(e.code()),
    };
    api::close(handle);
    answer
}

/// Send the whole controller and return what is known of the PC, packed as in [`pack`].
/// Below 0: it is over. Never waits for an answer.
pub fn send(handle: i64, keys: i32, sticks: i64) -> i64 {
    let Some(stream) = lock(pads()).get(&handle).cloned() else { return ENDED };
    let sent = lock(&stream).send(&unpack(keys, sticks));
    match sent {
        Ok(sent) => pack(&sent),
        Err(_) => {
            api::close(handle);
            ENDED
        }
    }
}

/// The last word was that the page is closed: the PC must still hear it.
pub(crate) fn left(handle: i64) -> bool {
    let stream = lock(pads()).get(&handle).cloned();
    stream.is_some_and(|s| lock(&s).left())
}

pub(crate) fn forget(handle: i64) {
    let gone = lock(pads()).remove(&handle);
    // After the list is free again: saying goodbye may take a moment.
    drop(gone);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_sticks_at_their_ends() {
        for (keys, sticks, state) in [
            (0, 0, PadState::default()),
            (-1, -1, PadState { buttons: 0xffff, lt: 255, rt: 255, lx: -1, ly: -1, rx: -1, ry: -1 }),
            (0x8000_0000_u32 as i32, i64::MIN, PadState { buttons: 0x8000, lx: i16::MIN, ..PadState::default() }),
            (0x0001_0000, 0x7fff, PadState { buttons: 1, ry: i16::MAX, ..PadState::default() }),
            (0x0000_ff00, 0x8000, PadState { lt: 255, ry: i16::MIN, ..PadState::default() }),
            (0x0000_00ff, 0x7fff_8000_0000, PadState { rt: 255, ly: 0x7fff, rx: i16::MIN, ..PadState::default() }),
        ] {
            assert_eq!(unpack(keys, sticks), state, "{keys:#x} {sticks:#x}");
        }
    }

    #[test]
    fn the_answer_at_its_ends() {
        let none = PadSent { sent: true, ..PadSent::default() };
        assert_eq!(pack(&none), 0);
        let all = PadSent { sent: false, large: 255, small: 255, flags: 0xff, unanswered: 255, delay_us: u32::MAX };
        assert_eq!(pack(&all), 0x3_ffff_ffff_ffff);
        for (sent, bits) in [
            (PadSent { large: 1, ..none }, 1),
            (PadSent { small: 1, ..none }, 1 << 8),
            (PadSent { unanswered: 1, ..none }, 1 << 16),
            (PadSent { delay_us: 1, ..none }, 1 << 24),
            (PadSent { delay_us: 0xff_ffff, ..none }, 0xff_ffff << 24),
            (PadSent { sent: false, ..none }, 1 << 48),
            (PadSent { flags: LOCKED, ..none }, 1 << 49),
            (PadSent { flags: 0xfe, ..none }, 0),
        ] {
            assert_eq!(pack(&sent), bits);
        }
    }
}
