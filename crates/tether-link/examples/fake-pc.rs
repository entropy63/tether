//! A pretend PC for testing the phone app: it pairs and answers like the real one,
//! but only remembers what it was asked. Nothing sleeps or shuts down.
//!
//!     cargo run -p tether-link --example fake-pc -- <address-the-phone-uses> <folder>
//!
//! It listens on this machine only, so that Windows never asks the person about its firewall. An
//! emulator gets here too, by 10.0.2.2. A real phone does not: that needs `--network`, and then
//! Windows asks once for each folder the program is started from.
//!
//! It writes the QR text to `<folder>/qr.txt`, a new one whenever the last was used,
//! every command to `<folder>/commands.log` and every report of the phone's sound to
//! `<folder>/media.log`. It asks each phone's media to do three things, once.
//!
//! It plays one of two made-up songs with a picture each; Next, Previous and Play do what they
//! say. Of the phone's own song it writes to `<folder>/songs.log` only how long its words are,
//! and it asks for each picture once.
//!
//! It lists made-up apps with made-up icons. Three of them cannot be opened: "Locked App"
//! answers as a locked PC, "Removed App" as one that is gone, "Broken App" as Windows
//! saying no. "Plain App" has no icon.
//!
//! Its two screens show bands of colour that move up, in every size the phone may ask for.
//! The mouse and the keyboard are taken and do nothing.
//!
//! Its gamepad shakes the phone while A is held, harder the further the right trigger is
//! pulled. Whenever other buttons are held it writes the whole pad to `<folder>/pad.log`.
//! While there is a file `<folder>/locked` it says that the PC is locked, and with a reason such
//! as `no_driver` in `<folder>/pad-no` it refuses.
//!
//! It has made-up downloads, which move and finish by the clock: eleven that show something
//! each, and enough finished ones for three pages. "garden-plans.zip" needs the password
//! "tulip"; the file of "walking-guide.pdf" is in use and stays. Every link leads to a file of
//! the name at its end, in two seconds: one with "missing" in it to nothing, one without a file
//! at its end (or with "web") to a web page, one with "many" to 250 files. A magnet link and any
//! torrent file lead to five files, and a magnet with "nobody" in it to nothing, for ever. While
//! there is a file `<folder>/downloads-off` the switch on the PC is off, with `downloads-no` the
//! download manager is not found, with `downloads-closed` it does not let Tether in, and with
//! `downloads-stopped` it does not run until the phone starts it, which takes three seconds. With
//! `downloads-no-keep` it is an older one, which cannot remove a download and keep what has arrived.
//! It can want the phone's camera (`docs/camera.md`) and is steered with files in the folder:
//! while there is `camera-call` an app holds the camera, with pictures of 720 lines or of as
//! many as the file says; while there is `camera-off` the switch on the PC is off, and with
//! `camera-none` this PC has no such thing. These are done once, and vanish: `camera-key` asks
//! for a picture that stands on its own, `camera-flip` for the other side, `camera-lens` for
//! the lens with the id in the file, `camera-quality` for so many lines from the lens in use,
//! `camera-rate` for so many pictures a second from it (0: "Auto"), `camera-view` for its zoom and place ("250 -1000 0"), and `camera-auto` lets the phone
//! change the lens by itself, or no more if there is a 0 in it. `camera-photo` has it take the photo of
//! the number in the file (999: the disk is full). `camera-sound` wants sound with the video, or no more if
//! there is a 0 in it.
//! What comes is written to `<folder>/camera.log`, a line each: `open <call> <lens> <lines>`,
//! `look <turn> <front> <warm>`, `picture <key> <bytes>`, `end <why>`, `closed`, and
//! `no <call> <why>`; `time <microseconds>` in front of a picture, `sound <microseconds> <bytes>`, `photo <number> <bytes> <sum>`,
//! `photo <number> lost` and `no photo <number> <why>`.
//!
//! A paired phone can add another device. Only one code is open at a time, so while there is a
//! file `<folder>/no-code` it shows none of its own.

