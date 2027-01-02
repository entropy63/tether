//! Black screens: a phone uses the PC, and its monitors show nothing of it.
//!
//! One black window on each monitor, above all others. Clicks and keys go through it to what is
//! below, and Windows leaves it out of every picture of the screen, so the phone's preview goes
//! on. The monitors stay on. Windows takes the windows away with Tether, however that ends:
//! nothing can stay black.
//!
//! Not with Windows' colour effect for the whole screen: that would cover the Start menu too, but
//! there is only one, which may be the person's own, and nobody says whether a picture of the
//! screen has it in it. Nor with the card's brightness table, which stays when a program dies.
//!
//! All of it is on a thread of its own, which is there only while the screens are black, and so
//! is the look at the keyboard for Esc.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_link::CommandError;
use windows::core::{w, Error, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetStockObject, BLACK_BRUSH, HBRUSH, HDC, HMONITOR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetAncestor, GetDesktopWindow,
    GetMessageW, GetTopWindow, GetWindow, GetWindowRect, IsWindowVisible, KillTimer, PeekMessageW, PostThreadMessageW,
    RegisterClassW, SetLayeredWindowAttributes, SetPropW, SetTimer, SetWindowDisplayAffinity, SetWindowPos,
    SetWindowsHookExW, UnhookWindowsHookEx, CHILDID_SELF, EVENT_OBJECT_HIDE, EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, GA_PARENT, GW_HWNDNEXT, HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, LLKHF_UP, LWA_ALPHA, MSG, OBJID_CLIENT, OBJID_WINDOW, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND,
    PM_NOREMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WDA_EXCLUDEFROMCAPTURE, WH_KEYBOARD_LL,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNTHREAD, WM_APP, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WTS_CONSOLE_DISCONNECT, WTS_SESSION_LOCK,
};

const CLASS: PCWSTR = w!("TetherBlack");
/// What the thread tells itself: the callbacks of Windows only say so, and its loop does it.
const BACK: u32 = WM_APP + 1;
const COVER: u32 = WM_APP + 2;
const ABOVE: u32 = WM_APP + 3;
const ESC_UP: u32 = WM_APP + 4;
/// Another window that also wants to be the topmost one is answered no more often than this.
const GAP: Duration = Duration::from_millis(50);
/// Esc is kept from the programs until it is let go, or for so long after its last sign.
const ESC_HELD: u32 = 2000;
/// For the windows to be made, or to go.
const PATIENCE: Duration = Duration::from_secs(3);

thread_local! {
    /// Esc was pressed here, and not let go yet.
    static ESC_DOWN: Cell<bool> = const { Cell::new(false) };
    /// An [`ABOVE`] is on its way.
    static TOLD_ABOVE: Cell<bool> = const { Cell::new(false) };
}

/// The screens of this PC, black or not.
#[derive(Default)]
pub struct Curtain(Mutex<Option<Run>>);

/// One time of being black.
struct Run {
    on: Arc<AtomicBool>,
    thread: u32,
    /// Ends when the windows are gone.
    gone: Receiver<()>,
}

impl Curtain {
    fn run(&self) -> MutexGuard<'_, Option<Run>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn on(&self) -> bool {
        self.run().as_ref().is_some_and(|run| run.on.load(Ordering::SeqCst))
    }

    pub fn set(&self, on: bool) -> std::result::Result<(), CommandError> {
        self.set_on(on, || Ok(()))
    }

    /// `first` is done on the new thread before anything else.
    fn set_on(
        &self,
        on: bool,
        first: impl FnOnce() -> Result<()> + Send + 'static,
    ) -> std::result::Result<(), CommandError> {
        let mut run = self.run();
        if let Some(now) = run.as_ref().filter(|run| run.on.load(Ordering::SeqCst)) {
            if on {
                return Ok(());
            }
            // SAFETY: a number for the loop of that thread; one that has ended hears nothing.
            let _ = unsafe { PostThreadMessageW(now.thread, BACK, WPARAM(0), LPARAM(0)) };
            if now.gone.recv_timeout(PATIENCE) == Err(RecvTimeoutError::Timeout) {
                log::warn!("black: the windows do not go");
                return Err(CommandError::Failed);
            }
            *run = None;
            return Ok(());
        }
        if !on {
            return Ok(());
        }
        let (flag, (sender, made), (going, gone)) = (Arc::new(AtomicBool::new(false)), channel(), channel());
        let its = flag.clone();
        std::thread::Builder::new()
            .name("screens-black".into())
            .spawn(move || be_black(&its, first, &sender, going))
            .map_err(|_| CommandError::Failed)?;
        let thread = match made.recv_timeout(PATIENCE) {
            Ok(Ok(thread)) => thread,
            Ok(Err(e)) => return Err(super::refused("making the screens black", e)),
            // It sees that nobody waits any more, and goes back.
            Err(_) => return Err(CommandError::Failed),
        };
        *run = Some(Run { on: flag, thread, gone });
        Ok(())
    }
}

