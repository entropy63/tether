//! Tether's end of the second process, see [`super::child`].

use std::collections::VecDeque;
use std::io::{self, Write};
use std::os::windows::io::{AsHandle, AsRawHandle, IntoRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_frames::Say;
use tether_link::camera::Packet;
use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, HANDLE};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess, CREATE_NO_WINDOW};

use super::child::{begins, hear};
use super::pipe::Used;
use super::preview;
use super::wire::{Order, KEY_PLEASE, PREVIEW};

/// Pictures that wait here at most, and how long one waits for room. The phone hears of a picture
/// only when it is in, so it sends fewer if this PC is slow.
const WAITING: usize = 4;
const PATIENCE: Duration = Duration::from_secs(1);

/// A preview is asked for so much after the last one, at the soonest,
const PACE: Duration = Duration::from_millis(100);
/// and waited for so long.
const NO_NEWS: Duration = Duration::from_secs(1);

/// Of the second process: see [`Child::start`].
pub type Asks = Box<dyn Fn() + Send>;
pub type Ended = Box<dyn FnOnce(bool, Duration) + Send>;

/// The second process of one app. Dropping it ends it.
pub struct Child {
    line: Arc<Line>,
    seen: Arc<Seen>,
}

/// What came for the popup. Only the last one is kept, and only here.
#[derive(Default)]
struct Seen {
    last: Mutex<Preview>,
    came: Condvar,
}

#[derive(Default)]
struct Preview {
    /// 0: none came yet.
    number: u32,
    jpeg: Vec<u8>,
    at: Option<Instant>,
    /// The second process has gone.
    over: bool,
}

impl Seen {
    fn last(&self) -> MutexGuard<'_, Preview> {
        self.last.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn change(&self, what: impl FnOnce(&mut Preview)) {
        what(&mut self.last());
        self.came.notify_all();
    }
}

struct Line {
    orders: Mutex<Orders>,
    changed: Condvar,
    process: OwnedHandle,
}

#[derive(Default)]
struct Orders {
    all: VecDeque<Vec<u8>>,
    /// How many of them are pictures. The others are few and small.
    pictures: usize,
    closed: bool,
}

impl Child {
    /// `command`: this program, so that it calls [`super::serve_camera`]. `asks`: it needs a picture
    /// that stands on its own. `ended`: it has gone, after so long; `true`: as it should, because the
    /// app let go. Both come from threads of their own.
    pub fn start(mut command: Command, used: Used, asks: Asks, ended: Ended) -> io::Result<Child> {
        let begun = Instant::now();
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.creation_flags(CREATE_NO_WINDOW.0).spawn()?;
        let (input, output) = (child.stdin.take(), child.stdout.take());
        let (Some(mut input), Some(mut output)) = (input, output) else { return Err(io::ErrorKind::BrokenPipe.into()) };
        let process = child.as_handle().try_clone_to_owned()?;
        let line = Arc::new(Line { orders: Mutex::default(), changed: Condvar::new(), process });
        // From here on it ends whatever happens.
        let seen = Arc::new(Seen::default());
        let this = Child { line: line.clone(), seen: seen.clone() };
        let pipe = give(used.pipe, &line.process)?;
        line.put(Order::Start { pipe, ask: used.ask }.to_bytes(), false);
        std::thread::Builder::new().name("camera-to".into()).spawn(move || {
            while let Some(order) = line.next() {
                if input.write_all(&order).is_err() {
                    line.close();
                }
            }
        })?;
        std::thread::Builder::new().name("camera-from".into()).spawn(move || {
            if begins(&mut output).is_ok() {
                while let Ok((kind, body)) = hear(&mut output, preview::MOST) {
                    match kind {
                        KEY_PLEASE => asks(),
                        PREVIEW => seen.change(|last| {
                            let number = last.number.wrapping_add(1).max(1);
                            *last = Preview { number, jpeg: body, at: Some(Instant::now()), over: false };
                        }),
                        _ => {}
                    }
                }
            }
            seen.change(|last| last.over = true);
            let well = child.wait().is_ok_and(|code| code.success());
            ended(well, begun.elapsed());
        })?;
        Ok(this)
    }

