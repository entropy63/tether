//! "Let the phone see this screen": the switch, the second process that captures,
//! and the bar with Stop that is up for as long as anything is being sent.

use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use tauri::{AppHandle, LogicalSize, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tether_control::bar::{Bar, BarWindow, Sign, Timing, Viewing};
use tether_control::shape::{Lease, Told};
use tether_link::screen::{
    ChildSource, End, Notice, Over, Packet, ScreenAsk, ScreenInfo, ScreenNo, ScreenSource, ShapeNow,
};
use tether_link::Fingerprint;

use crate::{phones, shape, theme};

/// Starts the program as the screen process.
pub const FLAG: &str = "--show-screen";
pub const BAR: &str = "screenbar";
const TITLE: &str = "Tether screen sharing";
const BAR_WIDTH: f64 = 400.0;
/// With "Put the screen back" on it.
const BAR_WIDE: f64 = 560.0;
/// And with the size a phone has set.
const BAR_SIZE: f64 = 650.0;
/// And with the name of the screen that has it.
const BAR_NAMED: f64 = 800.0;
/// With what Windows did not put back, in two lines.
const BAR_NOTE: f64 = 640.0;
/// The same with "Put the screen back".
const BAR_STUCK: f64 = 790.0;
const BAR_HEIGHT: f64 = 48.0;
const BAR_HIGH: f64 = 64.0;

/// The switch, as saved. Off until the person turns it on.
static ALLOWED: AtomicBool = AtomicBool::new(false);
/// "Stop" on the bar turned it off, and not the switch.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// Holds the window of the bar. Made for the first viewing.
static THE_BAR: OnceLock<Bar<TheWindow>> = OnceLock::new();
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
    STOPPED.store(false, Ordering::SeqCst);
    ALLOWED.store(on, Ordering::SeqCst);
}

/// "Stop" on the bar.
pub fn stop() {
    STOPPED.store(true, Ordering::SeqCst);
    ALLOWED.store(false, Ordering::SeqCst);
    if let Some(bar) = THE_BAR.get() {
        bar.stopped();
    }
}

pub fn open(app: &AppHandle, phone: Fingerprint, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
    // Which one it is, but not its name: this goes to the log.
    let device = phones::device(app, phone);
    let refused = |why: ScreenNo| {
        log::info!("screen: not shown to {device}: {why:?}");
        why
    };
    if !allowed() {
        return Err(refused(ScreenNo::Off));
    }
    let exe = std::env::current_exe().map_err(|_| refused(ScreenNo::Failed))?;
    // First, so that the capture starts with the size it is to have.
    let (outcome, lease) = shape::take(app, ask);
    let mut command = Command::new(exe);
    command.arg(FLAG);
    #[cfg(windows)]
    command.args(tether_win::screen::command_line(ask, FELL_BACK.swap(false, Ordering::SeqCst)));
    #[cfg(not(windows))]
    let _ = ask;
    // The bar takes about as long as the capture: both begin now.
    let bar = the_bar(app).map_err(|_| refused(ScreenNo::Failed))?.view();
    let source = ChildSource::start(command).map_err(refused)?;
    let info = source.info();
    log::info!(
        "screen: {device} is watching: asked for {} lines at {} a second{}, gets {}x{}",
        ask.height,
        ask.fps,
        // Only the full view asks for its shape.
        if ask.shape.is_some() { " in full screen" } else { "" },
        info.width,
        info.height
    );
    let shape = Shape { outcome, lease };
    let mut game = UntilOver::default();
    game.told(shape.now(), Instant::now());
    Ok(Box::new(Watched {
        app: app.clone(),
        source,
        info,
        shape,
        game,
        bar,
        held: None,
        device,
        begun: Instant::now(),
        pictures: 0,
        end: None,
    }))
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
    app: AppHandle,
    source: ChildSource,
    /// The last that the screen process has said of the pictures.
    info: ScreenInfo,
    shape: Shape,
    game: UntilOver,
    bar: Viewing<TheWindow>,
    /// A picture that has to wait for the bar.
    held: Option<Packet>,
    device: String,
    begun: Instant,
    pictures: u32,
    /// Why it is over, in words for the log.
    end: Option<&'static str>,
}

