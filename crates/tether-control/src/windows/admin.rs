//! The helper with administrator rights: how it is started, and the pipe between it and
//! Tether. What goes over the pipe is in [`crate::admin`].
//!
//! Tether makes a pipe with a name that was never there before, for one connection, for
//! this person only and not for other PCs. Then it starts this same program with "runas"
//! and the name, and takes nobody at the pipe but the process it has just started. The
//! helper in turn says and does nothing unless the pipe is that of the process that
//! started it, and that one is the same program. Whatever is not as it should be ends both.
//!
//! The helper has no window, reads and writes no files, starts nothing and logs nothing.
//! While nobody does anything it sleeps in one read. It ends with the pipe.

use std::collections::hash_map::RandomState;
use std::ffi::c_void;
use std::hash::{BuildHasher, Hasher};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::Duration;

use tether_link::CommandError;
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
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

use super::{firewall, input};
use crate::admin::{attend, Act, End, Line, Link, Own, StartNo, Started, Starter, FLAG, MAX_MESSAGE};

/// The helper's first word, once it is sure of Tether; the number is that of the messages.
const HELLO: [u8; 2] = [b'T', 1];
/// How long a helper that was started may take to say it. A slow disk is slow to start it.
const READY: Duration = Duration::from_secs(15);
/// How long it may take for one act. Other programs may look at each key first.
const PATIENCE: Duration = Duration::from_secs(3);
const NAME: &str = "tether-admin-";

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// # Safety
/// Nobody else may close it.
unsafe fn own(handle: HANDLE) -> OwnedHandle {
    // SAFETY: as said above.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

/// A name that was never used before, and that nobody can know before the helper is started.
fn new_name() -> String {
    let number = || RandomState::new().build_hasher().finish();
    format!("{NAME}{:016x}{:016x}", number(), number())
}

/// The whole name of the pipe. `None`: Tether has never made such a one up.
fn pipe_of(name: &str) -> Option<HSTRING> {
    let number = name.strip_prefix(NAME)?;
    let fine = number.len() == 32 && number.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    fine.then(|| HSTRING::from(format!(r"\\.\pipe\{name}")))
}

// Tether's end.

/// This person's account, as text.
fn account() -> windows::core::Result<String> {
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

/// Make the pipe: the first and only one of its name, for this account only, and for no
/// program of a lower level than ordinary ones.
fn listen(name: &str) -> windows::core::Result<OwnedHandle> {
    let pipe = pipe_of(name).ok_or_else(windows::core::Error::empty)?;
    let account = account()?;
    let words = HSTRING::from(format!("O:{account}D:P(A;;GA;;;{account})S:(ML;;NWNRNX;;;ME)"));
    let mut rights = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the rights live until the pipe is made, and are freed then.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&words, SDDL_REVISION_1, &mut rights, None)?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: rights.0,
            // No program that Tether starts gets it: it ends with Tether.
            bInheritHandle: BOOL(0),
        };
        let handle = CreateNamedPipeW(
            &pipe,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            64,
            MAX_MESSAGE as u32,
            0,
            Some(&attributes),
        );
        let made = if handle.is_invalid() { Err(windows::core::Error::from_thread()) } else { Ok(own(handle)) };
        LocalFree(Some(HLOCAL(rights.0)));
        made
    }
}

/// Tether's end of the pipe. Dropped, it is closed, and the helper ends.
struct Talk {
    pipe: OwnedHandle,
    ready: OwnedHandle,
    helper: Arc<OwnedHandle>,
    patience: Duration,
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
            log::warn!("admin: somebody else was at the helper's pipe");
            return None;
        }
        let mut hello = [0u8; 8];
        // SAFETY: see `wait`.
        let length = self.wait(READY, |state| unsafe { ReadFile(pipe, Some(&mut hello), None, Some(state)) })? as usize;
        (hello.get(..length) == Some(&HELLO[..])).then_some(())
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
fn start_with(launch: impl FnOnce(&str) -> Result<OwnedHandle, StartNo>) -> Result<(Talk, Arc<OwnedHandle>), StartNo> {
    let failed = |e: windows::core::Error| {
        log::warn!("admin: no pipe, windows code {:#x}", e.code().0);
        StartNo::Failed
    };
    let name = new_name();
    // There before anybody hears its name.
    let pipe = listen(&name).map_err(failed)?;
    // SAFETY: a new event, and ours.
    let ready = unsafe { CreateEventW(None, true, false, None).map(|e| own(e)) }.map_err(failed)?;
    let helper = Arc::new(launch(&name)?);
    let talk = Talk { pipe, ready, helper: helper.clone(), patience: PATIENCE };
    talk.meet().ok_or(StartNo::Failed)?;
    Ok((talk, helper))
}

