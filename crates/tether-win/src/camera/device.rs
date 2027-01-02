//! The virtual camera of Windows 11, for this user and only while Tether runs.

use std::sync::OnceLock;

use tether_frames::{Offer, FAST};
use windows::core::{implement, s, w, Error, Interface, Ref, Result, BOOL, GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, FARPROC};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoDecrementMTAUsage, CoIncrementMTAUsage, CO_MTA_USAGE_COOKIE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

use super::Address;

/// Windows adds "Windows Virtual Camera" to it.
pub const NAME: &str = "Tether phone camera";

// The DLL's own, copied: Tether does not contain the DLL's code. A test compares them.
pub const CLSID: GUID = GUID::from_u128(0xa6443fa2_0e27_40ca_82f3_b7f3efaa21a5);
pub const ATTR_PIPE: GUID = GUID::from_u128(0x74b5ed47_52b4_4a24_bd5b_660ce71ff14d);
pub const ATTR_OWNER: GUID = GUID::from_u128(0x9e14f451_a08e_45cd_bb01_9753ea273406);
pub const ATTR_MOST: GUID = GUID::from_u128(0x3c0f5e0a_7d6b_4b1e_9a52_61c4f0d83b97);
pub const ATTR_RATE: GUID = GUID::from_u128(0x95c78166_c955_4266_8702_4b5ce143f6f7);

type Create = unsafe extern "system" fn(
    MFVirtualCameraType,
    MFVirtualCameraLifetime,
    MFVirtualCameraAccess,
    PCWSTR,
    PCWSTR,
    *const GUID,
    u32,
    *mut Option<IMFVirtualCamera>,
) -> HRESULT;
type Supported = unsafe extern "system" fn(MFVirtualCameraType, *mut BOOL) -> HRESULT;

/// Windows' two functions, looked up when they are needed. Named in the program's list
/// of imports, they would keep all of Tether from starting on Windows 10.
fn functions() -> Option<(Create, Supported)> {
    static FOUND: OnceLock<Option<(Create, Supported)>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: a DLL of Windows from its own folder, never let go; both functions
        // have the types that Microsoft's header gives them.
        unsafe {
            let library = LoadLibraryExW(w!("mfsensorgroup.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let find = |name: PCSTR| -> FARPROC { GetProcAddress(library, name) };
            let create = find(s!("MFCreateVirtualCamera"))?;
            let supported = find(s!("MFIsVirtualCameraTypeSupported"))?;
            Some((
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(create),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Supported>(supported),
            ))
        }
    })
}

/// COM for as long as the camera is there, whatever thread made it.
struct Mta(CO_MTA_USAGE_COOKIE);

impl Drop for Mta {
    fn drop(&mut self) {
        // SAFETY: balances the call that gave the cookie.
        let _ = unsafe { CoDecrementMTAUsage(self.0) };
    }
}

struct Foundation;

impl Drop for Foundation {
    fn drop(&mut self) {
        // SAFETY: balances the `MFStartup` in `make`.
        let _ = unsafe { MFShutdown() };
    }
}

/// Hears a word for each thing Windows says about the camera.
pub type Hear = Box<dyn Fn(&str) + Send + Sync>;

/// The camera, as the PC's apps see it. Dropping it takes it away.
pub struct Device {
    // In this order they are let go.
    camera: IMFVirtualCamera,
    _foundation: Foundation,
    _com: Mta,
}

// SAFETY: the camera lives in COM's multithreaded apartment, which `_com` keeps, so any
// thread may use and drop it.
unsafe impl Send for Device {}

impl Device {
    /// Whether this Windows is one with virtual cameras (Windows 11), without loading anything.
    pub fn on_this_windows() -> bool {
        let version = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let build = version.and_then(|v| v.get_string("CurrentBuildNumber"));
        build.is_ok_and(|build| build.parse().is_ok_and(|build: u32| build >= 22000))
    }

    /// Whether this Windows has virtual cameras (Windows 11).
    pub fn possible() -> bool {
        let Some((_, supported)) = functions() else { return false };
        let mut is = BOOL(0);
        // SAFETY: only asks, and fills `is`.
        unsafe { supported(MFVirtualCameraType_SoftwareCameraSource, &mut is) }.is_ok() && is.as_bool()
    }

