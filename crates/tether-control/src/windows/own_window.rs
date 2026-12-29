//! Tether's own windows as Windows has them, whatever a toolkit's list of them says. Nothing
//! here waits for the thread of a window.

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindowVisible, PostMessageW, WM_CLOSE,
};

fn ours(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: only looks, at a window that may be gone by now.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        process == GetCurrentProcessId()
    }
}

/// It is on the screen: there, not hidden and not minimized.
pub fn shows(window: isize) -> bool {
    let window = HWND(window as *mut _);
    // SAFETY: only looks, as above.
    ours(window) && unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() }
}

struct Search<'a> {
    title: &'a str,
    found: Vec<isize>,
}

/// All windows of this process with that title, hidden ones too.
pub fn titled(title: &str) -> Vec<isize> {
    let mut search = Search { title, found: Vec::new() };
    // SAFETY: `note` gets the search, which is there until the call is over.
    let _ = unsafe { EnumWindows(Some(note), LPARAM(&raw mut search as isize)) };
    search.found
}

extern "system" fn note(window: HWND, search: LPARAM) -> BOOL {
    if ours(window) {
        // SAFETY: the search of `titled`; the text is no longer than its place.
        let (search, title) = unsafe {
            let mut title = [0; 128];
            let length = InternalGetWindowText(window, &mut title) as usize;
            (&mut *(search.0 as *mut Search), String::from_utf16_lossy(&title[..length]))
        };
        if title == search.title {
            search.found.push(window.0 as isize);
        }
    }
    true.into()
}

/// As its X would. Done by the time its thread has come to it.
pub fn ask_to_close(window: isize) {
    let window = HWND(window as *mut _);
    if ours(window) {
        // SAFETY: a message to a window of this process.
        let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}
