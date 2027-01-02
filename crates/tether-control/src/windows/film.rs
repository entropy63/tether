//! The PC under a recording of the phone's camera: how much fits on a disk, and sleep.

use std::any::Any;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationW, GetVolumePathNameW};
use windows::Win32::System::Power::{
    PowerRegisterSuspendResumeNotification, PowerUnregisterSuspendResumeNotification, SetThreadExecutionState,
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, ES_CONTINUOUS, ES_SYSTEM_REQUIRED, HPOWERNOTIFY,
};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMSUSPEND};

use crate::camera::{Space, Studio};

pub struct ThisPc;

impl Studio for ThisPc {
    fn space(&self, folder: &Path) -> Option<Space> {
        let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let (mut free, mut root, mut kind) = (0u64, [0u16; 261], [0u16; 32]);
        // SAFETY: terminated strings, and buffers whose lengths go with them.
        unsafe {
            GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), None, None).ok()?;
            let known = GetVolumePathNameW(PCWSTR(path.as_ptr()), &mut root).is_ok()
                && GetVolumeInformationW(PCWSTR(root.as_ptr()), None, None, None, None, Some(&mut kind)).is_ok();
            let small = known && String::from_utf16_lossy(&kind).starts_with("FAT");
            Some(Space { free, most: small.then_some(u32::MAX.into()) })
        }
    }

    fn awake(&self, sleeps: Box<dyn Fn() + Send + Sync>) -> Box<dyn Any> {
        // SAFETY: it counts for this thread alone, until it says otherwise or ends.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Box::new(Awake::new(sleeps))
    }
}

type Sleeps = Box<dyn Fn() + Send + Sync>;

struct Awake {
    watch: Option<HPOWERNOTIFY>,
    // Windows has pointers to these two.
    _asked: Box<DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
    _sleeps: Box<Sleeps>,
}

unsafe extern "system" fn on_power(sleeps: *const c_void, kind: u32, _: *const c_void) -> u32 {
    if kind == PBT_APMSUSPEND {
        // SAFETY: the box of an `Awake`, which is there until Windows has let go of it.
        unsafe { (*sleeps.cast::<Sleeps>())() };
    }
    0
}

impl Awake {
    fn new(sleeps: Sleeps) -> Self {
        let sleeps = Box::new(sleeps);
        let context = (&raw const *sleeps).cast_mut().cast();
        let asked = Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_power), Context: context });
        let mut watch = std::ptr::null_mut();
        // SAFETY: both boxes live until the registration is taken back.
        let error = unsafe {
            let asked = HANDLE((&raw const *asked).cast_mut().cast());
            PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, asked, &mut watch)
        };
        if error.0 != 0 {
            log::warn!("camera: a recording will not hear of sleep, code {}", error.0);
        }
        let watch = (error.0 == 0).then_some(HPOWERNOTIFY(watch as isize));
        Self { watch, _asked: asked, _sleeps: sleeps }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: taken back once. On the thread that asked for it, since it cannot leave it.
        unsafe {
            if let Some(watch) = self.watch.take() {
                let _ = PowerUnregisterSuspendResumeNotification(watch);
            }
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_tells_its_disk() {
        let folder = tempfile::tempdir().unwrap();
        let space = ThisPc.space(folder.path()).unwrap();
        assert!(space.free > 0);
        assert!(ThisPc.space(&folder.path().join("not there")).is_none());
    }
}
