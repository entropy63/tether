//! A network for measuring, on this machine only: every connection through it shares one line
//! with a speed and a delay. And what a thread cost.
//!
//! Loss cannot be shown honestly here. Both ends speak real TCP, but to this program and not to
//! each other, so nothing that is dropped here would be a lost packet to them. `loss` therefore
//! counts what CUBIC would do with that many losses (RFC 9438: 0.7 of the window after each, then
//! growing again) and holds the sender to it. It is a formula, not a measurement.

#![allow(dead_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const PACKET: f64 = 1460.0;
const PIECE: usize = 32 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct Line {
    /// There and back.
    pub delay: Duration,
    /// Bits in a second, each way. 0: as fast as it goes.
    pub bits: u64,
    /// The most a connection has on its way: what Windows and Android let a window grow to.
    pub window: usize,
    /// Lost packets, of 1.
    pub loss: f64,
}

impl Line {
    pub fn new(ms: u64, mbits: u64) -> Self {
        Self { delay: Duration::from_millis(ms), bits: mbits * 1_000_000, window: 4 * 1024 * 1024, loss: 0.0 }
    }

    pub fn losing(self, loss: f64) -> Self {
        Self { loss, ..self }
    }
}

/// How much one connection may have on its way, as CUBIC would have it.
struct Window {
    now: f64,
    most: f64,
    loss: f64,
    /// The window at the last loss, and when that was.
    was: f64,
    lost: Option<Instant>,
    /// Bytes until the next loss.
    until: f64,
    random: u64,
}

impl Window {
    fn new(line: &Line, seed: u64) -> Self {
        let most = line.window as f64;
        let now = if line.loss > 0.0 { 10.0 * PACKET } else { most };
        let mut it = Self { now, most, loss: line.loss, was: most, lost: None, until: 0.0, random: seed | 1 };
        it.until = it.next_loss();
        it
    }

    fn next_loss(&mut self) -> f64 {
        if self.loss <= 0.0 {
            return f64::INFINITY;
        }
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        let even = (self.random >> 11) as f64 / (1u64 << 53) as f64;
        -(1.0 - even).ln() / self.loss * PACKET
    }

    /// `bytes` were answered, `round` after they went.
    fn answered(&mut self, bytes: f64, round: f64) {
        self.until -= bytes;
        if self.until <= 0.0 {
            self.was = self.now;
            self.now = (self.now * 0.7).max(2.0 * PACKET);
            self.lost = Some(Instant::now());
            self.until = self.next_loss();
            return;
        }
        let Some(lost) = self.lost else {
            self.now = (self.now + bytes).min(self.most);
            return;
        };
        let was = self.was / PACKET;
        let t = lost.elapsed().as_secs_f64();
        let k = (was * 0.3 / 0.4).cbrt();
        let cubic = 0.4 * (t - k).powi(3) + was;
        let friendly = was * 0.7 + 0.53 * t / round.max(0.0005);
        self.now = self.now.max(cubic.max(friendly) * PACKET).min(self.most);
    }
}

struct Flight {
    bytes: usize,
    window: Window,
    /// When the answers come to what has arrived.
    answers: VecDeque<(Instant, usize)>,
    over: bool,
}

