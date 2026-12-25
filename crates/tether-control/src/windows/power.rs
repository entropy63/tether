//! Sleep, restart, shut down, lock, and the PC's name.

use tether_link::CommandError;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_SUCCESS, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    InitiateShutdownW, LockWorkStation, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER, SHUTDOWN_FORCE_OTHERS,
    SHUTDOWN_FORCE_SELF, SHUTDOWN_GRACE_OVERRIDE, SHUTDOWN_POWEROFF, SHUTDOWN_RESTART,
};
use windows::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::refused;

/// Ordinary users have this right, but it is off until asked for.
fn allow_shutdown() -> windows::core::Result<()> {
    // SAFETY: opens our own process token, turns one right on, and closes it.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
        let done = (|| {
            let mut luid = LUID::default();
            LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut luid)?;
            let wanted = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            AdjustTokenPrivileges(token, false, Some(&wanted), 0, None, None)?;
            // "Success" can still mean the right was not granted.
            match GetLastError() {
                ERROR_SUCCESS => Ok(()),
                other => Err(windows::core::Error::from(other)),
            }
        })();
        let _ = CloseHandle(token);
        done
    }
}

/// Sleep (not hibernate), leaving wake events such as Wake on LAN on.
pub fn sleep() -> Result<(), CommandError> {
    allow_shutdown().map_err(|e| refused("sleep", e))?;
    // SAFETY: three flags.
    if unsafe { SetSuspendState(0, 0, 0) } != 0 {
        Ok(())
    } else {
        Err(refused("sleep", windows::core::Error::from_thread()))
    }
}

/// Programs are closed without being asked: unsaved work is lost, which the phone
/// says before it asks for this.
pub fn shut_down(restart: bool) -> Result<(), CommandError> {
    allow_shutdown().map_err(|e| refused("shut down", e))?;
    let what = if restart { SHUTDOWN_RESTART } else { SHUTDOWN_POWEROFF };
    let flags = what | SHUTDOWN_FORCE_OTHERS | SHUTDOWN_FORCE_SELF | SHUTDOWN_GRACE_OVERRIDE;
    // SAFETY: this PC, no message, no waiting.
    let code = unsafe { InitiateShutdownW(None, None, 0, flags, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED) };
    if code == 0 {
        Ok(())
    } else {
        log::warn!("control: shut down failed, windows code {code}");
        Err(CommandError::Failed)
    }
}

pub fn lock() -> Result<(), CommandError> {
    // SAFETY: no arguments.
    unsafe { LockWorkStation() }.map_err(|e| refused("lock", e))
}

pub fn computer_name() -> String {
    let mut buffer = [0u16; 256];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is as long as said.
    let got = unsafe { GetComputerNameExW(ComputerNameDnsHostname, Some(PWSTR(buffer.as_mut_ptr())), &mut length) };
    let name = got.map(|()| String::from_utf16_lossy(&buffer[..length as usize])).unwrap_or_default();
    if name.is_empty() {
        "PC".into()
    } else {
        name
    }
}
