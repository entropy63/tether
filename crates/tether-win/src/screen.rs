//! Showing the screen to the phone. This runs in a second Tether process that ends
//! when the watching does, so that nothing of it stays loaded. Its output is the
//! packets of `tether_link::screen`; its input, the phone's bytes.

mod capture;
mod encode;
mod outputs;

use std::io::{Read, Write};
use std::sync::mpsc::{channel, TryRecvError};
use std::time::{Duration, Instant};

use tether_link::screen::{self, Notice, Packet, Screen, ScreenAsk, ScreenInfo, ScreenNo};
use windows::core::Result;
use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_LITE, MF_VERSION};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorInfo, CURSORINFO, CURSOR_SHOWING};

use capture::Capture;
use encode::{Encoder, Unit};
use outputs::Output;

/// How often the pointer is looked at, whatever the frame rate.
const POINTER: Duration = Duration::from_millis(33);
/// A still picture is sent this many times more, so that it gets sharp.
const SHARPEN: u32 = 2;
const SHARPEN_GAP: Duration = Duration::from_millis(200);
/// Between two tries to see a screen that cannot be seen.
const RETRY: Duration = Duration::from_millis(500);

struct Pipeline {
    capture: Capture,
    encoder: Encoder,
    info: ScreenInfo,
    left: i32,
    top: i32,
    screen_width: u32,
    screen_height: u32,
}

/// The pictures keep the screen's shape and are never larger than it.
fn size(screen: &Output, height: u16) -> (u32, u32) {
    // For a screen on its side, the number asked for is its shorter side.
    let short = screen.width.min(screen.height).max(1);
    let to = u32::from(height).min(short);
    let scale = |side: u32| (u64::from(side) * u64::from(to) / u64::from(short)) as u32 & !1;
    (scale(screen.width).max(2), scale(screen.height).max(2))
}

impl Pipeline {
    fn open(ask: &ScreenAsk) -> std::result::Result<Self, ScreenNo> {
        let all = outputs::list();
        let id = ask.screen.filter(|&id| (id as usize) < all.len()).unwrap_or(0);
        let screen = all.get(id as usize).ok_or(ScreenNo::Unavailable)?;
        let (width, height) = size(screen, ask.height);
        let fps = u32::from(ask.fps);
        let made = || -> Result<(Capture, Encoder)> {
            let capture = Capture::new(screen, width, height, fps)?;
            let encoder = Encoder::new(&capture.device, &capture.context, width, height, fps, ask.bitrate())?;
            Ok((capture, encoder))
        };
        let (capture, encoder) = made().map_err(|e| {
            log::warn!("screen: cannot show it: {e}");
            ScreenNo::Failed
        })?;
        let screens = all
            .iter()
            .enumerate()
            .map(|(i, o)| Screen {
                id: i as u32,
                name: o.name.clone(),
                width: o.width,
                height: o.height,
                primary: o.primary(),
                x: o.left,
                y: o.top,
            })
            .collect();
        Ok(Self {
            capture,
            encoder,
            info: ScreenInfo { screens, screen: id, width, height, fps: ask.fps },
            left: screen.left,
            top: screen.top,
            screen_width: screen.width,
            screen_height: screen.height,
        })
    }

    /// Where the pointer is on this screen, in 65535ths.
    fn pointer(&self) -> Option<(u16, u16)> {
        let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        // SAFETY: the size is set, as the call requires.
        unsafe { GetCursorInfo(&mut info).ok()? };
        if info.flags.0 & CURSOR_SHOWING.0 == 0 {
            return None;
        }
        let (x, y) = (info.ptScreenPos.x - self.left, info.ptScreenPos.y - self.top);
        let part = |v: i32, of: u32| {
            (v >= 0 && (v as u32) < of).then(|| (u64::from(v as u32) * 65535 / u64::from(of.max(2) - 1)) as u16)
        };
        Some((part(x, self.screen_width)?, part(y, self.screen_height)?))
    }
}

/// Once for the process.
fn prepare() -> Result<()> {
    // SAFETY: first calls of the process, before any window or COM object.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_LITE)
    }
}

