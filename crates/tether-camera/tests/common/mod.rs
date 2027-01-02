//! What the tests share: Tether's end of the pipe, and an app that uses the camera.
#![allow(dead_code)]

use std::ffi::c_void;
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use tether_camera::{source, DllGetClassObject, CLSID_TETHER_CAMERA};
use tether_frames::{test_picture, Ask, Head, Offer, Size, HELLO, PIPE_PREFIX};
use windows::core::{IUnknown, Interface, Owned, Result, BOOL, GUID, HRESULT, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    LocalFree, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, WAIT_OBJECT_0,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenOwner, TOKEN_OWNER, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoInitializeEx, IClassFactory, COINIT_MULTITHREADED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, OpenProcessToken, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

pub const P720: Size = Size::P720;
/// What a Tether gives that says nothing of a rate, and one where 60 was chosen.
pub const SMALL: Offer = Offer { most: P720, fast: false };
pub const ALL: Offer = Offer { most: Size::P2160, fast: false };
pub const FAST_ALL: Offer = Offer { most: Size::P2160, fast: true };
/// More than any step here needs, also while other builds run.
pub const LONG: Duration = Duration::from_secs(10);

pub fn ready() {
    // SAFETY: plain calls; Media Foundation is left running until the process ends.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
    }
}

pub fn code<T>(result: Result<T>) -> HRESULT {
    result.map_or_else(|e| e.code(), |_| HRESULT(0))
}

pub fn new_name() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64;
    format!("{now:016x}{:08x}{:08x}", process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The owner that Windows gives to what this process makes.
pub fn owner() -> String {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).unwrap();
        let token = Owned::new(token);
        let mut buffer = [0u64; 32];
        let mut length = 0;
        let place = buffer.as_mut_ptr().cast::<c_void>();
        GetTokenInformation(*token, TokenOwner, Some(place), size_of_val(&buffer) as u32, &mut length).unwrap();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*place.cast::<TOKEN_OWNER>()).Owner, &mut text).unwrap();
        let owner = text.to_string().unwrap();
        LocalFree(Some(HLOCAL(text.0.cast())));
        owner
    }
}

/// Tether's end of the pipe, as far as a test needs it.
pub struct Pretend {
    pipe: Owned<HANDLE>,
    event: Owned<HANDLE>,
}

impl Pretend {
    pub fn new(name: &str) -> Self {
        let name = HSTRING::from(format!("{PIPE_PREFIX}{name}"));
        unsafe {
            let pipe = CreateNamedPipeW(
                &name,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                1 << 20,
                64,
                0,
                None,
            );
            assert!(!pipe.is_invalid());
            Self { pipe: Owned::new(pipe), event: Owned::new(CreateEventW(None, true, false, PCWSTR::null()).unwrap()) }
        }
    }

    /// `None`: nothing happened within `patience`.
    pub fn run(&self, patience: Duration, call: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Option<Result<u32>> {
        let mut overlapped = OVERLAPPED { hEvent: *self.event, ..Default::default() };
        unsafe {
            match call(&mut overlapped) {
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                Err(e) => return Some(Err(e)),
                Ok(()) => {}
            }
            let done = WaitForSingleObject(*self.event, patience.as_millis() as u32) == WAIT_OBJECT_0;
            if !done {
                let _ = CancelIoEx(*self.pipe, Some(&overlapped));
            }
            let mut length = 0;
            let result = GetOverlappedResult(*self.pipe, &overlapped, &mut length, true);
            done.then(|| result.map(|()| length))
        }
    }

    pub fn connected(&self, patience: Duration) -> bool {
        match self.run(patience, |o| unsafe { ConnectNamedPipe(*self.pipe, Some(o)) }) {
            None => false,
            Some(Ok(_)) => true,
            Some(Err(e)) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
            Some(Err(e)) => panic!("{e}"),
        }
    }

    /// `Ok(None)`: the other end is there and says nothing.
    pub fn read(&self, to: &mut [u8], patience: Duration) -> Result<Option<usize>> {
        let length = self.run(patience, |o| unsafe { ReadFile(*self.pipe, Some(to), None, Some(o)) });
        length.transpose().map(|n| n.map(|n| n as usize))
    }

    pub fn ask(&self) -> Ask {
        let mut hello = [0; HELLO];
        assert_eq!(self.read(&mut hello, LONG).unwrap(), Some(HELLO));
        Ask::from_bytes(&hello).unwrap()
    }

    /// Connected, and the hello was read.
    pub fn meet(name: &str) -> Self {
        let pretend = Self::new(name);
        assert!(pretend.connected(LONG));
        pretend.ask();
        pretend
    }

    pub fn send(&self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            let sent = self.run(LONG, |o| unsafe { WriteFile(*self.pipe, Some(bytes), None, Some(o)) });
            bytes = &bytes[sent.expect("nobody reads")? as usize..];
        }
        Ok(())
    }

