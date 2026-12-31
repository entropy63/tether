//! The start of a helper with administrator rights, and the pipe between it and Tether. What
//! goes over the pipe is the business of each [`Kind`]: `admin.rs` and `heat.rs`.
//!
//! Tether makes a pipe with a name that was never there before, for one connection, for
//! this person only and not for other PCs. Then it starts this same program with "runas"
//! and the name, and takes nobody at the pipe but the process it has just started. The
//! helper in turn says and does nothing unless the pipe is that of the process that
//! started it, and that one is the same program. Whatever is not as it should be ends both.

use std::collections::hash_map::RandomState;
use std::ffi::c_void;
use std::hash::{BuildHasher, Hasher};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::Duration;

use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{
    LocalFree, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL,
    WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    SetNamedPipeHandleState, TransactNamedPipe, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE,
    PIPE_WAIT,
};
use windows::Win32::System::SystemServices::SECURITY_MANDATORY_HIGH_RID;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentProcessId, GetProcessId, GetProcessTimes, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, WaitForMultipleObjects, WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::{firewall, input};
use crate::admin::{Line, Link, Own, StartNo, Started, Starter};

/// One kind of helper. No two share a name for their pipes, nor a first word.
pub(super) struct Kind {
    /// Starts the program as this helper; the name of the pipe follows it.
    pub flag: &'static str,
    /// What the names of its pipes begin with.
    pub name: &'static str,
    /// The helper's first word, once it is sure of Tether; the number is that of the messages.
    pub hello: [u8; 2],
    /// The longest message to it.
    pub longest: usize,
}

/// How long a helper that was started may take to say its first word. A slow disk is slow to
/// start it.
const READY: Duration = Duration::from_secs(15);
/// How long it may take for one thing. Other programs may look at each key first.
const PATIENCE: Duration = Duration::from_secs(3);

pub(super) fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// # Safety
/// Nobody else may close it.
pub(super) unsafe fn own(handle: HANDLE) -> OwnedHandle {
    // SAFETY: as said above.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

/// 32 digits that nobody can know before.
pub(super) fn random() -> String {
    let number = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", number(), number())
}

/// A name that was never used before, and that nobody can know before the helper is started.
pub(super) fn new_name(kind: &Kind) -> String {
    format!("{}{}", kind.name, random())
}

/// The whole name of the pipe. `None`: Tether has never made such a one up.
pub(super) fn pipe_of(kind: &Kind, name: &str) -> Option<HSTRING> {
    let number = name.strip_prefix(kind.name)?;
    let fine = number.len() == 32 && number.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    fine.then(|| HSTRING::from(format!(r"\\.\pipe\{name}")))
}

// Tether's end.

/// This person's account, as text.
pub(super) fn account() -> windows::core::Result<String> {
    let mut token = HANDLE::default();
    let mut length = 0;
    // In pieces of eight bytes, as a pointer comes first in it. No account is longer.
    let mut room = [0u64; 32];
    let mut text = PWSTR::null();
    // SAFETY: the room is as long as said, and what Windows gives is freed again.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = own(token);
        let place = room.as_mut_ptr().cast::<c_void>();
        GetTokenInformation(raw(&token), TokenUser, Some(place), size_of_val(&room) as u32, &mut length)?;
        ConvertSidToStringSidW((*place.cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let account = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        account.map_err(|_| windows::core::Error::empty())
    }
}

/// Make something with these rights, in Windows' words for them. No program that Tether starts
/// gets it.
pub(super) fn with_rights<T>(words: &str, make: impl FnOnce(&SECURITY_ATTRIBUTES) -> T) -> windows::core::Result<T> {
    let words = HSTRING::from(words);
    let mut rights = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the rights live until it is made, and are freed then.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&words, SDDL_REVISION_1, &mut rights, None)?;
        let made = make(&SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: rights.0,
            bInheritHandle: BOOL(0),
        });
        LocalFree(Some(HLOCAL(rights.0)));
        Ok(made)
    }
}

/// Make the pipe: the first and only one of its name, for this account only, and for no
/// program of a lower level than ordinary ones.
pub(super) fn listen(kind: &Kind, name: &str) -> windows::core::Result<OwnedHandle> {
    let pipe = pipe_of(kind, name).ok_or_else(windows::core::Error::empty)?;
    let account = account()?;
    let words = format!("O:{account}D:P(A;;GA;;;{account})S:(ML;;NWNRNX;;;ME)");
    with_rights(&words, |rights| {
        // SAFETY: the name and the rights live until the pipe is made. It ends with Tether.
        unsafe {
            let handle = CreateNamedPipeW(
                &pipe,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64,
                kind.longest as u32,
                0,
                Some(rights),
            );
            if handle.is_invalid() {
                Err(windows::core::Error::from_thread())
            } else {
                Ok(own(handle))
            }
        }
    })?
}