use std::io::Write;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tether_link::camera::{CameraInfo, CameraNo, CameraSink, NoCamera};
use tether_link::downloads::{DownloadsAnswer, DownloadsAsk, DownloadsCard, DownloadsNow};
use tether_link::pad::{PadReply, PadSeat, PadState, LOCKED};
use tether_link::photo::PhotoSink;
use tether_link::screen::{
    self, ListedSize, Packet, Screen, ScreenAsk, ScreenInfo, ScreenNo, ScreenSizes, ScreenSource, ShapeNow,
};
use tether_link::server::{Handler, Paired, Server, ServerOptions, WaitAsk, Woken};
use tether_link::song::{Picture, Song, SongNow};
use tether_link::types::AudioOutput;
use tether_link::types::{
    AppEntry, AppIcon, AppList, Blocked, DiskStats, GpuStats, InputEvent, MediaAction, Mic, Mixer, MixerApp, PadAsk,
    PadNo, PhoneMedia, Stats, TvSettings, TvSound, Usage,
};
use tether_link::Fingerprint;
use tether_link::{Command, CommandError, Identity, PhoneStore, Projection, State, WakeTarget};

#[path = "fake-pc-screen/bands.rs"]
mod bands;
#[path = "fake-pc-downloads/pretend.rs"]
mod pretend;
// The tests use more of it.
#[allow(dead_code)]
#[path = "fake-pc-camera/camera.rs"]
mod camera;

struct Fake {
    address: Ipv4Addr,
    state: Mutex<State>,
    log: PathBuf,
    asked: AtomicBool,
    mixer: Mutex<Mixer>,
    music: Mutex<Music>,
    /// The phone's picture is wanted.
    picture: AtomicBool,
    downloads: pretend::Downloads,
    camera: Arc<camera::Camera>,
}

/// What the pretend PC plays.
struct Music {
    rev: u64,
    second: bool,
    playing: bool,
    /// Where it was, and when.
    at: (u64, Instant),
}

const COVERS: [&[u8]; 2] = [include_bytes!("fake-pc-song/ferry.jpg"), include_bytes!("fake-pc-song/hills.jpg")];

impl Music {
    fn picture(&self) -> Option<Picture> {
        Picture::new(COVERS[usize::from(self.second)])
    }
    fn position(&self) -> u64 {
        self.at.0 + if self.playing { self.at.1.elapsed().as_millis() as u64 } else { 0 }
    }
    fn song(&self) -> Song {
        let (title, artist, app, length) = if self.second {
            ("Clay Hills", "Orla and the Lanterns", "Browser", 242_000)
        } else {
            ("Evening Ferry", "The Paper Boats", "Music", 228_000)
        };
        Song {
            title: title.into(),
            artist: artist.into(),
            app: app.into(),
            playing: self.playing,
            position_ms: Some(self.position() % length),
            length_ms: Some(length),
            speed: 100,
            next: true,
            previous: true,
            picture: self.picture().map(|p| p.id().into()),
        }
    }
    fn change(&mut self, playing: bool, second: bool) {
        let at = if second == self.second { self.position() } else { 0 };
        *self = Music { rev: self.rev + 1, second, playing, at: (at, Instant::now()) };
    }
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

const APPS: [&str; 26] = [
    "Accounts",
    "Broken App",
    "Calculator",
    "Calendar",
    "Camera",
    "Chess",
    "Clock",
    "Drawing Board",
    "File Finder",
    "Garden Planner",
    "Locked App",
    "Mail",
    "Maps",
    "Music Box",
    "Notes",
    "Orbit Video Editor Professional 2026 with a very long name indeed",
    "Paint",
    "Photo Album",
    "Plain App",
    "Recipes",
    "Removed App",
    "Sheet Music",
    "Task List",
    "Télé",
    "Weather",
    "حاسبة",
];

fn app_id(n: usize) -> String {
    format!("{:016x}", 0x9f2c_51d0_7a3b_0000_u64 + n as u64)
}

/// A coloured disc on nothing, another colour for each app.
fn disc(n: usize) -> Option<Vec<u8>> {
    const SIDE: usize = 96;
    let color = [40 + (n * 67 % 180) as u8, 40 + (n * 101 % 180) as u8, 40 + (n * 149 % 180) as u8];
    let mut pixels = Vec::with_capacity(SIDE * SIDE * 4);
    for at in 0..SIDE * SIDE {
        let (x, y) = ((at % SIDE) as f32 - 47.5, (at / SIDE) as f32 - 47.5);
        let alpha = ((46.0 - x.hypot(y)).clamp(0.0, 1.0) * 255.0) as u8;
        pixels.extend_from_slice(&[color[0], color[1], color[2], alpha]);
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, SIDE as u32, SIDE as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().ok()?.write_image_data(&pixels).ok()?;
    Some(png)
}

/// Two pictures a second, each once the phone has shown those before it.
struct Bands {
    info: ScreenInfo,
    on_the_way: u32,
    n: u32,
    next: Instant,
}

impl ScreenSource for Bands {
    fn info(&self) -> ScreenInfo {
        self.info.clone()
    }

    fn next(&mut self, wait: Duration) -> Option<Packet> {
        if self.on_the_way > 1 || Instant::now() < self.next {
            std::thread::sleep(wait);
            return None;
        }
        self.on_the_way += 1;
        self.n += 1;
        self.next = Instant::now() + Duration::from_millis(500);
        Some(Packet::Video { key: true, data: bands::picture(self.info.width, self.info.height, self.n) })
    }

    fn told(&mut self, byte: u8) {
        match byte {
            screen::SHOWN => self.on_the_way = self.on_the_way.saturating_sub(1),
            // Its decoder begins anew: what was on the way is not shown any more.
            _ => self.on_the_way = 0,
        }
    }
}

/// A controller no game sees.
struct Pretend {
    log: PathBuf,
    last: PadState,
}

impl Pretend {
    fn note(&self, what: std::fmt::Arguments) {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&self.log) {
            let _ = writeln!(file, "{what}");
        }
    }
}

impl PadSeat for Pretend {
    fn set(&mut self, state: &PadState) -> Result<PadReply, PadNo> {
        const A: u16 = 0x1000;
        if state.buttons != self.last.buttons {
            self.note(format_args!("{state:?}"));
        }
        self.last = *state;
        let large = if state.buttons & A == 0 { 0 } else { 80 + state.rt / 2 };
        let flags = if self.log.with_file_name("locked").exists() { LOCKED } else { 0 };
        Ok(PadReply { large, small: large / 2, flags, ..PadReply::default() })
    }