    pub fn send_picture(&self, size: Size, number: u32) {
        self.send(&Head::picture(size, number).to_bytes()).unwrap();
        self.send(&test_picture(size, number)).unwrap();
    }

    pub fn closed(&self, patience: Duration) -> bool {
        match self.read(&mut [0; 1], patience) {
            Err(e) => e.code() == ERROR_BROKEN_PIPE.to_hresult(),
            Ok(_) => false,
        }
    }

    pub fn again(&self) {
        unsafe { DisconnectNamedPipe(*self.pipe).unwrap() };
        assert!(self.connected(LONG));
        self.ask();
    }
}

/// The next event, or `None` when none comes in time.
pub fn event(from: &impl Interface, patience: Duration) -> Option<IMFMediaEvent> {
    let from: IMFMediaEventGenerator = from.cast().unwrap();
    let until = Instant::now() + patience;
    loop {
        match unsafe { from.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
            Ok(event) => return Some(event),
            Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {}
            Err(_) => return None,
        }
        if Instant::now() > until {
            return None;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

pub fn events(from: &impl Interface, count: usize) -> Vec<MF_EVENT_TYPE> {
    let one = || MF_EVENT_TYPE(unsafe { event(from, LONG).expect("an event").GetType().unwrap() } as i32);
    (0..count).map(|_| one()).collect()
}

pub fn unknown(event: &IMFMediaEvent) -> IUnknown {
    unsafe {
        let value = event.GetValue().unwrap();
        IUnknown::try_from(&value).unwrap()
    }
}

pub struct Open {
    pub source: IMFMediaSource,
    pub stream: IMFMediaStream2,
}

pub fn media_types(descriptor: &IMFPresentationDescriptor) -> IMFMediaTypeHandler {
    unsafe {
        let (mut selected, mut stream) = (BOOL(0), None);
        descriptor.GetStreamDescriptorByIndex(0, &mut selected, &mut stream).unwrap();
        assert!(selected.as_bool());
        stream.unwrap().GetMediaTypeHandler().unwrap()
    }
}

pub fn start(source: &IMFMediaSource, format: u32) -> Result<()> {
    unsafe {
        let descriptor = source.CreatePresentationDescriptor()?;
        let handler = media_types(&descriptor);
        handler.SetCurrentMediaType(&handler.GetMediaTypeByIndex(format)?)?;
        source.Start(&descriptor, &GUID::zeroed(), &PROPVARIANT::default())
    }
}

/// Started with one of the formats, and all it says about that taken away.
pub fn open(pipe: &str, format: u32) -> Open {
    open_of(ALL, pipe, format)
}

pub fn open_of(offer: Offer, pipe: &str, format: u32) -> Open {
    ready();
    let source = source(pipe, &owner(), offer).unwrap();
    start(&source, format).unwrap();
    assert_eq!(events(&source, 1), [MESourceStarted]);
    let new = event(&source, LONG).unwrap();
    let stream: IMFMediaStream2 = unknown(&new).cast().unwrap();
    assert_eq!(events(&stream, 1), [MEStreamStarted]);
    Open { source, stream }
}

impl Open {
    pub fn request(&self) {
        unsafe { self.stream.RequestSample(None).unwrap() };
    }

    pub fn sample(&self) -> IMFSample {
        let event = event(&self.stream, LONG).expect("a picture");
        assert_eq!(unsafe { event.GetType().unwrap() }, MEMediaSample.0 as u32);
        unknown(&event).cast().unwrap()
    }

    pub fn picture(&self) -> Vec<u8> {
        self.request();
        bytes(&self.sample())
    }

    /// Ask until this picture comes: older ones may be on the way.
    pub fn until(&self, wanted: &[u8]) {
        let until = Instant::now() + LONG;
        while self.picture() != wanted {
            assert!(Instant::now() < until, "it never came");
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { self.source.Shutdown() };
    }
}

pub fn bytes(sample: &IMFSample) -> Vec<u8> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().unwrap();
        let (mut start, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut start, None, Some(&mut length)).unwrap();
        let bytes = std::slice::from_raw_parts(start, length as usize).to_vec();
        buffer.Unlock().unwrap();
        bytes
    }
}

pub fn factory() -> IClassFactory {
    unsafe {
        let mut out = std::ptr::null_mut();
        DllGetClassObject(&CLSID_TETHER_CAMERA, &IClassFactory::IID, &mut out).ok().unwrap();
        IClassFactory::from_raw(out)
    }
}