/// Tether's end of the pipe. Dropped, it is closed, and the helper ends.
pub(super) struct Talk {
    pipe: OwnedHandle,
    ready: OwnedHandle,
    helper: Arc<OwnedHandle>,
    pub(super) patience: Duration,
    hello: [u8; 2],
}

impl Talk {
    /// Begin something and wait until it is done: how many bytes came. `None`: it was not,
    /// or not in time, or the helper has ended.
    fn wait(&self, time: Duration, begin: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>) -> Option<u32> {
        let pipe = raw(&self.pipe);
        let mut state = OVERLAPPED { hEvent: raw(&self.ready), ..Default::default() };
        let mut count = 0;
        match begin(&mut state) {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => return Some(0),
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                let first = [raw(&self.ready), raw(&self.helper)];
                // SAFETY: both are open. Windows writes to `state` and to the caller's buffer
                // until the end of this, which is waited for.
                unsafe {
                    if WaitForMultipleObjects(&first, false, time.as_millis() as u32) != WAIT_OBJECT_0 {
                        let _ = CancelIoEx(pipe, Some(&state));
                        let _ = GetOverlappedResult(pipe, &state, &mut count, true);
                        return None;
                    }
                }
            }
            Err(_) => return None,
        }
        // SAFETY: it is done.
        unsafe { GetOverlappedResult(pipe, &state, &mut count, true) }.ok()?;
        Some(count)
    }

    /// Wait for the helper, and make sure it is that one.
    fn meet(&self) -> Option<()> {
        let pipe = raw(&self.pipe);
        // SAFETY: see `wait`; the pipe is open.
        self.wait(READY, |state| unsafe { ConnectNamedPipe(pipe, Some(state)) })?;
        let mut client = 0;
        // SAFETY: both handles are open. The helper's number stays its own while its handle is.
        let ours = unsafe {
            GetNamedPipeClientProcessId(pipe, &mut client).is_ok()
                && client != 0
                && client == GetProcessId(raw(&self.helper))
        };
        if !ours {
            log::warn!("helper: somebody else was at the helper's pipe");
            return None;
        }
        let mut hello = [0u8; 8];
        // SAFETY: see `wait`.
        let length = self.wait(READY, |state| unsafe { ReadFile(pipe, Some(&mut hello), None, Some(state)) })? as usize;
        (hello.get(..length) == Some(&self.hello[..])).then_some(())
    }
}

impl Link for Talk {
    fn ask(&mut self, message: &[u8]) -> Option<u8> {
        let mut answer = [0u8; 2];
        let (asks, says) = (message.as_ptr().cast::<c_void>(), answer.as_mut_ptr().cast::<c_void>());
        // SAFETY: both are as long as said, and `wait` returns when Windows is done with them.
        let length = self.wait(self.patience, |state| unsafe {
            TransactNamedPipe(
                raw(&self.pipe),
                Some(asks),
                message.len() as u32,
                Some(says),
                2,
                std::ptr::null_mut(),
                Some(state),
            )
        })?;
        (length == 1).then_some(answer[0])
    }
}

/// Start a helper with `launch`, which is given the pipe's name.
pub(super) fn start_with(
    kind: &Kind,
    launch: impl FnOnce(&str) -> Result<OwnedHandle, StartNo>,
) -> Result<(Talk, Arc<OwnedHandle>), StartNo> {
    let failed = |e: windows::core::Error| {
        log::warn!("helper: no pipe, windows code {:#x}", e.code().0);
        StartNo::Failed
    };
    let name = new_name(kind);
    // There before anybody hears its name.
    let pipe = listen(kind, &name).map_err(failed)?;
    // SAFETY: a new event, and ours.
    let ready = unsafe { CreateEventW(None, true, false, None).map(|e| own(e)) }.map_err(failed)?;
    let helper = Arc::new(launch(&name)?);
    let talk = Talk { pipe, ready, helper: helper.clone(), patience: PATIENCE, hello: kind.hello };
    talk.meet().ok_or(StartNo::Failed)?;
    Ok((talk, helper))
}