    /// Slow (up to seconds): not on the window's thread. Needs the DLL registered.
    /// `offer`: its `most` is of [`tether_frames::Size::most`], and `fast` only for a camera part
    /// that knows it, version 2. Microsoft's page wants all settings before the camera is
    /// started, so another `offer` needs another `Device`. An app that uses the camera would
    /// lose it: wait until none does.
    /// `log` hears what Windows says of the camera: `start`, `stop` and the like. Only
    /// for trials; the pipe says the same.
    ///
    /// `E_NOTIMPL`: this Windows has no virtual cameras. `E_ACCESSDENIED`: Windows'
    /// privacy switch for the camera, or the rights of the DLL's folder.
    /// `REGDB_E_CLASSNOTREG`: the DLL is not registered.
    pub fn make(pipe: &Address, offer: Offer, log: Option<Hear>) -> Result<Device> {
        let (create, _) = functions().ok_or_else(|| Error::from(E_NOTIMPL))?;
        // SAFETY: plain calls, each balanced by a `Drop` above; the texts outlive them.
        unsafe {
            let com = Mta(CoIncrementMTAUsage()?);
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let foundation = Foundation;
            let mut camera = None;
            create(
                MFVirtualCameraType_SoftwareCameraSource,
                MFVirtualCameraLifetime_Session,
                MFVirtualCameraAccess_CurrentUser,
                PCWSTR(HSTRING::from(NAME).as_ptr()),
                PCWSTR(HSTRING::from(format!("{{{CLSID:?}}}")).as_ptr()),
                std::ptr::null(),
                0,
                &mut camera,
            )
            .ok()?;
            let camera = camera.ok_or_else(|| Error::from(E_POINTER))?;
            // From here on, whatever fails, the camera is taken away again.
            let device = Device { camera, _foundation: foundation, _com: com };
            device.camera.SetString(&ATTR_PIPE, &HSTRING::from(&pipe.suffix))?;
            device.camera.SetString(&ATTR_OWNER, &HSTRING::from(&pipe.owner))?;
            device.camera.SetUINT32(&ATTR_MOST, offer.most.height() as u32)?;
            if offer.fast {
                device.camera.SetUINT32(&ATTR_RATE, FAST.into())?;
            }
            let callback = log.map(|log| IMFAsyncCallback::from(Told(log)));
            device.camera.Start(callback.as_ref())?;
            Ok(device)
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: plain calls on our own camera.
        let (removed, shut) = unsafe { (self.camera.Remove(), self.camera.Shutdown()) };
        for (what, result) in [("removing", removed), ("ending", shut)] {
            if let Err(e) = result {
                log::warn!("camera: {what} it failed, windows code {:#x}", e.code().0);
            }
        }
    }
}

/// Says in a word what Windows tells about the camera.
#[implement(IMFAsyncCallback)]
struct Told(Hear);

impl IMFAsyncCallback_Impl for Told_Impl {
    fn GetParameters(&self, _flags: *mut u32, _queue: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(&self, result: Ref<IMFAsyncResult>) -> Result<()> {
        // Microsoft's page does not say where in the result the event is.
        // SAFETY: plain calls on what Windows gave.
        let event = result.as_ref().and_then(|result| unsafe {
            let inside = [result.GetState(), result.GetObject()];
            inside.into_iter().flatten().find_map(|o| o.cast::<IMFMediaEvent>().ok()).or_else(|| result.cast().ok())
        });
        match event {
            Some(event) => (self.0)(&word(&event)),
            None => (self.0)("something unknown"),
        }
        Ok(())
    }
}

fn word(event: &IMFMediaEvent) -> String {
    // SAFETY: plain reads.
    let (kind, more, status) = unsafe { (event.GetType(), event.GetExtendedType(), event.GetStatus()) };
    let (kind, status) = (kind.unwrap_or_default(), status.unwrap_or_default().0);
    if kind != MEExtendedType.0 as u32 {
        return format!("event {kind}, code {status:#x}");
    }
    match more.unwrap_or_default() {
        MF_FRAMESERVER_VCAMEVENT_EXTENDED_SOURCE_INITIALIZE => "initialize".into(),
        MF_FRAMESERVER_VCAMEVENT_EXTENDED_SOURCE_START => "start".into(),
        MF_FRAMESERVER_VCAMEVENT_EXTENDED_SOURCE_STOP => "stop".into(),
        MF_FRAMESERVER_VCAMEVENT_EXTENDED_SOURCE_UNINITIALIZE => "uninitialize".into(),
        MF_FRAMESERVER_VCAMEVENT_EXTENDED_PIPELINE_SHUTDOWN => "shutdown".into(),
        other => format!("event {other:?}, code {status:#x}"),
    }
}
