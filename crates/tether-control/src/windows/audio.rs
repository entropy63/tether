//! Volume, mute, the list of sound outputs, and the media keys.

use tether_link::types::AudioOutput;
use tether_link::CommandError;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
};

use super::com::Com;
use super::refused;

/// Names from drivers are shown on the phone: keep them short.
const MAX_NAME_CHARS: usize = 80;
const MAX_OUTPUTS: u32 = 32;

fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: makes the system's device enumerator.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn default_volume() -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: plain COM calls on objects owned here.
    unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None) }
}

/// Runs `f` on the volume control of the output in use.
fn with_volume<T>(f: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<T>) -> Result<T, CommandError> {
    let _com = Com::new(COINIT_MULTITHREADED);
    default_volume().and_then(|v| f(&v)).map_err(|e| {
        if e.code() == ERROR_NOT_FOUND.to_hresult() {
            CommandError::Unavailable
        } else {
            refused("the volume", e)
        }
    })
}

pub fn volume() -> Option<(u8, bool)> {
    let _com = Com::new(COINIT_MULTITHREADED);
    let read = || -> windows::core::Result<(u8, bool)> {
        let control = default_volume()?;
        // SAFETY: reads two values.
        let (level, muted) = unsafe { (control.GetMasterVolumeLevelScalar()?, control.GetMute()?) };
        Ok(((level.clamp(0.0, 1.0) * 100.0).round() as u8, muted.as_bool()))
    };
    read().ok()
}

pub fn set_volume(percent: u8) -> Result<(), CommandError> {
    let level = f32::from(percent.min(100)) / 100.0;
    // SAFETY: a value in range; no event context.
    with_volume(|v| unsafe { v.SetMasterVolumeLevelScalar(level, std::ptr::null()) })
}

pub fn set_muted(muted: bool) -> Result<(), CommandError> {
    // SAFETY: as above.
    with_volume(|v| unsafe { v.SetMute(muted, std::ptr::null()) })
}

fn id_of(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: the string is Windows' to allocate and ours to free.
    unsafe {
        let raw = device.GetId()?;
        let id = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(id.unwrap_or_default())
    }
}

fn name_of(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: reads one property; the value frees itself.
    let value = unsafe { device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)? };
    Ok(value.to_string().chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect())
}

/// The outputs that are plugged in and switched on.
pub fn outputs() -> Vec<AudioOutput> {
    let _com = Com::new(COINIT_MULTITHREADED);
    let read = || -> windows::core::Result<Vec<AudioOutput>> {
        let enumerator = enumerator()?;
        // SAFETY: plain COM reads; every index is below the count.
        unsafe {
            let current = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|d| id_of(&d)).ok();
            let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut out = Vec::new();
            for index in 0..devices.GetCount()?.min(MAX_OUTPUTS) {
                let Ok(device) = devices.Item(index) else { continue };
                let Ok(id) = id_of(&device) else { continue };
                let name = name_of(&device).ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "Sound output".into());
                let current = current.as_deref() == Some(id.as_str());
                out.push(AudioOutput { id, name, current });
            }
            Ok(out)
        }
    };
    read().unwrap_or_default()
}

pub enum MediaKey {
    PlayPause,
    Next,
}

/// The same keys a keyboard's media buttons send, for whatever is playing on the PC.
pub fn media_key(key: MediaKey) -> Result<(), CommandError> {
    let vk: VIRTUAL_KEY = match key {
        MediaKey::PlayPause => VK_MEDIA_PLAY_PAUSE,
        MediaKey::Next => VK_MEDIA_NEXT_TRACK,
    };
    let press = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags | KEYEVENTF_EXTENDEDKEY, time: 0, dwExtraInfo: 0 },
        },
    };
    let inputs = [press(KEYBD_EVENT_FLAGS(0)), press(KEYEVENTF_KEYUP)];
    // SAFETY: two fully filled keyboard inputs.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(CommandError::Failed)
    }
}
