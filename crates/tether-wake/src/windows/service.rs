//! The Windows service around it all.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_SPECIFIC_ERROR, NO_ERROR};
use windows::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW, SERVICE_ACCEPT_SHUTDOWN,
    SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING,
    SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_TABLE_ENTRYW,
    SERVICE_WIN32_OWN_PROCESS,
};

use super::{adapters, install, listen, own_address, Event};
use crate::server::{Helper, PATIENCE};
use crate::setup::PORT;
use crate::worlds::Real;

static STOP: OnceLock<Event> = OnceLock::new();

/// Only Windows' service manager can start this; by hand it ends at once.
pub fn run() -> i32 {
    let Ok(stop) = Event::new(true) else { return 1 };
    let _ = STOP.set(stop);
    let mut name: Vec<u16> = crate::setup::SERVICE.encode_utf16().chain([0]).collect();
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_mut_ptr()), lpServiceProc: Some(main) },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: the table ends with an empty entry and outlives the call, which returns
    // when the service has stopped.
    match unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// `well` is false when the service ended though nobody asked for it. Windows starts
/// it again only when it is told of an error.
fn status(state: SERVICE_STATUS_CURRENT_STATE, well: bool) -> SERVICE_STATUS {
    let accepted = if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 };
    let (error, own) = if well { (NO_ERROR, 0) } else { (ERROR_SERVICE_SPECIFIC_ERROR, 1) };
    SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepted,
        dwWin32ExitCode: error.0,
        dwServiceSpecificExitCode: own,
        ..Default::default()
    }
}

fn tell(handle: SERVICE_STATUS_HANDLE, status: SERVICE_STATUS) {
    // SAFETY: the handle is the one Windows gave this service.
    let _ = unsafe { SetServiceStatus(handle, &status) };
}

unsafe extern "system" fn main(_: u32, _: *mut PWSTR) {
    // SAFETY: the handler has the right form and lives as long as the program.
    let Ok(handle) = (unsafe { RegisterServiceCtrlHandlerExW(w!("TetherWake"), Some(control), None) }) else { return };
    tell(handle, status(SERVICE_RUNNING, true));
    let well = STOP.get().is_some_and(|stop| {
        // Its own file, which only administrators can change, says which PC.
        let Some(pc) = install::own_pc() else { return false };
        let helper = Helper::new(Real::new(pc, adapters::list), PATIENCE);
        listen::run(own_address, PORT, stop, &helper)
    });
    tell(handle, status(SERVICE_STOPPED, well));
}

unsafe extern "system" fn control(code: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            if let Some(stop) = STOP.get() {
                stop.set();
            }
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_end_that_nobody_asked_for_is_an_error() {
        let asked = status(SERVICE_STOPPED, true);
        assert_eq!((asked.dwWin32ExitCode, asked.dwServiceSpecificExitCode), (0, 0));
        let by_itself = status(SERVICE_STOPPED, false);
        assert_eq!((by_itself.dwWin32ExitCode, by_itself.dwServiceSpecificExitCode), (1066, 1));
        assert_eq!(by_itself.dwControlsAccepted, 0);
        assert_ne!(status(SERVICE_RUNNING, true).dwControlsAccepted & SERVICE_ACCEPT_STOP, 0);
    }
}