/// Starts the real one.
pub struct Helper;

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
        input::could_be_administrator()
            && asks_nobody(read("EnableLUA"), read("ConsentPromptBehaviorAdmin"), read("TypeOfAdminApprovalMode"))
    }

    fn start(&self) -> Result<Started, StartNo> {
        let exe = std::env::current_exe().map_err(|_| StartNo::Failed)?;
        let (link, helper) = start_with(|name| {
            firewall::start_elevated(&exe, &format!("{FLAG} {name}")).map_err(|e| match e {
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

struct Pipe(OwnedHandle);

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

fn connect(name: &str) -> Option<Pipe> {
    let name = pipe_of(name)?;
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
        WriteFile(raw(&pipe), Some(&HELLO), None, None).ok()?;
        Some(Pipe(pipe))
    }
}

fn serve_with(name: Option<&str>, act: impl FnMut(&Act) -> Result<(), CommandError>) -> i32 {
    let Some(mut pipe) = name.and_then(connect) else { return 1 };
    match attend(&mut pipe, act) {
        End::Closed => 0,
        End::BadMessage => 2,
    }
}

/// All that the helper is: `tether.exe --admin-input <the pipe's name>`. Gives its exit code.
pub fn serve(name: Option<&str>) -> i32 {
    // Before anything is touched: Tether's places are in real pixels.
    // SAFETY: called once, before any window or screen is asked for.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    serve_with(name, input::act)
}

/// The pipe and both checks for real, between ordinary processes: each test starts this test
/// program again as the helper. It gets no administrator rights and presses nothing; it
/// writes down what it was told to do.
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;
    use tether_link::types::{Key, Modifier, MouseButton};

    const ROLE: &str = "TETHER_TEST_ROLE";
    const PIPE: &str = "TETHER_TEST_PIPE";
    const NOTES: &str = "TETHER_TEST_NOTES";
    const DOWN: Act = Act::Button { button: MouseButton::Left, down: true };
    const UP: Act = Act::Button { button: MouseButton::Left, down: false };
    const CTRL: Act = Act::Modifier { modifier: Modifier::Ctrl, down: true };
    const NO_CTRL: Act = Act::Modifier { modifier: Modifier::Ctrl, down: false };

    fn again(program: &Path, role: &str, name: &str, notes: &Path) -> Child {
        const NO_WINDOW: u32 = 0x0800_0000;
        Command::new(program)
            .args(["--exact", "windows::admin::tests::another_process", "--nocapture"])
            .envs([(ROLE, role), (PIPE, name)])
            .env(NOTES, notes)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .unwrap()
    }

    fn me() -> PathBuf {
        std::env::current_exe().unwrap()
    }

    /// Not a test by itself: what the processes that the others start do.
    #[test]
    fn another_process() {
        let Ok(role) = std::env::var(ROLE) else { return };
        let (name, notes) = (std::env::var(PIPE).unwrap(), PathBuf::from(std::env::var_os(NOTES).unwrap()));
        let note = |act: &Act| {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&notes).unwrap();
            writeln!(file, "{:?}", act.message().unwrap()).unwrap();
        };
        let code = match role.as_str() {
            "helper" => serve_with(Some(&name), |act| {
                note(act);
                if *act == Act::Key(Key::Escape) {
                    std::thread::sleep(Duration::from_secs(1));
                }
                if *act == Act::MaskTap {
                    Err(CommandError::Failed)
                } else {
                    Ok(())
                }
            }),
            // Only the way there and back is measured.
            "fast" => serve_with(Some(&name), |_| Ok(())),
            "sleeper" => {
                std::thread::sleep(Duration::from_secs(20));
                9
            }
            "gone" => 7,
            // A helper whose parent is not the one with the pipe.
            "go-between" => again(&me(), "helper", &name, &notes).wait().unwrap().code().unwrap(),
            // Tether itself, which dies while a button and a key are held.
            "tether" => {
                let (mut link, _) = start_with(|name| Ok(again(&me(), "helper", name, &notes).into())).unwrap();
                for act in [DOWN, CTRL] {
                    assert_eq!(link.ask(&act.message().unwrap()), Some(1));
                }
                std::process::abort();
            }
            _ => 8,
        };
        std::process::exit(code);
    }

    struct Notes(tempfile::TempDir);

    impl Notes {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn path(&self) -> PathBuf {
            self.0.path().join("notes")
        }
        fn are(&self, acts: &[Act]) -> bool {
            let lines: String = acts.iter().map(|a| format!("{:?}\n", a.message().unwrap())).collect();
            std::fs::read_to_string(self.path()).unwrap_or_default() == lines
        }
        fn until(&self, acts: &[Act]) {
            let start = Instant::now();
            while !self.are(acts) {
                assert!(start.elapsed() < Duration::from_secs(10), "{:?}", std::fs::read_to_string(self.path()));
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        /// A helper as Tether starts it, but with ordinary rights.
        fn helper(&self) -> (Talk, Arc<OwnedHandle>) {
            start_with(|name| Ok(again(&me(), "helper", name, &self.path()).into())).unwrap()
        }
    }

    fn code(process: &OwnedHandle) -> u32 {
        use windows::Win32::System::Threading::GetExitCodeProcess;
        let mut code = 0;
        unsafe {
            assert_eq!(WaitForSingleObject(raw(process), 10_000), WAIT_OBJECT_0, "it did not end");
            GetExitCodeProcess(raw(process), &mut code).unwrap();
        }
        code
    }

    fn say(link: &mut Talk, act: &Act) -> Option<u8> {
        link.ask(&act.message().unwrap())
    }

    #[test]
    fn what_tether_says_is_done_in_order_and_let_go_when_it_closes_the_pipe() {
        let notes = Notes::new();
        let (mut link, helper) = notes.helper();
        let text = Act::Text("Ä 🙂".repeat(100));
        for act in [&CTRL, &Act::Key(Key::C), &text, &DOWN] {
            assert_eq!(say(&mut link, act), Some(1), "{act:?}");
        }
        assert_eq!(say(&mut link, &Act::MaskTap), Some(3), "what Windows refused is told");
        assert!(notes.are(&[CTRL, Act::Key(Key::C), text.clone(), DOWN, Act::MaskTap]));
        drop(link);
        assert_eq!(code(&helper), 0);
        assert!(notes.are(&[CTRL, Act::Key(Key::C), text, DOWN, Act::MaskTap, UP, NO_CTRL]));
    }

    #[test]
    fn when_tether_dies_the_helper_lets_go_and_ends() {
        let notes = Notes::new();
        let mut tether = again(&me(), "tether", "-", &notes.path());
        assert!(!tether.wait().unwrap().success());
        notes.until(&[DOWN, CTRL, UP, NO_CTRL]);
    }

    #[test]
    fn a_message_that_tether_never_says_ends_it() {
        for bad in [&[99u8, 1][..], &[1, 0], &[0; 16], &[b'x'; MAX_MESSAGE + 40]] {
            let notes = Notes::new();
            let (mut link, helper) = notes.helper();
            assert_eq!(say(&mut link, &DOWN), Some(1));
            assert_eq!(link.ask(bad), None);
            assert!([0, 2].contains(&code(&helper)));
            assert!(notes.are(&[DOWN, UP]));
            assert_eq!(say(&mut link, &DOWN), None, "nobody is there any more");
        }
    }

    #[test]
    fn a_stranger_at_the_pipe_is_turned_away() {
        let notes = Notes::new();
        let mut stranger = None;
        let started = Instant::now();
        let no = start_with(|name| {
            // This process, quicker than the helper.
            let name = pipe_of(name).unwrap();
            let open = |name| unsafe {
                CreateFileW(
                    name,
                    GENERIC_READ.0 | GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    Default::default(),
                    None,
                )
            };
            let pipe = unsafe { own(open(&name).unwrap()) };
            // It even says the right word.
            unsafe { WriteFile(raw(&pipe), Some(&HELLO), None, None) }.unwrap();
            // And there is room for one only.
            assert!(open(&name).is_err());
            stranger = Some(pipe);
            Ok(again(&me(), "sleeper", "-", &notes.path()).into())
        });
        assert!(no.is_err());
        assert!(started.elapsed() < Duration::from_secs(5), "nobody was waited for");
        let mut room = [0u8; 8];
        let stranger = stranger.unwrap();
        assert!(unsafe { ReadFile(raw(&stranger), Some(&mut room), None, None) }.is_err(), "it heard something");
    }

    #[test]
    fn the_helper_does_nothing_for_a_tether_that_did_not_start_it() {
        let (name, notes) = (new_name(), Notes::new());
        let _pipe = listen(&name).unwrap();
        // This process has the pipe, and the go-between starts the helper.
        let mut between = again(&me(), "go-between", &name, &notes.path());
        assert_eq!(between.wait().unwrap().code(), Some(1));
        assert!(notes.are(&[]));
    }

    #[test]
    fn the_helper_does_nothing_for_another_program() {
        let notes = Notes::new();
        let copy = notes.0.path().join("other.exe");
        std::fs::copy(me(), &copy).unwrap();
        let mut ended = None;
        let no = start_with(|name| {
            let helper: OwnedHandle = again(&copy, "helper", name, &notes.path()).into();
            ended = helper.try_clone().ok();
            Ok(helper)
        });
        assert!(no.is_err());
        assert_eq!(code(&ended.unwrap()), 1);
        assert!(notes.are(&[]));
    }

    #[test]
    fn a_helper_that_does_not_come_is_not_waited_for() {
        let notes = Notes::new();
        let started = Instant::now();
        assert!(start_with(|_| Ok(again(&me(), "gone", "-", &notes.path()).into())).is_err());
        assert!(matches!(start_with(|_| Err(StartNo::Refused)), Err(StartNo::Refused)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_end_of_the_helper_is_noticed() {
        let notes = Notes::new();
        let (mut link, helper) = notes.helper();
        assert_eq!(say(&mut link, &DOWN), Some(1));
        // As from the Task Manager.
        unsafe { windows::Win32::System::Threading::TerminateProcess(raw(&helper), 5) }.unwrap();
        assert_eq!(code(&helper), 5);
        assert_eq!(say(&mut link, &UP), None);
    }

    #[test]
    fn one_that_hangs_is_given_up() {
        let notes = Notes::new();
        let (mut link, helper) = notes.helper();
        link.patience = Duration::from_millis(100);
        let started = Instant::now();
        assert_eq!(say(&mut link, &Act::Key(Key::Escape)), None);
        assert!(started.elapsed() < Duration::from_millis(900));
        drop(link);
        assert_eq!(code(&helper), 0);
    }

    #[test]
    fn a_pipe_that_is_there_already_is_not_used() {
        let name = new_name();
        let _first = listen(&name).unwrap();
        assert!(listen(&name).is_err());
        assert_ne!(new_name(), new_name());
    }

    #[test]
    fn only_a_name_that_tether_makes_up_is_opened() {
        assert!(pipe_of(&new_name()).is_some());
        let long = format!("{NAME}{}", "0".repeat(33));
        for name in ["", "x", NAME, &long, r"C:\file", r"\\pc\pipe\tether-admin-00000000000000000000000000000000"] {
            assert!(pipe_of(name).is_none() && serve_with(Some(name), |_| panic!()) == 1, "{name}");
        }
        assert!(pipe_of(&format!("{NAME}{}", "../".repeat(11))[..NAME.len() + 32]).is_none());
        assert_eq!(serve_with(None, |_| panic!()), 1);
    }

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

    /// `cargo test --release -p tether-control --lib -- --ignored --nocapture the_way_there`
    #[test]
    #[ignore = "measures"]
    fn the_way_there_and_back_is_short() {
        let notes = Notes::new();
        let (mut link, _helper) = start_with(|name| Ok(again(&me(), "fast", name, &notes.path()).into())).unwrap();
        let message = Act::Move { dx: 1, dy: 1 }.message().unwrap();
        for (what, pause) in [("one after the other", 0), ("125 a second", 8)] {
            let mut took: Vec<Duration> = (0..if pause == 0 { 20_000 } else { 1_000 })
                .map(|_| {
                    std::thread::sleep(Duration::from_millis(pause));
                    let start = Instant::now();
                    assert_eq!(link.ask(&message), Some(1));
                    start.elapsed()
                })
                .collect();
            took.sort();
            let at = |part: f64| took[(took.len() as f64 * part) as usize];
            println!("{what}: half within {:?}, 99 of 100 within {:?}", at(0.5), at(0.99));
        }
    }
}
