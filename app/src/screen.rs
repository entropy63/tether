//! "Let the phone see this screen": the switch, the second process that captures,
//! and the bar with Stop that is up for as long as anything is being sent.

use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tether_control::shape::{Lease, Told};
use tether_link::screen::{ChildSource, End, Notice, Packet, ScreenAsk, ScreenInfo, ScreenNo, ScreenSource, ShapeNow};

use crate::{phones, shape, theme};

/// Starts the program as the screen process.
pub const FLAG: &str = "--show-screen";
pub const BAR: &str = "screenbar";
const BAR_WIDTH: f64 = 340.0;
/// With "Put the screen back" on it.
const BAR_WIDE: f64 = 500.0;
/// And with the size a phone has set.
const BAR_SIZE: f64 = 590.0;
/// And with the name of the screen that has it.
const BAR_NAMED: f64 = 740.0;
/// With what Windows did not put back, in two lines.
const BAR_NOTE: f64 = 640.0;
/// The same with "Put the screen back".
const BAR_STUCK: f64 = 790.0;
const BAR_HEIGHT: f64 = 48.0;
const BAR_HIGH: f64 = 64.0;

/// The switch, as saved. Off until the person turns it on.
static ALLOWED: AtomicBool = AtomicBool::new(false);
static VIEWERS: AtomicUsize = AtomicUsize::new(0);
/// The last viewing had to look at the screen another way than the first.
static FELL_BACK: AtomicBool = AtomicBool::new(false);
/// How the monitors are. Not back as they were, or not all of it: the bar is there for that
/// too, whether a phone watches or not.
static TOLD: Mutex<Told> = Mutex::new(Told::Own);
static LEFT: Mutex<Option<String>> = Mutex::new(None);
/// The screen that has the size a phone set, if there are more than one.
static SET_ON: Mutex<Option<String>> = Mutex::new(None);
/// Windows has said that the screens changed, and someone is about to look.
static LOOKING: AtomicBool = AtomicBool::new(false);
/// Hears Windows while a monitor that is away is waited for, and there may be no bar.
#[cfg(windows)]
static HEARS: Mutex<Option<tether_control::screens::Listener>> = Mutex::new(None);
/// For [`changed`], which Windows calls with nothing.
static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn allowed() -> bool {
    ALLOWED.load(Ordering::SeqCst)
}

pub fn set_allowed(on: bool) {
    ALLOWED.store(on, Ordering::SeqCst);
}

pub fn open(app: &AppHandle, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
    if !allowed() {
        return Err(ScreenNo::Off);
    }
    let exe = std::env::current_exe().map_err(|_| ScreenNo::Failed)?;
    // First, so that the capture starts with the size it is to have.
    let (outcome, lease) = shape::take(app, ask);
    let mut command = Command::new(exe);
    command.arg(FLAG);
    #[cfg(windows)]
    command.args(tether_win::screen::command_line(ask, FELL_BACK.swap(false, Ordering::SeqCst)));
    #[cfg(not(windows))]
    let _ = ask;
    let source = ChildSource::start(command)?;
    let shape = Shape { outcome, lease };
    if VIEWERS.fetch_add(1, Ordering::SeqCst) == 0 {
        show_bar(app);
    }
    log::info!("screen: the phone is watching");
    Ok(Box::new(Watched { source, shape, app: app.clone() }))
}

/// What came of the phone's wish for its shape.
struct Shape {
    outcome: Option<ShapeNow>,
    lease: Option<Lease>,
}

impl Shape {
    /// With a lease, what is so now: the monitor may be back by itself, or by someone here.
    fn now(&self) -> Option<ShapeNow> {
        self.lease.as_ref().map_or(self.outcome, Lease::shape)
    }

    fn told(&self, info: ScreenInfo) -> ScreenInfo {
        ScreenInfo { shape: self.now(), trial_left: self.lease.as_ref().and_then(Lease::trial_left), ..info }
    }
}

struct Watched {
    source: ChildSource,
    shape: Shape,
    app: AppHandle,
}

impl ScreenSource for Watched {
    fn info(&self) -> ScreenInfo {
        self.shape.told(self.source.info())
    }

    fn next(&mut self, wait: Duration) -> Option<Packet> {
        if !allowed() {
            return Some(Packet::End(End::Stopped));
        }
        match self.source.next(wait) {
            Some(Packet::Notice(Notice::Fallback)) => {
                FELL_BACK.store(true, Ordering::SeqCst);
                None
            }
            // The screen has changed.
            Some(Packet::Info(info)) => {
                if let Some(lease) = &self.shape.lease {
                    lease.look();
                }
                Some(Packet::Info(self.shape.told(info)))
            }
            packet => packet,
        }
    }

    fn told(&mut self, byte: u8) {
        self.source.told(byte);
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        log::info!("screen: the phone stopped watching");
        if VIEWERS.fetch_sub(1, Ordering::SeqCst) == 1 {
            bar_is(&self.app);
        }
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|p| p.into_inner())
}

/// A monitor has the phone's shape or another size, or is not back as it was.
pub fn shaped() -> bool {
    *lock(&TOLD) != Told::Own
}

