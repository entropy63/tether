//! Checks the volume mixer against a real Windows, changing only its own sound:
//! it plays two seconds of silence, finds itself in the list, turns itself down
//! and mutes itself, and reads both back. Prints the other sessions by name.
//!
//!     cargo build -p tether-control --example mixer-probe --target x86_64-pc-windows-gnullvm --release

#[cfg(windows)]
fn main() {
    use std::time::Duration;

    use tether_control::{Machine, SoundSession, SystemMachine};
    use windows::Win32::Media::Audio::{
        waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
        CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER,
    };

    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: 48_000,
        nAvgBytesPerSec: 192_000,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut silence = vec![0u8; 192_000 * 8];
    let mut header = WAVEHDR {
        lpData: windows::core::PSTR(silence.as_mut_ptr()),
        dwBufferLength: silence.len() as u32,
        ..Default::default()
    };
    let size = size_of::<WAVEHDR>() as u32;
    let mut out = HWAVEOUT::default();
    // SAFETY: the format, header and samples outlive the stream, which is closed below.
    let opened = unsafe {
        let opened = waveOutOpen(Some(&mut out), WAVE_MAPPER, &format, None, None, CALLBACK_NULL);
        if opened == 0 {
            waveOutPrepareHeader(out, &mut header, size);
            waveOutWrite(out, &mut header, size);
        }
        opened
    };
    if opened != 0 {
        println!("no sound output here (code {opened}): nothing to check");
        std::process::exit(2);
    }
    std::thread::sleep(Duration::from_millis(700));

    let pc = SystemMachine::default();
    let me = std::env::current_exe().expect("own path").to_string_lossy().to_lowercase();
    let mine = |all: &[SoundSession]| all.iter().find(|s| s.app == me).cloned();
    let before = pc.sound_sessions();
    for s in &before {
        println!(
            "  {:>3}%{}{} {}",
            s.volume,
            if s.muted { " muted" } else { "" },
            if s.playing { " playing" } else { "" },
            if s.system { "(system sounds)" } else { &s.name }
        );
    }
    let mut failed = 0;
    let mut check = |what: &str, ok: bool| {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        failed += u32::from(!ok);
    };
    let found = mine(&before);
    check("this program is listed, and playing", found.as_ref().is_some_and(|s| s.playing));
    if let Some(found) = found {
        check("its volume is set", pc.set_sound_sessions(&me, Some(37), None).is_ok());
        check("its mute is set", pc.set_sound_sessions(&me, None, Some(true)).is_ok());
        let now = mine(&pc.sound_sessions());
        check("both read back", now.is_some_and(|s| s.volume == 37 && s.muted));
        // Windows remembers these for the program: leave them as they were.
        let _ = pc.set_sound_sessions(&me, Some(found.volume), Some(found.muted));
    }
    check("an app that is not there is refused", pc.set_sound_sessions("no such app", Some(1), None).is_err());
    // SAFETY: stops the stream before its buffer goes.
    unsafe {
        waveOutReset(out);
        waveOutUnprepareHeader(out, &mut header, size);
        waveOutClose(out);
    }
    std::process::exit(i32::from(failed > 0));
}

#[cfg(not(windows))]
fn main() {
    println!("Windows only");
}