impl Drop for Curtain {
    fn drop(&mut self) {
        let _ = self.set(false);
    }
}

/// The whole life of the thread.
fn be_black(on: &AtomicBool, first: impl FnOnce() -> Result<()>, made: &Sender<Result<u32>>, gone: Sender<()>) {
    // Esc first: without a way back at the PC there is no black.
    let begun = first().and_then(|()| {
        let mut message = MSG::default();
        // SAFETY: real pixels for the windows of this thread; the look makes its message queue.
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        }
        Ok((Keys::new()?, Windows::new()?))
    });
    let (_keys, windows) = match begun {
        Ok((keys, windows)) => (keys, windows),
        Err(e) => {
            let _ = made.send(Err(e));
            return;
        }
    };
    on.store(true, Ordering::SeqCst);
    let mut windows = Some((windows, gone));
    // SAFETY: no arguments.
    if made.send(Ok(unsafe { GetCurrentThreadId() })).is_err() {
        on.store(false, Ordering::SeqCst);
        return;
    }
    log::info!("black: the screens are black");
    let (mut raised, mut again, mut held) = (None::<Instant>, 0, 0);
    let mut message = MSG::default();
    // SAFETY: the loop of this thread, whose windows and timers these are.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if !message.hwnd.is_invalid() {
            // SAFETY: as it came.
            unsafe { DispatchMessageW(&message) };
            continue;
        }
        match (message.message, &mut windows) {
            (BACK, black) => {
                // With its sender, which is what whoever waits for it hears.
                if black.take().is_some() {
                    on.store(false, Ordering::SeqCst);
                    log::info!("black: the screens are shown again");
                }
                if !ESC_DOWN.get() {
                    return;
                }
                // SAFETY: a timer of this thread; with its number it is begun anew.
                held = unsafe { SetTimer(None, held, ESC_HELD, None) };
            }
            (ESC_UP, None) => return,
            (COVER, Some((windows, _))) => {
                if let Err(e) = windows.cover() {
                    super::refused("covering a changed screen", e);
                }
            }
            (ABOVE, Some((windows, _))) => match raised.map(|at| at.elapsed()).filter(|since| *since < GAP) {
                // SAFETY: as above.
                Some(since) => again = unsafe { SetTimer(None, again, (GAP - since).as_millis() as u32 + 1, None) },
                None => {
                    raised = Some(Instant::now());
                    TOLD_ABOVE.set(false);
                    windows.raise();
                }
            },
            (WM_TIMER, black) => {
                let id = message.wParam.0;
                // SAFETY: as above.
                let _ = unsafe { KillTimer(None, id) };
                match black {
                    Some((windows, _)) if id == again => {
                        raised = Some(Instant::now());
                        TOLD_ABOVE.set(false);
                        windows.raise();
                    }
                    None if id == held => return,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    on.store(false, Ordering::SeqCst);
}

fn tell(what: u32) {
    // SAFETY: to this thread itself.
    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), what, WPARAM(0), LPARAM(0)) };
}

// ---------------------------------------------------------------- Esc

/// What becomes of a key: whether the programs miss it, and what the loop is told. Only Esc of a
/// real keyboard ends it, and that one is not for whatever lies unseen below; `ours`: its press
/// was. What a phone sends goes to the programs as always.
fn key(code: u32, injected: bool, up: bool, ours: bool) -> (bool, Option<u32>) {
    match (code == u32::from(VK_ESCAPE.0) && !injected, up) {
        (true, false) => (true, Some(BACK)),
        (true, true) if ours => (true, Some(ESC_UP)),
        _ => (false, None),
    }
}

/// Hears the keyboard until it is dropped.
struct Keys(HHOOK);