impl Watched {
    fn ends(&mut self, why: &'static str, how: End) -> Option<Packet> {
        self.end = Some(why);
        Some(Packet::End(how))
    }
}

impl ScreenSource for Watched {
    fn info(&self) -> ScreenInfo {
        self.shape.told(self.source.info())
    }

    fn next(&mut self, wait: Duration) -> Option<Packet> {
        if !allowed() {
            let stopped = STOPPED.load(Ordering::SeqCst);
            return self.ends(if stopped { "Stop on the bar" } else { "the switch was turned off" }, End::Stopped);
        }
        match self.bar.sign(wait) {
            Sign::Up => {}
            Sign::Waiting => return None,
            Sign::Never => return self.ends("the bar could not be shown", End::Failed),
        }
        if self.game.is_over(Instant::now(), || shape::is_owned(&self.app)) {
            // The pictures are as they were: this only has the phone ask again.
            self.shape.outcome = None;
            return Some(Packet::Info(ScreenInfo { shape: None, trial_left: None, ..self.info.clone() }));
        }
        match self.held.take().or_else(|| self.source.next(wait)) {
            Some(Packet::Notice(Notice::Fallback)) => {
                FELL_BACK.store(true, Ordering::SeqCst);
                None
            }
            // The screen has changed.
            Some(Packet::Info(info)) => {
                if let Some(lease) = &self.shape.lease {
                    lease.look();
                }
                self.info = info.clone();
                let info = self.shape.told(info);
                self.game.told(info.shape, Instant::now());
                Some(Packet::Info(info))
            }
            // Looked at again: it was waited for, and the bar may have gone meanwhile.
            Some(picture @ Packet::Video { .. }) => {
                if self.bar.up() {
                    self.pictures += 1;
                    Some(picture)
                } else {
                    self.held = Some(picture);
                    None
                }
            }
            Some(Packet::End(End::Blind)) => self.ends("there was nothing to see", End::Blind),
            Some(Packet::End(how)) => self.ends("the screen process failed", how),
            packet => packet,
        }
    }

    fn told(&mut self, byte: u8) {
        self.source.told(byte);
    }

    fn over(&mut self, how: Over) {
        self.end = Some(match how {
            Over::Closed => "the device closed it",
            Over::Lost => "the connection was lost",
            Over::Quit => "the link was closed",
        });
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        log::info!(
            "screen: {} stopped watching after {:.1} s and {} pictures: {}",
            self.device,
            self.begun.elapsed().as_secs_f32(),
            self.pictures,
            self.end.unwrap_or("the answer did not reach the device")
        );
    }
}

/// From when a game owns the screen until it does not any more: then the phone is to ask again.
/// Looks once a second, and only after an answer that said [`ShapeNow::Owned`].
#[derive(Default)]
struct UntilOver {
    next: Option<Instant>,
    /// So many looks in a row have found no game.
    free: u8,
    /// It was said, and is said once.
    said: bool,
}

/// Out of a game and back again is no end of it.
const LOOKS: u8 = 3;
const EVERY: Duration = Duration::from_secs(1);

impl UntilOver {
    /// What the phone is told now.
    fn told(&mut self, shape: Option<ShapeNow>, now: Instant) {
        if shape != Some(ShapeNow::Owned) || self.said {
            self.next = None;
        } else if self.next.is_none() {
            (self.next, self.free) = (Some(now + EVERY), 0);
        }
    }

    /// Whether to say now that it is over.
    fn is_over(&mut self, now: Instant, owned: impl FnOnce() -> bool) -> bool {
        if self.next.is_none_or(|next| now < next) {
            return false;
        }
        self.next = Some(now + EVERY);
        self.free = if owned() { 0 } else { self.free + 1 };
        self.said = self.free == LOOKS;
        if self.said {
            self.next = None;
        }
        self.said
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
    THE_BAR.get().is_some_and(Bar::viewed)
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
        let noted = note().is_some();
        if noted || THE_BAR.get().is_some() {
            if let Ok(bar) = the_bar(&app) {
                bar.note(noted);
            }
        }
        phones::changed(&app);
    });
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

