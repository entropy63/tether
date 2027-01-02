//! The camera part that Windows' camera service loads. The service that reads the camera
//! runs under a low account (LocalService), but its monitor (FrameServerMonitor) loads this
//! file too and is LocalSystem, which may do anything on the PC. So it does as little as
//! possible: it says which formats there are and copies finished pictures out of a pipe that
//! Tether made. No network, no keys, no decoding, no files, no registry.
#![cfg(windows)]
// The linker would like the two exports left out of the import library, which nobody uses.
#![allow(linker_messages)]

mod activate;
mod line;
mod source;
mod stream;
mod used;

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard};

use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_POINTER, E_UNEXPECTED, S_FALSE, S_OK,
};
use windows::Win32::Media::MediaFoundation::IMFMediaSource;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};

use used::Counted;

pub const CLSID_TETHER_CAMERA: GUID = GUID::from_u128(0xa6443fa2_0e27_40ca_82f3_b7f3efaa21a5);
/// Text: the 32 hex digits after `PIPE_PREFIX`.
pub const ATTR_PIPE: GUID = GUID::from_u128(0x74b5ed47_52b4_4a24_bd5b_660ce71ff14d);
/// Text: the SID that must own the pipe.
pub const ATTR_OWNER: GUID = GUID::from_u128(0x9e14f451_a08e_45cd_bb01_9753ea273406);
/// Number: lines of the largest size that apps are offered.
pub const ATTR_MOST: GUID = GUID::from_u128(0x3c0f5e0a_7d6b_4b1e_9a52_61c4f0d83b97);

/// Number: 60, if apps are offered that many pictures a second. Not given: 30, as before there
/// was this one.
pub const ATTR_RATE: GUID = GUID::from_u128(0x95c78166_c955_4266_8702_4b5ce143f6f7);

/// A Media Foundation object kept in one of ours, with what belongs to it.
pub(crate) struct Safe<T>(pub T);
// SAFETY: every object kept here (event queue, attribute store, descriptors, samples,
// stream, requests' tokens) is one of Media Foundation's own or ours; they are
// free-threaded, and Windows calls a source from any thread. No other type goes in here.
unsafe impl<T> Send for Safe<T> {}
unsafe impl<T> Sync for Safe<T> {}

/// Around the body of every call from Windows: a panic must not leave this file.
pub(crate) fn guard<T>(what: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(what)).unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The source without the way there, for tests.
#[doc(hidden)]
pub fn source(pipe: &str, owner: &str, offer: tether_frames::Offer) -> Result<IMFMediaSource> {
    source::Source::make(source::Settings::new(pipe.into(), owner.into()), offer, None)
}

#[implement(IClassFactory)]
struct Factory(#[allow(dead_code)] Counted);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        guard(|| {
            if out.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: checked just now; Windows gives a place for one pointer.
            unsafe { *out = std::ptr::null_mut() };
            if outer.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let made: IUnknown = activate::Activate::make()?;
            // SAFETY: `query` adds a reference to what it writes to `out`.
            unsafe { made.query(iid, out).ok() }
        })
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            used::add();
        } else {
            used::take();
        }
        Ok(())
    }
}

/// # Safety
/// Called by COM, with the pointers its contract names.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    // Built without `--profile camera-dll`, a panic would go past `guard` and end the camera
    // service with every camera of the PC. Such a file is no camera. (Not a `compile_error!`:
    // release builds of the examples in tether-win compile this crate too.)
    if cfg!(panic = "abort") {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let made = guard(|| {
        if class.is_null() || iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        *out = std::ptr::null_mut();
        if *class != CLSID_TETHER_CAMERA {
            return Err(CLASS_E_CLASSNOTAVAILABLE.into());
        }
        let factory: IClassFactory = Factory(Counted::new()).into();
        factory.query(iid, out).ok()
    });
    made.map_or_else(|e| e.code(), |()| HRESULT(0))
}

/// Yes, once every object and every thread of ours is gone. A program that still has the file
/// loaded keeps it from being deleted when the camera is removed.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if used::nothing() {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_stays_inside() {
        let result = guard(|| -> Result<()> { panic!("on purpose, for this test") });
        assert_eq!(result.unwrap_err().code(), E_UNEXPECTED);
    }
}
