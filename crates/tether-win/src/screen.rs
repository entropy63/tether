//! Showing the screen to the phone. This runs in a second Tether process that ends
//! when the watching does, so that nothing of it stays loaded. Its output is the
//! packets of `tether_link::screen`; its input, the phone's bytes.

mod capture;
mod encode;
mod gdi;
mod graphics;
mod outputs;

use std::io::Read;
use std::sync::mpsc::{channel, TryRecvError};
use std::time::{Duration, Instant};

use tether_link::screen::{self, End, Notice, Packet, Screen, ScreenAsk, ScreenInfo, ScreenNo};
use windows::core::{Interface, Result};
use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_LITE, MF_VERSION};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorInfo, CURSORINFO, CURSOR_SHOWING};

use capture::{Capture, Method};
use encode::{Encoder, Unit, Which};
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter1, IDXGIDevice, DXGI_ERROR_UNSUPPORTED};

/// How often the pointer is looked at, whatever the frame rate.
const POINTER: Duration = Duration::from_millis(33);
/// A still picture is sent this many times more, so that it gets sharp.
const SHARPEN: u32 = 2;
const SHARPEN_GAP: Duration = Duration::from_millis(200);
/// Between two tries to see a screen that cannot be seen.
const RETRY: Duration = Duration::from_millis(500);
/// An encoder that has given nothing for this long is given up.
const PATIENCE: Duration = Duration::from_secs(2);
/// The duplication's time for its first picture when it showed nothing at the last
/// viewing. It hands one out at once when it works, so a lid opened since then is
/// still noticed.
const SECOND_CHANCE: Duration = Duration::from_millis(500);
/// Pictures given after the last change, at most, to get it out of an encoder that
/// holds some back.
const FLUSH: u32 = 8;

struct Pipeline {
    capture: Capture,
    encoder: Encoder,
    info: ScreenInfo,
    left: i32,
    top: i32,
    screen_width: u32,
    screen_height: u32,
    opened: Instant,
    /// When the encoder was first given a picture.
    fed: Option<Instant>,
    /// It has given one back.
    delivered: bool,
}

