//! Tether's end of the pipe. It is open to Windows' camera service and to nobody else:
//! the rule on the pipe keeps other accounts out, and the caller is asked who it is
//! before it gets anything.

use std::collections::VecDeque;
use std::os::windows::io::{AsHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tether_frames::{Ask, HELLO, PIPE_PREFIX};
use windows::core::{Error, Owned, Result, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    LocalFree, ERROR_ACCESS_DENIED, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, E_ABORT, E_INVALIDARG, HANDLE, HLOCAL,
    WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    SDDL_REVISION_1,
};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::Security::{
    CheckTokenMembership, GetTokenInformation, RevertToSelf, TokenUser, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    ReadFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, ImpersonateNamedPipeClient, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken, SetEvent,
    WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// The camera service itself, not the account it shares with other services. Made from
/// the service's name, so it is the same on every Windows; a test compares it.
pub const FRAME_SERVER: &str = "S-1-5-80-3915894004-2104103821-3047269622-1811662266-774708259";
/// Read and write bytes, read the attributes and the owner, wait. Not `GENERIC_WRITE`:
/// that contains the right to make an instance of the pipe, and so to pose as Tether.
const SERVICE_RIGHTS: &str = "0x120083";

/// Apps at once, and one that is listening.
const INSTANCES: u32 = 4;
const HELLO_WITHIN: Duration = Duration::from_secs(1);
/// After this many refusals in this time, the next caller waits a little.
const REFUSALS: usize = 5;
const REFUSALS_IN: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_secs(1);

/// What the camera part must know to find the pipe, and to know it is ours.
#[derive(Clone)]
pub struct Address {
    pub suffix: String,
    pub owner: String,
}

/// Who may ask for pictures. `Me` is for tests and is refused in the app's code by review.
// Not a way to keep the list open: `Me` can be chosen, only not by accident.
#[allow(clippy::manual_non_exhaustive)]
pub enum Who {
    CameraService,
    #[doc(hidden)]
    Me,
}

/// An app started the camera. It is on until the other end of `pipe` closes, and it ends
/// for the app's side when `pipe` is dropped. The handle was opened for overlapped use.
pub struct Used {
    pub pipe: OwnedHandle,
    pub ask: Ask,
}

/// Waits for the camera service. Dropping it ends its thread and closes the pipe; what
/// was handed out as [`Used`] stays open.
pub struct Listener {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

struct Shared {
    name: HSTRING,
    rule: Rule,
    who: Who,
    stop: Event,
    turns: AtomicU32,
}

impl Listener {
    /// `used` runs on the listener's thread, once per app that starts the camera. It
    /// must be quick, and must not drop the listener.
    pub fn start(who: Who, used: Box<dyn Fn(Used) + Send>) -> Result<(Listener, Address)> {
        let owner = my_sid()?;
        let rule = Rule::new(&rule(&owner))?;
        let mut tries = 0;
        let (suffix, name, first) = loop {
            let suffix = suffix()?;
            let name = HSTRING::from(format!("{PIPE_PREFIX}{suffix}"));
            match Instance::new(&name, &rule, true) {
                Ok(first) => break (suffix, name, first),
                // Another program holds the name: take a new one instead.
                Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() && tries < 3 => tries += 1,
                Err(e) => return Err(e),
            }
        };
        let shared = Arc::new(Shared { name, rule, who, stop: Event::new()?, turns: AtomicU32::new(0) });
        let inside = shared.clone();
        let thread =
            thread::Builder::new().name("tether-camera-pipe".into()).spawn(move || run(&inside, first, &*used))?;
        Ok((Listener { shared, thread: Some(thread) }, Address { suffix, owner }))
    }

    /// How often the thread woke because of a caller.
    #[doc(hidden)]
    pub fn turns(&self) -> u32 {
        self.shared.turns.load(Ordering::Relaxed)
    }

    #[doc(hidden)]
    pub fn thread(&self) -> BorrowedHandle<'_> {
        self.thread.as_ref().expect("only `drop` takes it").as_handle()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.stop.set();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Never waits with a time limit but for the hello of someone who is connected, and
/// after a row of refusals.
fn run(shared: &Shared, first: Instance, used: &dyn Fn(Used)) {
    let mut next = first;
    let mut refusals = Refusals::default();
    loop {
        if refusals.too_many(Instant::now()) && shared.stop.within(PAUSE) {
            return;
        }
        // One instance is always there, so the name is never free for another program.
        let connected = next.connect(&shared.stop);
        if shared.stop.within(Duration::ZERO) {
            return;
        }
        shared.turns.fetch_add(1, Ordering::Relaxed);
        if connected.is_err() {
            // It came and left again.
            next.disconnect();
            refusals.add(Instant::now());
            continue;
        }
        let client = match Instance::new(&shared.name, &shared.rule, false) {
            Ok(fresh) => std::mem::replace(&mut next, fresh),
            // No more instances: this one is let go and used again.
            Err(_) => {
                next.disconnect();
                refusals.add(Instant::now());
                continue;
            }
        };
        match hello(shared, &client) {
            Some(ask) => used(Used { pipe: client.into_handle(), ask }),
            None => refusals.add(Instant::now()),
        }
    }
}

/// What the caller asks for, if it is one that may ask.
fn hello(shared: &Shared, client: &Instance) -> Option<Ask> {
    let mut hello = [0; HELLO];
    client.read_within(&mut hello, HELLO_WITHIN, &shared.stop).ok()?;
    // The caller can only be asked for after something of it was read.
    if !allowed(client, &shared.who) {
        log::warn!("camera: a program that is not Windows' camera service was refused");
        return None;
    }
    Ask::from_bytes(&hello)
}

#[derive(Default)]
struct Refusals(VecDeque<Instant>);

impl Refusals {
    fn add(&mut self, now: Instant) {
        self.0.push_back(now);
        if self.0.len() > REFUSALS {
            self.0.pop_front();
        }
    }

    fn too_many(&self, now: Instant) -> bool {
        self.0.len() == REFUSALS && self.0.front().is_some_and(|first| now.duration_since(*first) < REFUSALS_IN)
    }
}

/// Whether the caller is Windows' camera service. Always goes back to being itself.
fn allowed(pipe: &Instance, who: &Who) -> bool {
    let wanted = match who {
        Who::CameraService => Sid::new(FRAME_SERVER),
        Who::Me => my_sid().and_then(|me| Sid::new(&me)),
    };
    let Ok(wanted) = wanted else { return false };
    // SAFETY: every handle is owned as soon as it is there; between the first call and
    // `RevertToSelf` nothing runs but one look at our own thread.
    unsafe {
        if ImpersonateNamedPipeClient(*pipe.0).is_err() {
            return false;
        }
        let mut token = HANDLE::default();
        let opened = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token);
        // A thread that cannot go back must not go on.
        if RevertToSelf().is_err() {
            std::process::abort();
        }
        if opened.is_err() {
            return false;
        }
        let token = Owned::new(token);
        let mut is = BOOL(0);
        CheckTokenMembership(Some(*token), wanted.0, &mut is).is_ok() && is.as_bool()
    }
}

/// The access rule: this user, and the camera service with as little as it needs. No
/// one else is on it, not even administrators, and nothing is inherited.
fn rule(user: &str) -> String {
    format!("O:{user}D:P(A;;GA;;;{user})(A;;{SERVICE_RIGHTS};;;{FRAME_SERVER})")
}

fn suffix() -> Result<String> {
    let mut random = [0; 16];
    // SAFETY: fills the given bytes.
    unsafe { BCryptGenRandom(None, &mut random, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok()? };
    Ok(random.iter().map(|b| format!("{b:02x}")).collect())
}

/// The account this process runs as.
pub fn my_sid() -> Result<String> {
    // SAFETY: the buffer is large enough for a user with the longest SID there is, and
    // aligned for the pointer in it; Windows' text is freed after the copy.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = Owned::new(token);
        let mut buffer = [0u64; 32];
        let place = buffer.as_mut_ptr();
        GetTokenInformation(*token, TokenUser, Some(place.cast()), size_of_val(&buffer) as u32, &mut 0)?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*place.cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let copy = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        copy.map_err(|_| E_INVALIDARG.into())
    }
}

/// A SID in Windows' own memory.
struct Sid(PSID);

impl Sid {
    fn new(text: &str) -> Result<Self> {
        let mut sid = PSID::default();
        // SAFETY: Windows gives memory of its own, freed below.
        unsafe { ConvertStringSidToSidW(&HSTRING::from(text), &mut sid)? };
        Ok(Self(sid))
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0 .0))) };
    }
}