impl Keys {
    fn new() -> Result<Self> {
        // SAFETY: a function of this program, for the time that `self` is there.
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hear_key), Some(GetModuleHandleW(None)?.into()), 0).map(Self) }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        // SAFETY: it was set by this thread.
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

extern "system" fn hear_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: with such a code Windows hands over one of these.
        let pressed = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let (injected, up) = (pressed.flags.contains(LLKHF_INJECTED), pressed.flags.contains(LLKHF_UP));
        let (ours, what) = key(pressed.vkCode, injected, up, ESC_DOWN.get());
        if let Some(what) = what {
            ESC_DOWN.set(!up);
            tell(what);
        }
        if ours {
            return LRESULT(1);
        }
    }
    // SAFETY: handed on as it came.
    unsafe { CallNextHookEx(None, code, w, l) }
}

// ---------------------------------------------------------------- the windows

struct Windows {
    /// Never shown. Hears what Windows tells every window, also while there is no monitor.
    hears: HWND,
    black: Vec<HWND>,
    events: Vec<HWINEVENTHOOK>,
}

impl Windows {
    fn new() -> Result<Self> {
        // SAFETY: a plain class with a colour and a function of this program. When it is there
        // already, this does nothing.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(hear),
                hInstance: GetModuleHandleW(None)?.into(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
        }
        let mut new = Self { hears: window(&RECT::default())?, black: Vec::new(), events: Vec::new() };
        // SAFETY: a window of this thread, taken off the list again in `drop`.
        if let Err(e) = unsafe { WTSRegisterSessionNotification(new.hears, NOTIFY_FOR_THIS_SESSION) } {
            super::refused("hearing of the lock screen", e);
        }
        new.cover()?;
        if new.black.is_empty() {
            return Err(Error::empty());
        }
        for (from, to) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER),
            (EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let how = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNTHREAD;
            // SAFETY: a function of this program, called by the loop of this thread.
            let hook = unsafe { SetWinEventHook(from, to, None, Some(hear_others), 0, 0, how) };
            if hook.is_invalid() {
                return Err(Error::from_thread());
            }
            new.events.push(hook);
        }
        // For what came between the windows and the hooks.
        new.raise();
        Ok(new)
    }

    /// A black window on every monitor there is now, and no other.
    fn cover(&mut self) -> Result<()> {
        let monitors = monitors();
        while self.black.len() > monitors.len() {
            if let Some(window) = self.black.pop() {
                // SAFETY: a window of this thread.
                let _ = unsafe { DestroyWindow(window) };
            }
        }
        for (i, r) in monitors.iter().enumerate() {
            if i == self.black.len() {
                self.black.push(black_window(r)?);
            }
            let (wide, high) = (r.right - r.left, r.bottom - r.top);
            // SAFETY: as above.
            unsafe {
                let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                SetWindowPos(self.black[i], Some(HWND_TOPMOST), r.left, r.top, wide, high, how)?;
            }
        }
        Ok(())
    }

    fn raise(&self) {
        if covered(&self.black) {
            return;
        }
        for window in &self.black {
            let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            // SAFETY: a window of this thread.
            let _ = unsafe { SetWindowPos(*window, Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
        }
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        // SAFETY: all of it is this thread's.
        unsafe {
            for hook in self.events.drain(..) {
                let _ = UnhookWinEvent(hook);
            }
            let _ = WTSUnRegisterSessionNotification(self.hears);
            for window in self.black.drain(..).chain([self.hears]) {
                let _ = DestroyWindow(window);
            }
        }
    }
}

/// Not shown yet.
fn window(r: &RECT) -> Result<HWND> {
    let how = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    let (wide, high) = (r.right - r.left, r.bottom - r.top);
    // SAFETY: a plain window of the class above.
    unsafe {
        let ours = Some(GetModuleHandleW(None)?.into());
        CreateWindowExW(how, CLASS, None, WS_POPUP, r.left, r.top, wide, high, None, None, ours, None)
    }
}

/// Not shown yet either, but left out of pictures already: otherwise the phone would see black.
fn black_window(r: &RECT) -> Result<HWND> {
    let window = window(r)?;
    // SAFETY: a window of this thread, and plain settings of it.
    let set = unsafe {
        SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA)
            .and_then(|()| SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE))
            // So that Windows does not take it for a program in full screen, and holds its
            // notifications back for it.
            .and_then(|()| SetPropW(window, w!("NonRudeHWND"), Some(HANDLE(1 as _))))
    };
    if let Err(e) = set {
        // SAFETY: as above.
        let _ = unsafe { DestroyWindow(window) };
        return Err(e);
    }
    Ok(window)
}