impl Pipeline {
    fn open(ask: &ScreenAsk, which: Which, method: Method) -> std::result::Result<Self, ScreenNo> {
        let all = outputs::list();
        let id = ask.screen.filter(|&id| (id as usize) < all.len()).unwrap_or(0);
        let screen = all.get(id as usize).ok_or(ScreenNo::Unavailable)?;
        let fps = u32::from(ask.fps);
        let made = || -> Result<(Capture, Encoder)> {
            let mut method = method;
            let capture = loop {
                match (Capture::new(method, screen, ask.height, fps), method.next()) {
                    // Some PCs cannot duplicate a screen at all.
                    (Err(e), Some(next)) if e.code() == DXGI_ERROR_UNSUPPORTED => method = next,
                    (made, _) => break made?,
                }
            };
            let encoder = encoder(&capture, which, ask)?;
            Ok((capture, encoder))
        };
        let (capture, encoder) = made().map_err(|e| {
            log::warn!("screen: cannot show it: {e}");
            ScreenNo::Failed
        })?;
        let (width, height) = (capture.width, capture.height);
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
            info: ScreenInfo { screens, screen: id, width, height, fps: ask.fps, shape: None, trial_left: None },
            left: screen.left,
            top: screen.top,
            screen_width: screen.width,
            screen_height: screen.height,
            opened: Instant::now(),
            fed: None,
            delivered: false,
        })
    }

    /// A look at the screen by one of the ways not tried yet.
    fn after(ask: &ScreenAsk, which: Which, mut method: Method) -> Option<Self> {
        while let Some(next) = method.next() {
            log::warn!("screen: {} shows nothing; trying {}", method.name(), next.name());
            if let Ok(new) = Self::open(ask, which, next) {
                return Some(new);
            }
            method = next;
        }
        None
    }

    /// Give up the card's encoder for Windows' own. False when there is none.
    fn without_the_card(&mut self, ask: &ScreenAsk) -> bool {
        match encoder(&self.capture, Which::Windows, ask) {
            Ok(new) => {
                log::warn!("screen: {} gave no picture; using {}", self.encoder.name, new.name);
                self.encoder = new;
                (self.opened, self.fed, self.delivered) = (Instant::now(), None, false);
                true
            }
            Err(_) => false,
        }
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

fn encoder(capture: &Capture, which: Which, ask: &ScreenAsk) -> Result<Encoder> {
    let (width, height, fps) = (capture.width, capture.height, u32::from(ask.fps));
    Encoder::new(which, &capture.device, &capture.context, width, height, fps, ask.bitrate(), &mut Vec::new())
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

/// The last argument when the first way of looking showed nothing last time.
const QUICK: &str = "quick";

/// `height fps [screen] [quick]`, as [`command_line`] gives them.
fn ask_from(args: &[String]) -> Option<ScreenAsk> {
    let ask = ScreenAsk {
        height: args.first()?.parse().ok()?,
        fps: args.get(1)?.parse().ok()?,
        screen: args.get(2).and_then(|s| s.parse().ok()),
        // Done by then, by the process that starts this one.
        shape: None,
        size: None,
        over: None,
    };
    ask.is_valid().then_some(ask)
}

/// Where a screen of [`ScreenAsk::screen`] is on the desktop now: its upper left corner.
pub fn corner(screen: Option<u32>) -> (i32, i32) {
    // The main one is always the first, and always there; no need to look.
    let id = screen.unwrap_or(0) as usize;
    if id == 0 {
        (0, 0)
    } else {
        outputs::list().get(id).map_or((0, 0), |o| (o.left, o.top))
    }
}

/// The arguments for the process that shows what `ask` asks for.
pub fn command_line(ask: &ScreenAsk, quick: bool) -> Vec<String> {
    let mut args = vec![ask.height.to_string(), ask.fps.to_string()];
    args.extend(ask.screen.map(|s| s.to_string()));
    args.extend(quick.then(|| QUICK.to_string()));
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
        Ok(()) => Pipeline::open(&ask, Which::Any, Method::Duplication),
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
    let quick = args.iter().any(|a| a == QUICK);
    i32::from(run(ask, quick, pipeline, listen, send).is_err())
}

/// The encoder and the way of looking in use at the end; an error: the other side is
/// gone.
fn run(
    ask: ScreenAsk,
    quick: bool,
    pipeline: Pipeline,
    mut listen: impl FnMut() -> std::result::Result<u8, TryRecvError>,
    mut send: impl FnMut(&Packet) -> bool,
) -> std::result::Result<String, ()> {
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
    let mut which = Which::Any;
    // The way of looking to start again with, and the one that last showed something.
    let (mut method, mut shown) = (Method::Duplication, None);
    let mut told_fallback = false;
    let mut flush = 0;
    let mut name = String::new();
    loop {
        loop {
            match listen() {
                Ok(screen::SHOWN) => credit = (credit + 1).min(ask.window()),
                Ok(screen::WANT_KEY) => want_key = true,
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(name),
            }
        }
        let now = Instant::now();
        let Some(p) = pipeline.as_mut() else {
            if now >= next_try {
                next_try = now + RETRY;
                let opened = Pipeline::open(&ask, which, method);
                if opened.is_err() {
                    method = Method::Duplication;
                }
                if let Ok(new) = opened {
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
        name = format!("{}, {}", p.encoder.name, p.capture.method.name());
        let mut units: Vec<Unit> = Vec::new();
        // The screen is gone for now; the encoder failed.
        let (mut lost, mut failed) = (false, false);
        match p.encoder.ready() {
            Ok(ready) => units = ready,
            Err(_) => failed = true,
        }
        if now >= next_frame && !failed {
            // A late round does not bring a burst after it.
            next_frame = (next_frame + interval).max(now);
            match p.capture.grab() {
                Ok(new) => changed |= new,
                Err(_) => lost = true,
            }
            let again = sharpen > 0 && now.duration_since(sent_at) >= SHARPEN_GAP;
            // An encoder may hold pictures back: the same one is given again
            // until something comes out, and a few times more for the last change.
            let held = p.encoder.tally.given > p.encoder.tally.received;
            let push = !p.delivered || (held && flush > 0);
            if !lost && credit > 0 && p.capture.seen_anything() && (changed || want_key || again || push) {
                flush = if changed || want_key { FLUSH } else { flush.saturating_sub(1) };
                p.fed.get_or_insert(now);
                let time = now.duration_since(started).as_nanos() as i64 / 100;
                let encoded =
                    p.capture.picture().and_then(|picture| p.encoder.encode(&picture, time, length, want_key));
                match encoded {
                    Ok(mut new) => units.append(&mut new),
                    Err(e) => {
                        log::warn!("screen: encoding failed: {e}");
                        failed = true;
                    }
                }
                if changed || again {
                    sharpen = if changed { SHARPEN } else { sharpen.saturating_sub(1) };
                }
                (changed, want_key, sent_at) = (false, false, now);
            }
        }
        p.delivered |= !units.is_empty();
        for unit in units {
            credit = credit.saturating_sub(1);
            send(Packet::Video { key: unit.key, data: unit.data })?;
        }
        let (seen, from) = (p.capture.seen_anything(), p.capture.method);
        if seen {
            (method, shown) = (from, Some(from));
            if from != Method::Duplication && !told_fallback {
                told_fallback = true;
                send(Packet::Notice(Notice::Fallback))?;
            }
        }
        // Nothing comes of this way of looking. An error from the duplication, or
        // from a way that has worked, is the lock screen: that one is waited out.
        let patience = if quick && from == Method::Duplication { SECOND_CHANCE } else { PATIENCE };
        let blind =
            !seen && (p.opened.elapsed() > patience || (lost && from != Method::Duplication && shown != Some(from)));
        if blind && shown.is_none() {
            // Gone before the next one starts.
            drop(pipeline.take());
            let Some(new) = Pipeline::after(&ask, which, from) else {
                log::warn!("screen: there is nothing to see");
                send(Packet::End(End::Blind))?;
                return Ok(name);
            };
            send(Packet::Info(new.info.clone()))?;
            pipeline = Some(new);
            (want_key, pointer, flush) = (true, None, 0);
            continue;
        }
        if lost || blind {
            // The lock screen, an administrator question, or the screen changed.
            // After a picture, it is looked for one way after another until it is
            // back.
            if blind {
                method = from.next().unwrap_or(Method::Duplication);
            }
            send(Packet::Notice(Notice::Hidden))?;
            pipeline = None;
            next_try = now + RETRY;
            continue;
        }
        let silent = !p.delivered && p.fed.is_some_and(|at| at.elapsed() > PATIENCE);
        if failed || silent {
            if p.encoder.hardware && p.without_the_card(&ask) {
                (which, want_key, credit) = (Which::Windows, true, ask.window());
                continue;
            }
            log::warn!("screen: no picture can be made");
            send(Packet::End(End::Failed))?;
            return Ok(name);
        }
        let wake = next_frame.min(next_pointer);
        std::thread::sleep(wake.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)));
    }
}

/// The card a D3D device is on.
fn card_of(capture: &Capture) -> String {
    let card: Result<IDXGIAdapter1> = capture
        .device
        .cast::<IDXGIDevice>()
        // SAFETY: asks which card the device is on.
        .and_then(|d| unsafe { d.GetAdapter() })
        .and_then(|a| a.cast());
    card.map_or_else(|e| format!("unknown: {e}"), |a| outputs::describe(&a))
}

fn failures(say: &mut impl FnMut(String), errors: &[(&'static str, windows::core::Error)]) {
    for (call, e) in errors {
        say(format!("  first failure of {call}: {:#010x} {}", e.code().0 as u32, e.message()));
    }
}

/// Stage 1: the screen alone, scaled, nothing encoded.
fn try_capture(capture: &mut Capture, secs: u64, say: &mut impl FnMut(String)) -> bool {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        if capture.grab().is_err() || (capture.seen_anything() && capture.picture().is_err()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(33));
    }
    let seen = &capture.seen;
    say(format!(
        "  asked {}, nothing new {}, frames {}, with a new image {}, pointer only {}, scaled {}, held back as all black {}",
        seen.tries, seen.nothing_new, seen.frames, seen.new_images, seen.pointer_only, seen.scaled, seen.black
    ));
    match seen.first {
        Some(after) => say(format!("  first picture after {} ms", after.as_millis())),
        None => say("  no picture at all".into()),
    }
    // One number for the whole picture, to tell a black one; nothing of what is on it.
    let mut lit = false;
    if capture.seen_anything() {
        match capture.picture().and_then(|picture| capture.brightness(&picture)) {
            Ok((average, _)) => {
                lit = average > 17;
                say(format!("  average brightness {average} (16 or less is black)"));
            }
            Err(e) => say(format!("  brightness could not be read: {:#010x} {}", e.code().0 as u32, e.message())),
        }
    }
    let seen = &capture.seen;
    failures(say, &seen.errors);
    let pass = lit && seen.errors.is_empty();
    say(format!("{} {}", if pass { "PASS" } else { "FAIL" }, capture.method.name()));
    pass
}

/// Stages 2 and 3: one encoder at the frame rate, given the screen as if it scrolled: a
/// still one would say little about how long a picture takes.
fn try_encoder(
    label: &str,
    which: Which,
    capture: &mut Capture,
    ask: &ScreenAsk,
    say: &mut impl FnMut(String),
) -> bool {
    let fps = u32::from(ask.fps);
    let mut refused = Vec::new();
    let made = Encoder::new(
        which,
        &capture.device,
        &capture.context,
        capture.width,
        capture.height,
        fps,
        ask.bitrate(),
        &mut refused,
    );
    for line in refused {
        say(format!("  refused: {line}"));
    }
    let Ok(mut encoder) = made else {
        say(format!("FAIL {label}: none could be set up"));
        return false;
    };
    say(format!("  {label}: {} (takes textures: {})", encoder.name, encoder.on_card()));
    let bright =
        |capture: &mut Capture| capture.picture().and_then(|picture| capture.brightness(&picture)).unwrap_or_default();
    let first_seen = bright(capture);
    let interval = Duration::from_secs(1) / fps;
    let length = interval.as_nanos() as i64 / 100;
    let begun = Instant::now();
    let (mut bytes, mut keys, mut first) = (0, 0, None);
    let (mut next, mut busy, mut longest) = (begun, Duration::ZERO, Duration::ZERO);
    for i in 0..fps * 3 {
        let from = Instant::now();
        // Also what is new on the screen, as in the app; a locked one gives nothing new.
        let _ = capture.grab();
        capture.scrolled(i * 4 % 64);
        let Ok(picture) = capture.picture() else {
            say("  no picture to give it".into());
            break;
        };
        let made = encoder.encode(&picture, i64::from(i) * length, length, i == 0).and_then(|mut units| {
            encoder.ready().map(|more| {
                units.extend(more);
                units
            })
        });
        let Ok(units) = made else { break };
        for unit in units {
            if first.is_none() {
                let (kinds, level) = (kinds(&unit.data), level(&unit.data));
                first = Some((encoder.tally.given, begun.elapsed().as_millis(), unit.key, kinds, level));
            }
            bytes += unit.data.len();
            keys += u32::from(unit.key);
        }
        (busy, longest) = (busy + from.elapsed(), longest.max(from.elapsed()));
        next = (next + interval).max(Instant::now());
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    let took = begun.elapsed().as_secs_f64();
    capture.scrolled(0);
    say(format!(
        "  average and highest brightness of the first picture {first_seen:?}, of the last {:?}",
        bright(capture)
    ));
    let t = &encoder.tally;
    say(format!(
        "  given {}, received {}, need-input events {}, have-output events {}, stream changes {}, need-more answers {}, other events {}",
        t.given, t.received, t.need_input, t.have_output, t.stream_changes, t.need_more, t.other_events
    ));
    failures(say, &t.errors);
    say(format!(
        "  {:.1} pictures a second; each took {:.1} ms, the longest {:.1} ms",
        f64::from(t.received) / took,
        busy.as_secs_f64() * 1000.0 / f64::from(t.given.max(1)),
        longest.as_secs_f64() * 1000.0
    ));
    if let Some((given, ms, key, kinds, level)) = &first {
        say(format!(
            "  first picture after {given} given, {ms} ms: key {key}, Annex B kinds {kinds:?}, H.264 level {level:?}"
        ));
    }
    say(format!("  {bytes} bytes, {keys} key pictures"));
    let whole = first.as_ref().is_some_and(|f| f.2 && f.3.contains(&7));
    let pass = whole && t.errors.is_empty();
    say(format!("{} {label}", if pass { "PASS" } else { "FAIL" }));
    pass
}

/// The size of the picture the capture gets of the screen at that corner of the desktop, for
/// the trial of the monitor in the phone's shape. It looks once and keeps nothing.
pub fn seen_size(at: (i32, i32)) -> std::result::Result<(u32, u32), String> {
    let screen = outputs::list().into_iter().find(|o| (o.left, o.top) == at).ok_or("no screen there")?;
    let capture = Capture::new(Method::Duplication, &screen, u16::MAX, 30).map_err(|e| e.message())?;
    if capture.seen_anything() {
        Ok((capture.width, capture.height))
    } else {
        Err("no picture came".into())
    }
}

/// How bright the main screen is to each way of looking at it, for the trial of the black screens:
/// 16 is black. It looks for a moment and keeps nothing.
pub fn seen_brightness() -> Vec<(&'static str, std::result::Result<u8, String>)> {
    let look = |method: Method| {
        let all = outputs::list();
        let screen = all.first().ok_or("no screen there")?;
        let mut capture = Capture::new(method, screen, 720, 30).map_err(|e| e.message())?;
        let until = Instant::now() + SECOND_CHANCE;
        while Instant::now() < until && capture.grab().is_ok() {
            std::thread::sleep(POINTER);
        }
        if !capture.seen_anything() {
            return Err("no picture came".to_string());
        }
        let seen = capture.picture().and_then(|picture| capture.brightness(&picture));
        seen.map(|(average, _)| average).map_err(|e| e.message())
    };
    Method::ALL.into_iter().map(|method| (method.name(), look(method))).collect()
}

/// For trying it on a PC without Tether: each stage by itself, then the whole way
/// as the app goes, to nobody. Nothing is written anywhere. `bare`: without the way of
/// looking that draws a border on the screen.
pub fn probe(height: u16, fps: u8, bare: bool, say: &mut impl FnMut(String)) -> i32 {
    let ask = ScreenAsk { screen: None, height, fps, shape: None, size: None, over: None };
    if let Err(e) = prepare() {
        say(format!("FAIL start: {e}"));
        return 1;
    }
    for (i, a) in outputs::adapters().iter().enumerate() {
        say(format!("card {i}: {}", outputs::describe(a)));
    }
    let all = outputs::list();
    for (i, o) in all.iter().enumerate() {
        let on = outputs::describe(&o.adapter);
        say(format!("screen {i}: {} {}x{} at {},{}, on {on}", o.name, o.width, o.height, o.left, o.top));
    }
    for name in encode::card_encoders() {
        say(format!("card encoder listed: {name}"));
    }
    let Some(screen) = all.first() else {
        say("FAIL: no screen".into());
        return 1;
    };
    say(format!("video: at most {height} lines at {fps} fps and {} bit/s", ask.bitrate()));
    // Each way of looking by itself. Only one is open at a time: a process may
    // duplicate a screen only once.
    let mut good = None;
    for method in Method::ALL.into_iter().filter(|m| !(bare && *m == Method::Graphics)) {
        say(format!("way: {}", method.name()));
        match Capture::new(method, screen, height, u32::from(fps)) {
            Ok(mut capture) => {
                say(format!("  D3D device on {}", card_of(&capture)));
                say(format!("  pictures of {}x{}", capture.width, capture.height));
                if try_capture(&mut capture, 3, say) && good.is_none() {
                    good = Some(method);
                }
            }
            Err(e) => say(format!("FAIL {}: cannot start: {:#010x} {}", method.name(), e.code().0 as u32, e.message())),
        }
    }
    let mut encoded = false;
    if let Some(method) = good {
        say(format!("encoders, fed by {}", method.name()));
        match Capture::new(method, screen, height, u32::from(fps)) {
            Ok(mut capture) => {
                // A first picture to give them.
                let until = Instant::now() + PATIENCE;
                while !capture.seen_anything() && Instant::now() < until && capture.grab().is_ok() {
                    std::thread::sleep(Duration::from_millis(33));
                }
                let card = try_encoder("card encoder", Which::Card, &mut capture, &ask, say);
                let own = try_encoder("Windows encoder", Which::Windows, &mut capture, &ask, say);
                encoded = card || own;
            }
            Err(e) => say(format!("FAIL encoders: {} would not start again: {}", method.name(), e.message())),
        }
    } else {
        say("no way of looking gave a picture, so the encoders were not tried".into());
    }

    if bare && good != Some(Method::Duplication) {
        // The next way it would try is the one with the border.
        say("the whole way was not tried".into());
        return 1;
    }
    say("whole way, as the app goes".into());
    let pipeline = match Pipeline::open(&ask, Which::Any, Method::Duplication) {
        Ok(p) => p,
        Err(why) => {
            say(format!("FAIL whole way: open: {why:?}"));
            return 1;
        }
    };
    let until = Instant::now() + Duration::from_secs(10);
    let (mut pictures, mut keys, mut bytes, mut pointers, mut hidden, mut first) = (0, 0, 0usize, 0, 0, None);
    let mut gave_up = false;
    let begun = Instant::now();
    // Every picture is "shown" at once.
    let owed = std::cell::Cell::new(0);
    let listen = || {
        if Instant::now() >= until {
            return Err(TryRecvError::Disconnected);
        }
        if owed.get() > 0 {
            owed.set(owed.get() - 1);
            return Ok(screen::SHOWN);
        }
        Err(TryRecvError::Empty)
    };
    let used = run(ask, false, pipeline, listen, |packet| {
        match packet {
            Packet::Video { key, data } => {
                first.get_or_insert_with(|| begun.elapsed());
                pictures += 1;
                keys += usize::from(*key);
                bytes += data.len();
                owed.set(owed.get() + 1);
            }
            Packet::Pointer(_) => pointers += 1,
            Packet::Notice(Notice::Hidden) => hidden += 1,
            Packet::End(_) => gave_up = true,
            _ => {}
        }
        true
    });
    say(format!("  used at the end: {}", used.unwrap_or_default()));
    say(format!("  pictures {pictures} ({keys} key), {bytes} bytes, first after {first:?}"));
    say(format!("  pointer moves {pointers}, times hidden {hidden}, gave up: {gave_up}"));
    let whole = pictures > 0 && keys > 0 && !gave_up;
    say(format!("{} whole way", if whole { "PASS" } else { "FAIL" }));
    i32::from(!(good.is_some() && encoded && whole))
}

/// The kinds of the parts of an H.264 picture: a first one needs 7, 8 and 5.
fn kinds(data: &[u8]) -> Vec<u8> {
    data.windows(4).filter(|w| w[..3] == [0, 0, 1]).map(|w| w[3] & 0x1f).take(8).collect()
}

/// Ten times the H.264 level the stream says it has, such as 51.
fn level(data: &[u8]) -> Option<u8> {
    let at = data.windows(4).position(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 7)?;
    data.get(at + 6).copied()
}