/// `height fps [screen]`, as [`command_line`] gives them.
fn ask_from(args: &[String]) -> Option<ScreenAsk> {
    let ask = ScreenAsk {
        height: args.first()?.parse().ok()?,
        fps: args.get(1)?.parse().ok()?,
        screen: args.get(2).and_then(|s| s.parse().ok()),
    };
    ask.is_valid().then_some(ask)
}

/// The arguments for the process that shows what `ask` asks for.
pub fn command_line(ask: &ScreenAsk) -> Vec<String> {
    let mut args = vec![ask.height.to_string(), ask.fps.to_string()];
    args.extend(ask.screen.map(|s| s.to_string()));
    args
}

/// Run as the screen process until the input closes or the output breaks.
pub fn serve_screen(args: &[String]) -> i32 {
    let mut out = std::io::stdout().lock();
    let mut send = move |packet: &Packet| packet.write(&mut out).is_ok();
    let Some(ask) = ask_from(args) else {
        send(&Packet::No(ScreenNo::Unavailable));
        return 1;
    };
    let pipeline = match prepare() {
        Ok(()) => Pipeline::open(&ask),
        Err(_) => Err(ScreenNo::Failed),
    };
    let pipeline = match pipeline {
        Ok(p) => p,
        Err(why) => {
            send(&Packet::No(why));
            return 1;
        }
    };
    let (sender, told) = channel();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut byte = [0];
        while input.read_exact(&mut byte).is_ok() {
            if sender.send(byte[0]).is_err() {
                break;
            }
        }
    });
    let listen = move || told.try_recv();
    i32::from(run(ask, pipeline, listen, send).is_err())
}

/// An error: the other side is gone.
fn run(
    ask: ScreenAsk,
    pipeline: Pipeline,
    mut listen: impl FnMut() -> std::result::Result<u8, TryRecvError>,
    mut send: impl FnMut(&Packet) -> bool,
) -> std::result::Result<(), ()> {
    let mut send = move |p: Packet| if send(&p) { Ok(()) } else { Err(()) };
    send(Packet::Info(pipeline.info.clone()))?;
    let interval = Duration::from_secs(1) / u32::from(ask.fps);
    let length = interval.as_nanos() as i64 / 100;
    let started = Instant::now();
    let mut pipeline = Some(pipeline);
    let mut credit = ask.window();
    // The phone has nothing to start from yet.
    let mut want_key = true;
    let (mut changed, mut sharpen) = (false, 0);
    let (mut next_frame, mut next_pointer, mut next_try) = (started, started, started);
    let mut sent_at = started;
    let mut pointer = None;
    loop {
        loop {
            match listen() {
                Ok(screen::SHOWN) => credit = (credit + 1).min(ask.window()),
                Ok(screen::WANT_KEY) => want_key = true,
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        let now = Instant::now();
        let Some(p) = pipeline.as_mut() else {
            if now >= next_try {
                next_try = now + RETRY;
                if let Ok(new) = Pipeline::open(&ask) {
                    send(Packet::Notice(Notice::Visible))?;
                    send(Packet::Info(new.info.clone()))?;
                    pipeline = Some(new);
                    (want_key, pointer) = (true, None);
                }
            }
            std::thread::sleep(Duration::from_millis(30));
            continue;
        };
        if now >= next_pointer {
            next_pointer = now + POINTER;
            let at = p.pointer();
            if at != pointer {
                pointer = at;
                send(Packet::Pointer(at))?;
            }
        }
        let mut units: Vec<Unit> = Vec::new();
        let mut lost = false;
        match p.encoder.ready() {
            Ok(ready) => units = ready,
            Err(_) => lost = true,
        }
        if now >= next_frame && !lost {
            // A late round does not bring a burst after it.
            next_frame = (next_frame + interval).max(now);
            match p.capture.grab() {
                Ok(new) => changed |= new,
                Err(_) => lost = true,
            }
            let again = sharpen > 0 && now.duration_since(sent_at) >= SHARPEN_GAP;
            if !lost && credit > 0 && p.capture.seen_anything() && (changed || want_key || again) {
                let time = now.duration_since(started).as_nanos() as i64 / 100;
                let encoded =
                    p.capture.picture().and_then(|picture| p.encoder.encode(&picture, time, length, want_key));
                match encoded {
                    Ok(mut new) => units.append(&mut new),
                    Err(e) => {
                        log::warn!("screen: encoding failed: {e}");
                        lost = true;
                    }
                }
                sharpen = if changed { SHARPEN } else { sharpen.saturating_sub(1) };
                (changed, want_key, sent_at) = (false, false, now);
            }
        }
        for unit in units {
            credit = credit.saturating_sub(1);
            send(Packet::Video { key: unit.key, data: unit.data })?;
        }
        if lost {
            // The lock screen, an administrator question, or the screen changed.
            send(Packet::Notice(Notice::Hidden))?;
            pipeline = None;
            next_try = now + RETRY;
            continue;
        }
        let wake = next_frame.min(next_pointer);
        std::thread::sleep(wake.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)));
    }
}

