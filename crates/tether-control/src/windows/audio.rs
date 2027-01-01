//! Volume, mute, the microphone, the list of sound outputs, and the media keys.

use tether_link::types::{AudioOutput, Mic};
use tether_link::CommandError;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eRender, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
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

/// Fails with "not found" when Windows has none for that.
fn default_device(from: &IMMDeviceEnumerator, flow: EDataFlow, role: ERole) -> windows::core::Result<IMMDevice> {
    // SAFETY: a plain COM call on an object owned by the caller.
    unsafe { from.GetDefaultAudioEndpoint(flow, role) }
}

/// The level and mute of a device; it does not open its sound.
fn control_of(device: &IMMDevice) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: as above.
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

fn default_volume() -> windows::core::Result<IAudioEndpointVolume> {
    control_of(&default_device(&enumerator()?, eRender, eConsole)?)
}

fn not_found(e: &windows::core::Error) -> bool {
    e.code() == ERROR_NOT_FOUND.to_hresult()
}

fn answer(what: &str, e: windows::core::Error) -> CommandError {
    if not_found(&e) {
        CommandError::Unavailable
    } else {
        refused(what, e)
    }
}

/// 0 to 100, and whether it is muted.
fn level_and_mute(control: &IAudioEndpointVolume) -> windows::core::Result<(u8, bool)> {
    // SAFETY: reads two values.
    let (level, muted) = unsafe { (control.GetMasterVolumeLevelScalar()?, control.GetMute()?) };
    Ok(((level.clamp(0.0, 1.0) * 100.0).round() as u8, muted.as_bool()))
}

