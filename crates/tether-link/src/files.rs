//! Files between the PC and the phone, on a connection of their own. The rules (who may have
//! what, where it goes) are `tether-sync`'s; the words are described in docs/sync-protocol.md.
//!
//! After [`crate::types::Request::Files`] is answered with [`crate::types::Response::Files`],
//! the connection carries frames, each way: 1 byte of kind, 4 bytes of number, 4 bytes of
//! length, then that many bytes. A word is JSON; data are the bytes of a file as they are.
//! Content goes one way only on one connection, so the two sides can never both wait for the
//! other to read.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use rustls::Connection;
use serde::{de::DeserializeOwned, Serialize};

use crate::client::Closer;

/// The most bytes of a file in one frame. Read from the disk, encrypted, sent and written as
/// one: from 64 KB on it makes little difference to the processor, and a stop is heard between
/// two of them.
pub const PIECE: usize = 256 * 1024;
/// The longest word.
pub const MAX_WORD: usize = 4 * 1024;
/// While something that a person feels shares the way, pieces are smaller: nothing gets in
/// between the bytes of one.
pub const SMALL_PIECE: usize = 64 * 1024;
/// The receiver says how much it has after every so many bytes, or after fewer
/// ([`SMALL_PIECE`]) when it then has to wait for more.
pub const TELL_EVERY: u64 = PIECE as u64;
/// Nothing moves for this long: the other side is gone.
pub const SILENCE: Duration = Duration::from_secs(20);
/// Read from the socket at once. By itself rustls reads 4 KB at a time.
const SOCKET: usize = 256 * 1024;

/// Windows does not wake a read when the connection is closed from another thread, so a long
/// wait looks up this often.
const LOOK_UP: Duration = Duration::from_secs(1);

const HEAD: usize = 9;
const WORD: u8 = 0;
const DATA: u8 = 1;

/// What came. After [`Came::Data`], take the bytes with [`FileLine::take`] first.
#[derive(Debug, PartialEq, Eq)]
pub enum Came<W> {
    Word(W),
    Data { n: u32, len: usize },
}

pub struct FileLine {
    conn: Connection,
    sock: TcpStream,
    /// From the socket, still encrypted: `raw[at..end]`.
    raw: Box<[u8]>,
    at: usize,
    end: usize,
    /// The frame that is coming, as far as it is no data.
    frame: Vec<u8>,
    /// Bytes still to be taken of the data that came.
    left: usize,
    /// Given to the encryption and not yet to the socket.
    unsent: usize,
    /// How long a read waits now.
    patience: Option<Duration>,
    heard: Instant,
    waited: Duration,
}

impl FileLine {
    pub(crate) fn new(conn: impl Into<Connection>, sock: TcpStream) -> io::Result<Self> {
        let mut conn = conn.into();
        // Kept small by sending after every piece.
        conn.set_buffer_limit(None);
        sock.set_nodelay(true)?;
        sock.set_write_timeout(Some(SILENCE))?;
        Ok(Self {
            conn,
            sock,
            raw: vec![0; SOCKET].into(),
            at: 0,
            end: 0,
            frame: Vec::with_capacity(256),
            left: 0,
            unsent: 0,
            patience: None,
            heard: Instant::now(),
            waited: Duration::ZERO,
        })
    }

    /// Ends this line from another thread.
    pub fn closer(&self) -> io::Result<Closer> {
        self.sock.try_clone().map(Closer::new)
    }

    /// Nothing more of what has come is waiting here.
    pub fn drained(&self) -> bool {
        self.at == self.end && self.left == 0
    }

    /// Since the last bytes came.
    pub fn quiet(&self) -> Duration {
        self.heard.elapsed()
    }

    /// Something was just asked: the other side has from now on to answer.
    pub fn expect(&mut self) {
        self.heard = Instant::now();
    }

    /// All the time spent waiting for the network or the other side, both ways.
    pub fn waited(&self) -> Duration {
        self.waited
    }

    /// Goes out with what follows it, or when something is waited for.
    pub fn word(&mut self, word: &impl Serialize) -> io::Result<()> {
        let body = serde_json::to_vec(word).map_err(io::Error::other)?;
        self.frame(WORD, 0, &body)
    }

    /// At most [`PIECE`] bytes of the file `n`.
    pub fn data(&mut self, n: u32, bytes: &[u8]) -> io::Result<()> {
        self.frame(DATA, n, bytes)
    }

