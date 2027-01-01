//! The way between `tether.exe --mcp` and the running Tether: a local pipe of Windows.
//!
//! It takes only the same person in the same Windows session: other accounts are kept out
//! by the pipe's own rights, programs with fewer rights (a browser's pages) by its level,
//! and other PCs by a flag. Each question is a connection of its own, one line there and
//! one line back. While nobody asks, one pipe waits and one thread sleeps on it.

use std::collections::hash_map::RandomState;
use std::ffi::c_void;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_PIPE_BUSY,
    ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, RevertToSelf, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientSessionId, GetNamedPipeServerProcessId,
    ImpersonateNamedPipeClient, PeekNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, OpenEventW, OpenProcess, OpenProcessToken,
    OpenThreadToken, QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use crate::desk::{Desk, LONGEST};
use crate::mcp::Lost;
use crate::wire::{Answer, Ask, MAX_ANSWER, MAX_ASK};

/// Most connections at once.
pub const MAX_CONNECTIONS: u32 = 4;
/// Somebody who connects and says nothing is not waited for longer than this.
const SILENCE: Duration = Duration::from_secs(2);
/// How long the go-between waits for one of the four places.
const WAIT_FOR_PLACE: Duration = Duration::from_secs(3);
/// How long it waits for the answer: a little longer than Tether takes at most.
const WAIT_FOR_ANSWER: Duration = LONGEST.saturating_add(Duration::from_secs(2));

/// Where Tether sits, and which program it has to be.
#[derive(Clone, Debug)]
pub struct Place {
    name: String,
    /// `None`: the same program as this one.
    exe: Option<String>,
}

impl Place {
    /// The one of the installed Tether in this Windows session.
    pub fn real() -> Self {
        Self { name: format!("tether-mcp-{}", session()), exe: None }
    }

    /// Another one, for tests. It can never be the real one: a number follows
    /// `tether-mcp-` there.
    pub fn test(name: &str, exe: &str) -> Self {
        let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        Self { name: format!("tether-mcp-test-{name}"), exe: Some(exe.to_owned()) }
    }

    fn pipe(&self) -> HSTRING {
        HSTRING::from(format!(r"\\.\pipe\{}", self.name))
    }

    /// A name that was never used before.
    fn news(&self) -> String {
        format!(r"Local\{}-{:016x}", self.name, RandomState::new().build_hasher().finish())
    }
}

fn session() -> u32 {
    let mut session = 0;
    // Only fails for a process that is not there.
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    session
}

struct Owned(HANDLE);

// A handle may be used and closed on any thread.
unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn event(name: Option<&str>, rights: Option<&Rights>) -> windows::core::Result<Owned> {
    let attributes = rights.map(Rights::attributes);
    let attributes = attributes.as_ref().map(std::ptr::from_ref);
    let made = match name {
        Some(name) => unsafe { CreateEventW(attributes, true, false, &HSTRING::from(name)) },
        None => unsafe { CreateEventW(attributes, true, false, None) },
    };
    made.map(Owned)
}

fn millis(left: Duration) -> u32 {
    // Rounded up, so that a loop does not spin through the last millisecond.
    u32::try_from(left.as_micros().div_ceil(1000)).unwrap_or(INFINITE - 1).min(INFINITE - 1)
}

/// Which of `handles` came first; `None`: time is up.
fn wait(handles: &[HANDLE], until: Option<Instant>) -> Option<usize> {
    let time = until.map_or(INFINITE, |until| millis(until.saturating_duration_since(Instant::now())));
    let answer = unsafe { WaitForMultipleObjects(handles, false, time) };
    if answer == WAIT_TIMEOUT {
        return None;
    }
    let first = answer.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    // Anything else is a failure; so are the handles after it.
    (first < handles.len()).then_some(first)
}

/// Why nothing more comes or goes over a pipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// The other end closed it, or Windows failed.
    Closed,
    Late,
    Stopped,
}

