//! The phone as a controller for the PC's games.
//!
//! The phone opens a connection of its own for it. After [`crate::types::Request::Pad`]
//! is answered with [`crate::types::Response::Pad`], that connection carries only
//! [`PadFrame`]s from the phone, each with the whole controller, and one [`PadReply`]
//! for each of them. Both have a fixed size and every bit pattern is a valid one, so
//! there is nothing to parse.
//!
//! The phone sends on every change, at most every 8 ms, and every 50 ms without one: a
//! frame that did not reach the game is made good by the next.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use rustls::{ServerConnection, StreamOwned};

use crate::timed::Timed;
use crate::types::PadNo;

/// In [`PadState::buttons`], a bit XInput does not use: the person closed the page.
/// Never given to the driver.
pub const LEAVE: u16 = 0x0800;
/// In [`PadReply::flags`]: the PC is locked, and nothing is pressed there.
pub const LOCKED: u8 = 1;
/// More messages than this within a second is not a phone of ours.
pub const MOST_A_SECOND: usize = 250;
/// With this many messages unanswered the phone sends no more.
pub const MOST_UNANSWERED: u8 = 8;
/// Without a message for this long, everything is let go.
pub const QUIET: Duration = Duration::from_millis(500);
/// Nothing from the other side for this long: it is gone.
pub const SILENCE: Duration = Duration::from_secs(10);
/// Letting go was refused: again after this long.
const AGAIN: Duration = Duration::from_millis(50);

/// The whole controller, with the names, bits and directions of XInput: up and right
/// are positive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadState {
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

/// From the phone. Big-endian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadFrame {
    /// 1, 2, 3 … on each connection.
    pub count: u32,
    pub state: PadState,
}

/// From the PC, for each frame. Big-endian.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadReply {
    /// That of the frame.
    pub count: u32,
    /// How strongly the game shakes the controller.
    pub large: u8,
    pub small: u8,
    /// [`LOCKED`]
    pub flags: u8,
    pub spare: u8,
}

impl PadFrame {
    pub const SIZE: usize = 16;

    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let s = &self.state;
        let mut out = [0; Self::SIZE];
        out[..4].copy_from_slice(&self.count.to_be_bytes());
        out[4..6].copy_from_slice(&s.buttons.to_be_bytes());
        out[6] = s.lt;
        out[7] = s.rt;
        for (at, axis) in [s.lx, s.ly, s.rx, s.ry].into_iter().enumerate() {
            out[8 + 2 * at..10 + 2 * at].copy_from_slice(&axis.to_be_bytes());
        }
        out
    }

    pub fn from_bytes(b: &[u8; Self::SIZE]) -> Self {
        let axis = |at: usize| i16::from_be_bytes([b[at], b[at + 1]]);
        Self {
            count: u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            state: PadState {
                buttons: u16::from_be_bytes([b[4], b[5]]),
                lt: b[6],
                rt: b[7],
                lx: axis(8),
                ly: axis(10),
                rx: axis(12),
                ry: axis(14),
            },
        }
    }
}

impl PadReply {
    pub const SIZE: usize = 8;

    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let c = self.count.to_be_bytes();
        [c[0], c[1], c[2], c[3], self.large, self.small, self.flags, self.spare]
    }

    pub fn from_bytes(b: &[u8; Self::SIZE]) -> Self {
        let count = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        Self { count, large: b[4], small: b[5], flags: b[6], spare: b[7] }
    }
}

/// The controller of one connection. Dropping it without [`PadSeat::leave`] says that the
/// link was lost. After an `Err` the link leaves.
pub trait PadSeat: Send {
    /// [`LEAVE`] is never set in `state`. The link fills in the reply's count.
    fn set(&mut self, state: &PadState) -> Result<PadReply, PadNo>;
    /// The phone has said nothing for [`QUIET`]: let go of everything. Called again now and
    /// then while the silence lasts. `false`: that did not work yet, so ask again soon.
    fn quiet(&mut self) -> Result<bool, PadNo>;
    /// Take the controller out now.
    fn leave(self: Box<Self>);
}

/// Bytes gathered up to a message of `N`, however they were cut on the way.
pub(crate) struct Parts<const N: usize> {
    bytes: [u8; N],
    have: usize,
}

impl<const N: usize> Parts<N> {
    pub(crate) fn new() -> Self {
        Self { bytes: [0; N], have: 0 }
    }

    /// The next whole message out of `from`; `None` when more must arrive first. The other
    /// side ending the stream is an error.
    pub(crate) fn next(&mut self, from: &mut impl Read) -> io::Result<Option<[u8; N]>> {
        loop {
            match from.read(&mut self.bytes[self.have..]) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.have += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
            if self.have == N {
                self.have = 0;
                return Ok(Some(self.bytes));
            }
        }
    }
}

/// When the last messages came, to notice too many.
struct Pace {
    at: [Option<Instant>; MOST_A_SECOND],
    next: usize,
}

impl Pace {
    fn new() -> Self {
        Self { at: [None; MOST_A_SECOND], next: 0 }
    }

    /// Whether one more at `now` is still within the limit.
    fn takes(&mut self, now: Instant) -> bool {
        // The one that many messages ago.
        let before = self.at[self.next].replace(now);
        self.next = (self.next + 1) % MOST_A_SECOND;
        before.is_none_or(|b| now.duration_since(b) >= Duration::from_secs(1))
    }
}

