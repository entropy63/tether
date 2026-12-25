//! Keeping SignalRGB off the screen: see [`crate::window_guard`].
//!
//! A window that shows up is only minimized, never closed or hidden and its process
//! never ended: closing could quit SignalRGB (the lights would stop), and hiding it
//! from outside could leave its own tray icon unable to bring it back.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PeekMessageW, SetForegroundWindow, ShowWindowAsync, GWL_EXSTYLE, MSG, PM_NOREMOVE, SW_MINIMIZE,
    SW_SHOWMINNOACTIVE, WS_EX_TOOLWINDOW,
};

use crate::window_guard::{Guard, Window};

const PROCESSES: [&str; 2] = ["SignalRgb.exe", "SignalRgbLauncher.exe"];
/// How long to watch when SignalRGB is already running, and when it has to start.
const RUNNING: Duration = Duration::from_secs(6);
const STARTING: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_millis(50);
/// A window that takes the focus this soon after the link did so because of it.
const SOON: Duration = Duration::from_secs(2);

/// What the screen looked like before the link was opened.
pub struct Before {
    guard: Guard,
    focus: isize,
    focus_was_signalrgb: bool,
    running: bool,
    names: Names,
}

pub fn before() -> Before {
    let mut names = Names::default();
    let (windows, running) = look(&mut names);
    let focus = foreground();
    Before { guard: Guard::new(&windows), focus_was_signalrgb: names.is_signalrgb(focus), focus, running, names }
}

impl Before {
    /// Watch for a few seconds, without making the caller wait.
    pub fn watch(self) {
        let spawned = std::thread::Builder::new().name("signalrgb-window".into()).spawn(move || self.run());
        if let Err(e) = spawned {
            log::warn!("control: cannot watch SignalRGB's window: {e}");
        }
    }

    fn run(mut self) {
        // A thread needs a message queue before it can share another's input state.
        let mut message = MSG::default();
        // SAFETY: reads nothing from the queue.
        let _ = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };

        let start = Instant::now();
        let watch_for = if self.running { RUNNING } else { STARTING };
        // Looks left in which to give the focus back.
        let mut owed = 0u8;
        while start.elapsed() < watch_for {
            std::thread::sleep(EVERY);
            let (windows, _) = look(&mut self.names);
            let away = self.guard.put_away(&windows);
            let focus = foreground();
            if focus != self.focus && !self.focus_was_signalrgb && self.names.is_signalrgb(focus) {
                // A window the person had open is theirs to click, except straight
                // after the link, when it came forward by itself.
                let ours_to_move = !self.guard.was_open(focus) || start.elapsed() < SOON;
                if ours_to_move {
                    owed = 20;
                }
            }
            for id in &away {
                let how = if *id == focus { SW_MINIMIZE } else { SW_SHOWMINNOACTIVE };
                // SAFETY: asks another thread's window; a closed one is ignored.
                // Async, so a program that hangs cannot hang this.
                let _ = unsafe { ShowWindowAsync(hwnd(*id), how) };
            }
            if owed > 0 {
                owed -= 1;
                if foreground() != self.focus {
                    give_focus_back(self.focus);
                }
            }
        }
    }
}

fn hwnd(id: isize) -> HWND {
    HWND(id as *mut core::ffi::c_void)
}

fn foreground() -> isize {
    // SAFETY: no arguments.
    unsafe { GetForegroundWindow() }.0 as isize
}

/// Windows only lets the program in front hand the focus on, so borrow its input
/// state for the call.
fn give_focus_back(to: isize) {
    let to = hwnd(to);
    // SAFETY: plain calls on window handles that may have closed, which they allow.
    unsafe {
        if to.is_invalid() || !IsWindow(Some(to)).as_bool() {
            return;
        }
        let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = GetCurrentThreadId();
        let joined = other != 0 && other != me && AttachThreadInput(me, other, true).as_bool();
        let _ = SetForegroundWindow(to);
        if joined {
            let _ = AttachThreadInput(me, other, false);
        }
    }
}

/// Which processes are SignalRGB's, asked once for each.
#[derive(Default)]
struct Names(HashMap<u32, Option<&'static str>>);

impl Names {
    fn of(&mut self, window: HWND) -> Option<&'static str> {
        let mut pid = 0u32;
        // SAFETY: `pid` outlives the call.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        *self.0.entry(pid).or_insert_with(|| process_name(pid))
    }

    fn is_signalrgb(&mut self, window: isize) -> bool {
        window != 0 && self.of(hwnd(window)).is_some()
    }
}

fn process_name(pid: u32) -> Option<&'static str> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: the handle is closed below; `path` and `len` outlive the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let got = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        got.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    let file = path.rsplit('\\').next()?;
    PROCESSES.into_iter().find(|name| file.eq_ignore_ascii_case(name))
}

struct Looking<'a> {
    names: &'a mut Names,
    windows: Vec<Window>,
    running: bool,
}

/// SignalRGB's windows that are visible, and whether SignalRGB itself is running
/// (in the tray it has windows, none of them visible).
fn look(names: &mut Names) -> (Vec<Window>, bool) {
    let mut looking = Looking { names, windows: Vec::new(), running: false };
    // SAFETY: the pointer lives for as long as the enumeration.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut looking as *mut Looking<'_> as isize)) };
    (looking.windows, looking.running)
}

unsafe extern "system" fn each(window: HWND, looking: LPARAM) -> BOOL {
    // SAFETY: `look` passes this pointer and waits for the enumeration to end.
    let looking = unsafe { &mut *(looking.0 as *mut Looking<'_>) };
    let Some(name) = looking.names.of(window) else { return true.into() };
    looking.running |= name == PROCESSES[0];
    // SAFETY: plain reads of a window that may close meanwhile, which they allow.
    unsafe {
        // Tool windows are menus and tooltips, not the window that bothers anyone.
        if !IsWindowVisible(window).as_bool() || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return true.into();
        }
        let minimized = IsIconic(window).as_bool();
        let mut rect = RECT::default();
        // Small helper windows that some toolkits keep "visible" are not on screen.
        if !minimized
            && (GetWindowRect(window, &mut rect).is_err()
                || rect.right - rect.left < 200
                || rect.bottom - rect.top < 120)
        {
            return true.into();
        }
        looking.windows.push(Window { id: window.0 as isize, minimized });
    }
    true.into()
}
