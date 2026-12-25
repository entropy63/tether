//! What is in front, and where its text caret is. All points are physical pixels.

use crate::host::{Rect, Target};
use std::ffi::c_void;
use std::sync::mpsc::channel;
use std::time::Duration;
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetWindowDpiAwarenessContext, LogicalToPhysicalPointForPerMonitorDPI,
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, IsHungAppWindow, GUITHREADINFO,
    OBJID_CARET,
};

/// Longest wait for a program to say where its caret is.
const CARET_WAIT: Duration = Duration::from_millis(80);

/// Makes this thread see real pixels for as long as it lives.
struct Dpi(DPI_AWARENESS_CONTEXT);

impl Dpi {
    fn set(context: DPI_AWARENESS_CONTEXT) -> Self {
        // SAFETY: changes only how this thread sees coordinates.
        Dpi(unsafe { SetThreadDpiAwarenessContext(context) })
    }
}

impl Drop for Dpi {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: puts back what `set` got.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

#[derive(Clone, Copy)]
struct Spot {
    x: i32,
    y: i32,
    height: i32,
}

/// The window in front, 0 if there is none.
pub fn foreground_window() -> isize {
    // SAFETY: a plain question to Windows.
    unsafe { GetForegroundWindow().0 as isize }
}

/// Work area and scale of the screen under a point.
pub fn screen_at(x: i32, y: i32) -> (Rect, f64) {
    let _dpi = Dpi::set(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    // SAFETY: plain questions to Windows with local buffers.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let work = if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let w = info.rcWork;
            Rect { left: w.left, top: w.top, right: w.right, bottom: w.bottom }
        } else {
            Rect::default()
        };
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        (work, f64::from(dpi_x) / 96.0)
    }
}

/// The window in front unless it is the taskbar or the desktop, else 0.
pub fn foreground_program() -> isize {
    let window = foreground_window();
    let mut name = [0u16; 64];
    // SAFETY: reads the class name into a local buffer.
    let length = unsafe { GetClassNameW(HWND(window as *mut c_void), &mut name) };
    let class = String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0).min(name.len())]);
    let shell = [
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland",
        "Progman",
        "WorkerW",
    ];
    if shell.contains(&class.as_str()) {
        0
    } else {
        window
    }
}

/// The window in front and the best place for the popup. Call it before showing any
/// window of our own.
pub fn current_target() -> Target {
    let _dpi = Dpi::set(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    // SAFETY: plain questions to Windows with local buffers.
    unsafe {
        let window = GetForegroundWindow();
        let mut thread = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let known = GetGUIThreadInfo(0, &mut thread).is_ok();

        let mut bounds = RECT::default();
        let bounded = !window.is_invalid() && GetWindowRect(window, &mut bounds).is_ok();
        // Some programs park a hidden caret far away: only believe one inside the window.
        let inside =
            |s: &Spot| bounded && s.x >= bounds.left && s.x < bounds.right && s.y >= bounds.top && s.y < bounds.bottom;

        let caret = (if known { system_caret(&thread) } else { None }).filter(inside).or_else(|| {
            let focus = if known && !thread.hwndFocus.is_invalid() { thread.hwndFocus } else { window };
            msaa_caret(focus).filter(inside)
        });
        let spot = caret.unwrap_or_else(|| {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            Spot { x: p.x, y: p.y, height: 0 }
        });

        let (work, scale) = screen_at(spot.x, spot.y);

        Target { window: window.0 as isize, x: spot.x, y: spot.y, height: spot.height, work, scale }
    }
}

/// The classic caret that most native programs use.
fn system_caret(thread: &GUITHREADINFO) -> Option<Spot> {
    let (window, r) = (thread.hwndCaret, thread.rcCaret);
    if window.is_invalid() || r.bottom <= r.top {
        return None;
    }
    let mut top = POINT { x: r.left, y: r.top };
    let mut bottom = POINT { x: r.left, y: r.bottom };
    // SAFETY: converts two local points. The caret is given in the program's own
    // units, which differ from real pixels if it does not handle scaling.
    unsafe {
        {
            let _theirs = Dpi::set(GetWindowDpiAwarenessContext(window));
            if !ClientToScreen(window, &mut top).as_bool() || !ClientToScreen(window, &mut bottom).as_bool() {
                return None;
            }
        }
        let _ = LogicalToPhysicalPointForPerMonitorDPI(Some(window), &mut top);
        let _ = LogicalToPhysicalPointForPerMonitorDPI(Some(window), &mut bottom);
    }
    Some(Spot { x: top.x, y: top.y, height: (bottom.y - top.y).max(0) })
}

/// Browsers and editors that draw their own caret report it through accessibility.
/// A slow program must not hold up the popup, so this runs on a thread we can leave.
fn msaa_caret(window: HWND) -> Option<Spot> {
    // SAFETY: a plain question about a window.
    if window.is_invalid() || unsafe { IsHungAppWindow(window) }.as_bool() {
        return None;
    }
    let raw = window.0 as isize;
    let (send, receive) = channel();
    std::thread::Builder::new()
        .name("clip-caret".into())
        .spawn(move || {
            let _ = send.send(ask_caret(HWND(raw as *mut c_void)));
        })
        .ok()?;
    receive.recv_timeout(CARET_WAIT).ok().flatten()
}

fn ask_caret(window: HWND) -> Option<Spot> {
    let _dpi = Dpi::set(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    // SAFETY: COM is set up on this fresh thread and closed after every COM object
    // made here is gone.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return None;
        }
        let spot = accessible_caret(window);
        CoUninitialize();
        spot
    }
}

/// # Safety
/// COM must be initialised on this thread.
unsafe fn accessible_caret(window: HWND) -> Option<Spot> {
    let mut raw: *mut c_void = std::ptr::null_mut();
    unsafe {
        AccessibleObjectFromWindow(window, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw).ok()?;
        if raw.is_null() {
            return None;
        }
        // Takes over the reference and releases it when dropped.
        let caret = IAccessible::from_raw(raw);
        // CHILDID_SELF: the object itself.
        let mut child = VARIANT::default();
        (*child.Anonymous.Anonymous).vt = VT_I4;
        let (mut x, mut y, mut width, mut height) = (0, 0, 0, 0);
        caret.accLocation(&mut x, &mut y, &mut width, &mut height, &child).ok()?;
        (height > 0 && (x, y) != (0, 0)).then_some(Spot { x, y, height })
    }
}
