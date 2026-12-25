//! Tries what Tether does for silent phone sound on a PC with no phone: makes a
//! mixer entry of its own that is named like a phone's, plays a quiet tone into it,
//! and runs the same listening and restarting on it.

#[cfg(not(windows))]
fn main() {
    println!("Windows only");
}

#[cfg(windows)]
fn main() {
    if let Err(e) = probe::run() {
        println!("FAIL  no test sound could be made, windows code {:#x}", e.code().0);
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod probe {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tether_core::{Heard, PhoneSound};
    use tether_win::PhoneEntry;
    use windows::core::w;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioClient, IAudioRenderClient, IAudioSessionControl, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    static FAILED: AtomicBool = AtomicBool::new(false);

    fn say(what: &str, ok: bool, got: impl std::fmt::Debug) {
        if !ok {
            FAILED.store(true, Ordering::SeqCst);
        }
        println!("{}  {what}: {got:?}", if ok { "ok  " } else { "FAIL" });
    }

    /// Feeds the entry until `stop`; a quiet tone while `tone`, silence otherwise.
    fn play(
        tone: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        volume: Arc<Mutex<Option<bool>>>,
    ) -> windows::core::Result<()> {
        // SAFETY: plain COM calls; the buffer is written only up to the frames Windows
        // gave, with the float samples the shared mix format uses.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient =
                devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let (channels, rate, bits) =
                ((*format).nChannels as usize, (*format).nSamplesPerSec, (*format).wBitsPerSample);
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, format, None)?;
            CoTaskMemFree(Some(format.cast()));
            let session: IAudioSessionControl = client.GetService()?;
            session.SetDisplayName(w!("Tether test (A2DP SNK)"), std::ptr::null())?;
            let own: ISimpleAudioVolume = client.GetService()?;
            own.SetMute(false, std::ptr::null())?;
            own.SetMasterVolume(1.0, std::ptr::null())?;
            let render: IAudioRenderClient = client.GetService()?;
            let size = client.GetBufferSize()?;
            client.Start()?;
            let mut at = 0u64;
            while !stop.load(Ordering::SeqCst) {
                let free = size - client.GetCurrentPadding()?;
                if free > 0 {
                    let buffer = render.GetBuffer(free)?;
                    let play = tone.load(Ordering::SeqCst) && bits == 32;
                    if play {
                        let samples = std::slice::from_raw_parts_mut(buffer.cast::<f32>(), free as usize * channels);
                        for frame in samples.chunks_mut(channels) {
                            at += 1;
                            let t = at as f32 / rate as f32;
                            frame.fill((t * 440.0 * std::f32::consts::TAU).sin() * 0.02);
                        }
                    }
                    render.ReleaseBuffer(free, if play { 0 } else { AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 })?;
                }
                *volume.lock().unwrap() = Some(own.GetMute()?.as_bool());
                std::thread::sleep(Duration::from_millis(20));
            }
            client.Stop()?;
        }
        Ok(())
    }

    /// Every recording source with the state Tether reads for it.
    fn sources() {
        let list = tether_win::list_sources();
        for (name, state) in &list {
            println!("      recording source: {state}: {name}");
        }
        let named = !list.is_empty() && list.iter().all(|(name, _)| !name.is_empty());
        say("recording sources are listed with names", named, list.len());
    }

    pub fn run() -> windows::core::Result<()> {
        sources();
        // Only the list, which reads and changes nothing.
        if std::env::args().any(|a| a == "sources") {
            std::process::exit(i32::from(FAILED.load(Ordering::SeqCst)));
        }
        let mut sound = PhoneEntry;
        let before = sound.listen();
        say("with no phone, no entry", before == Heard::NotListed, before);
        if before != Heard::NotListed {
            println!("A phone is playing here; stop it and run this again.");
            std::process::exit(1);
        }

        let tone = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(Mutex::new(None));
        let player = {
            let (tone, stop, muted) = (tone.clone(), stop.clone(), muted.clone());
            std::thread::spawn(move || play(tone, stop, muted))
        };
        std::thread::sleep(Duration::from_secs(1));
        if player.is_finished() {
            return player.join().unwrap_or(Ok(()));
        }

        let heard = sound.listen();
        say("tone playing", heard == Heard::Sound, heard);

        // What the entry's mute is while the restart runs, and after it.
        let seen = Arc::new(AtomicBool::new(false));
        let watcher = {
            let (seen, muted) = (seen.clone(), muted.clone());
            std::thread::spawn(move || {
                for _ in 0..100 {
                    if *muted.lock().unwrap() == Some(true) {
                        seen.store(true, Ordering::SeqCst);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            })
        };
        let restarted = sound.restart();
        let _ = watcher.join();
        say("restart done", restarted, restarted);
        say("the entry was muted during it", seen.load(Ordering::SeqCst), seen.load(Ordering::SeqCst));
        let after = *muted.lock().unwrap();
        say("muted afterwards", after == Some(false), after);
        let heard = sound.listen();
        say("tone heard again", heard == Heard::Sound, heard);

        tone.store(false, Ordering::SeqCst);
        std::thread::sleep(Duration::from_secs(1));
        let heard = sound.listen();
        say("silence", heard == Heard::Nothing, heard);

        stop.store(true, Ordering::SeqCst);
        let _ = player.join();
        if FAILED.load(Ordering::SeqCst) {
            std::process::exit(1);
        }
        println!("ALL OK");
        Ok(())
    }
}