/// It is not back, and Tether can try again.
pub fn stuck() -> bool {
    *lock(&TOLD) == Told::Stuck
}

/// The size a phone has set.
pub fn size() -> Option<(i32, i32)> {
    match *lock(&TOLD) {
        Told::Sized(width, height) => Some((width, height)),
        _ => None,
    }
}

/// And on which screen, if there are more than one.
pub fn set_on() -> Option<String> {
    lock(&SET_ON).clone()
}

/// The screens are not back as they were, in words.
pub fn note() -> Option<String> {
    let plain = || stuck().then(|| "The screen is not as it was before".to_string());
    lock(&LEFT).clone().or_else(plain)
}

pub fn watched() -> bool {
    VIEWERS.load(Ordering::SeqCst) > 0
}

/// How the monitors are has changed.
pub fn shape_is(app: &AppHandle, told: Told) {
    *lock(&TOLD) = told;
    *lock(&LEFT) = shape::leftover(app);
    *lock(&SET_ON) = shape::set_on(app);
    let app = app.clone();
    // Whoever says so must not wait for the window.
    std::thread::spawn(move || {
        #[cfg(windows)]
        listen(&app);
        bar_is(&app);
        phones::changed(&app);
    });
}

fn wants_bar() -> bool {
    watched() || note().is_some()
}

/// Listen for a monitor that is away, for as long as one is.
#[cfg(windows)]
pub fn listen(app: &AppHandle) {
    let mut hears = lock(&HEARS);
    if !shape::waits(app) {
        *hears = None;
    } else if hears.is_none() {
        let _ = APP.set(app.clone());
        *hears = tether_control::screens::listen(changed);
    }
}

/// Windows says that a screen has changed: what was left over may be right by now, or a monitor
/// there again.
#[cfg(windows)]
fn changed() {
    // It says so several times for one change, and before it is done with it.
    let nothing = || lock(&LEFT).is_none() && !APP.get().is_some_and(shape::waits);
    if nothing() || LOOKING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(700));
        LOOKING.store(false, Ordering::SeqCst);
        if let Some(app) = APP.get() {
            shape::look_again(app);
        }
    });
}

/// Have the bar there if it is needed, and as it is to be.
fn bar_is(app: &AppHandle) {
    match app.get_webview_window(BAR) {
        Some(bar) if wants_bar() => {
            place(&bar);
            let _ = bar.eval("window.look()");
        }
        Some(bar) => {
            let _ = bar.destroy();
        }
        None if wants_bar() => show_bar(app),
        None => {}
    }
}

/// In the middle of the top of the main screen, as wide as its words need.
fn place(bar: &WebviewWindow) {
    let noted = !watched() && lock(&LEFT).is_some();
    let wide = match size() {
        _ if noted && stuck() => BAR_STUCK,
        // The buttons are the same, and the words are fewer.
        _ if noted || (stuck() && !watched()) => BAR_NOTE,
        Some(_) if set_on().is_some() => BAR_NAMED,
        Some(_) => BAR_SIZE,
        None if shaped() => BAR_WIDE,
        None => BAR_WIDTH,
    };
    let _ = bar.set_size(LogicalSize::new(wide, if noted { BAR_HIGH } else { BAR_HEIGHT }));
    if let Ok(Some(monitor)) = bar.primary_monitor() {
        let width = (wide * monitor.scale_factor()) as i32;
        let x = monitor.position().x + (monitor.size().width as i32 - width) / 2;
        let _ = bar.set_position(PhysicalPosition::new(x, monitor.position().y + 8));
    }
}

/// At the top of the main screen, above everything, and not part of the picture
/// the phone gets.
fn show_bar(app: &AppHandle) {
    let app = app.clone();
    // Not from the link's thread: building a window waits for the main one.
    std::thread::spawn(move || {
        if app.get_webview_window(BAR).is_some() {
            return;
        }
        let built = WebviewWindowBuilder::new(&app, BAR, WebviewUrl::App("screenbar.html".into()))
            .initialization_script(theme::page_start(&app))
            .on_page_load(theme::page_loaded)
            .title("Tether screen sharing")
            .inner_size(BAR_WIDTH, BAR_HEIGHT)
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .closable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .focused(false)
            .content_protected(true)
            .visible(false)
            .build();
        match built {
            Ok(bar) => {
                place(&bar);
                #[cfg(windows)]
                {
                    let _ = APP.set(app.clone());
                    let of = bar.clone();
                    let _ = bar.run_on_main_thread(move || {
                        if let Ok(window) = of.hwnd() {
                            tether_control::screens::when_changed(window.0 as isize, changed);
                        }
                    });
                }
                theme::paint(&bar);
                let _ = bar.show();
                // It may be needed no more: the viewing may have ended while the window was being made.
                if !wants_bar() {
                    let _ = bar.destroy();
                }
            }
            Err(e) => {
                // Another thread was quicker, or nobody watches: then it matters less.
                if app.get_webview_window(BAR).is_some() || !watched() {
                    log::warn!("screen: no other bar: {e}");
                    return;
                }
                // No sign, no sharing.
                log::error!("screen: no bar, so not sharing: {e}");
                set_allowed(false);
            }
        }
    });
}
