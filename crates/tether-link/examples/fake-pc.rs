//! A pretend PC for testing the phone app: it pairs and answers like the real one,
//! but only remembers what it was asked. Nothing sleeps or shuts down.
//!
//!     cargo run -p tether-link --example fake-pc -- <address-the-phone-uses> <folder>
//!
//! It writes the QR text to `<folder>/qr.txt`, a new one whenever the last was used,
//! every command to `<folder>/commands.log` and every report of the phone's sound to
//! `<folder>/media.log`. It asks each phone's media to do three things, once.

use std::io::Write;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tether_link::server::{Handler, Server, ServerOptions};
use tether_link::types::AudioOutput;
use tether_link::types::{
    DiskStats, GpuStats, MediaAction, Mic, Mixer, MixerApp, PhoneMedia, Stats, TvSettings, TvSound, Usage,
};
use tether_link::Fingerprint;
use tether_link::{Command, CommandError, Identity, PhoneStore, Projection, State, WakeTarget};

struct Fake {
    state: Mutex<State>,
    log: PathBuf,
    asked: AtomicBool,
    mixer: Mutex<Mixer>,
}

/// Two apps to show in the mixer. The list's number is past what Java's `long` counts
/// up to, as the real PC's may be.
fn apps() -> Mixer {
    let app = |id: &str, name: &str, volume: u8, playing: bool, system: bool| MixerApp {
        id: id.into(),
        name: name.into(),
        volume,
        muted: false,
        playing,
        system,
    };
    Mixer {
        rev: u64::MAX - 10,
        apps: vec![app("a1", "Spotify", 80, true, false), app("s", "System sounds", 100, false, true)],
    }
}

impl Fake {
    fn change_app(&self, id: &str, change: impl FnOnce(&mut MixerApp)) -> Result<(), CommandError> {
        let mut mixer = self.mixer.lock().unwrap();
        change(mixer.apps.iter_mut().find(|a| a.id == id).ok_or(CommandError::Invalid)?);
        mixer.rev += 1;
        Ok(())
    }
}

impl Handler for Fake {
    /// Two cards and two drives, one value of each missing.
    fn stats(&self) -> Option<Stats> {
        const GB: u64 = 1 << 30;
        let usage = |used, total| Some(Usage { used: used * GB, total: total * GB });
        let card = |name: &str, percent, celsius, memory| GpuStats { name: name.into(), percent, celsius, memory };
        let disk = |name: &str, space, busy| DiskStats {
            name: name.into(),
            space,
            active_percent: Some(busy),
            read: Some(2 << 20),
            write: Some(1 << 19),
        };
        Some(Stats {
            cpu_percent: Some(23),
            cpu_mhz: Some(4200),
            memory: usage(12, 32),
            gpus: vec![
                card("NVIDIA GeForce RTX 3070", Some(41), Some(58), usage(3, 8)),
                card("Intel UHD Graphics 770", Some(2), None, None),
            ],
            disks: vec![disk("C:", usage(420, 931), 7), disk("D:", usage(1500, 1863), 0)],
            net_down: Some(3 << 20),
            net_up: Some(1 << 18),
            uptime_secs: Some(93_784),
            ..Stats::default()
        })
    }

    fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn run(&self, command: &Command) -> Result<(), CommandError> {
        let mut file =
            std::fs::OpenOptions::new().create(true).append(true).open(&self.log).map_err(|_| CommandError::Failed)?;
        let line = serde_json::to_string(command).map_err(|_| CommandError::Failed)?;
        writeln!(file, "{line}").map_err(|_| CommandError::Failed)?;
        let mut s = self.state.lock().unwrap();
        match command {
            Command::SetVolume { percent } => s.volume = Some(*percent),
            Command::SetMuted { muted } => s.muted = Some(*muted),
            Command::SetOutput { id } => {
                if !s.outputs.iter().any(|o| &o.id == id) {
                    return Err(CommandError::Invalid);
                }
                s.outputs.iter_mut().for_each(|o| o.current = &o.id == id);
            }
            Command::SetProjection { mode } => s.projection = Some(*mode),
            Command::SetLights { on } => s.lights = Some(*on),
            Command::SetTvSettings { screen, lights, sound } => {
                let name = |id: &str| s.outputs.iter().find(|o| o.id == id).map(|o| o.name.clone());
                let sound = match sound {
                    Some(id) => Some(TvSound { name: name(id).ok_or(CommandError::Invalid)?, id: id.clone() }),
                    None => None,
                };
                s.tv_settings = Some(TvSettings { screen: *screen, lights: *lights, sound });
            }
            Command::SetTvMode { on } => {
                s.tv_mode = Some(*on);
                s.lights = Some(!*on);
                s.projection = Some(if *on { Projection::SecondOnly } else { Projection::Extend });
            }
            Command::StartTimer { minutes, then } => {
                let secs = minutes * 60;
                s.timer = Some(tether_link::types::TimerState { then: *then, total_secs: secs, remaining_secs: secs });
            }
            Command::CancelTimer => s.timer = None,
            Command::SetPhoneAudioPaused { paused } => s.phone_audio_paused = Some(*paused),
            Command::SetAppVolume { id, percent } => self.change_app(id, |a| a.volume = *percent)?,
            Command::SetAppMuted { id, muted } => self.change_app(id, |a| a.muted = *muted)?,
            Command::SetMicVolume { percent } => s.mic.as_mut().ok_or(CommandError::Unavailable)?.volume = *percent,
            Command::SetMicMuted { muted } => s.mic.as_mut().ok_or(CommandError::Unavailable)?.muted = *muted,
            _ => {}
        }
        Ok(())
    }