/// Begin something on `pipe` and wait until it is done, until `until`, or until `stop`.
fn overlapped(
    pipe: HANDLE,
    stop: Option<HANDLE>,
    until: Option<Instant>,
    begin: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
) -> Result<u32, End> {
    let ready = event(None, None).map_err(|_| End::Closed)?;
    let mut state = OVERLAPPED { hEvent: ready.0, ..Default::default() };
    let mut count = 0;
    match begin(&mut state) {
        Ok(()) => {}
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
            let handles: Vec<HANDLE> = [Some(ready.0), stop].into_iter().flatten().collect();
            let end = match wait(&handles, until) {
                Some(0) => None,
                Some(_) => Some(End::Stopped),
                None => Some(End::Late),
            };
            if let Some(end) = end {
                // Windows writes to `state` and the buffer until this is over.
                unsafe {
                    let _ = CancelIoEx(pipe, Some(&state));
                    let _ = GetOverlappedResult(pipe, &state, &mut count, true);
                }
                return Err(end);
            }
        }
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => return Ok(0),
        Err(_) => return Err(End::Closed),
    }
    unsafe { GetOverlappedResult(pipe, &state, &mut count, true) }.map_err(|_| End::Closed)?;
    Ok(count)
}

/// One line without its end. `None`: it is longer than `most`.
fn read_line(pipe: HANDLE, most: usize, stop: Option<HANDLE>, until: Instant) -> Result<Option<Vec<u8>>, End> {
    let mut line = Vec::new();
    let mut part = vec![0u8; 4096];
    loop {
        let count =
            overlapped(pipe, stop, Some(until), |state| unsafe { ReadFile(pipe, Some(&mut part), None, Some(state)) })?
                as usize;
        if count == 0 {
            return Err(End::Closed);
        }
        let part = &part[..count.min(4096)];
        let end = part.iter().position(|b| *b == b'\n');
        line.extend_from_slice(&part[..end.unwrap_or(part.len())]);
        if line.len() > most {
            return Ok(None);
        }
        if end.is_some() {
            return Ok(Some(line));
        }
    }
}

fn write_line(pipe: HANDLE, text: &str, stop: Option<HANDLE>, until: Instant) -> Result<(), End> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(b'\n');
    let mut left = bytes.as_slice();
    while !left.is_empty() {
        let part = &left[..left.len().min(32 * 1024)];
        let count =
            overlapped(pipe, stop, Some(until), |state| unsafe { WriteFile(pipe, Some(part), None, Some(state)) })?;
        if count == 0 {
            return Err(End::Closed);
        }
        left = &left[count as usize..];
    }
    Ok(())
}

// Who somebody is.

/// The account of a token, as text.
fn account(token: &Owned) -> windows::core::Result<String> {
    let mut length = 0;
    // Says only how much room it takes.
    let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &mut length) };
    // In pieces of eight bytes, as a pointer comes first in it.
    let mut room = vec![0u64; (length as usize).div_ceil(8).max(1)];
    let place = room.as_mut_ptr().cast::<c_void>();
    unsafe { GetTokenInformation(token.0, TokenUser, Some(place), length, &mut length) }?;
    let user = unsafe { &*place.cast::<TOKEN_USER>() };
    let mut text = PWSTR::null();
    unsafe {
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let account = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        account.map_err(|_| windows::core::Error::empty())
    }
}

fn my_account() -> windows::core::Result<String> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }?;
    account(&Owned(token))
}

/// The account of whoever wrote to this pipe. It has to have been read from first.
fn their_account(pipe: HANDLE) -> windows::core::Result<String> {
    unsafe { ImpersonateNamedPipeClient(pipe) }?;
    let mut token = HANDLE::default();
    let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) };
    if unsafe { RevertToSelf() }.is_err() {
        // This thread would go on as somebody else.
        std::process::abort();
    }
    opened?;
    account(&Owned(token))
}

