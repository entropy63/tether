//! The client end of the pipe: finds Tether, says what is wanted, takes pictures in.

use tether_frames::{Ask, Format, Head, HEAD, PIPE_PREFIX};
use windows::core::{Error, Owned, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    LocalFree, ERROR_IO_PENDING, E_ABORT, E_ACCESSDENIED, E_INVALIDARG, HANDLE, HLOCAL, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{ConvertStringSidToSidW, GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{EqualSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use crate::source::Settings;
use crate::stream::{Core, Run};

/// Between two tries to reach Tether, in milliseconds. Only while an app has the camera on.
const RETRY_PIPE: u32 = 200;
/// Read and write bytes, read the attributes and the owner, wait. Not "write" as a
/// whole, which the pipe's rule does not allow.
const RIGHTS: u32 = 0x0012_0083;

/// An event of Windows that stays set.
pub(crate) struct Event(Owned<HANDLE>);
// SAFETY: a handle to an event may be used from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> Result<Self> {
        // SAFETY: a new handle, owned from here on.
        unsafe { Ok(Self(Owned::new(CreateEventW(None, true, false, PCWSTR::null())?))) }
    }

    pub fn set(&self) {
        // SAFETY: the handle lives as long as `self`.
        let _ = unsafe { SetEvent(*self.0) };
    }

    fn within(&self, milliseconds: u32) -> bool {
        // SAFETY: as above.
        unsafe { WaitForSingleObject(*self.0, milliseconds) == WAIT_OBJECT_0 }
    }
}

/// Until `run` ends: connect to Tether, say what is wanted, take pictures in.
pub(crate) fn read(core: &Core, run: &Run, settings: &Settings) {
    let name = HSTRING::from(format!("{PIPE_PREFIX}{}", settings.pipe));
    loop {
        if let Ok(pipe) = open(&name, &settings.owner) {
            let _ = take(core, run, pipe);
        }
        core.alone(run);
        if run.ended.within(RETRY_PIPE) {
            return;
        }
    }
}

fn open(name: &HSTRING, owner: &str) -> Result<Owned<HANDLE>> {
    // SAFETY: every pointer Windows fills is checked or freed here; the handle is owned
    // as soon as it is there.
    unsafe {
        // Tether may ask who we are, but not act as us.
        let how = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        let pipe = Owned::new(CreateFileW(name, RIGHTS, FILE_SHARE_NONE, None, OPEN_EXISTING, how, None)?);
        // Only a pipe that Tether's own account made.
        let (mut found, mut all) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
        GetSecurityInfo(
            *pipe,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut found),
            None,
            None,
            None,
            Some(&mut all),
        )
        .ok()?;
        let mut wanted = PSID::default();
        let read = ConvertStringSidToSidW(&HSTRING::from(owner), &mut wanted);
        let same = read.is_ok() && !found.is_invalid() && EqualSid(found, wanted).is_ok();
        LocalFree(Some(HLOCAL(all.0)));
        if !wanted.is_invalid() {
            LocalFree(Some(HLOCAL(wanted.0)));
        }
        if same {
            Ok(pipe)
        } else {
            Err(E_ACCESSDENIED.into())
        }
    }
}

fn take(core: &Core, run: &Run, pipe: Owned<HANDLE>) -> Result<()> {
    let end = End { pipe, ended: &run.ended, moved: Event::new()? };
    let Format { size, fps, .. } = run.format;
    end.write(&Ask { size, fps }.to_bytes())?;
    let mut spare = None;
    let mut any = false;
    loop {
        let mut head = [0; HEAD];
        end.read(&mut head)?;
        let head = Head::from_bytes(&head, size).ok_or_else(|| Error::from(E_INVALIDARG))?;
        if head.length == 0 {
            // Without a picture on this pipe, the last one is of an older pipe.
            if any {
                core.heard(run);
            }
            continue;
        }
        let mut picture = spare.take().unwrap_or_else(|| vec![0; size.nv12()]);
        end.read(&mut picture)?;
        spare = core.picture(run, picture);
        any = true;
    }
}

/// Our end of an open pipe. Every wait on it ends when the use of the camera ends.
struct End<'a> {
    pipe: Owned<HANDLE>,
    ended: &'a Event,
    moved: Event,
}

impl End<'_> {
    /// All of it, or an error.
    fn read(&self, mut to: &mut [u8]) -> Result<()> {
        while !to.is_empty() {
            // SAFETY: `to` stays where it is until `finish` returned.
            let length = self.finish(|o| unsafe { ReadFile(*self.pipe, Some(to), None, Some(o)) })?;
            to = &mut to[length..];
        }
        Ok(())
    }

    fn write(&self, mut from: &[u8]) -> Result<()> {
        while !from.is_empty() {
            // SAFETY: as in `read`.
            let length = self.finish(|o| unsafe { WriteFile(*self.pipe, Some(from), None, Some(o)) })?;
            from = &from[length..];
        }
        Ok(())
    }

    /// Begin one transfer and wait until Windows is done with its memory, whatever
    /// comes first. Never 0 bytes.
    fn finish(&self, begin: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Result<usize> {
        let mut overlapped = OVERLAPPED { hEvent: *self.moved.0, ..Default::default() };
        // A raw pointer, used until the end: Windows writes to it in between.
        let overlapped = &raw mut overlapped;
        if let Err(e) = begin(overlapped) {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                return Err(e);
            }
        }
        // SAFETY: the handles live as long as `self`; `overlapped` until the end of this
        // function, and Windows has let go of it before that.
        unsafe {
            let first = WaitForMultipleObjects(&[*self.ended.0, *self.moved.0], false, INFINITE);
            let ended = first.0 != WAIT_OBJECT_0.0 + 1;
            if ended {
                let _ = CancelIoEx(*self.pipe, Some(overlapped));
            }
            let mut length = 0;
            let result = GetOverlappedResult(*self.pipe, overlapped, &mut length, true);
            if ended || (result.is_ok() && length == 0) {
                return Err(E_ABORT.into());
            }
            result.map(|()| length as usize)
        }
    }
}