fn pump(mut from: TcpStream, mut to: TcpStream, line: Line, free: Arc<Mutex<Instant>>, seed: u64) {
    let half = line.delay / 2;
    let flight = Arc::new((
        Mutex::new(Flight { bytes: 0, window: Window::new(&line, seed), answers: VecDeque::new(), over: false }),
        Condvar::new(),
    ));
    let (give, take) = mpsc::channel::<(Instant, Vec<u8>)>();
    let (spare, spares) = mpsc::channel::<Vec<u8>>();
    let for_writer = flight.clone();
    let writer = std::thread::spawn(move || {
        for (at, piece) in take {
            let left = at.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                std::thread::sleep(left);
            }
            let went = to.write_all(&piece).is_ok();
            let (flight, more) = &*for_writer;
            let mut flight = flight.lock().unwrap();
            flight.answers.push_back((Instant::now() + half, piece.len()));
            flight.over |= !went;
            more.notify_one();
            if !went {
                break;
            }
            let _ = spare.send(piece);
        }
        let _ = to.shutdown(Shutdown::Write);
    });
    loop {
        let (state, more) = &*flight;
        let room = {
            let mut flight = state.lock().unwrap();
            loop {
                while flight.answers.front().is_some_and(|a| a.0 <= Instant::now()) {
                    let (_, bytes) = flight.answers.pop_front().unwrap();
                    flight.bytes -= bytes;
                    flight.window.answered(bytes as f64, line.delay.as_secs_f64());
                }
                let room = (flight.window.now as usize).saturating_sub(flight.bytes);
                if flight.over || room >= PIECE.min(flight.window.now as usize) {
                    break room;
                }
                let next = flight.answers.front().map(|a| a.0.saturating_duration_since(Instant::now()));
                flight = match next {
                    Some(next) => more.wait_timeout(flight, next.max(Duration::from_micros(50))).unwrap().0,
                    None => more.wait(flight).unwrap(),
                };
            }
        };
        let mut piece = spares.try_recv().unwrap_or_else(|_| vec![0; PIECE]);
        piece.resize(PIECE.min(room.max(1)), 0);
        let n = match from.read(&mut piece) {
            Ok(n @ 1..) if !state.lock().unwrap().over => n,
            _ => break,
        };
        piece.truncate(n);
        let at = {
            let mut free = free.lock().unwrap();
            let takes = if line.bits == 0 { 0.0 } else { n as f64 * 8.0 / line.bits as f64 };
            *free = (*free).max(Instant::now()) + Duration::from_secs_f64(takes);
            *free + half
        };
        state.lock().unwrap().bytes += n;
        if give.send((at, piece)).is_err() {
            break;
        }
    }
    drop(give);
    let _ = writer.join();
    let _ = from.shutdown(Shutdown::Both);
}

/// Where to connect to reach `port` of this machine over such a line.
pub fn over(port: u16, line: Line) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let own = listener.local_addr().unwrap().port();
    let free = [Arc::new(Mutex::new(Instant::now())), Arc::new(Mutex::new(Instant::now()))];
    std::thread::spawn(move || {
        for (i, near) in listener.incoming().enumerate() {
            let Ok(near) = near else { return };
            let Ok(far) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)) else { continue };
            let _ = (near.set_nodelay(true), far.set_nodelay(true));
            let (near2, far2) = (near.try_clone().unwrap(), far.try_clone().unwrap());
            let (up, down) = (free[0].clone(), free[1].clone());
            let seed = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(i as u64 + 1);
            std::thread::spawn(move || pump(near, far, line, up, seed));
            std::thread::spawn(move || pump(far2, near2, line, down, seed ^ 0xabcdef));
        }
    });
    own
}

/// What this thread has used.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cost {
    pub processor: Duration,
    pub allocations: u64,
    pub allocated: u64,
}

impl Cost {
    pub fn now() -> Self {
        let (allocations, allocated) = COUNT.with(Cell::get);
        Self { processor: thread_time(), allocations, allocated }
    }

    pub fn since(self, before: Cost) -> Cost {
        Cost {
            processor: self.processor.saturating_sub(before.processor),
            allocations: self.allocations - before.allocations,
            allocated: self.allocated - before.allocated,
        }
    }
}

#[cfg(windows)]
fn thread_time() -> Duration {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn GetThreadTimes(t: isize, made: *mut u64, ended: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    }
    let (mut made, mut ended, mut kernel, mut user) = (0, 0, 0, 0);
    // SAFETY: four places for a FILETIME each, and the handle of this thread itself.
    unsafe { GetThreadTimes(GetCurrentThread(), &mut made, &mut ended, &mut kernel, &mut user) };
    Duration::from_nanos((kernel + user) * 100)
}

#[cfg(not(windows))]
fn thread_time() -> Duration {
    Duration::ZERO
}

thread_local!(static COUNT: Cell<(u64, u64)> = const { Cell::new((0, 0)) });

/// Put this in place of the allocator to have [`Cost`] count: `#[global_allocator]`.
pub struct Counting;

// SAFETY: the system's own allocator, with a counter beside it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set((c.get().0 + 1, c.get().1 + layout.size() as u64)));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        System.dealloc(at, layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set((c.get().0 + 1, c.get().1 + layout.size() as u64)));
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set((c.get().0 + 1, c.get().1 + size as u64)));
        System.realloc(at, layout, size)
    }
}