/// Only this account may open it, and no program of a lower level than ordinary ones.
struct Rights(PSECURITY_DESCRIPTOR);

impl Rights {
    fn only(account: &str) -> windows::core::Result<Self> {
        let words = format!("O:{account}D:P(A;;GA;;;{account})S:(ML;;NWNRNX;;;ME)");
        let mut made = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(words),
                SDDL_REVISION_1,
                &mut made,
                None,
            )
        }?;
        Ok(Self(made))
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0 .0,
            bInheritHandle: BOOL(0),
        }
    }
}

impl Drop for Rights {
    fn drop(&mut self) {
        unsafe { LocalFree(Some(HLOCAL(self.0 .0))) };
    }
}

unsafe impl Send for Rights {}
unsafe impl Sync for Rights {}

// The running Tether's end.

struct Places {
    /// How many pipes there are, with the one that waits.
    pipes: u32,
    /// All of them are taken: the next one that is done is handed back here.
    wanted: bool,
    back: Option<Owned>,
}

struct Shared {
    place: Place,
    desk: Desk,
    account: String,
    session: u32,
    rights: Rights,
    stop: Owned,
    places: Mutex<Places>,
    freed: Condvar,
    /// The event that is set when the list of tools changes, and its name.
    news: Mutex<Option<(Owned, String)>>,
    /// Nobody waits for Claude any more, though it is on.
    lost: AtomicBool,
    /// For a test: Windows gives neither a pipe nor a thread.
    #[cfg(test)]
    bare: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Shared {
    fn pipe(&self, first: bool) -> windows::core::Result<Owned> {
        #[cfg(test)]
        if self.bare.load(Ordering::SeqCst) {
            return Err(windows::core::Error::empty());
        }
        let only = if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { Default::default() };
        let handle = unsafe {
            CreateNamedPipeW(
                &self.place.pipe(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | only,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                MAX_CONNECTIONS,
                4096,
                4096,
                0,
                Some(&self.rights.attributes()),
            )
        };
        if handle.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        Ok(Owned(handle))
    }

    fn new_news(&self) -> Option<(Owned, String)> {
        let name = self.place.news();
        event(Some(&name), Some(&self.rights)).ok().map(|e| (e, name))
    }

    fn stopped(&self) -> bool {
        wait(&[self.stop.0], Some(Instant::now())).is_some()
    }

    fn accept(self: Arc<Self>, pipe: Owned) {
        // One of the pipes is this thread's, until it returns.
        self.clone().accept_all(pipe);
        lock(&self.places).pipes -= 1;
        self.freed.notify_all();
    }

    fn accept_all(self: Arc<Self>, mut pipe: Owned) {
        loop {
            let handle = pipe.0;
            match overlapped(handle, Some(self.stop.0), None, |state| unsafe { ConnectNamedPipe(handle, Some(state)) })
            {
                Ok(_) => {}
                Err(End::Stopped) => return,
                Err(_) => {
                    // Somebody who left before the pipe looked. The same one waits again.
                    let _ = unsafe { DisconnectNamedPipe(handle) };
                    if wait(&[self.stop.0], Some(Instant::now() + Duration::from_millis(20))).is_some() {
                        return;
                    }
                    continue;
                }
            }
            // The next one is there before this one can be gone, so that the name always
            // stays with Tether. The last place is only given once another is handed back.
            let next = {
                let mut places = lock(&self.places);
                let next = if places.pipes < MAX_CONNECTIONS {
                    self.pipe(false).ok().inspect(|_| places.pipes += 1)
                } else {
                    None
                };
                // Under the same lock: one that is done just now has to hand its pipe back.
                places.wanted = next.is_none();
                next
            };
            let shared = self.clone();
            let started = self.thread(move || {
                shared.talk(pipe.0);
                let _ = unsafe { DisconnectNamedPipe(pipe.0) };
                let mut places = lock(&shared.places);
                if places.wanted {
                    places.wanted = false;
                    places.back = Some(pipe);
                } else {
                    // Closed first: who waits for the last one wants the name to be free.
                    drop(pipe);
                    places.pipes -= 1;
                }
                shared.freed.notify_all();
            });
            if started.is_err() {
                // Its pipe is closed with the thread that never was.
                let mut places = lock(&self.places);
                places.pipes -= 1;
                places.wanted = false;
            }
            pipe = match next {
                Some(next) => next,
                None => {
                    let mut places = lock(&self.places);
                    loop {
                        if let Some(back) = places.back.take() {
                            break back;
                        }
                        if places.pipes == 0 || !places.wanted {
                            // No thread could be started: begin anew.
                            match self.pipe(false) {
                                Ok(new) => {
                                    places.pipes += 1;
                                    break new;
                                }
                                Err(_) => {
                                    log::error!("claude: no pipe");
                                    // For the thread that takes one off at its end.
                                    places.pipes += 1;
                                    drop(places);
                                    self.lost.store(true, Ordering::SeqCst);
                                    self.desk.tell();
                                    return;
                                }
                            }
                        }
                        places = self.freed.wait(places).unwrap_or_else(|p| p.into_inner());
                    }
                }
            };
        }
    }

    fn thread(&self, work: impl FnOnce() + Send + 'static) -> std::io::Result<JoinHandle<()>> {
        #[cfg(test)]
        if self.bare.load(Ordering::SeqCst) {
            return Err(std::io::ErrorKind::OutOfMemory.into());
        }
        std::thread::Builder::new().name("claude-pipe".into()).spawn(work)
    }

    /// One question and its answer.
    fn talk(&self, pipe: HANDLE) {
        let stop = Some(self.stop.0);
        let until = Instant::now() + SILENCE;
        let mut theirs = u32::MAX;
        let near = unsafe { GetNamedPipeClientSessionId(pipe, &mut theirs) }.is_ok() && theirs == self.session;
        let Ok(line) = read_line(pipe, MAX_ASK, stop, until) else { return };
        // What they wrote is not looked at before it is known who they are.
        if !near || their_account(pipe).ok().as_ref() != Some(&self.account) {
            log::warn!("claude: somebody else at the pipe was turned away");
            return;
        }
        let answer = match line {
            None => Answer::refused("That is too long for Tether."),
            Some(line) => {
                let gone = || self.stopped() || unsafe { PeekNamedPipe(pipe, None, 0, None, None, None) }.is_err();
                let news = lock(&self.news).as_ref().map(|n| n.1.clone());
                self.desk.answer(&line, news, &gone)
            }
        };
        // Also while stopping: a call that was carried out is said to be.
        let until = Instant::now() + SILENCE;
        if write_line(pipe, &answer.line(), None, until).is_ok() {
            // Closing now would take the answer away from under them: they close first. What
            // they still write is thrown away.
            let mut rest = [0u8; 1024];
            let mut more = || {
                overlapped(pipe, None, Some(until), |state| unsafe {
                    ReadFile(pipe, Some(&mut rest), None, Some(state))
                })
            };
            while more().is_ok_and(|count| count > 0) {}
        }
    }
}

/// The pipe while the switch is on. Dropped, it is gone at once, and so is every
/// connection.
pub struct Server {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(place: Place, desk: Desk) -> Result<Self, String> {
        let words = |e: windows::core::Error| format!("no pipe for Claude: {:#010x}", e.code().0);
        let account = my_account().map_err(words)?;
        let rights = Rights::only(&account).map_err(words)?;
        let shared = Arc::new(Shared {
            place,
            desk,
            account,
            session: session(),
            rights,
            stop: event(None, None).map_err(words)?,
            places: Mutex::new(Places { pipes: 1, wanted: false, back: None }),
            freed: Condvar::new(),
            news: Mutex::new(None),
            lost: AtomicBool::new(false),
            #[cfg(test)]
            bare: AtomicBool::new(false),
        });
        // Fails if somebody else has the name.
        let first = shared.pipe(true).map_err(words)?;
        *lock(&shared.news) = shared.new_news();
        let accept = shared.clone();
        let thread = std::thread::Builder::new()
            .name("claude-wait".into())
            .stack_size(128 * 1024)
            .spawn(move || accept.accept(first))
            .map_err(|_| "no thread for Claude".to_string())?;
        Ok(Self { shared, thread: Some(thread) })
    }

    /// Windows gave no new pipe, and nobody waits any more. Only a new server helps.
    pub fn lost(&self) -> bool {
        self.shared.lost.load(Ordering::SeqCst)
    }

    /// The list of tools has changed: every connected Claude hears of it.
    pub fn changed(&self) {
        let next = self.shared.new_news();
        let before = std::mem::replace(&mut *lock(&self.shared.news), next);
        if let Some((event, _)) = before {
            let _ = unsafe { SetEvent(event.0) };
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.shared.stop.0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // The name is free once the last pipe is closed, and then it can be turned on again.
        let places = lock(&self.shared.places);
        let last = 2 * SILENCE;
        drop(self.shared.freed.wait_timeout_while(places, last, |p| p.pipes > 0).unwrap_or_else(|p| p.into_inner()));
        // Nothing to look at any more: that is news too.
        if let Some((event, _)) = lock(&self.shared.news).take() {
            let _ = unsafe { SetEvent(event.0) };
        }
    }
}

// The go-between's end.

/// The running Tether, to notice when it ends.
pub struct Tether(Owned);

fn program(process: &Owned) -> windows::core::Result<String> {
    let mut path = vec![0u16; 32 * 1024];
    let mut length = path.len() as u32;
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length) }?;
    Ok(String::from_utf16_lossy(&path[..length as usize]))
}

fn who_serves(pipe: &Owned, place: &Place) -> Result<Tether, Lost> {
    let mut id = 0;
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut id) }.map_err(|_| Lost::NotTether)?;
    // Without the second right the end of Tether is noticed later, and that is all.
    let open = |rights| unsafe { OpenProcess(rights, false, id) };
    let process = open(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)
        .or_else(|_| open(PROCESS_QUERY_LIMITED_INFORMATION))
        .map(Owned)
        .map_err(|_| Lost::NotTether)?;
    let theirs = program(&process).map_err(|_| Lost::NotTether)?;
    let right = match &place.exe {
        Some(exe) => exe.replace('/', "\\"),
        // A copy, as Windows gives it only for a real handle.
        None => {
            let me = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, GetCurrentProcessId()) };
            me.map(Owned).and_then(|me| program(&me)).map_err(|_| Lost::NotTether)?
        }
    };
    // Whoever took the name while Tether was closed is not asked anything.
    (theirs.to_lowercase() == right.to_lowercase()).then_some(Tether(process)).ok_or(Lost::NotTether)
}

