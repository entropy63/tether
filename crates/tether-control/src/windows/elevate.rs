//! Running Windows' own tools with administrator rights. Windows may ask the person first,
//! but many PCs are set so that it asks an administrator nothing at all. So whoever calls
//! this must have the person's own yes before.

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::com::Com;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Windows asked, and the person said no.
    Refused,
    Failed,
}

pub(super) fn system_folder() -> Result<PathBuf, Error> {
    let mut buffer = [0u16; 260];
    // SAFETY: fills the given buffer.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(Error::Failed);
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
}

/// Run one of Windows' own tools with administrator rights and wait for it, at most
/// `patience`. After that it is `Failed`, but the tool goes on: look what became of it.
pub(super) fn elevated(program: &Path, arguments: &str, patience: Duration) -> Result<u32, Error> {
    let _com = Com::new(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    let file = HSTRING::from(program.as_os_str());
    let arguments = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call; the handle is closed below.
    unsafe {
        ShellExecuteExW(&mut info).map_err(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                Error::Refused
            } else {
                log::warn!("could not start the tool with administrator rights, windows code {:#x}", e.code().0);
                Error::Failed
            }
        })?;
        let process = info.hProcess;
        if process.is_invalid() {
            return Err(Error::Failed);
        }
        let mut code = 1;
        let ended = WaitForSingleObject(process, patience.as_millis() as u32) == WAIT_OBJECT_0;
        let read = ended && GetExitCodeProcess(process, &mut code).is_ok();
        let _ = CloseHandle(process);
        if read {
            Ok(code)
        } else {
            Err(Error::Failed)
        }
    }
}