/// The bar on a screen so wide, in pixels, at this display scale: no wider than that, or the
/// button that puts a narrow screen back would be beside it. Its width before scaling, and how
/// far from the left it begins.
fn fitted(wide: f64, screen: u32, scale: f64) -> (f64, i32) {
    let wide = wide.min(f64::from(screen) / scale);
    (wide, (screen as i32 - (wide * scale) as i32) / 2)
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
    let high = if noted { BAR_HIGH } else { BAR_HEIGHT };
    let Ok(Some(monitor)) = bar.primary_monitor() else {
        let _ = bar.set_size(LogicalSize::new(wide, high));
        return;
    };
    let (wide, x) = fitted(wide, monitor.size().width, monitor.scale_factor());
    let _ = bar.set_size(LogicalSize::new(wide, high));
    let _ = bar.set_position(PhysicalPosition::new(monitor.position().x + x, monitor.position().y + 8));
}

fn the_bar(app: &AppHandle) -> std::io::Result<&'static Bar<TheWindow>> {
    // Two threads may come here at once.
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = lock(&MAKING);
    if THE_BAR.get().is_none() {
        let window = TheWindow {
            app: app.clone(),
            made: Mutex::new(None),
            shown: AtomicIsize::new(0),
            failing: AtomicBool::new(false),
        };
        let _ = THE_BAR.set(Bar::new(window, Timing::default())?);
    }
    THE_BAR.get().ok_or_else(|| std::io::ErrorKind::Other.into())
}

/// The window of the bar. Only the thread of [`Bar`] makes and closes it: two at once would
/// both be made, under one label, and Tauri would know only one of them.
struct TheWindow {
    app: AppHandle,
    made: Mutex<Option<WebviewWindow>>,
    /// The same as Windows knows it. 0: there is none, or it is closing.
    shown: AtomicIsize,
    /// Said once, and not for every try.
    failing: AtomicBool,
}

#[cfg(windows)]
fn handle(bar: &WebviewWindow) -> isize {
    bar.hwnd().map_or(0, |h| h.0 as isize)
}

#[cfg(windows)]
use tether_control::own_window;

/// Elsewhere Tether shows no screen, and has no bar.
#[cfg(not(windows))]
mod own_window {
    pub fn shows(_: isize) -> bool {
        false
    }
    pub fn titled(_: &str) -> Vec<isize> {
        Vec::new()
    }
    pub fn ask_to_close(_: isize) {}
}
#[cfg(not(windows))]
fn handle(_: &WebviewWindow) -> isize {
    0
}

impl BarWindow for TheWindow {
    fn shows(&self) -> bool {
        own_window::shows(self.shown.load(Ordering::SeqCst))
    }

    fn gone(&self) -> bool {
        own_window::titled(TITLE).is_empty()
    }

    fn open(&self) {
        let mut made = lock(&self.made);
        // Hidden or minimized by someone. An answer means that it is still there.
        let there = made.take().filter(|bar| bar.is_visible().is_ok());
        let bar = match there.map_or_else(|| build(&self.app), Ok) {
            Ok(bar) => bar,
            Err(e) => {
                if !self.failing.swap(true, Ordering::SeqCst) {
                    log::warn!("screen: no bar yet: {e}");
                }
                return;
            }
        };
        self.failing.store(false, Ordering::SeqCst);
        place(&bar);
        let _ = bar.unminimize();
        let _ = bar.show();
        // The answer comes after all of the above was done.
        let _ = bar.is_visible();
        self.shown.store(handle(&bar), Ordering::SeqCst);
        *made = Some(bar);
    }

    fn look(&self) {
        if let Some(bar) = lock(&self.made).as_ref() {
            place(bar);
            let _ = bar.eval("window.look()");
        }
        let shown = self.shown.load(Ordering::SeqCst);
        own_window::titled(TITLE).into_iter().filter(|&w| w != shown).for_each(own_window::ask_to_close);
    }

    fn close(&self) {
        self.shown.store(0, Ordering::SeqCst);
        match lock(&self.made).take() {
            Some(bar) => {
                if let Err(e) = bar.destroy() {
                    log::warn!("screen: the bar was not closed: {e}");
                }
            }
            // One that did not go, or that nobody knows of.
            None => own_window::titled(TITLE).into_iter().for_each(own_window::ask_to_close),
        }
    }
}

