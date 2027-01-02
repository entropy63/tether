//! What Windows says about the phone's sound right now, written to the log so that
//! a silent connection can be told apart from the other ways it fails. States
//! only: no device names, nothing that was played.
//!
//! It only reads. What is done about silence is in `phone_sound`.

use std::time::Duration;

use windows::Win32::Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE,
    DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

/// Windows lists a phone that can play here as a recording source with this in its
/// name, one per phone.
pub(crate) const SOURCE: &str = "A2DP SNK";
/// The output is listened to this often, this many times.
const EVERY: Duration = Duration::from_millis(100);
const TIMES: u32 = 6;

fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: makes the system's device enumerator.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// A name property read as the text Windows stored. Empty if it is not there.
pub(crate) fn text(store: &IPropertyStore, key: &PROPERTYKEY) -> String {
    // SAFETY: the string is read only when the value says it is one, and is copied
    // before the value frees it.
    unsafe {
        let Ok(value) = store.GetValue(key) else { return String::new() };
        let inner = &value.Anonymous.Anonymous;
        if inner.vt != VT_LPWSTR || inner.Anonymous.pwszVal.is_null() {
            return String::new();
        }
        inner.Anonymous.pwszVal.to_string().unwrap_or_default()
    }
}

/// An endpoint's names: the one Windows shows and its interface's.
fn names(device: &IMMDevice) -> String {
    // SAFETY: opens the properties for reading.
    let Ok(store) = (unsafe { device.OpenPropertyStore(STGM_READ) }) else { return String::new() };
    let shown = text(&store, &PKEY_Device_FriendlyName);
    let interface = text(&store, &PKEY_DeviceInterface_FriendlyName);
    format!("{shown} {interface}").trim().to_string()
}

/// Every recording source and its state, for the check program.
pub fn list_sources() -> Vec<(String, &'static str)> {
    // SAFETY: fine if this thread is already set up.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    sources().unwrap_or_default()
}

fn sources() -> windows::core::Result<Vec<(String, &'static str)>> {
    let all = DEVICE_STATE(
        DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_NOTPRESENT.0 | DEVICE_STATE_UNPLUGGED.0,
    );
    let mut list = Vec::new();
    // SAFETY: plain COM reads; every index is below the count.
    unsafe {
        let devices = enumerator()?.EnumAudioEndpoints(eCapture, all)?;
        for index in 0..devices.GetCount()? {
            let Ok(device) = devices.Item(index) else { continue };
            let state = match device.GetState()? {
                DEVICE_STATE_ACTIVE => "active",
                DEVICE_STATE_UNPLUGGED => "unplugged",
                DEVICE_STATE_DISABLED => "disabled",
                _ => "not present",
            };
            list.push((names(&device), state));
        }
    }
    Ok(list)
}

/// Whether the phone's source is unplugged. `None` without one that is switched on.
pub(crate) fn unplugged() -> Option<bool> {
    // SAFETY: fine if this thread is already set up.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    match source() {
        Ok("active") => Some(false),
        Ok("unplugged" | "not present") => Some(true),
        _ => None,
    }
}

/// The best state among the phone sources: with one in use the others do not matter.
fn source() -> windows::core::Result<&'static str> {
    let rank = |state: &str| match state {
        "active" => 4,
        "unplugged" => 3,
        "disabled" => 2,
        _ => 1,
    };
    let best = sources()?.into_iter().filter(|(name, _)| name.contains(SOURCE)).max_by_key(|(_, state)| rank(state));
    Ok(best.map_or("not listed", |(_, state)| state))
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