/// What a seat is asked while the phone is known to be paired and allowed.
pub(crate) type Step<'a> = &'a mut dyn FnMut() -> Result<PadReply, PadNo>;

/// Take the phone's frames until either side ends it. `allowed` runs a step while the phone
/// cannot be removed, or refuses it.
pub(crate) fn serve(
    tls: &mut StreamOwned<ServerConnection, Timed>,
    seat: Box<dyn PadSeat>,
    allowed: &dyn Fn(Step) -> Result<PadReply, PadNo>,
) -> io::Result<()> {
    // Dropped on every way out but the two that take it: that is "the link was lost".
    let mut seat = seat;
    tls.sock.relax(QUIET)?;
    tls.sock.sock.set_nodelay(true)?;
    // A phone that takes no answers for so long is as good as silent.
    tls.sock.sock.set_write_timeout(Some(QUIET))?;
    let mut waits = QUIET;
    let mut parts = Parts::<{ PadFrame::SIZE }>::new();
    let mut pace = Pace::new();
    let mut count = 0u32;
    let mut heard = Instant::now();
    let mut look = heard + QUIET;
    loop {
        while let Some(bytes) = parts.next(&mut tls.conn.reader())? {
            let frame = PadFrame::from_bytes(&bytes);
            let now = Instant::now();
            count = count.wrapping_add(1);
            if frame.count != count || !pace.takes(now) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            heard = now;
            look = now + QUIET;
            if frame.state.buttons & LEAVE != 0 {
                seat.leave();
                return end(tls);
            }
            match allowed(&mut || seat.set(&frame.state)) {
                Ok(reply) => tls.conn.writer().write_all(&PadReply { count, ..reply }.to_bytes())?,
                Err(_) => {
                    seat.leave();
                    return end(tls);
                }
            }
        }
        while tls.conn.wants_write() {
            tls.conn.write_tls(&mut tls.sock.sock)?;
        }

        let now = Instant::now();
        if now.duration_since(heard) >= SILENCE {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if now >= look {
            let mut gone = false;
            let quiet = allowed(&mut || {
                gone = seat.quiet()?;
                Ok(PadReply::default())
            });
            if quiet.is_err() {
                seat.leave();
                return end(tls);
            }
            look = now + if gone { QUIET } else { AGAIN };
        }
        // After a whole message it is as good as the same each time, and is not set again.
        let left = look.saturating_duration_since(now).max(Duration::from_millis(1));
        let wait = if left + Duration::from_millis(5) >= QUIET { QUIET } else { left };
        if wait != waits {
            tls.sock.sock.set_read_timeout(Some(wait))?;
            waits = wait;
        }
        match tls.conn.read_tls(&mut tls.sock.sock) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => {
                tls.conn.process_new_packets().map_err(io::Error::other)?;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
    }
}

/// Say goodbye, so that the phone need not wait to find out.
fn end(tls: &mut StreamOwned<ServerConnection, Timed>) -> io::Result<()> {
    tls.conn.send_close_notify();
    while tls.conn.wants_write() {
        tls.conn.write_tls(&mut tls.sock.sock)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that are the same on every run (xorshift).
    fn numbers(seed: u64) -> impl FnMut() -> u64 {
        let mut x = seed;
        move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        }
    }

    #[test]
    fn both_sizes_and_the_order_of_the_bytes() {
        let state = PadState { buttons: 0x1234, lt: 5, rt: 6, lx: 0x0708, ly: -2, rx: i16::MIN, ry: i16::MAX };
        let bytes = PadFrame { count: 0x0102_0304, state }.to_bytes();
        assert_eq!(bytes, [1, 2, 3, 4, 0x12, 0x34, 5, 6, 7, 8, 0xff, 0xfe, 0x80, 0, 0x7f, 0xff]);
        let reply = PadReply { count: 0x0a0b_0c0d, large: 1, small: 2, flags: LOCKED, spare: 4 };
        assert_eq!(reply.to_bytes(), [10, 11, 12, 13, 1, 2, 1, 4]);
        assert_eq!(PadReply::from_bytes(&reply.to_bytes()), reply);
    }

    #[test]
    fn every_bit_pattern_is_a_controller() {
        let mut next = numbers(0x7e7e_2026);
        for _ in 0..100_000 {
            let mut bytes = [0; PadFrame::SIZE];
            bytes[..8].copy_from_slice(&next().to_be_bytes());
            bytes[8..].copy_from_slice(&next().to_be_bytes());
            assert_eq!(PadFrame::from_bytes(&bytes).to_bytes(), bytes);
            let half: [u8; PadReply::SIZE] = bytes[..8].try_into().unwrap();
            assert_eq!(PadReply::from_bytes(&half).to_bytes(), half);
        }
    }

    #[test]
    fn two_hundred_and_fifty_in_any_second_and_not_one_more() {
        let start = Instant::now();
        let mut pace = Pace::new();
        // At the pace of the phone, for a long time.
        assert!((0..5000).all(|n| pace.takes(start + Duration::from_millis(8 * n))));
        let start = start + Duration::from_secs(60);
        assert!((0..250).all(|n| pace.takes(start + Duration::from_millis(n))));
        assert!(!pace.takes(start + Duration::from_millis(999)));
        let mut pace = Pace::new();
        assert!((0..250).all(|_| pace.takes(start)));
        assert!(pace.takes(start + Duration::from_secs(1)));
    }
}