    fn frame(&mut self, kind: u8, n: u32, body: &[u8]) -> io::Result<()> {
        let most = if kind == DATA { PIECE } else { MAX_WORD };
        if body.len() > most {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut head = [kind; HEAD];
        head[1..5].copy_from_slice(&n.to_be_bytes());
        head[5..].copy_from_slice(&(body.len() as u32).to_be_bytes());
        self.conn.writer().write_all(&head)?;
        self.conn.writer().write_all(body)?;
        self.unsent += HEAD + body.len();
        // Many small files go together.
        if self.unsent >= if live() { SMALL_PIECE } else { PIECE } {
            self.flush()?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if self.unsent == 0 && !self.conn.wants_write() {
            return Ok(());
        }
        let started = Instant::now();
        while self.conn.wants_write() {
            match self.conn.write_tls(&mut self.sock) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        self.unsent = 0;
        self.waited += started.elapsed();
        Ok(())
    }

    /// The next word or the start of data. `None`: nothing (whole) within `wait`; with no wait
    /// at all it only looks.
    pub fn next<W: DeserializeOwned>(&mut self, wait: Duration) -> io::Result<Option<Came<W>>> {
        if self.left > 0 {
            return Err(ErrorKind::InvalidInput.into());
        }
        if !wait.is_zero() {
            self.flush()?;
        }
        let until = Instant::now() + wait;
        let bad = || io::Error::from(ErrorKind::InvalidData);
        loop {
            let mut want = HEAD;
            if self.frame.len() >= HEAD {
                let number = |at: usize| u32::from_be_bytes(self.frame[at..at + 4].try_into().unwrap_or_default());
                let (n, len) = (number(1), number(5) as usize);
                match self.frame[0] {
                    DATA if len <= PIECE => {
                        self.frame.clear();
                        self.left = len;
                        return Ok(Some(Came::Data { n, len }));
                    }
                    WORD if len <= MAX_WORD => want = HEAD + len,
                    _ => return Err(bad()),
                }
                if self.frame.len() == want {
                    let word = serde_json::from_slice(&self.frame[HEAD..]).map_err(|_| bad());
                    self.frame.clear();
                    return word.map(|w| Some(Came::Word(w)));
                }
            }
            let mut some = [0; 512];
            let missing = (want - self.frame.len()).min(some.len());
            let n = self.plain(&mut some[..missing], until.saturating_duration_since(Instant::now()))?;
            if n == 0 {
                return Ok(None);
            }
            self.frame.extend_from_slice(&some[..n]);
        }
    }

    /// The next bytes of the data that came, as many as there are or fit. 0: that was all.
    pub fn take(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let want = out.len().min(self.left);
        let mut got = 0;
        while got < want {
            match self.plain(&mut out[got..want], SILENCE)? {
                0 => return Err(ErrorKind::TimedOut.into()),
                n => got += n,
            }
        }
        self.left -= want;
        Ok(want)
    }

    /// Decrypted bytes; 0 when there are none within `wait`.
    fn plain(&mut self, out: &mut [u8], wait: Duration) -> io::Result<usize> {
        let until = Instant::now() + wait;
        loop {
            match self.conn.reader().read(out) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            if self.at == self.end {
                let left = until.saturating_duration_since(Instant::now());
                if !self.fill(left.min(LOOK_UP))? {
                    if left <= LOOK_UP {
                        return Ok(0);
                    }
                    continue;
                }
            }
            let mut part = &self.raw[self.at..self.end];
            self.conn.read_tls(&mut part)?;
            self.at = self.end - part.len();
            self.conn.process_new_packets().map_err(|_| ErrorKind::InvalidData)?;
        }
    }

    /// Read from the socket; `false`: nothing came within `wait`.
    fn fill(&mut self, wait: Duration) -> io::Result<bool> {
        let started = Instant::now();
        let read = if wait.is_zero() {
            self.sock.set_nonblocking(true)?;
            let read = self.sock.read(&mut self.raw);
            self.sock.set_nonblocking(false)?;
            read
        } else {
            let wait = wait.max(Duration::from_millis(1));
            if self.patience != Some(wait) {
                self.sock.set_read_timeout(Some(wait))?;
                self.patience = Some(wait);
            }
            // Only looked at first: Windows may lose what arrives just as a read gives up.
            match self.sock.peek(&mut [0]) {
                Ok(_) => self.sock.read(&mut self.raw),
                Err(e) => Err(e),
            }
        };
        self.waited += started.elapsed();
        match read {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                (self.at, self.end) = (0, n);
                self.heard = Instant::now();
                Ok(true)
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }
}

/// On their way at most, sent and not yet told of by the receiver. More than any home network
/// needs, and the bound for what a slow receiver makes the system hold.
pub const WINDOW: u64 = 8 * 1024 * 1024;
/// Never fewer, so that it always goes on.
const LEAST: u64 = 4 * SMALL_PIECE as u64;
/// While a finger, a game or a picture is under way too, files may make them wait this long.
const GIVE_WAY: Duration = Duration::from_millis(8);

/// How much the sender may have on its way. TCP would fill every queue between the two sides,
/// and all that shares the Wi-Fi then waits behind it. So while [`live`], only as much goes as
/// keeps that wait short, worked out from how long the answers take.
#[derive(Debug)]
pub struct Flow {
    sent: u64,
    told: u64,
    window: u64,
    /// The quickest answer so far: the way itself, with nothing waiting in it.
    quickest: Option<Duration>,
    /// For each piece: where it ended, when it went, how much was on its way then.
    went: VecDeque<(u64, Instant, u64)>,
}

impl Default for Flow {
    fn default() -> Self {
        Self { sent: 0, told: 0, window: WINDOW, quickest: None, went: VecDeque::new() }
    }
}

impl Flow {
    pub fn went(&mut self, bytes: usize, now: Instant) {
        self.sent += bytes as u64;
        self.went.push_back((self.sent, now, self.sent - self.told));
    }

    /// Whether another piece may go.
    pub fn room(&self) -> bool {
        self.sent - self.told < self.window
    }

    pub fn under_way(&self) -> u64 {
        self.sent - self.told
    }

    /// The receiver has `bytes` of all that was sent. `false`: that cannot be.
    pub fn told(&mut self, bytes: u64, now: Instant, live: bool) -> bool {
        if bytes > self.sent || bytes < self.told {
            return false;
        }
        self.told = bytes;
        let mut last = None;
        while self.went.front().is_some_and(|w| w.0 <= bytes) {
            last = self.went.pop_front();
        }
        let Some((_, at, under_way)) = last else { return true };
        let took = now.saturating_duration_since(at).max(Duration::from_micros(100));
        let quickest = self.quickest.map_or(took, |q| q.min(took));
        self.quickest = Some(quickest);
        self.window = if live {
            let want = under_way as f64 * (quickest + GIVE_WAY).as_secs_f64() / took.as_secs_f64();
            // Half the way each time: one late answer is no slow network.
            ((self.window + want as u64) / 2).clamp(LEAST, WINDOW)
        } else {
            WINDOW
        };
        true
    }
}

/// Streams that a person feels: the preview, the gamepad, the camera.
static STREAMS: AtomicUsize = AtomicUsize::new(0);
/// The last touch of the mouse or keyboard, in milliseconds since [`clock`] started.
static TOUCHED: AtomicU64 = AtomicU64::new(0);
const TOUCHED_FOR: u64 = 2_000;

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    // Never 0, which means "not yet".
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

pub(crate) fn touched() {
    TOUCHED.store(clock(), Ordering::Relaxed);
}

/// Files give way now ([`Flow`]).
pub fn live() -> bool {
    let touched = TOUCHED.load(Ordering::Relaxed);
    STREAMS.load(Ordering::Relaxed) > 0 || (touched > 0 && clock().saturating_sub(touched) < TOUCHED_FOR)
}

/// Held by such a stream.
#[derive(Debug)]
pub struct Felt(());

impl Felt {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        STREAMS.fetch_add(1, Ordering::Relaxed);
        Self(())
    }
}

impl Drop for Felt {
    fn drop(&mut self) {
        STREAMS.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: usize = PIECE;

    /// As the sender does it.
    fn piece(live: bool) -> usize {
        if live {
            SMALL_PIECE
        } else {
            PIECE
        }
    }

    /// A way of 5 ms and 100 bytes in a microsecond, where what does not fit waits.
    fn over_a_way(live: bool) -> (Flow, Duration) {
        let p = piece(live);
        let (mut flow, mut now) = (Flow::default(), Instant::now());
        let (mut arrive, mut free): (VecDeque<(Instant, u64)>, Instant) = (VecDeque::new(), now);
        let (mut sent, mut wait) = (0, Duration::ZERO);
        for _ in 0..2_000 {
            while flow.room() {
                flow.went(p, now);
                sent += p as u64;
                free = free.max(now) + Duration::from_micros(p as u64 / 100);
                wait = free - now;
                arrive.push_back((free + Duration::from_millis(5), sent));
            }
            let (at, bytes) = arrive.pop_front().unwrap();
            now = now.max(at);
            assert!(flow.told(bytes, now, live));
        }
        (flow, wait)
    }

    #[test]
    fn files_fill_the_way_when_they_are_alone() {
        let (flow, wait) = over_a_way(false);
        assert_eq!(flow.window, WINDOW);
        assert!(wait > Duration::from_millis(70), "{wait:?}");
    }

    #[test]
    fn files_give_way_to_what_a_person_feels_and_still_use_the_way() {
        let (flow, wait) = over_a_way(true);
        assert!(wait < Duration::from_millis(12), "{wait:?}");
        // More than the way holds: it is never idle.
        assert!(flow.window >= 500_000, "{}", flow.window);
    }

    #[test]
    fn a_receiver_that_says_nothing_stops_the_sender() {
        let (mut flow, now) = (Flow::default(), Instant::now());
        let mut pieces = 0;
        while flow.room() {
            flow.went(P, now);
            pieces += 1;
        }
        assert_eq!(pieces * P as u64, WINDOW);
        assert!(!flow.told(WINDOW + 1, now, false), "more than was sent");
        assert!(flow.told(P as u64, now, false) && flow.room());
        assert!(!flow.told(1, now, false), "less than before");
    }
}
