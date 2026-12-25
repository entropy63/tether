//! The phone's own entry in Windows' volume mixer: whether sound arrives there,
//! and the one thing done about it when none does.
//!
//! Muting that entry for a moment and unmuting it makes Windows stop and start the
//! PC's side of the stream, without touching the Bluetooth link. The idea is from
//! AudioPlaybackConnector2; whether it helps on Tether's PCs is not proven.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tether_core::{Heard, PhoneSound};
use windows::core::Interface;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eRender, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

use crate::sound_check::SOURCE;

const EVERY: Duration = Duration::from_millis(200);
const TIMES: u32 = 10;
/// Below this the meter is taken as showing nothing.
const QUIET: f32 = 0.0001;
const MUTED_FOR: Duration = Duration::from_secs(1);
const MAX_SESSIONS: i32 = 256;

/// Held while the entry is muted, so that quitting can wait for the unmute:
/// Windows remembers a mute, and one left behind would be silence for good.
static MUTED: Mutex<()> = Mutex::new(());

/// Returns once no restart is half done. Call before the process ends.
pub fn finish_restart() {
    drop(MUTED.lock().unwrap_or_else(PoisonError::into_inner));
}

struct Entry {
    volume: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
    /// Muted or at zero, here or on the whole output it plays to.
    turned_down: bool,
}

/// Whether this is what Windows calls the phone's sound: "... (<phone> A2DP SNK)".
fn is_phone(session: &IAudioSessionControl2) -> bool {
    // SAFETY: the string is Windows' to allocate and ours to free.
    unsafe {
        let Ok(raw) = session.GetDisplayName() else { return false };
        let name = raw.to_string().unwrap_or_default();
        CoTaskMemFree(Some(raw.0.cast()));
        name.contains(SOURCE)
    }
}

/// The phone's entries on every output in use.
fn entries() -> windows::core::Result<Vec<Entry>> {
    // SAFETY: fine if this thread is already set up.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut found = Vec::new();
    // SAFETY: plain COM calls on objects owned here; every index is below its count.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            let mut on_device = || -> windows::core::Result<()> {
                let device = devices.Item(index)?;
                let output: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
                let output_down = output.GetMute()?.as_bool() || output.GetMasterVolumeLevelScalar()? <= 0.0;
                let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
                for number in 0..sessions.GetCount()?.min(MAX_SESSIONS) {
                    let Ok(control) = sessions.GetSession(number) else { continue };
                    if control.GetState()? == AudioSessionStateExpired || !is_phone(&control.cast()?) {
                        continue;
                    }
                    let volume: ISimpleAudioVolume = control.cast()?;
                    let turned_down = output_down || volume.GetMute()?.as_bool() || volume.GetMasterVolume()? <= 0.0;
                    found.push(Entry { meter: control.cast()?, volume, turned_down });
                }
                Ok(())
            };
            // One output that cannot be read does not hide the others.
            let _ = on_device();
        }
    }
    Ok(found)
}

/// The phone's sound, as Windows' mixer has it.
pub struct PhoneEntry;

impl PhoneSound for PhoneEntry {
    fn unplugged(&mut self) -> Option<bool> {
        crate::sound_check::unplugged()
    }

    fn listen(&mut self) -> Heard {
        let entries = match entries() {
            Ok(entries) => entries,
            Err(e) => {
                log::warn!("audio repair: the mixer could not be read, windows code {:#x}", e.code().0);
                return Heard::NotListed;
            }
        };
        if entries.is_empty() {
            return Heard::NotListed;
        }
        let open: Vec<&Entry> = entries.iter().filter(|e| !e.turned_down).collect();
        if open.is_empty() {
            return Heard::TurnedDown;
        }
        for _ in 0..TIMES {
            // SAFETY: reads one value.
            if open.iter().any(|e| unsafe { e.meter.GetPeakValue() }.is_ok_and(|p| p > QUIET)) {
                return Heard::Sound;
            }
            std::thread::sleep(EVERY);
        }
        Heard::Nothing
    }

    fn restart(&mut self) -> bool {
        let Ok(entries) = entries() else { return false };
        let _held = MUTED.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a plain value and no event context, here and below. Only entries
        // that were not muted are muted, so only those are unmuted.
        let muted: Vec<&Entry> = entries
            .iter()
            .filter(|e| !e.turned_down && unsafe { e.volume.SetMute(true, std::ptr::null()) }.is_ok())
            .collect();
        if muted.is_empty() {
            return false;
        }
        std::thread::sleep(MUTED_FOR);
        let mut all = true;
        for entry in muted {
            let unmute = || unsafe { entry.volume.SetMute(false, std::ptr::null()) };
            if let Err(e) = unmute().or_else(|_| unmute()) {
                log::warn!("audio repair: the phone's entry stayed muted, windows code {:#x}", e.code().0);
                all = false;
            }
        }
        all
    }
}