fn set_level(control: &IAudioEndpointVolume, percent: u8) -> windows::core::Result<()> {
    let level = f32::from(percent.min(100)) / 100.0;
    // SAFETY: a value in range; no event context.
    unsafe { control.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
}

fn set_mute(control: &IAudioEndpointVolume, muted: bool) -> windows::core::Result<()> {
    // SAFETY: as above.
    unsafe { control.SetMute(muted, std::ptr::null()) }
}

/// Runs `f` on the volume control of the output in use.
fn with_volume<T>(f: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<T>) -> Result<T, CommandError> {
    let _com = Com::new(COINIT_MULTITHREADED);
    default_volume().and_then(|v| f(&v)).map_err(|e| answer("the volume", e))
}

pub fn volume() -> Option<(u8, bool)> {
    let _com = Com::new(COINIT_MULTITHREADED);
    default_volume().and_then(|v| level_and_mute(&v)).ok()
}

pub fn set_volume(percent: u8) -> Result<(), CommandError> {
    with_volume(|v| set_level(v, percent))
}

pub fn set_muted(muted: bool) -> Result<(), CommandError> {
    with_volume(|v| set_mute(v, muted))
}

/// Leaves out a device that is there already, by its id. What could not be looked up
/// stays: it is one that refused.
fn each_once<T, E>(found: impl IntoIterator<Item = Result<(String, T), E>>) -> Vec<Result<T, E>> {
    let mut ids = Vec::new();
    let mut all = Vec::new();
    for one in found {
        match one {
            Ok((id, _)) if ids.contains(&id) => {}
            Ok((id, device)) => {
                ids.push(id);
                all.push(Ok(device));
            }
            Err(e) => all.push(Err(e)),
        }
    }
    all
}

/// What the phone is told of the microphones, the default one first; `None` in the
/// list is one that did not answer, which may well be listening.
fn mic_of(read: &[Option<(u8, bool)>]) -> Option<Mic> {
    let (volume, _) = read.iter().flatten().next()?;
    Some(Mic { volume: *volume, muted: read.iter().all(|one| one.is_some_and(|(_, muted)| muted)) })
}

/// Does `f` to every one, also after one refused; the answer is the first refusal.
fn to_every_one<T, E>(all: Vec<Result<T, E>>, f: impl Fn(&T) -> Result<(), E>) -> Result<(), E> {
    let mut answer = Ok(());
    for one in all {
        let done = one.and_then(|one| f(&one));
        answer = answer.and(done);
    }
    answer
}

/// The controls of Windows' default microphone and of the default one for calls. Empty
/// without a microphone. Nothing here listens.
fn microphones() -> windows::core::Result<Vec<windows::core::Result<IAudioEndpointVolume>>> {
    let enumerator = enumerator()?;
    let look = |role| {
        let device = default_device(&enumerator, eCapture, role)?;
        Ok((id_of(&device)?, device))
    };
    let found = [eConsole, eCommunications].into_iter().map(look).filter(|one| !one.as_ref().is_err_and(not_found));
    Ok(each_once(found).into_iter().map(|one| control_of(&one?)).collect())
}

pub fn mic() -> Option<Mic> {
    let _com = Com::new(COINIT_MULTITHREADED);
    let read = |one: windows::core::Result<IAudioEndpointVolume>| level_and_mute(&one.ok()?).ok();
    mic_of(&microphones().ok()?.into_iter().map(read).collect::<Vec<_>>())
}

fn change_mics(f: impl Fn(&IAudioEndpointVolume) -> windows::core::Result<()>) -> Result<(), CommandError> {
    let _com = Com::new(COINIT_MULTITHREADED);
    let refusal = |e| answer("the microphone", e);
    let all = microphones().map_err(refusal)?;
    if all.is_empty() {
        return Err(CommandError::Unavailable);
    }
    to_every_one(all, f).map_err(refusal)
}

pub fn set_mic_volume(percent: u8) -> Result<(), CommandError> {
    change_mics(|m| set_level(m, percent))
}

pub fn set_mic_muted(muted: bool) -> Result<(), CommandError> {
    change_mics(|m| set_mute(m, muted))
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
    Previous,
}

/// The same keys a keyboard's media buttons send, for whatever is playing on the PC.
pub fn media_key(key: MediaKey) -> Result<(), CommandError> {
    let vk: VIRTUAL_KEY = match key {
        MediaKey::PlayPause => VK_MEDIA_PLAY_PAUSE,
        MediaKey::Next => VK_MEDIA_NEXT_TRACK,
        MediaKey::Previous => VK_MEDIA_PREV_TRACK,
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

/// The choices only: no device is asked or changed.
#[cfg(test)]
mod tests {
    use super::*;

    type Device = (&'static str, u8, bool);

    /// The default microphone and the one for calls, as (id, level, muted).
    fn told(default: Option<Device>, calls: Option<Device>) -> Option<Mic> {
        let found = [default, calls].into_iter().flatten().map(|(id, level, muted)| Ok((id.into(), (level, muted))));
        let read: Vec<_> = each_once::<_, ()>(found).into_iter().map(Result::ok).collect();
        mic_of(&read)
    }

    #[test]
    fn muted_is_said_only_when_every_microphone_is() {
        assert_eq!(told(None, None), None);
        // One for both, and none for calls.
        for calls in [Some(("a", 70, true)), None] {
            assert_eq!(told(Some(("a", 70, true)), calls), Some(Mic { volume: 70, muted: true }));
        }
        // Two: the level is the default one's.
        assert_eq!(told(Some(("a", 70, true)), Some(("b", 20, false))), Some(Mic { volume: 70, muted: false }));
        assert_eq!(told(Some(("a", 70, false)), Some(("b", 20, true))), Some(Mic { volume: 70, muted: false }));
        assert_eq!(told(Some(("a", 70, true)), Some(("b", 20, true))), Some(Mic { volume: 70, muted: true }));
        // Only one for calls.
        assert_eq!(told(None, Some(("b", 20, true))), Some(Mic { volume: 20, muted: true }));
    }

    #[test]
    fn a_microphone_that_does_not_answer_is_not_taken_for_muted() {
        assert_eq!(mic_of(&[Some((70, true)), None]), Some(Mic { volume: 70, muted: false }));
        assert_eq!(mic_of(&[None, Some((20, true))]), Some(Mic { volume: 20, muted: false }));
        assert_eq!(mic_of(&[None]), None);
    }

    #[test]
    fn a_device_counts_once_and_a_failed_look_stays() {
        let same: [Result<_, u8>; 2] = [Ok(("a".into(), 1)), Ok(("a".into(), 2))];
        assert_eq!(each_once(same), [Ok(1)]);
        let failed = [Ok(("a".into(), 1)), Err(5)];
        assert_eq!(each_once(failed), [Ok(1), Err(5)]);
    }

    #[test]
    fn every_microphone_is_changed_even_after_one_refused() {
        let changed = std::cell::RefCell::new(Vec::new());
        let change = |n: &u8| {
            changed.borrow_mut().push(*n);
            if *n == 1 {
                Err("refused")
            } else {
                Ok(())
            }
        };
        assert_eq!(to_every_one(vec![Ok(1), Ok(2)], change), Err("refused"));
        assert_eq!(to_every_one(vec![Err("not there"), Ok(3)], change), Err("not there"));
        assert_eq!(to_every_one(vec![Ok(4), Ok(5)], change), Ok(()));
        assert_eq!(*changed.borrow(), [1, 2, 3, 4, 5]);
    }
}