/// For trying it on a PC without Tether: show the screen to nobody for `secs`
/// seconds, keep the video, and say what happened.
pub fn probe(height: u16, fps: u8, secs: u64, video: &mut impl Write, say: &mut impl FnMut(String)) -> i32 {
    let ask = ScreenAsk { screen: None, height, fps };
    if let Err(e) = prepare() {
        say(format!("FAIL start: {e}"));
        return 1;
    }
    for (i, o) in outputs::list().iter().enumerate() {
        say(format!("screen {i}: {} {}x{} at {},{}", o.name, o.width, o.height, o.left, o.top));
    }
    let pipeline = match Pipeline::open(&ask) {
        Ok(p) => p,
        Err(why) => {
            say(format!("FAIL open: {why:?}"));
            return 1;
        }
    };
    say(format!("encoder: {} (textures: {})", pipeline.encoder.name, pipeline.encoder.on_card()));
    say(format!("video: {}x{} at {} fps, at most {} bit/s", pipeline.info.width, pipeline.info.height, fps, ask.bitrate()));
    let until = Instant::now() + Duration::from_secs(secs);
    let (mut pictures, mut keys, mut bytes, mut pointers, mut hidden, mut first) = (0, 0, 0usize, 0, 0, None);
    let begun = Instant::now();
    // Every picture is "shown" at once.
    let mut owed = 0;
    let owed_cell = std::cell::Cell::new(0);
    let listen = || {
        if Instant::now() >= until {
            return Err(TryRecvError::Disconnected);
        }
        if owed_cell.get() > 0 {
            owed_cell.set(owed_cell.get() - 1);
            return Ok(screen::SHOWN);
        }
        Err(TryRecvError::Empty)
    };
    let _ = run(ask, pipeline, listen, |packet| {
        match packet {
            Packet::Video { key, data } => {
                first.get_or_insert_with(|| begun.elapsed());
                if pictures == 0 {
                    say(format!("first picture: key {key}, Annex B kinds {:?}", kinds(data)));
                }
                pictures += 1;
                keys += usize::from(*key);
                bytes += data.len();
                owed += 1;
                owed_cell.set(owed_cell.get() + 1);
                let _ = video.write_all(data);
            }
            Packet::Pointer(_) => pointers += 1,
            Packet::Notice(Notice::Hidden) => hidden += 1,
            _ => {}
        }
        true
    });
    say(format!("pictures: {pictures} ({keys} key), {bytes} bytes, first after {first:?}"));
    say(format!("pointer moves: {pointers}, times hidden: {hidden}"));
    i32::from(pictures == 0 || keys == 0)
}

/// The kinds of the parts of an H.264 picture: a first one needs 7, 8 and 5.
fn kinds(data: &[u8]) -> Vec<u8> {
    data.windows(4).filter(|w| w[..3] == [0, 0, 1]).map(|w| w[3] & 0x1f).take(8).collect()
}