fn monitors() -> Vec<RECT> {
    extern "system" fn note(_: HMONITOR, _: HDC, place: *mut RECT, all: LPARAM) -> BOOL {
        // SAFETY: the list below, and the place that Windows hands over.
        unsafe { (*(all.0 as *mut Vec<RECT>)).push(*place) };
        true.into()
    }
    let mut all: Vec<RECT> = Vec::new();
    // SAFETY: the list is there until the call is over.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(note), LPARAM(&raw mut all as isize)) };
    all
}

/// Nothing that can be seen is above any of these windows.
fn covered(ours: &[HWND]) -> bool {
    let mut left = ours.len();
    // SAFETY: looks at windows from the top down; one that goes meanwhile ends the look.
    let mut at = unsafe { GetTopWindow(None) }.ok();
    while let Some(window) = at.filter(|_| left > 0) {
        if ours.contains(&window) {
            left -= 1;
        } else if seen(window) {
            return false;
        }
        // SAFETY: as above.
        at = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
    }
    left == 0
}

fn seen(window: HWND) -> bool {
    let (mut place, mut cloaked) = (RECT::default(), 0u32);
    // SAFETY: plain questions about a window, which may be gone.
    unsafe {
        let size = size_of::<u32>() as u32;
        IsWindowVisible(window).as_bool()
            && GetWindowRect(window, &mut place).is_ok()
            && place.right > place.left
            && place.bottom > place.top
            && !(DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size).is_ok() && cloaked != 0)
    }
}

/// Whether the screens are shown again at this message. The questions of Windows about ending
/// are to be seen, and the lock screen is black for nobody.
fn goes_back(what: u32, w: WPARAM) -> bool {
    match what {
        // Someone ends Tether by closing its windows: not one monitor alone.
        WM_QUERYENDSESSION | WM_ENDSESSION | WM_CLOSE => true,
        WM_POWERBROADCAST => [PBT_APMSUSPEND, PBT_APMRESUMEAUTOMATIC].contains(&(w.0 as u32)),
        WM_WTSSESSION_CHANGE => [WTS_SESSION_LOCK, WTS_CONSOLE_DISCONNECT].contains(&(w.0 as u32)),
        _ => false,
    }
}

extern "system" fn hear(window: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if goes_back(what, w) {
        tell(BACK);
    }
    match what {
        WM_DISPLAYCHANGE => tell(COVER),
        // Its place is a monitor, whatever the scale.
        WM_DPICHANGED => {
            tell(COVER);
            return LRESULT(0);
        }
        WM_CLOSE => return LRESULT(0),
        _ => {}
    }
    // SAFETY: handed on as it came.
    unsafe { DefWindowProcW(window, what, w, l) }
}

extern "system" fn hear_others(_: HWINEVENTHOOK, event: u32, window: HWND, object: i32, child: i32, _: u32, _: u32) {
    if child != CHILDID_SELF as i32 {
        return;
    }
    // SAFETY: plain questions about a window, which may be gone.
    let on_top = || unsafe {
        let desktop = GetDesktopWindow();
        match event {
            EVENT_OBJECT_HIDE => false,
            // A change of the order is told of what the windows lie in: the inside of the desktop.
            EVENT_OBJECT_REORDER => window == desktop && [OBJID_CLIENT.0, OBJID_WINDOW.0].contains(&object),
            _ => object == OBJID_WINDOW.0 && GetAncestor(window, GA_PARENT) == desktop,
        }
    };
    if !TOLD_ABOVE.get() && on_top() {
        TOLD_ABOVE.set(true);
        tell(ABOVE);
    }
}

