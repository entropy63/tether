//! The Windows calls: cards, waiting, the service, installing, and the boxes.

mod adapters;
mod boxes;
mod install;
mod listen;
mod make;
mod service;

use std::net::Ipv4Addr;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Threading::{CreateEventW, SetEvent};

use crate::packet;
use crate::server::{Helper, PATIENCE};
use crate::setup::Failure;
use crate::texts;
use crate::worlds::{Play, Pretend};

/// No DLL from the program's own folder, also not one that Windows' DLLs ask for
/// later: that folder is often the one of all downloads. False when Windows refuses.
pub fn only_system_dlls() -> bool {
    // SAFETY: a plain call.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_ok()
}

/// Instead of going on without that: say so, or tell the program that waits for this
/// one. The result is the exit code.
pub fn unsafe_here() -> i32 {
    if std::env::args_os().len() < 2 {
        boxes::by_windows(&texts::failed(Failure::Unsafe));
    }
    Failure::Unsafe as i32
}

/// What the program does, by how it was started. The result is its exit code.
pub fn start(given: &[&str]) -> i32 {
    match given {
        [] => {
            boxes::by_hand();
            0
        }
        ["--service"] => service::run(),
        ["--install"] => install::as_administrator(true),
        ["--remove"] => install::as_administrator(false),
        ["--try", port] => pretend(port, "wakes"),
        ["--try", port, play] => pretend(port, play),
        _ => 2,
    }
}

/// For development: the page on this computer only, with a pretend PC. Sends nothing.
fn pretend(port: &str, play: &str) -> i32 {
    let (Ok(port), Some(play), Ok(stop)) = (port.parse(), Play::named(play), Event::new(true)) else { return 2 };
    let helper = Helper::new(Pretend::new(play), PATIENCE);
    i32::from(!listen::run(|| Some(Ipv4Addr::LOCALHOST), port, &stop, &helper))
}

fn own_address() -> Option<Ipv4Addr> {
    packet::own_address(&adapters::list())
}

/// Something to wait for.
struct Event(HANDLE);

// SAFETY: a Windows event may be used from every thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    /// `stays`: set once, it stays set. Otherwise the first who waited resets it.
    fn new(stays: bool) -> windows::core::Result<Event> {
        // SAFETY: no pointers are passed.
        unsafe { CreateEventW(None, stays, false, PCWSTR::null()) }.map(Event)
    }

    fn set(&self) {
        // SAFETY: the handle is ours and open.
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and used by nobody after this.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::{s, HSTRING};
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetProcAddress, LoadLibraryW};

    fn load(name: &str) -> Option<HMODULE> {
        // SAFETY: only copies of, or, Windows' own DLLs are loaded here.
        unsafe { LoadLibraryW(&HSTRING::from(name)) }.ok()
    }

    /// Changes this whole test program, so there is only this one test of it.
    #[test]
    fn a_dll_beside_the_program_is_not_loaded() {
        let name = format!("tether-wake-planted-{}.dll", std::process::id());
        let planted = std::env::current_exe().unwrap().with_file_name(&name);
        std::fs::copy(install::system_folder().unwrap().join("version.dll"), &planted).unwrap();
        let before = load(&name);
        if let Some(module) = before {
            // SAFETY: it was loaded just now, and nothing of it is used.
            unsafe { FreeLibrary(module) }.unwrap();
        }
        let limited = only_system_dlls();
        let after = load(&name);
        let _ = std::fs::remove_file(&planted);
        assert!(before.is_some(), "the way in that is to be closed");
        assert!(limited && after.is_none());

        // The boxes need version 6 of Windows' controls, which is not in System32.
        let controls = load("comctl32.dll").unwrap();
        let mut path = [0; 300];
        // SAFETY: the module is loaded, and the buffer is long enough.
        let length = unsafe { GetModuleFileNameW(Some(controls), &mut path) } as usize;
        let path = String::from_utf16_lossy(&path[..length]).to_lowercase();
        assert!(path.contains("\\winsxs\\") && path.contains("common-controls"), "{path}");
        // SAFETY: as above.
        assert!(unsafe { GetProcAddress(controls, s!("TaskDialogIndirect")) }.is_some());
    }
}