    fn quiet(&mut self) -> Result<bool, PadNo> {
        self.last = PadState::default();
        self.note(format_args!("silent"));
        Ok(true)
    }

    fn leave(self: Box<Self>) {
        self.note(format_args!("left"));
    }
}

impl Fake {
    fn note_song(&self, what: std::fmt::Arguments) {
        let file = std::fs::OpenOptions::new().create(true).append(true).open(self.log.with_file_name("songs.log"));
        if let Ok(mut file) = file {
            let _ = writeln!(file, "{what}");
        }
    }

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
        let camera = self.camera.state().filter(|_| !self.log.with_file_name("camera-none").exists());
        State { camera, downloads: self.downloads.on(), ..self.state.lock().unwrap().clone() }
    }

    /// It calls a phone for its camera and tells of finished downloads, and nothing else.
    fn wait_all(&self, phone: Fingerprint, ask: &WaitAsk, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<Woken> {
        let Some(mark) = ask.downloads else {
            return ask.camera.as_ref().map(|_| self.camera.wait(phone, ask, timeout, gone));
        };
        let end = Instant::now() + timeout;
        loop {
            // In turns: each of the two has a wait of its own.
            let left = end.saturating_duration_since(Instant::now());
            let step = if ask.camera.is_some() { left.min(Duration::from_millis(200)) } else { left };
            let downloads = self.downloads.done(mark, step);
            let finished = downloads.is_some_and(|d| d.mark != mark);
            let camera = ask.camera.as_ref().and_then(|_| self.camera.wait(phone, ask, Duration::ZERO, gone).camera);
            if finished || camera.is_some() || step == left || gone() {
                return Some(Woken { paused: ask.paused, downloads, camera, ..Woken::default() });
            }
        }
    }

    fn camera(&self, phone: Fingerprint, call: u64) -> Result<(CameraInfo, Box<dyn CameraSink>), NoCamera> {
        self.camera.open(phone, call)
    }

    fn camera_front(&self, phone: Fingerprint) -> Option<bool> {
        self.camera.front(phone)
    }

    fn camera_side(&self, phone: Fingerprint, front: bool) {
        self.camera.side(phone, front);
    }

    fn camera_chosen(&self, phone: Fingerprint) -> Option<Fingerprint> {
        self.camera.chosen_for(phone)
    }

    fn camera_no(&self, _phone: Fingerprint, call: u64, why: CameraNo) {
        self.camera.no(call, why);
    }

    fn camera_photo(&self, _: Fingerprint, call: u64, photo: u64, total: u64) -> Result<Box<dyn PhotoSink>, NoCamera> {
        self.camera.photo(call, photo, total)
    }

    fn input(
        &self,
        _phone: Fingerprint,
        _connection: u64,
        _events: &[InputEvent],
    ) -> Result<Option<Blocked>, CommandError> {
        Ok(None)
    }

    fn screen(&self, _phone: Fingerprint, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        let screen =
            |id, name: &str, x, primary| Screen { id, name: name.into(), width: 2560, height: 1440, primary, x, y: 0 };
        let height = u32::from(ask.height);
        let info = ScreenInfo {
            screens: vec![screen(0, "Main screen", 0, true), screen(1, "Screen 2", 2560, false)],
            screen: ask.screen.unwrap_or(0).min(1),
            width: height * 16 / 9,
            height,
            fps: ask.fps,
            shape: ask.size.map(|_| ShapeNow::Matched),
            trial_left: None,
        };
        Ok(Box::new(Bands { info, on_the_way: 0, n: 0, next: Instant::now() }))
    }

    fn screen_sizes(&self, _phone: Fingerprint, _screen: Option<u32>) -> Option<ScreenSizes> {
        let size = |width, height| ListedSize { width, height, rate: 60, saved: width == 2560, own: width == 2560 };
        let sizes = vec![size(2560, 1440), size(1920, 1200), size(1920, 1080), size(1280, 720)];
        Some(ScreenSizes { sizes, why: None })
    }

    fn pad(&self, _: Fingerprint, _: u64, _: &PadAsk, _: Paired) -> Result<Box<dyn PadSeat>, PadNo> {
        if let Ok(why) = std::fs::read_to_string(self.log.with_file_name("pad-no")) {
            return Err(serde_json::from_value(why.trim().into()).unwrap_or(PadNo::Failed));
        }
        Ok(Box::new(Pretend { log: self.log.with_file_name("pad.log"), last: PadState::default() }))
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
            Command::SetBlack { on } => s.black = Some(*on),
            Command::SetPhoneAudioPaused { paused } => s.phone_audio_paused = Some(*paused),
            Command::SetAppVolume { id, percent } => self.change_app(id, |a| a.volume = *percent)?,
            Command::SetAppMuted { id, muted } => self.change_app(id, |a| a.muted = *muted)?,
            Command::SetMicVolume { percent } => s.mic.as_mut().ok_or(CommandError::Unavailable)?.volume = *percent,
            Command::SetMicMuted { muted } => s.mic.as_mut().ok_or(CommandError::Unavailable)?.muted = *muted,
            Command::OpenApp { id } => {
                let n = (0..APPS.len()).find(|n| app_id(*n) == *id).ok_or(CommandError::Invalid)?;
                match APPS[n] {
                    "Locked App" => return Err(CommandError::Unavailable),
                    "Removed App" => return Err(CommandError::Invalid),
                    "Broken App" => return Err(CommandError::Failed),
                    _ => {}
                }
            }
            Command::PlayPause | Command::NextTrack | Command::PreviousTrack => {
                let mut music = self.music.lock().unwrap();
                let (playing, second) = (music.playing, music.second);
                match command {
                    Command::PlayPause => music.change(!playing, second),
                    _ => music.change(playing, !second),
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn song_wait(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<SongNow>> {
        let end = Instant::now() + timeout;
        loop {
            let music = self.music.lock().unwrap();
            if music.rev != seen {
                return Some(Some(SongNow { rev: music.rev, song: Some(music.song()) }));
            }
            drop(music);
            if gone() || Instant::now() >= end {
                return Some(None);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn song_picture(&self, _phone: Fingerprint, id: &str) -> Option<Picture> {
        self.music.lock().unwrap().picture().filter(|p| p.id() == id)
    }

    fn phone_song(&self, _phone: Fingerprint, song: Option<Song>) {
        match song {
            Some(s) => {
                let (title, artist) = (s.title.chars().count(), s.artist.chars().count());
                self.note_song(format_args!("song {title} {artist} {} {}", s.playing, s.picture.is_some()));
                self.picture.store(s.picture.is_some(), Ordering::SeqCst);
            }
            None => self.note_song(format_args!("none")),
        }
    }

    fn phone_picture(&self, _phone: Fingerprint, picture: Picture) {
        self.note_song(format_args!("picture {}", picture.jpeg().len()));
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

    fn apps(&self, _phone: Fingerprint, seen: u64) -> Option<Option<AppList>> {
        let app = |(n, name): (usize, &&str)| AppEntry { id: app_id(n), name: (*name).into(), stamp: n as u32 };
        Some((seen != 8123).then(|| AppList { rev: 8123, apps: APPS.iter().enumerate().map(app).collect() }))
    }

    fn app_icons(&self, _phone: Fingerprint, ids: &[String]) -> Option<Vec<AppIcon>> {
        let icon = |id: &String| {
            let n = (0..APPS.len()).find(|n| app_id(*n) == *id).filter(|n| APPS[*n] != "Plain App");
            AppIcon::new(id, n.and_then(disc).as_deref())
        };
        Some(ids.iter().map(icon).collect())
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
                if self.picture.swap(false, Ordering::SeqCst) {
                    return Some(vec![MediaAction::SongPicture]);
                }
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

    fn downloads_wait(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsNow>> {
        Some(self.downloads.list(seen, timeout, gone))
    }

    fn downloads_card(
        &self,
        _phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsCard>> {
        Some(self.downloads.card(seen, timeout, gone))
    }

    fn downloads(
        &self,
        phone: Fingerprint,
        connection: u64,
        ask: DownloadsAsk,
        gone: &dyn Fn() -> bool,
    ) -> Option<DownloadsAnswer> {
        Some(self.downloads.ask(phone, connection, ask, gone))
    }

    fn downloads_ended(&self, _phone: Fingerprint, connection: u64) {
        self.downloads.ended(connection);
    }

    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn may_invite(&self) -> bool {
        true
    }
    fn invite_addresses(&self) -> Vec<Ipv4Addr> {
        vec![self.address]
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }

    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        vec![WakeTarget { mac: "02:00:00:00:00:01".into(), broadcast: "255.255.255.255".into() }]
    }
}

/// The only way to listen on the whole network, see the top.
const NETWORK: &str = "--network";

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
        p1440: true,
        tv_settings: Some(TvSettings::default()),
        tv_note: None,
        audio_watch: false,
        screen: Some(true),
        scales: vec![tether_link::types::ScreenScale {
            x: 0,
            y: 0,
            percent: 150,
            recommended: 150,
            choices: vec![100, 125, 150, 175],
            undo: None,
        }],
        mic: Some(Mic { volume: 70, muted: false }),
        apps: true,
        match_shape: None,
        match_upright: None,
        pc_size: Some(true),
        gamepad: true,
        admin_windows: std::env::args().any(|a| a == "--admin"),
        // The server fills this in.
        invite: None,
        song: true,
        // As the file says that stands for the switch.
        downloads: None,
        // As the files in the folder say.
        camera: None,
        files: false,
        // The server fills these in.
        camera_chosen: None,
        camera_front: None,
        black: Some(false),
    };
    let log = folder.join("camera.log");
    let camera = camera::Camera::new(move |line| {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&log) {
            let _ = writeln!(file, "{line}");
        }
    });
    let (steered, mut files) = (camera.clone(), camera::Files::new(&folder));
    std::thread::spawn(move || loop {
        files.look(&steered);
        std::thread::sleep(Duration::from_millis(50));
    });
    let handler = Arc::new(Fake {
        address,
        state: Mutex::new(state),
        log: folder.join("commands.log"),
        asked: AtomicBool::new(false),
        mixer: Mutex::new(apps()),
        music: Mutex::new(Music { rev: u64::MAX / 2 + 5, second: false, playing: true, at: (84_000, Instant::now()) }),
        picture: AtomicBool::new(false),
        downloads: pretend::Downloads::new(folder.clone()),
        camera,
    });
    let store = Arc::new(Mutex::new(PhoneStore::load(folder.join("phones.json"))));
    let identity = Identity::generate().expect("identity");
    // The port is in the code; the usual ones belong to a Tether that runs here.
    let options = if std::env::args().any(|a| a == NETWORK) {
        ServerOptions::default()
    } else {
        ServerOptions { port: 0, discovery_port: 0, loopback_only: true }
    };
    let server = Server::start(options, &identity, store, handler).expect("server");
    loop {
        if folder.join("no-code").exists() {
            server.close_pairing();
        } else if server.pairing_remaining().is_none() {
            let code = server.open_pairing(vec![address]).expect("code");
            std::fs::write(folder.join("qr.txt"), code.to_text()).expect("qr.txt");
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