/// On a desktop that is never shown: nothing of this is on the screen of the PC.
#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::GENERIC_ALL;
    use windows::Win32::System::StationsAndDesktops::{
        CreateDesktopW, EnumDesktopWindows, SetThreadDesktop, DESKTOP_CONTROL_FLAGS, HDESK,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowDisplayAffinity, GetWindowLongW, PostMessageW, GWL_EXSTYLE,
    };

    const ROLE: &str = "TETHER_TEST_BLACK";

    /// The one of that name, made if it is not there. It goes with the last process that has it.
    fn hidden(name: &str) -> HDESK {
        // SAFETY: a desktop of its own; nothing switches to it.
        let made =
            unsafe { CreateDesktopW(&HSTRING::from(name), None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None) };
        made.expect("a desktop that is not shown")
    }

    /// Do it there. If this thread cannot go there, nothing is done.
    fn there<T: Send + 'static>(name: &str, what: impl FnOnce() -> T + Send + 'static) -> T {
        let name = name.to_string();
        let run = move || {
            // SAFETY: a thread without any window yet.
            unsafe { SetThreadDesktop(hidden(&name)) }.unwrap();
            what()
        };
        std::thread::spawn(run).join().unwrap()
    }

    fn goes_black(curtain: &Curtain, name: &str) {
        let name = name.to_string();
        // SAFETY: as above, and with an error no window is made.
        curtain.set_on(true, move || unsafe { SetThreadDesktop(hidden(&name)) }).unwrap();
    }

    extern "system" fn note(window: HWND, all: LPARAM) -> BOOL {
        let mut class = [0; 32];
        // SAFETY: the list of `black_on` or `on_screen`.
        unsafe {
            let length = GetClassNameW(window, &mut class) as usize;
            if class[..length] == *CLASS.as_wide() && IsWindowVisible(window).as_bool() {
                (*(all.0 as *mut Vec<isize>)).push(window.0 as isize);
            }
        }
        true.into()
    }

    fn black_on(name: &str) -> Vec<isize> {
        let mut all: Vec<isize> = Vec::new();
        // SAFETY: the list is there until the call is over. An empty desktop is an error too.
        let _ = unsafe { EnumDesktopWindows(Some(hidden(name)), Some(note), LPARAM(&raw mut all as isize)) };
        all
    }

    fn on_screen() -> usize {
        let mut all: Vec<isize> = Vec::new();
        // SAFETY: as above.
        let _ = unsafe { EnumWindows(Some(note), LPARAM(&raw mut all as isize)) };
        all.len()
    }

    fn until(what: impl Fn() -> bool) -> bool {
        (0..300).any(|_| {
            let done = what();
            if !done {
                std::thread::sleep(Duration::from_millis(10));
            }
            done
        })
    }

    fn places(name: &str, windows: Vec<isize>) -> Vec<RECT> {
        there(name, move || {
            // SAFETY: real pixels for this thread, and plain questions.
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            let place = |w: &isize| {
                let mut place = RECT::default();
                // SAFETY: as above.
                unsafe { GetWindowRect(HWND(*w as _), &mut place) }.unwrap();
                place
            };
            windows.iter().map(place).collect()
        })
    }

    fn all_monitors(name: &str) -> Vec<RECT> {
        there(name, || {
            // SAFETY: as above.
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            monitors()
        })
    }

    fn same(mut a: Vec<RECT>, mut b: Vec<RECT>) -> bool {
        a.sort_by_key(|r| (r.left, r.top));
        b.sort_by_key(|r| (r.left, r.top));
        a == b
    }

    #[test]
    fn every_monitor_is_covered_and_no_picture_shows_it() {
        const ON: &str = "tether-test-black-1";
        let curtain = Curtain::default();
        assert!(!curtain.on());
        goes_black(&curtain, ON);
        assert!(curtain.on());
        let windows = black_on(ON);
        assert!(!windows.is_empty());
        assert!(same(places(ON, windows.clone()), all_monitors(ON)));
        for window in &windows {
            let (window, mut affinity) = (HWND(*window as _), 0);
            // SAFETY: plain questions.
            let style = unsafe {
                GetWindowDisplayAffinity(window, &mut affinity).unwrap();
                GetWindowLongW(window, GWL_EXSTYLE) as u32
            };
            assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
            let wanted = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            assert_eq!(style & wanted.0, wanted.0);
        }
        assert_eq!(on_screen(), 0, "the real screen");
        // Twice is once.
        curtain.set(true).unwrap();
        assert_eq!(black_on(ON), windows);
        curtain.set(false).unwrap();
        assert!(!curtain.on() && black_on(ON).is_empty());
        curtain.set(false).unwrap();
    }

    #[test]
    fn a_window_that_gets_above_is_covered_again() {
        const ON: &str = "tether-test-black-2";
        let curtain = Curtain::default();
        goes_black(&curtain, ON);
        let ours = black_on(ON);
        let again = there(ON, move || {
            let ours: Vec<HWND> = ours.iter().map(|w| HWND(*w as _)).collect();
            assert!(covered(&ours));
            // SAFETY: a plain window on the hidden desktop, of this thread.
            let other = unsafe {
                let how = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
                CreateWindowExW(how, w!("STATIC"), None, WS_POPUP, 10, 10, 100, 100, None, None, None, None)
            };
            let other = other.unwrap();
            let show = || {
                let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                // SAFETY: as above.
                unsafe { SetWindowPos(other, Some(HWND_TOPMOST), 10, 10, 100, 100, how) }.unwrap();
            };
            show();
            assert!(seen(other));
            let first = until(|| covered(&ours));
            show();
            let second = until(|| covered(&ours));
            // SAFETY: as above.
            unsafe { DestroyWindow(other) }.unwrap();
            (first, second)
        });
        assert_eq!(again, (true, true));
    }

    #[test]
    fn changed_monitors_are_covered_anew() {
        const ON: &str = "tether-test-black-3";
        let curtain = Curtain::default();
        goes_black(&curtain, ON);
        let window = black_on(ON)[0];
        // As if its monitor had been smaller.
        there(ON, move || {
            let how = SWP_NOACTIVATE | SWP_NOMOVE;
            // SAFETY: a window of this process.
            unsafe { SetWindowPos(HWND(window as _), None, 0, 0, 320, 200, how) }.unwrap();
        });
        assert!(!same(places(ON, black_on(ON)), all_monitors(ON)));
        // SAFETY: a message as Windows sends it.
        unsafe { PostMessageW(Some(HWND(window as _)), WM_DISPLAYCHANGE, WPARAM(32), LPARAM(0)) }.unwrap();
        assert!(until(|| same(places(ON, black_on(ON)), all_monitors(ON))));
        assert!(curtain.on());
    }

    #[test]
    fn sleep_the_lock_screen_and_the_end_of_windows_show_the_screens() {
        const ON: &str = "tether-test-black-4";
        let back = [
            (WM_POWERBROADCAST, PBT_APMSUSPEND),
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK),
            (WM_ENDSESSION, 1),
            (WM_CLOSE, 0),
        ];
        let curtain = Curtain::default();
        for (what, w) in back {
            goes_black(&curtain, ON);
            let window = HWND(black_on(ON)[0] as _);
            // SAFETY: a message as Windows sends it.
            unsafe { PostMessageW(Some(window), what, WPARAM(w as usize), LPARAM(0)) }.unwrap();
            assert!(until(|| !curtain.on()), "{what:#x}");
            assert!(until(|| black_on(ON).is_empty()), "{what:#x}");
        }
        // Another power or session message does nothing.
        assert!(!goes_back(WM_POWERBROADCAST, WPARAM(10)));
        assert!(!goes_back(WM_WTSSESSION_CHANGE, WPARAM(8)));
    }

    #[test]
    fn only_esc_of_a_real_keyboard_ends_it() {
        let esc = u32::from(VK_ESCAPE.0);
        // Down, held, and up again: the programs below hear nothing of it.
        assert_eq!(key(esc, false, false, false), (true, Some(BACK)));
        assert_eq!(key(esc, false, false, true), (true, Some(BACK)));
        assert_eq!(key(esc, false, true, true), (true, Some(ESC_UP)));
        // It was down before.
        assert_eq!(key(esc, false, true, false), (false, None));
        // From a phone.
        assert_eq!(key(esc, true, false, false), (false, None));
        assert_eq!(key(esc, true, true, false), (false, None));
        // Any other key.
        assert_eq!(key(0x41, false, false, false), (false, None));
    }

    /// Not a test by itself: the process that the next one ends.
    #[test]
    fn another_process() {
        let Ok(name) = std::env::var(ROLE) else { return };
        let curtain = Curtain::default();
        goes_black(&curtain, &name);
        std::thread::sleep(Duration::from_secs(20));
    }

    #[test]
    fn nothing_stays_black_when_the_process_is_killed() {
        use std::os::windows::process::CommandExt;
        const ON: &str = "tether-test-black-5";
        const NO_WINDOW: u32 = 0x0800_0000;
        let _kept = hidden(ON);
        let mut other = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "windows::black::tests::another_process", "--nocapture"])
            .env(ROLE, ON)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .unwrap();
        let black = until(|| !black_on(ON).is_empty());
        let _ = other.kill();
        let _ = other.wait();
        assert!(black);
        assert!(until(|| black_on(ON).is_empty()));
    }
}