    pub fn look(&self, turn: u8) {
        self.line.put(Packet::Look { turn, front: false, warm: 0 }.to_bytes(), false);
    }

    /// Words in place of the video, or the video.
    pub fn show(&self, say: Option<Say>) {
        self.line.put(Order::Say(say).to_bytes(), false);
    }

    /// What the app gets, small, and its number: a newer one than `after`, or for 0 the one that is
    /// there now. Waits for it. `None`: nothing new for a second. At most ten a second are made,
    /// and none that nobody asks for.
    pub fn preview(&self, after: u32) -> Option<(u32, Vec<u8>)> {
        let given = |last: &Preview| Some((last.number, last.jpeg.clone()));
        let (had, at) = {
            let last = self.seen.last();
            if after != 0 && last.number != 0 && last.number != after {
                return given(&last);
            }
            (last.number, last.at)
        };
        if let Some(at) = at {
            std::thread::sleep((at + PACE).saturating_duration_since(Instant::now()));
        }
        self.line.put(Order::Peek { again: after == 0 }.to_bytes(), false);
        let old = |last: &mut Preview| last.number == had && !last.over;
        let waited = self.seen.came.wait_timeout_while(self.seen.last(), NO_NEWS, old);
        let last = waited.unwrap_or_else(|p| p.into_inner()).0;
        (last.number != had).then(|| given(&last)).flatten()
    }

    /// May wait a moment for room. One that takes nothing for a second is ended.
    pub fn picture(&self, key: bool, data: &[u8]) {
        if !self.line.put(Packet::Picture { key, data: data.to_vec() }.to_bytes(), true) {
            self.line.end();
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.line.end();
    }
}

/// The pipe becomes one of that process, and only of that one: so it closes with it.
fn give(pipe: OwnedHandle, process: &OwnedHandle) -> io::Result<u64> {
    let mut given = HANDLE::default();
    // SAFETY: both processes are there; Windows closes our handle in any case, so it is not ours
    // any more.
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            HANDLE(pipe.into_raw_handle()),
            HANDLE(process.as_raw_handle()),
            &mut given,
            0,
            false,
            DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE,
        )?;
    }
    Ok(given.0 as usize as u64)
}

impl Line {
    fn orders(&self) -> MutexGuard<'_, Orders> {
        self.orders.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `false`: there was no room for a picture.
    fn put(&self, order: Vec<u8>, picture: bool) -> bool {
        let mut orders = self.orders();
        if picture {
            let full = |orders: &mut Orders| orders.pictures >= WAITING && !orders.closed;
            let waited = self.changed.wait_timeout_while(orders, PATIENCE, full);
            orders = waited.unwrap_or_else(|p| p.into_inner()).0;
            if orders.pictures >= WAITING && !orders.closed {
                return false;
            }
            orders.pictures += 1;
        }
        if !orders.closed {
            orders.all.push_back(order);
            self.changed.notify_all();
        }
        true
    }

    fn next(&self) -> Option<Vec<u8>> {
        let empty = |orders: &mut Orders| orders.all.is_empty() && !orders.closed;
        let mut orders = self.changed.wait_while(self.orders(), empty).unwrap_or_else(|p| p.into_inner());
        if orders.closed {
            return None;
        }
        let order = orders.all.pop_front()?;
        if matches!(order.get(4), Some(1 | 2)) {
            orders.pictures -= 1;
        }
        self.changed.notify_all();
        Some(order)
    }

    fn close(&self) {
        let mut orders = self.orders();
        orders.closed = true;
        orders.all.clear();
        self.changed.notify_all();
    }

    fn end(&self) {
        self.close();
        // SAFETY: a process of our own, which may have ended already.
        let _ = unsafe { TerminateProcess(HANDLE(self.process.as_raw_handle()), 1) };
    }
}
