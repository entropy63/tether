//! What Windows says about the phone's sound right now, written to the log so that
//! a silent connection can be told apart from the other ways it fails. States
//! only: no device names, nothing that was played.
//!
//! It only reads. Nothing here closes or reopens a connection: a quiet output does
//! not prove the link is broken.

use std::time::Duration;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE,
    DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

/// Windows lists a phone that can play here as a recording source with this in its
/// name, one per phone.
const SOURCE: &str = "A2DP SNK";
/// The output is listened to this often, this many times.
const EVERY: Duration = Duration::from_millis(100);
const TIMES: u32 = 6;

fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: makes the system's device enumerator.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// The best state among the phone sources: with one in use the others do not matter.
fn source() -> windows::core::Result<&'static str> {
    let all = DEVICE_STATE(
        DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_NOTPRESENT.0 | DEVICE_STATE_UNPLUGGED.0,
    );
    let mut found: Option<(u8, &'static str)> = None;
    // SAFETY: plain COM reads; every index is below the count.
    unsafe {
        let devices = enumerator()?.EnumAudioEndpoints(eCapture, all)?;
        for index in 0..devices.GetCount()? {
            let Ok(device) = devices.Item(index) else { continue };
            let Ok(store) = device.OpenPropertyStore(STGM_READ) else { continue };
            let Ok(name) = store.GetValue(&PKEY_Device_FriendlyName) else { continue };
            if !name.to_string().contains(SOURCE) {
                continue;
            }
            let state = match device.GetState()? {
                DEVICE_STATE_ACTIVE => (4, "active"),
                DEVICE_STATE_UNPLUGGED => (3, "unplugged"),
                DEVICE_STATE_DISABLED => (2, "disabled"),
                _ => (1, "not present"),
            };
            found = found.max(Some(state));
        }
    }
    Ok(found.map_or("not listed", |f| f.1))
}

/// Whether anything at all is coming out of the output in use.
fn output() -> windows::core::Result<&'static str> {
    // SAFETY: plain COM calls on objects owned here.
    unsafe {
        let device = enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        if volume.GetMute()?.as_bool() {
            return Ok("muted");
        }
        let meter: IAudioMeterInformation = device.Activate(CLSCTX_ALL, None)?;
        for _ in 0..TIMES {
            if meter.GetPeakValue()? > 0.001 {
                return Ok("has sound");
            }
            std::thread::sleep(EVERY);
        }
    }
    Ok("silent")
}

/// Read both and write one line. Takes under a second.
pub fn log_sound_check(why: &str) {
    // SAFETY: fine if this thread is already set up.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let say = |read: windows::core::Result<&'static str>| read.unwrap_or("unknown");
    log::info!("audio check ({why}): phone source {}, PC output {}", say(source()), say(output()));
}

/// The same after `wait`, on its own thread.
pub fn log_sound_check_later(why: &'static str, wait: Duration) {
    let _ = std::thread::Builder::new().name("tether-sound-check".into()).spawn(move || {
        std::thread::sleep(wait);
        log_sound_check(why);
    });
}
