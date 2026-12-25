//! The real thing. Windows 10 2004 or newer.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tether_core::settings::PhoneRef;
use tether_core::{AudioBackend, AudioEvent, AudioHandle, Outcome};
use windows::core::HSTRING;
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Foundation::TypedEventHandler;
use windows::Media::Audio::{
    AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus, AudioPlaybackConnectionState,
};
use windows::Media::Devices::{AudioDeviceRole, DefaultAudioRenderDeviceChangedEventArgs, MediaDevice};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{
    PowerRegisterSuspendResumeNotification, PowerUnregisterSuspendResumeNotification,
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND};

use crate::sound_check::log_sound_check_later;

/// Long enough after a change for the sound to be moving again.
const SETTLED: Duration = Duration::from_secs(3);

/// Phone audio: Windows plays what the phone sends.
pub struct WinAudio {
    events: AudioHandle,
    conn: Option<Open>,
    /// Bumped on every deliberate close, so a late "closed" notice from our own
    /// close is not mistaken for the phone leaving.
    generation: Arc<AtomicU64>,
    /// The phone we care about, for the nearby watcher.
    wanted: Arc<Mutex<Option<String>>>,
    _watch: Option<PhoneWatch>,
    /// Kept so that it can be given back.
    output_watch: Option<i64>,
}

struct Open {
    connection: AudioPlaybackConnection,
    token: i64,
}

impl WinAudio {
    /// Call on the thread that will use it: it joins the Windows runtime there.
    pub fn new(events: AudioHandle) -> Self {
        // Fine if the thread is already set up (returns S_FALSE).
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let wanted = Arc::new(Mutex::new(None));
        let watch = watch_phones(events.clone(), wanted.clone());
        let output_watch = watch_output();
        Self { events, conn: None, generation: Arc::new(AtomicU64::new(0)), wanted, _watch: watch, output_watch }
    }

    fn close_current(&mut self) {
        if let Some(open) = self.conn.take() {
            self.generation.fetch_add(1, Ordering::SeqCst);
            let _ = open.connection.RemoveStateChanged(open.token);
            let _ = open.connection.Close();
        }
    }

