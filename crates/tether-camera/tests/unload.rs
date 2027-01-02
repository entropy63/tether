//! When may Windows take the DLL out of a program again? Only when nothing of it is in
//! use, and then it must: a file that is loaded somewhere cannot be deleted.
#![cfg(windows)]

mod common;

use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use tether_camera::{source, DllCanUnloadNow, ATTR_OWNER, ATTR_PIPE, CLSID_TETHER_CAMERA};
use tether_frames::Head;
use windows::core::{s, w, Interface, GUID, HRESULT, HSTRING};
use windows::Win32::Foundation::{FreeLibrary, S_FALSE, S_OK};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::IClassFactory;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

/// The count is one for the whole process, so one test at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ready();
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Threads take a moment to leave.
fn free_soon() -> bool {
    let until = Instant::now() + LONG;
    while DllCanUnloadNow() != S_OK {
        if Instant::now() > until {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
    true
}

#[test]
fn every_object_counts() {
    let _alone = alone();
    assert_eq!(DllCanUnloadNow(), S_OK);
    unsafe {
        let factory = factory();
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        let activate: IMFActivate = factory.CreateInstance(None).unwrap();
        drop(factory);
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        let source: IMFMediaSource = activate.ActivateObject().unwrap();
        drop(activate);
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        start(&source, 0).unwrap();
        assert_eq!(events(&source, 1), [MESourceStarted]);
        let stream: IMFMediaStream2 = unknown(&event(&source, LONG).unwrap()).cast().unwrap();
        source.Shutdown().unwrap();
        drop(source);
        // Only the stream is left, and what it answers is code of the DLL.
        assert_eq!(code(stream.RequestSample(None)), MF_E_SHUTDOWN);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        drop(stream);
        assert!(free_soon());

        // COM's own way to hold it without an object.
        let factory = common::factory();
        factory.LockServer(true).unwrap();
        drop(factory);
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        common::factory().LockServer(false).unwrap();
        assert_eq!(DllCanUnloadNow(), S_OK);
    }
}

/// Also when a program forgets `Shutdown`, as one that only lists the cameras may.
#[test]
fn nothing_stays_whatever_the_order() {
    let _alone = alone();
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Start,
        Stop,
        Shutdown,
    }
    use Step::*;
    let mut orders: Vec<Vec<Step>> = vec![vec![]];
    for length in 0..3 {
        let longer: Vec<_> = orders.iter().filter(|o| o.len() == length).cloned().collect();
        for order in longer {
            orders.extend([Start, Stop, Shutdown].map(|step| [&order[..], &[step]].concat()));
        }
    }
    assert_eq!(orders.len(), 40);
    for order in orders {
        for (tether, stream_first) in [(false, false), (false, true), (true, false), (true, true)] {
            let name = new_name();
            let pretend = tether.then(|| Pretend::new(&name));
            let source = source(&name, &owner(), SMALL).unwrap();
            let mut stream = None;
            for step in &order {
                // After `Shutdown` it is refused; that must hold nothing either.
                match step {
                    Start => {
                        let _ = start(&source, 0);
                    }
                    Stop => drop(unsafe { source.Stop() }),
                    Shutdown => drop(unsafe { source.Shutdown() }),
                }
                while let Some(event) = event(&source, Duration::ZERO) {
                    if unsafe { event.GetType().unwrap() } == MENewStream.0 as u32 {
                        stream = Some(unknown(&event).cast::<IMFMediaStream2>().unwrap());
                    }
                }
                if let Some(stream) = &stream {
                    let _ = unsafe { stream.RequestSample(None) };
                }
            }
            // One use, still on: let go of in the middle of a picture.
            if let (Some(pretend), [Start] | [Stop, Start]) = (&pretend, &order[..]) {
                assert!(pretend.connected(LONG));
                pretend.ask();
                pretend.send(&Head::picture(P720, 1).to_bytes()).unwrap();
                assert_eq!(DllCanUnloadNow(), S_FALSE);
            }
            if stream_first {
                drop(stream.take());
            }
            drop(source);
            drop(stream);
            assert!(free_soon(), "{order:?}, Tether is there: {tether}, stream first: {stream_first}");
        }
    }
}

/// The DLL that was built together with this test.
fn dll() -> PathBuf {
    // <profile>/build/tether-camera/<number>/out/<this test>.exe
    let test = std::env::current_exe().unwrap();
    let builds = test.ancestors().nth(3).unwrap();
    let files = fs::read_dir(builds).unwrap().map(|build| build.unwrap().path().join("out/tether_camera.dll"));
    let newest = files.filter(|file| file.exists()).max_by_key(|file| file.metadata().unwrap().modified().unwrap());
    newest.unwrap_or_else(|| panic!("no DLL below {}", builds.display()))
}

/// Unloaded in the very moment the last object is let go, while its threads still leave.
#[test]
fn the_file_itself_is_let_go() {
    let _alone = alone();
    type GetClass = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
    let path = HSTRING::from(dll().as_os_str());
    for round in 0..40 {
        let name = new_name();
        let pretend = Pretend::new(&name);
        unsafe {
            let library = LoadLibraryW(&path).unwrap();
            let can = GetProcAddress(library, s!("DllCanUnloadNow")).unwrap();
            assert_eq!(can() as i32, S_OK.0);
            let get: GetClass = std::mem::transmute(GetProcAddress(library, s!("DllGetClassObject")).unwrap());
            let mut out = std::ptr::null_mut();
            get(&CLSID_TETHER_CAMERA, &IClassFactory::IID, &mut out).ok().unwrap();
            let activate: IMFActivate = IClassFactory::from_raw(out).CreateInstance(None).unwrap();
            activate.SetString(&ATTR_PIPE, &HSTRING::from(&name)).unwrap();
            activate.SetString(&ATTR_OWNER, &HSTRING::from(owner())).unwrap();
            let source: IMFMediaSource = activate.ActivateObject().unwrap();
            let descriptor = source.CreatePresentationDescriptor().unwrap();
            source.Start(&descriptor, &GUID::zeroed(), &PROPVARIANT::default()).unwrap();
            assert!(pretend.connected(LONG));
            pretend.ask();
            assert_eq!(can() as i32, S_FALSE.0);
            if round % 2 == 0 {
                source.Shutdown().unwrap();
            }
            drop((source, activate));
            FreeLibrary(library).unwrap();
        }
        let until = Instant::now() + LONG;
        while unsafe { GetModuleHandleW(w!("tether_camera.dll")) }.is_ok() {
            assert!(Instant::now() < until, "still loaded, round {round}");
            thread::sleep(Duration::from_millis(1));
        }
    }
    // What the removal needs in the end.
    let copy = tempfile::tempdir().unwrap();
    let file = copy.path().join("copy.dll");
    fs::copy(dll(), &file).unwrap();
    unsafe {
        let library = LoadLibraryW(&HSTRING::from(file.as_os_str())).unwrap();
        assert!(fs::remove_file(&file).is_err());
        FreeLibrary(library).unwrap();
    }
    fs::remove_file(&file).unwrap();
}
