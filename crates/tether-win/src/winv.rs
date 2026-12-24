//! Taking Win+V over from Windows, and giving it back. Current user only.
//!
//! Nothing here needs the app to be running, so an uninstaller can call `disable`.

use crate::winv_rules::{self, Change, Marker, Value};
use std::time::{Duration, Instant};
use windows::core::{w, HRESULT, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
use windows_registry::{Type, CURRENT_USER};

const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const DISABLED: &str = "DisabledHotkeys";
const OURS: &str = r"Software\app.tether.pc";
const MARK: &str = "WinVAdded";

/// `HRESULT` for "no such key or value".
const NOT_FOUND: HRESULT = HRESULT(0x8007_0002_u32 as i32);

fn text(code: i32) -> String {
    format!("Windows would not change the setting (code {code:#x})")
}

/// The value and whether it is (or should be made) the "expandable" kind, which is
/// what Windows guides use for a new one.
fn read_letters() -> Result<(Option<String>, bool), String> {
    let key = match CURRENT_USER.open(ADVANCED) {
        Ok(key) => key,
        Err(e) if e.code().0 == NOT_FOUND.0 => return Ok((None, true)),
        Err(e) => return Err(text(e.code().0)),
    };
    match key.get_type(DISABLED) {
        Ok(kind @ (Type::String | Type::ExpandString)) => {
            let value = key.get_string(DISABLED).map_err(|e| text(e.code().0))?;
            Ok((Some(value), kind == Type::ExpandString))
        }
        // Something we do not understand: leave it alone.
        Ok(_) => Err("The Windows setting for hot keys has an unexpected form; it was not changed".into()),
        Err(e) if e.code().0 == NOT_FOUND.0 => Ok((None, true)),
        Err(e) => Err(text(e.code().0)),
    }
}

fn write_letters(value: &Value, expand: bool) -> Result<(), String> {
    if *value == Value::Keep {
        return Ok(());
    }
    let key = CURRENT_USER.create(ADVANCED).map_err(|e| text(e.code().0))?;
    let done = match value {
        Value::Set(s) if expand => key.set_expand_string(DISABLED, s),
        Value::Set(s) => key.set_string(DISABLED, s),
        Value::Delete => key.remove_value(DISABLED),
        Value::Keep => return Ok(()),
    };
    done.map_err(|e| text(e.code().0))
}

fn read_marker() -> Option<Marker> {
    Marker::from_u32(CURRENT_USER.open(OURS).ok()?.get_u32(MARK).ok()?)
}

fn write_marker(marker: Option<Marker>) -> Result<(), String> {
    if marker == read_marker() {
        return Ok(());
    }
    let key = CURRENT_USER.create(OURS).map_err(|e| text(e.code().0))?;
    let done = match marker {
        Some(m) => key.set_u32(MARK, m.to_u32()),
        None => key.remove_value(MARK),
    };
    done.map_err(|e| text(e.code().0))
}

/// Add "V" to `DisabledHotkeys`, keeping other letters, and remember whether Tether
/// added it. Takes effect when Explorer next starts.
pub fn enable() -> Result<(), String> {
    let (old, expand) = read_letters()?;
    let before = read_marker();
    let Change { value, marker } = winv_rules::enable(old.as_deref(), before);
    // The note goes first: if we stop half way, `disable` still knows.
    write_marker(marker)?;
    write_letters(&value, expand).inspect_err(|_| {
        let _ = write_marker(before);
    })
}

/// Remove only the V that Tether added. Does nothing if Tether added none.
pub fn disable() -> Result<(), String> {
    let marker = read_marker();
    if marker.is_none() {
        return Ok(());
    }
    let (old, expand) = read_letters()?;
    let change = winv_rules::disable(old.as_deref(), marker);
    write_letters(&change.value, expand)?;
    write_marker(change.marker)
}

// ---------------------------------------------------------------- Explorer

/// The process that draws the taskbar, if there is one on this desktop.
fn taskbar_process() -> Option<u32> {
    // SAFETY: looks up a window by its class name.
    let window: HWND = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()?;
    let mut id = 0;
    // SAFETY: fills one number.
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    (id != 0).then_some(id)
}

/// Is this Explorer, in our own sign-in session?
///
/// # Safety
/// `process` must be a handle of the process `id` with query rights.
unsafe fn is_our_explorer(process: HANDLE, id: u32) -> bool {
    let (mut theirs, mut ours) = (0, 0);
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    unsafe {
        if ProcessIdToSessionId(id, &mut theirs).is_err()
            || ProcessIdToSessionId(GetCurrentProcessId(), &mut ours).is_err()
            || theirs != ours
            || QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length).is_err()
        {
            return false;
        }
    }
    let path = String::from_utf16_lossy(&name[..length as usize]);
    path.rsplit('\\').next().is_some_and(|file| file.eq_ignore_ascii_case("explorer.exe"))
}

fn stop_explorer(id: u32) -> Result<(), String> {
    let cannot = |e: windows::core::Error| format!("Windows Explorer could not be restarted (code {:#x})", e.code().0);
    let rights = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    // SAFETY: the handle is used for this one process and closed.
    unsafe {
        let process = OpenProcess(rights, false, id).map_err(cannot)?;
        if !is_our_explorer(process, id) {
            let _ = CloseHandle(process);
            return Err("The taskbar is not drawn by Windows Explorer, so it was not restarted".into());
        }
        // A non-zero exit code makes Windows start the shell again by itself.
        let stopped = TerminateProcess(process, 1);
        if stopped.is_ok() {
            WaitForSingleObject(process, 5000);
        }
        let _ = CloseHandle(process);
        stopped.map_err(cannot)
    }
}

fn taskbar_within(time: Duration) -> bool {
    let started = Instant::now();
    loop {
        if taskbar_process().is_some() {
            return true;
        }
        if started.elapsed() >= time {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Restart Explorer for this user's session only. Takes a few seconds, so call it
/// away from the user interface.
pub fn restart_explorer() -> Result<(), String> {
    if let Some(id) = taskbar_process() {
        stop_explorer(id)?;
        if taskbar_within(Duration::from_secs(4)) {
            return Ok(());
        }
    }
    let windows = std::env::var_os("SystemRoot").ok_or("Windows folder not found")?;
    std::process::Command::new(std::path::Path::new(&windows).join("explorer.exe"))
        .spawn()
        .map_err(|e| format!("Windows Explorer could not be started ({:?})", e.kind()))?;
    if taskbar_within(Duration::from_secs(8)) {
        Ok(())
    } else {
        Err("Windows Explorer did not come back. Sign out and in again.".into())
    }
}
