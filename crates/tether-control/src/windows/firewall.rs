//! The Windows Firewall rules the phone link needs: incoming and this program only;
//! from the same network on private networks, or from Tailscale to Tailscale.
//!
//! Reading needs no rights. Changing needs administrator rights, so Windows asks
//! the person each time; nothing here is done unless they pressed a button for it.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::{w, BSTR, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, NetFwPolicy2, NET_FW_ACTION_ALLOW, NET_FW_PROFILE2_PRIVATE, NET_FW_RULE_DIR_IN,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::com::Com;
use crate::rules::{self, AWAY_RULE, RULE};

/// How long one of Windows' own tools may take.
const TOOL: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The person said no to Windows' question.
    Refused,
    Failed,
}

/// Is there a rule of ours that lets this program be reached on private networks?
pub fn allows(exe: &Path) -> bool {
    has(RULE, exe)
}

/// Is the rule for Tailscale there too? Installs from before 0.10.0 lack it.
pub fn allows_away(exe: &Path) -> bool {
    has(AWAY_RULE, exe)
}

fn has(name: &str, exe: &Path) -> bool {
    let _com = Com::new(COINIT_MULTITHREADED);
    let read = || -> windows::core::Result<bool> {
        // SAFETY: plain COM reads.
        unsafe {
            let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL)?;
            let rule = policy.Rules()?.Item(&BSTR::from(name))?;
            let program = String::try_from(rule.ApplicationName()?).unwrap_or_default();
            Ok(program.to_lowercase() == exe.to_string_lossy().to_lowercase()
                && rule.Enabled()?.as_bool()
                && rule.Action()? == NET_FW_ACTION_ALLOW
                && rule.Direction()? == NET_FW_RULE_DIR_IN
                && rule.Profiles()? & NET_FW_PROFILE2_PRIVATE.0 != 0)
        }
    };
    read().unwrap_or(false)
}

fn system_folder() -> Result<PathBuf, Error> {
    let mut buffer = [0u16; 260];
    // SAFETY: fills the given buffer.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(Error::Failed);
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
}

/// Start a program with administrator rights. Windows asks the person, unless it is set
/// not to: then this waits for the answer.
pub(super) fn start_elevated(program: &Path, arguments: &str) -> Result<OwnedHandle, Error> {
    let _com = Com::new(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    // Not a folder of the person's: a program may look for its parts in the one it starts in.
    let folder = HSTRING::from(system_folder()?.as_os_str());
    let file = HSTRING::from(program.as_os_str());
    let arguments = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call; the handle is ours to close.
    unsafe {
        ShellExecuteExW(&mut info).map_err(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                Error::Refused
            } else {
                log::warn!("could not start with administrator rights, windows code {:#x}", e.code().0);
                Error::Failed
            }
        })?;
        if info.hProcess.is_invalid() {
            return Err(Error::Failed);
        }
        Ok(OwnedHandle::from_raw_handle(info.hProcess.0))
    }
}

/// Run a program with administrator rights and wait so long for its exit code.
pub(super) fn elevated(program: &Path, arguments: &str, time: Duration) -> Result<u32, Error> {
    let owned = start_elevated(program, arguments)?;
    let process = HANDLE(owned.as_raw_handle());
    let mut code = 1;
    // SAFETY: the handle is open until the end of this.
    let read = unsafe {
        WaitForSingleObject(process, time.as_millis() as u32) == WAIT_OBJECT_0
            && GetExitCodeProcess(process, &mut code).is_ok()
    };
    if read {
        Ok(code)
    } else {
        Err(Error::Failed)
    }
}

/// Add the rules for this program. Older rules of this program,
/// including a "block" one made by Windows' own pop-up, are removed first.
pub fn add(exe: &Path) -> Result<(), Error> {
    let system = system_folder()?;
    let arguments = rules::add_arguments(&system.join("netsh.exe"), exe).ok_or(Error::Failed)?;
    let code = elevated(&system.join("cmd.exe"), &arguments, TOOL)?;
    if code == 0 && allows(exe) {
        log::info!("firewall: rule added");
        Ok(())
    } else {
        log::warn!("firewall: rule not added, code {code}");
        Err(Error::Failed)
    }
}

/// Remove the rules with our name.
pub fn remove() -> Result<(), Error> {
    let system = system_folder()?;
    let arguments = rules::remove_arguments(&system.join("netsh.exe")).ok_or(Error::Failed)?;
    let code = elevated(&system.join("cmd.exe"), &arguments, TOOL)?;
    if code == 0 {
        log::info!("firewall: rule removed");
        Ok(())
    } else {
        Err(Error::Failed)
    }
}