fn connect(place: &Place) -> Result<Owned, Lost> {
    let until = Instant::now() + WAIT_FOR_PLACE;
    let name = place.pipe();
    loop {
        // The other end may learn who asks, and may not act as them.
        let opened = unsafe {
            CreateFileW(
                &name,
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        };
        match opened {
            Ok(pipe) => return Ok(Owned(pipe)),
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Err(Lost::NotThere),
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => return Err(Lost::NotTether),
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() => {
                let left = millis(until.saturating_duration_since(Instant::now()));
                if left == 0 {
                    return Err(Lost::Busy);
                }
                // Whether it worked does not matter: the next try tells.
                let _ = unsafe { WaitNamedPipeW(&name, left) };
            }
            Err(_) => return Err(Lost::Broken),
        }
    }
}

/// Ask the running Tether one thing.
pub fn ask(place: &Place, ask: &Ask) -> Result<(Answer, Tether), Lost> {
    let line = serde_json::to_string(ask).map_err(|_| Lost::Broken)?;
    if line.len() > MAX_ASK {
        return Err(Lost::TooLong);
    }
    let pipe = connect(place)?;
    let tether = who_serves(&pipe, place)?;
    let until = Instant::now() + WAIT_FOR_ANSWER;
    write_line(pipe.0, &line, None, until).map_err(|_| Lost::Broken)?;
    let answer = read_line(pipe.0, MAX_ANSWER, None, until).ok().flatten().ok_or(Lost::Broken)?;
    let answer = serde_json::from_slice(&answer).map_err(|_| Lost::Broken)?;
    Ok((answer, tether))
}

/// Sleep until the list of tools changes or Tether ends; where Windows does not let its end
/// be seen, at most for `at_most`.
pub fn wait_for_news(tether: &Tether, news: Option<&str>, at_most: Duration) {
    let event = news
        .and_then(|name| unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) }.ok())
        .map(Owned);
    let Some(event) = event else {
        // It changed between the answer and now, or it cannot be waited for.
        std::thread::sleep(Duration::from_millis(500));
        return;
    };
    let ended = unsafe { WaitForMultipleObjects(&[tether.0 .0], false, 0) };
    if ended == WAIT_TIMEOUT {
        let _ = wait(&[event.0, tether.0 .0], None);
    } else if ended != WAIT_OBJECT_0 {
        let _ = wait(&[event.0], Some(Instant::now() + at_most));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::{Done, No, Works};

    struct Nothing;

    impl Works for Nothing {
        fn carry(&self, _: tether_actions::Call) -> Result<Done, No> {
            Err("Nothing.".into())
        }
    }

    /// As installed, both ends are the same program. The name is one for tests: the real one
    /// is never opened here, as an installed Tether may be behind it.
    #[test]
    fn the_same_program_at_both_ends_is_known_without_being_told_its_path() {
        let place = Place { name: format!("tether-mcp-test-same{}", std::process::id()), exe: None };
        let desk = Desk::new(Nothing, || {});
        let _server = Server::start(place.clone(), desk).unwrap();
        assert!(matches!(ask(&place, &Ask::Tools), Ok((Answer::Refused { .. }, _))));
    }

    /// Before, the page went on saying that all is well.
    #[test]
    fn it_says_so_when_windows_gives_no_more_pipes() {
        let place = Place { name: format!("tether-mcp-test-bare{}", std::process::id()), exe: None };
        let told = Arc::new(AtomicBool::new(false));
        let tell = told.clone();
        let desk = Desk::new(Nothing, move || tell.store(true, Ordering::SeqCst));
        let server = Server::start(place.clone(), desk.clone()).unwrap();
        assert!(ask(&place, &Ask::Tools).is_ok() && !server.lost());
        // The first question's pipe is closed a moment after its answer. Until then it would
        // be handed back and go on, which is right, and not what is tried here.
        let until = Instant::now() + Duration::from_secs(5);
        while lock(&server.shared.places).pipes > 1 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        server.shared.bare.store(true, Ordering::SeqCst);
        // The pipe that waits is the last one.
        assert!(ask(&place, &Ask::Tools).is_err());
        let until = Instant::now() + Duration::from_secs(5);
        while !told.load(Ordering::SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(told.load(Ordering::SeqCst) && server.lost());
        drop(server);
        // Turned on again, as the page says.
        let _server = Server::start(place.clone(), desk).unwrap();
        assert!(ask(&place, &Ask::Tools).is_ok());
    }

    #[test]
    fn a_name_for_tests_is_never_the_real_one() {
        let real = Place::real();
        assert!(real.name.strip_prefix("tether-mcp-").unwrap().parse::<u32>().is_ok() && real.exe.is_none());
        for name in ["", "1", "../1", r"\\.\pipe\tether-mcp-1", "-1"] {
            let test = Place::test(name, "x").name;
            assert!(test.starts_with("tether-mcp-test-") && !test[16..].contains(['\\', '/', '.', '-']), "{test}");
        }
    }
}