/// Starts the real one of a kind.
pub(super) struct Helper(pub(super) &'static Kind);

impl Starter for Helper {
    fn own(&self) -> Own {
        if input::run_as_administrator() {
            Own::Admin
        } else if input::own_integrity().is_some_and(|level| level >= SECURITY_MANDATORY_HIGH_RID as u32) {
            Own::Enough
        } else {
            Own::Normal
        }
    }

    fn silent(&self) -> bool {
        let read = |value: &str| {
            let policies = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
            windows_registry::LOCAL_MACHINE.open(policies).and_then(|key| key.get_u32(value)).ok()
        };
        // Tether has the rights already, and what it starts gets them too.
        self.own() != Own::Normal
            || input::could_be_administrator()
                && asks_nobody(read("EnableLUA"), read("ConsentPromptBehaviorAdmin"), read("TypeOfAdminApprovalMode"))
    }

    fn start(&self) -> Result<Started, StartNo> {
        let exe = std::env::current_exe().map_err(|_| StartNo::Failed)?;
        let (link, helper) = start_with(self.0, |name| {
            firewall::start_elevated(&exe, &format!("{} {name}", self.0.flag)).map_err(|e| match e {
                firewall::Error::Refused => StartNo::Refused,
                firewall::Error::Failed => StartNo::Failed,
            })
        })?;
        let ended = move || {
            // SAFETY: the handle is open until this returns.
            unsafe { WaitForSingleObject(raw(&helper), INFINITE) };
        };
        Ok(Started { link: Box::new(link), ended: Box::new(ended) })
    }
}

/// By Windows' settings: whether an administrator's program gets their rights without a
/// question. What is not set, or not known, counts as a question.
fn asks_nobody(lua: Option<u32>, behavior: Option<u32>, mode: Option<u32>) -> bool {
    // With "Administrator protection" (2) Windows asks every time.
    lua == Some(1) && behavior == Some(0) && mode != Some(2)
}

// The helper's end.

pub(super) struct Pipe(OwnedHandle);

impl Line for Pipe {
    fn next(&mut self, room: &mut [u8]) -> Option<usize> {
        let mut length = 0;
        // SAFETY: the room is there until this returns. One that does not fit is an error.
        unsafe { ReadFile(raw(&self.0), Some(room), Some(&mut length), None) }.ok()?;
        Some(length as usize)
    }
    fn answer(&mut self, byte: u8) -> bool {
        // SAFETY: as above.
        unsafe { WriteFile(raw(&self.0), Some(&[byte]), None, None) }.is_ok()
    }
}

/// Which program a process is, and when it was started.
fn program(id: u32) -> Option<(String, u64)> {
    let mut path = vec![0u16; 32 * 1024];
    let mut length = path.len() as u32;
    let (mut started, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [ended, kernel, user] = &mut other;
    // SAFETY: the handle is closed at the end, and the room is as long as said.
    unsafe {
        let process = own(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?);
        QueryFullProcessImageNameW(raw(&process), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).ok()?;
        GetProcessTimes(raw(&process), &mut started, ended, kernel, user).ok()?;
    }
    let started = u64::from(started.dwHighDateTime) << 32 | u64::from(started.dwLowDateTime);
    Some((String::from_utf16_lossy(&path[..length as usize]).to_lowercase(), started))
}

/// The process that started this one. With "runas" Windows names the one that asked for it,
/// not its own service that did it.
fn parent() -> Option<u32> {
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: the list is closed at the end, and the entry says how long it is.
    unsafe {
        let me = GetCurrentProcessId();
        let list = own(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut there = Process32FirstW(raw(&list), &mut entry);
        while there.is_ok() {
            if entry.th32ProcessID == me {
                return Some(entry.th32ParentProcessID);
            }
            there = Process32NextW(raw(&list), &mut entry);
        }
    }
    None
}

/// Whether that process started this one, and is the same program.
fn is_my_tether(id: u32) -> bool {
    // SAFETY: only a number.
    let me = unsafe { GetCurrentProcessId() };
    let (Some(theirs), Some(mine)) = (program(id), program(me)) else { return false };
    // One that was started later has only got the number of a parent that is gone.
    parent() == Some(id) && theirs.0 == mine.0 && theirs.1 <= mine.1
}

pub(super) fn connect(kind: &Kind, name: &str) -> Option<Pipe> {
    let name = pipe_of(kind, name)?;
    // SAFETY: the handle is ours, and everything lives until each call returns.
    unsafe {
        // Whoever has the pipe can learn nothing from it of who this is, and even less act as it.
        let opened = CreateFileW(
            &name,
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS,
            None,
        );
        let pipe = own(opened.ok()?);
        let mut server = 0;
        GetNamedPipeServerProcessId(raw(&pipe), &mut server).ok()?;
        if !is_my_tether(server) {
            return None;
        }
        SetNamedPipeHandleState(raw(&pipe), Some(&PIPE_READMODE_MESSAGE), None, None).ok()?;
        WriteFile(raw(&pipe), Some(&kind.hello), None, None).ok()?;
        Some(Pipe(pipe))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_counts_as_asking_unless_it_is_set_not_to() {
        assert!(asks_nobody(Some(1), Some(0), None) && asks_nobody(Some(1), Some(0), Some(1)));
        for (lua, behavior, mode) in [
            (Some(1), Some(5), None),
            (Some(1), Some(2), Some(1)),
            (Some(1), None, None),
            (None, Some(0), None),
            (Some(0), Some(0), None),
            (Some(1), Some(0), Some(2)),
        ] {
            assert!(!asks_nobody(lua, behavior, mode));
        }
    }
}