    fn try_connect(&mut self, phone_id: &str) -> windows::core::Result<Outcome> {
        // Never an old object again, even one that says it is open.
        self.close_current();

        let connection = match AudioPlaybackConnection::TryCreateFromId(&HSTRING::from(phone_id)) {
            Ok(c) => c,
            Err(_) => return Ok(Outcome::NotFound),
        };
        let gen = self.generation.load(Ordering::SeqCst);
        let current = self.generation.clone();
        let events = self.events.clone();
        let token = connection.StateChanged(&TypedEventHandler::new(
            move |sender: windows::core::Ref<AudioPlaybackConnection>, _| {
                if let Some(c) = sender.as_ref() {
                    if current.load(Ordering::SeqCst) == gen {
                        let closed = c.State()? == AudioPlaybackConnectionState::Closed;
                        log::info!("audio: Windows says the link is {}", if closed { "closed" } else { "open" });
                        if closed {
                            events.send(AudioEvent::Dropped);
                        }
                    }
                }
                Ok(())
            },
        ))?;

        // "Start" makes this PC visible to the phone as a speaker; "Open" connects.
        connection.StartAsync()?.join()?;
        let started = Instant::now();
        let result = connection.OpenAsync()?.join()?;
        let status = result.Status()?;
        log::info!(
            "audio: Windows answered the open with {} (code {:#x}) after {} ms",
            status.0,
            result.ExtendedError().map_or(0, |e| e.0),
            started.elapsed().as_millis()
        );
        let mut outcome = match status {
            AudioPlaybackConnectionOpenResultStatus::Success => Outcome::Connected,
            AudioPlaybackConnectionOpenResultStatus::RequestTimedOut => Outcome::TimedOut,
            AudioPlaybackConnectionOpenResultStatus::DeniedBySystem => Outcome::Denied,
            _ => Outcome::Failed,
        };
        // "Opened" and then not open is no connection: close it and try again.
        if outcome == Outcome::Connected {
            let until = Instant::now() + Duration::from_secs(2);
            while connection.State()? != AudioPlaybackConnectionState::Opened {
                if Instant::now() >= until {
                    log::warn!("audio: the link did not stay open");
                    outcome = Outcome::Failed;
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        if outcome == Outcome::Connected {
            log_sound_check_later("after connecting", SETTLED);
            self.conn = Some(Open { connection, token });
        } else {
            self.generation.fetch_add(1, Ordering::SeqCst);
            let _ = connection.RemoveStateChanged(token);
            let _ = connection.Close();
        }
        Ok(outcome)
    }
}

impl AudioBackend for WinAudio {
    fn connect(&mut self, phone_id: &str) -> Outcome {
        if let Ok(mut w) = self.wanted.lock() {
            *w = Some(phone_id.to_string());
        }
        match self.try_connect(phone_id) {
            Ok(o) => o,
            Err(e) => {
                log::warn!("connect failed, windows code {:#x}", e.code().0);
                Outcome::Failed
            }
        }
    }

    fn disconnect(&mut self) {
        self.close_current();
    }

    fn detour(&mut self) {
        let wanted = self.wanted.lock().ok().and_then(|w| w.clone());
        let Ok(phones) = list_phones() else { return };
        let Some(other) = phones.into_iter().find(|p| Some(&p.id) != wanted.as_ref()) else {
            log::info!("audio: no other paired device to switch to");
            return;
        };
        if let Err(e) = open_briefly(&other.id) {
            log::warn!("audio: switching to the other device failed, windows code {:#x}", e.code().0);
        }
    }

    fn is_open(&mut self) -> bool {
        // When Windows cannot say, the link is left alone.
        self.conn
            .as_ref()
            .is_some_and(|open| open.connection.State().map_or(true, |s| s == AudioPlaybackConnectionState::Opened))
    }
}

/// Opens a device's audio and lets it go again at once.
fn open_briefly(id: &str) -> windows::core::Result<()> {
    let connection = AudioPlaybackConnection::TryCreateFromId(&HSTRING::from(id))?;
    connection.StartAsync()?.join()?;
    let started = Instant::now();
    let status = connection.OpenAsync()?.join()?.Status()?;
    log::info!(
        "audio: switched to another paired device for a moment, Windows answered {} after {} ms",
        status.0,
        started.elapsed().as_millis()
    );
    connection.Close()
}

impl Drop for WinAudio {
    fn drop(&mut self) {
        if let Some(token) = self.output_watch.take() {
            let _ = MediaDevice::RemoveDefaultAudioRenderDeviceChanged(token);
        }
    }
}

/// Note in the log when the PC moves its sound to another output.
fn watch_output() -> Option<i64> {
    let handler = TypedEventHandler::new(|_, args: windows::core::Ref<DefaultAudioRenderDeviceChangedEventArgs>| {
        if args.as_ref().is_some_and(|a| a.Role().is_ok_and(|r| r == AudioDeviceRole::Default)) {
            log::info!("audio: the PC's sound output changed");
            log_sound_check_later("after the output changed", SETTLED);
        }
        Ok(())
    });
    MediaDevice::DefaultAudioRenderDeviceChanged(&handler)
        .map_err(|e| log::warn!("sound output watcher not started, windows code {:#x}", e.code().0))
        .ok()
}

// ---------------------------------------------------------------- paired phones

/// Phones Windows has paired that can send audio here. Blocks for a moment, so it
/// is meant for a worker thread. Separate from `WinAudio`, so the list is not held
/// up while a connection attempt is running.
pub fn list_phones() -> Result<Vec<PhoneRef>, String> {
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let run = || -> windows::core::Result<Vec<PhoneRef>> {
        let selector = AudioPlaybackConnection::GetDeviceSelector()?;
        let found = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
        let mut out = Vec::new();
        for d in found {
            out.push(PhoneRef { id: d.Id()?.to_string_lossy(), name: d.Name()?.to_string_lossy() });
        }
        Ok(out)
    };
    run().map_err(|e| format!("Windows could not list Bluetooth devices (code {:#x})", e.code().0))
}

// ---------------------------------------------------------------- phone nearby

/// Fires `InRange` when Windows reports the chosen phone appearing or changing.
/// Dropping this stops the watcher.
struct PhoneWatch {
    watcher: DeviceWatcher,
}

impl Drop for PhoneWatch {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
    }
}

fn watch_phones(handle: AudioHandle, wanted: Arc<Mutex<Option<String>>>) -> Option<PhoneWatch> {
    let build = || -> windows::core::Result<DeviceWatcher> {
        let selector = AudioPlaybackConnection::GetDeviceSelector()?;
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector)?;
        let (h1, w1) = (handle.clone(), wanted.clone());
        watcher.Added(&TypedEventHandler::new(move |_, info: windows::core::Ref<DeviceInformation>| {
            if let Some(i) = info.as_ref() {
                if is_wanted(&w1, &i.Id()?.to_string_lossy()) {
                    h1.send(AudioEvent::InRange);
                }
            }
            Ok(())
        }))?;
        let (h2, w2) = (handle, wanted);
        watcher.Updated(&TypedEventHandler::new(move |_, upd: windows::core::Ref<DeviceInformationUpdate>| {
            if let Some(u) = upd.as_ref() {
                if is_wanted(&w2, &u.Id()?.to_string_lossy()) {
                    h2.send(AudioEvent::InRange);
                }
            }
            Ok(())
        }))?;
        watcher.Start()?;
        Ok(watcher)
    };
    match build() {
        Ok(watcher) => Some(PhoneWatch { watcher }),
        Err(e) => {
            log::warn!("phone watcher not started, windows code {:#x}", e.code().0);
            None
        }
    }
}

fn is_wanted(wanted: &Arc<Mutex<Option<String>>>, id: &str) -> bool {
    wanted.lock().map(|w| w.as_deref() == Some(id)).unwrap_or(false)
}

// ---------------------------------------------------------------- sleep and wake

/// Tells the audio part when the PC wakes up. Dropping this stops it.
pub struct PowerWatch {
    handle: HPOWERNOTIFY,
    _params: Box<DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
    ctx: *mut AudioHandle,
}

// The raw pointer is only touched by Windows (as callback context) and on drop.
unsafe impl Send for PowerWatch {}
// Nothing is reachable through a shared reference.
unsafe impl Sync for PowerWatch {}

unsafe extern "system" fn on_power(context: *const c_void, kind: u32, _setting: *const c_void) -> u32 {
    if kind == PBT_APMSUSPEND {
        log::info!("audio: the PC is going to sleep");
        log::logger().flush();
    }
    if is_wake(kind) {
        // SAFETY: `context` is the leaked `Box<AudioHandle>` made in `watch_power`;
        // it lives until `PowerWatch` is dropped, after unregistering.
        let handle = unsafe { &*(context as *const AudioHandle) };
        handle.send(AudioEvent::Resumed);
    }
    0
}

/// Windows sends this once on every wake. After it, and possibly much later, it sends
/// "resumed by the user" as well when a person touches the PC: acting on that one too
/// would cut a sound connection that has been made since.
fn is_wake(kind: u32) -> bool {
    kind == PBT_APMRESUMEAUTOMATIC
}

pub fn watch_power(handle: AudioHandle) -> Option<PowerWatch> {
    let ctx = Box::into_raw(Box::new(handle));
    let mut params =
        Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_power), Context: ctx as *mut c_void });
    let mut registration: *mut c_void = std::ptr::null_mut();
    let err = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            HANDLE(params.as_mut() as *mut _ as *mut c_void),
            &mut registration,
        )
    };
    if err.0 != 0 {
        log::warn!("sleep/wake watcher not started, code {}", err.0);
        drop(unsafe { Box::from_raw(ctx) });
        return None;
    }
    Some(PowerWatch { handle: HPOWERNOTIFY(registration as isize), _params: params, ctx })
}

impl Drop for PowerWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = PowerUnregisterSuspendResumeNotification(self.handle);
            drop(Box::from_raw(self.ctx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_of_the_two_resume_notices_counts() {
        assert!(is_wake(PBT_APMRESUMEAUTOMATIC));
        assert!(!is_wake(windows::Win32::UI::WindowsAndMessaging::PBT_APMRESUMESUSPEND));
    }
}