struct Rule(PSECURITY_DESCRIPTOR);
// SAFETY: memory that nobody writes to once it is made.
unsafe impl Send for Rule {}
unsafe impl Sync for Rule {}

impl Rule {
    fn new(text: &str) -> Result<Self> {
        let mut made = PSECURITY_DESCRIPTOR::default();
        // SAFETY: as in `Sid`.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(text),
                SDDL_REVISION_1,
                &mut made,
                None,
            )?
        };
        Ok(Self(made))
    }
}

impl Drop for Rule {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0 .0))) };
    }
}

/// An event of Windows.
pub(super) struct Event(Owned<HANDLE>);
// SAFETY: a handle to an event may be used from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    /// One that stays set.
    pub fn new() -> Result<Self> {
        Self::make(true)
    }

    /// One that wakes a single wait and is not set any more.
    pub fn once() -> Result<Self> {
        Self::make(false)
    }

    fn make(stays: bool) -> Result<Self> {
        // SAFETY: a new handle, owned from here on.
        unsafe { Ok(Self(Owned::new(CreateEventW(None, stays, false, PCWSTR::null())?))) }
    }

    /// Only as long as the event lives.
    pub fn handle(&self) -> HANDLE {
        *self.0
    }

    pub fn set(&self) {
        // SAFETY: the handle lives as long as `self`.
        let _ = unsafe { SetEvent(*self.0) };
    }

    fn within(&self, patience: Duration) -> bool {
        // SAFETY: as above.
        unsafe { WaitForSingleObject(*self.0, patience.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

/// One end of the pipe: listening, or with one caller.
struct Instance(Owned<HANDLE>);
// SAFETY: a handle to a pipe may be used from any thread.
unsafe impl Send for Instance {}

impl Instance {
    fn new(name: &HSTRING, rule: &Rule, first: bool) -> Result<Self> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: rule.0 .0,
            bInheritHandle: false.into(),
        };
        let mut open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
        if first {
            open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        let kind = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: the name and the rule outlive the call.
        let handle = unsafe { CreateNamedPipeW(name, open, kind, INSTANCES, 1 << 20, 64, 0, Some(&attributes)) };
        if handle.is_invalid() {
            return Err(Error::from_thread());
        }
        // SAFETY: a new handle, owned from here on.
        Ok(Self(unsafe { Owned::new(handle) }))
    }

    /// Without a time limit: until someone calls, or `stop`.
    fn connect(&self, stop: &Event) -> Result<()> {
        // SAFETY: the overlapped structure lives until `finish` returned.
        let connected = self.finish(None, stop, |o| unsafe { ConnectNamedPipe(*self.0, Some(o)) });
        match connected {
            // The caller was quicker than we.
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
            other => other.map(drop),
        }
    }

    fn disconnect(&self) {
        // SAFETY: our own pipe.
        let _ = unsafe { DisconnectNamedPipe(*self.0) };
    }

    /// Exactly these bytes, or an error.
    fn read_within(&self, mut to: &mut [u8], patience: Duration, stop: &Event) -> Result<()> {
        let until = Instant::now() + patience;
        while !to.is_empty() {
            let left = until.saturating_duration_since(Instant::now());
            // SAFETY: `to` stays where it is until `finish` returned.
            let length = self.finish(Some(left), stop, |o| unsafe { ReadFile(*self.0, Some(to), None, Some(o)) })?;
            if length == 0 {
                return Err(E_ABORT.into());
            }
            to = &mut to[length..];
        }
        Ok(())
    }

    /// Begin one thing and wait until Windows is done with its memory, whatever comes first.
    fn finish(
        &self,
        patience: Option<Duration>,
        stop: &Event,
        begin: impl FnOnce(*mut OVERLAPPED) -> Result<()>,
    ) -> Result<usize> {
        let done = Event::new()?;
        let mut overlapped = OVERLAPPED { hEvent: *done.0, ..Default::default() };
        // A raw pointer, used until the end: Windows writes to it in between.
        let overlapped = &raw mut overlapped;
        if let Err(e) = begin(overlapped) {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                return Err(e);
            }
        }
        // SAFETY: the handles live as long as this call; Windows has let go of
        // `overlapped` when `GetOverlappedResult` returns.
        unsafe {
            let limit = patience.map_or(INFINITE, |p| p.as_millis() as u32);
            let first = WaitForMultipleObjects(&[*stop.0, *done.0], false, limit);
            let given_up = first.0 != WAIT_OBJECT_0.0 + 1;
            if given_up {
                let _ = CancelIoEx(*self.0, Some(overlapped));
            }
            let mut length = 0;
            let result = GetOverlappedResult(*self.0, overlapped, &mut length, true);
            if given_up {
                return Err(E_ABORT.into());
            }
            result.map(|()| length as usize)
        }
    }

    fn into_handle(self) -> OwnedHandle {
        // SAFETY: a valid handle, owned by what is made here from now on.
        unsafe { OwnedHandle::from_raw_handle(Owned::into_raw(self.0).0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_is_exactly_this() {
        let service = "S-1-5-80-3915894004-2104103821-3047269622-1811662266-774708259";
        assert_eq!(rule("S-1-5-21-1"), format!("O:S-1-5-21-1D:P(A;;GA;;;S-1-5-21-1)(A;;0x120083;;;{service})"));
    }

    #[test]
    fn five_refusals_in_a_row_make_a_pause() {
        let (t, mut refusals) = (Instant::now(), Refusals::default());
        for i in 0..4 {
            refusals.add(t + Duration::from_secs(i));
            assert!(!refusals.too_many(t + Duration::from_secs(i)));
        }
        refusals.add(t + Duration::from_secs(4));
        assert!(refusals.too_many(t + Duration::from_secs(9)));
        assert!(!refusals.too_many(t + Duration::from_secs(10)));
    }
}
