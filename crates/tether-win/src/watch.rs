//! Windows tells us each time another window comes to the front; nothing polls.

use crate::front::{front_kind, LastProgram, WindowNow};
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetClassNameW, GetForegroundWindow, GetMessageW, GetShellWindow, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT,
};

static LAST: Mutex<LastProgram> = Mutex::new(LastProgram::NONE);
static POPUP: AtomicIsize = AtomicIsize::new(0);

fn last() -> std::sync::MutexGuard<'static, LastProgram> {
    LAST.lock().unwrap_or_else(|p| p.into_inner())
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: writes one number; a stale handle leaves it 0.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

fn came_to_front(window: HWND) {
    if window.is_invalid() {
        return;
    }
    let mut name = [0u16; 64];
    // SAFETY: reads the class name into a local buffer, and asks plain questions.
    let (length, shell, ours) = unsafe { (GetClassNameW(window, &mut name), GetShellWindow(), GetCurrentProcessId()) };
    let class = String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0).min(name.len())]);
    let process = process_of(window);
    let of_shell = !shell.is_invalid() && process_of(shell) == process;
    let popup = window.0 as isize == POPUP.load(Ordering::Relaxed);
    let kind = front_kind(&class, of_shell, process == ours, popup);
    last().came_to_front(kind, window.0 as isize, process);
}

unsafe extern "system" fn changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    // 0: the window itself.
    if object == 0 {
        came_to_front(window);
    }
}

/// Start remembering the program in front. `popup` is Tether's popup window.
pub fn watch_foreground(popup: isize) {
    POPUP.store(popup, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("front".into()).spawn(|| {
        // SAFETY: the callback lives as long as the program, and its events arrive
        // through this thread's message loop.
        unsafe {
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if hook.is_invalid() {
                log::warn!("cannot follow the window in front: pasting from the tray will only copy");
                return;
            }
            came_to_front(GetForegroundWindow());
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    });
    if let Err(e) = spawned {
        log::warn!("cannot follow the window in front: {e}");
    }
}

/// The program window the person was last in, or 0 when that is not certain.
pub fn last_program() -> isize {
    let remembered = *last();
    remembered.target(|window| {
        let window = HWND(window as *mut c_void);
        // SAFETY: questions about a handle that may be stale.
        unsafe {
            if !IsWindow(Some(window)).as_bool() {
                return None;
            }
            let mut cloaked = 0u32;
            let asked =
                DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
            Some(WindowNow {
                process: process_of(window),
                visible: IsWindowVisible(window).as_bool(),
                minimized: IsIconic(window).as_bool(),
                cloaked: asked.is_ok() && cloaked != 0,
            })
        }
    })
}