    fn mixer_wait(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<Mixer>> {
        let end = std::time::Instant::now() + timeout;
        loop {
            let now = self.mixer.lock().unwrap().clone();
            if now.rev != seen {
                return Some(Some(now));
            }
            if gone() || std::time::Instant::now() >= end {
                return Some(None);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn media_report(&self, _phone: Fingerprint, media: PhoneMedia) -> bool {
        let file = std::fs::OpenOptions::new().create(true).append(true).open(self.log.with_file_name("media.log"));
        let (Ok(mut file), Ok(line)) = (file, serde_json::to_string(&media)) else { return false };
        writeln!(file, "{line}").is_ok()
    }

    fn media_wait(&self, _phone: Fingerprint, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<Vec<MediaAction>> {
        if self.asked.swap(true, Ordering::SeqCst) {
            let end = std::time::Instant::now() + timeout;
            while std::time::Instant::now() < end {
                if gone() {
                    let file = std::fs::OpenOptions::new().append(true).open(self.log.with_file_name("media.log"));
                    if let Ok(mut file) = file {
                        let _ = writeln!(file, "gone");
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            return Some(Vec::new());
        }
        Some(vec![
            MediaAction::PlayPause,
            MediaAction::SetVolume { percent: 35 },
            MediaAction::SetMuted { muted: true },
        ])
    }

    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }

    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        vec![WakeTarget { mac: "02:00:00:00:00:01".into(), broadcast: "255.255.255.255".into() }]
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let address: Ipv4Addr = args.next().and_then(|a| a.parse().ok()).expect("address the phone uses");
    let folder = PathBuf::from(args.next().expect("folder"));
    std::fs::create_dir_all(&folder).expect("folder");
    let outputs = vec![
        AudioOutput { id: "speakers".into(), name: "Speakers".into(), current: true },
        AudioOutput { id: "headphones".into(), name: "Headphones".into(), current: false },
    ];
    let state = State {
        volume: Some(42),
        muted: Some(false),
        outputs,
        projection: Some(Projection::Extend),
        lights: Some(true),
        tv_mode: Some(false),
        timer: None,
        phone_audio_paused: Some(false),
        input: true,
        stats: true,
        ring: None,
        phone_sound: true,
        mixer: true,
        modifiers: true,
        smooth: true,
        middle: true,
        tv_settings: Some(TvSettings::default()),
        tv_note: None,
        audio_watch: false,
        screen: None,
        scales: vec![tether_link::types::ScreenScale {
            x: 0,
            y: 0,
            percent: 150,
            recommended: 150,
            choices: vec![100, 125, 150, 175],
            undo: None,
        }],
        mic: Some(Mic { volume: 70, muted: false }),
    };
    let handler = Arc::new(Fake {
        state: Mutex::new(state),
        log: folder.join("commands.log"),
        asked: AtomicBool::new(false),
        mixer: Mutex::new(apps()),
    });
    let store = Arc::new(Mutex::new(PhoneStore::load(folder.join("phones.json"))));
    let identity = Identity::generate().expect("identity");
    let server = Server::start(ServerOptions::default(), &identity, store, handler).expect("server");
    loop {
        if server.pairing_remaining().is_none() {
            let code = server.open_pairing(vec![address]).expect("code");
            std::fs::write(folder.join("qr.txt"), code.to_text()).expect("qr.txt");
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