/// At the top of the main screen, above everything, and not part of the picture
/// the phone gets.
fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let bar = WebviewWindowBuilder::new(app, BAR, WebviewUrl::App("screenbar.html".into()))
        .initialization_script(theme::page_start(app))
        .on_page_load(theme::page_loaded)
        .title(TITLE)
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
        .build()?;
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
    Ok(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screen of a tablet that stands, on a usual monitor at the usual scales.
    #[test]
    fn the_bar_is_never_wider_than_the_screen() {
        assert_eq!(fitted(BAR_WIDE, 2560, 1.0), (BAR_WIDE, 1000));
        assert_eq!(fitted(BAR_WIDE, 2560, 1.5), (BAR_WIDE, 860));
        assert_eq!(fitted(BAR_WIDE, 902, 1.5), (BAR_WIDE, 31));
        assert_eq!(fitted(BAR_WIDE, 676, 1.25), (676.0 / 1.25, 0));
        assert_eq!(fitted(BAR_STUCK, 676, 1.5), (676.0 / 1.5, 0));
    }

    /// Every 8 ms for that many seconds, as the link does it. What `game` says at each look, and
    /// when it was said to be over, in whole seconds.
    fn watch(of: &mut UntilOver, from: Instant, seconds: u64, game: impl Fn(u64) -> bool) -> (Vec<u64>, Vec<u64>) {
        let (mut looks, mut said) = (Vec::new(), Vec::new());
        for millis in (0..seconds * 1000).step_by(8) {
            let now = from + Duration::from_millis(millis);
            let over = of.is_over(now, || {
                looks.push(millis / 1000);
                game(millis / 1000)
            });
            if over {
                said.push(millis / 1000);
            }
        }
        (looks, said)
    }

    #[test]
    fn three_looks_without_the_game_say_once_that_it_is_over() {
        let (mut of, from) = (UntilOver::default(), Instant::now());
        of.told(Some(ShapeNow::Owned), from);
        let (looks, said) = watch(&mut of, from, 20, |second| second < 5);
        assert_eq!(looks, [1, 2, 3, 4, 5, 6, 7], "once a second, and none after that");
        assert_eq!(said, [7]);
    }

    #[test]
    fn out_of_the_game_for_a_moment_says_nothing() {
        let (mut of, from) = (UntilOver::default(), Instant::now());
        of.told(Some(ShapeNow::Owned), from);
        let (looks, said) = watch(&mut of, from, 20, |second| second % 3 == 0);
        assert_eq!((looks.len(), said.len()), (19, 0));
    }

    #[test]
    fn without_that_word_nothing_is_looked_at() {
        for shape in [None, Some(ShapeNow::Matched), Some(ShapeNow::Trial), Some(ShapeNow::Busy)] {
            let (mut of, from) = (UntilOver::default(), Instant::now());
            of.told(shape, from);
            assert_eq!(watch(&mut of, from, 20, |_| false), (vec![], vec![]), "{shape:?}");
        }
    }

    /// The screen changes meanwhile, and the phone is told how it is: each of these may begin or
    /// end the looking, but the end of a game is said only once in a viewing.
    #[test]
    fn what_the_phone_is_told_meanwhile_decides() {
        let (mut of, from) = (UntilOver::default(), Instant::now());
        of.told(Some(ShapeNow::Owned), from);
        of.told(None, from);
        assert_eq!(watch(&mut of, from, 9, |_| false), (vec![], vec![]), "it has gone back already");
        of.told(Some(ShapeNow::Owned), from);
        assert_eq!(watch(&mut of, from, 2, |_| false).0, [1]);
        // Told the same again, for another size of the picture: it goes on from there.
        of.told(Some(ShapeNow::Owned), from + Duration::from_secs(2));
        assert_eq!(watch(&mut of, from + Duration::from_secs(2), 9, |_| false).1.len(), 1);
        of.told(Some(ShapeNow::Owned), from);
        assert_eq!(watch(&mut of, from, 20, |_| false), (vec![], vec![]));
    }
}
