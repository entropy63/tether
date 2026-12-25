//! Bringing the earlier window back and pressing Ctrl+V in it.

use crate::{clip_io, keys};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, HWND};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow,
    IsWindowVisible, PeekMessageW, SetForegroundWindow, ShowWindowAsync, GA_ROOTOWNER, MSG, PM_NOREMOVE, SW_RESTORE,
};

/// Bring `window` back to the front and send Ctrl+V, once. Releases modifier keys that
/// are still held. Put the content on the clipboard first: on an error it stays there.
/// `again` puts it there once more, in case something else was copied meanwhile.
///
/// The keys are only sent when no other program is busy with the clipboard, because
/// the program typed into could not read it then. Returns once they are sent; that
/// program reads the clipboard a moment later.
pub fn paste_into(window: isize, again: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    // The copy was made just now.
    let copied = Instant::now();
    let window = HWND(window as *mut c_void);
    // SAFETY: questions about a window handle that may be stale.
    let there =
        !window.is_invalid() && unsafe { IsWindow(Some(window)).as_bool() && IsWindowVisible(window).as_bool() };
    if !there {
        return Err("The window you were in is gone. The copy is on the clipboard.".into());
    }
    let front = bring_forward(window);
    if refuses_input(window) {
        return Err("That program runs as administrator, so Tether cannot type into it. Press Ctrl+V there.".into());
    }
    if !front {
        return Err("Windows would not switch to that window. Press Ctrl+V there.".into());
    }
    // This also gives the program the moment it needs to put the keyboard focus back.
    clip_io::wait_until_free(copied)?;
    if !clip_io::still_ours() {
        again()?;
        clip_io::wait_until_free(Instant::now())?;
    }
    send_paste()
}

/// The window itself, or a dialog that belongs to it.
fn is_front(window: HWND) -> bool {
    // SAFETY: plain questions about windows.
    unsafe {
        let front = GetForegroundWindow();
        front == window || (!front.is_invalid() && GetAncestor(front, GA_ROOTOWNER) == window)
    }
}

fn wait_front(window: HWND) -> bool {
    let started = Instant::now();
    loop {
        if is_front(window) {
            return true;
        }
        if started.elapsed() > Duration::from_millis(150) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Windows limits who may change the window in front, so try in rising steps.
fn bring_forward(window: HWND) -> bool {
    // SAFETY: window calls that do not wait for the other program.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        if is_front(window) {
            return true;
        }
        let _ = SetForegroundWindow(window);
        if wait_front(window) {
            return true;
        }
        // Having just sent input ourselves allows the switch.
        let _ = send(&[(keys::VK_NOTHING, false), (keys::VK_NOTHING, true)]);
        let _ = SetForegroundWindow(window);
        if wait_front(window) {
            return true;
        }
        // Last: share input with the thread that is in front now.
        let front = GetForegroundWindow();
        if front.is_invalid() || IsHungAppWindow(front).as_bool() || IsHungAppWindow(window).as_bool() {
            return false;
        }
        let mut message = MSG::default();
        // Makes sure this thread has a message queue to attach.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, None));
        let attached = theirs != 0 && theirs != ours && AttachThreadInput(ours, theirs, true).as_bool();
        let _ = BringWindowToTop(window);
        let _ = SetForegroundWindow(window);
        if attached {
            let _ = AttachThreadInput(ours, theirs, false);
        }
        wait_front(window)
    }
}

/// Windows silently drops keys sent to a program with higher rights than ours, so
/// this has to be checked beforehand.
fn refuses_input(window: HWND) -> bool {
    let mut process_id = 0;
    // SAFETY: every handle opened here is closed here.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process_id));
        let Some(ours) = integrity(GetCurrentProcess()).ok().flatten() else { return false };
        let process = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) {
            Ok(process) => process,
            Err(e) => return e.code() == E_ACCESSDENIED,
        };
        let theirs = integrity(process);
        let _ = CloseHandle(process);
        match theirs {
            Ok(Some(level)) => level > ours,
            Ok(None) => false,
            Err(e) => e.code() == E_ACCESSDENIED,
        }
    }
}

/// How trusted a process is (normal programs are lower than "administrator" ones).
///
/// # Safety
/// `process` must be a live process handle.
unsafe fn integrity(process: HANDLE) -> windows::core::Result<Option<u32>> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        // Aligned room for the label and the id it points to.
        let mut buffer = [0u64; 16];
        let mut length = 0;
        let got = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        got?;
        let label = &*(buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>());
        let sid = label.Label.Sid;
        let count = GetSidSubAuthorityCount(sid);
        if count.is_null() || *count == 0 {
            return Ok(None);
        }
        let level = GetSidSubAuthority(sid, u32::from(*count) - 1);
        Ok((!level.is_null()).then(|| *level))
    }
}

/// Sends key presses (`true` = release) in one go and says how many went in.
fn send(keys_to_send: &[(u16, bool)]) -> usize {
    let inputs: Vec<INPUT> = keys_to_send
        .iter()
        .map(|&(vk, up)| {
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if up {
                flags |= KEYEVENTF_KEYUP;
            }
            if keys::is_extended(vk) {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            // SAFETY: a plain lookup.
            let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
                },
            }
        })
        .collect();
    // SAFETY: a slice of fully filled keyboard inputs.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize }
}

fn send_paste() -> Result<(), String> {
    // SAFETY: reads the state of single keys.
    let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
    let held: Vec<u16> = keys::HELD_MATTERS.into_iter().filter(|&k| down(k)).collect();
    let plan = keys::paste_keys(&held);
    if send(&plan) == plan.len() {
        return Ok(());
    }
    // Never leave our Ctrl stuck down.
    if let Some(&last) = plan.last() {
        let _ = send(&[last]);
    }
    Err("Windows did not take the key presses. Press Ctrl+V there.".into())
}
