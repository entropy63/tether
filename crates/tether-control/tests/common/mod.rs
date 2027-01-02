//! A pretend PC and a phone paired with the real controller over real sockets on
//! this machine: nothing sleeps, shuts down, changes or is pressed.

#![allow(dead_code)]

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use tether_control::admin::{attend, Act, AdminInput, Around, Line, Link, Own, StartNo, Started, Starter};
use tether_control::heat::{CpuHeat, DriverIs, Place, READ};
use tether_control::net::Adapter;
use tether_control::{
    AppShell, Contact, Controller, Hooks, Machine, Options, Pad, PadDriver, PadError, Scale, SongSource, SoundSession,
    StartApp,
};
use tether_link::client::{self, LinkError, PcRecord};
use tether_link::pad::PadState;
use tether_link::screen::{ListedSize, ScreenAsk, ScreenNo, ScreenSizes, ScreenSource};
use tether_link::server::{Server, ServerOptions};
use tether_link::song::{Picture, Song};
use tether_link::types::{AudioOutput, Blocked, Key, Mic, Modifier, MouseButton, PadNo, Stats};
use tether_link::{Command, CommandError, Fingerprint, Identity, PhoneStore, Projection, Session};

/// Screens that another test knows more of: each scale with its monitor, and a way to set one.
pub trait Screens: Send {
    fn scales(&self) -> Vec<(Scale, String)>;
    fn set(&self, at: (i32, i32), percent: u16) -> bool;
}

pub struct Pc {
    /// Used in the place of `scales`.
    pub screens: Option<Box<dyn Screens>>,
    pub done: Vec<String>,
    /// What the mouse and keyboard did.
    pub input: Vec<String>,
    pub can_input: bool,
    pub can_stats: bool,
    /// What is in the way of the window with the keyboard, and of the one under the
    /// pointer.
    pub front: Option<Blocked>,
    pub under_pointer: Option<Blocked>,
    pub swapped: bool,
    /// Windows refuses every input.
    pub refuses_input: bool,
    /// How many it has refused.
    pub refused: u32,
    /// When it was asked what is in the way of the window with the keyboard.
    pub looks: Vec<Instant>,
    pub stats: Stats,
    /// Readings running now, and the most that ever ran together.
    pub reading: (u32, u32),
    /// How often it was read.
    pub reads: u32,
    /// While set, reading the volume does not return.
    pub volume_stuck: bool,
    pub volume: Option<(u8, bool)>,
    /// Windows does not mute or unmute.
    pub mute_fails: bool,
    pub mic: Option<Mic>,
    pub projection: Option<Projection>,
    /// The monitors are black; `None`: this PC cannot do that.
    pub black: Option<bool>,
    pub output: &'static str,
    /// The TV's sound output is there.
    pub tv: bool,
    pub signalrgb: bool,
    /// The sound sessions of the mixer; `None`: this PC has no mixer.
    pub sessions: Option<Vec<SoundSession>>,
    pub sound_reads: u32,
    /// The download manager; `None`: this PC cannot have one.
    pub gopeed: Option<Arc<dyn tether_control::gopeed::Gopeed>>,
    /// The players; `None`: this PC cannot tell what it plays.
    pub players: Option<Players>,
    pub scales: Vec<Scale>,
    /// The Start menu; `None`: this PC cannot list it.
    pub start_menu: Option<Vec<StartApp>>,
    /// While an entry is here, it does not answer; with "read ", "icon " or "open " before
    /// it, only not to that. "" is the list of entries, "shell" the shell itself.
    pub hangs: Vec<String>,
    /// How long reading one entry takes.
    pub slow: Duration,
    /// What the Start menu was asked: "keys", "read", "icon" or "open", with the entry.
    pub shell: Vec<String>,
    /// What opening an app answers.
    pub opens: Result<(), CommandError>,
    pub pad_driver: PadDriver,
    /// How often it was asked for the driver.
    pub driver_asks: u32,
    /// How often plugging in was begun, whether it does not end yet, and why it fails.
    pub plugs: u32,
    pub plug_held: bool,
    pub plug_fails: Option<PadNo>,
    /// What the controller was given: "in", each state ("A", "B", "none" or all of it) and
    /// "out".
    pub pad: Vec<String>,
    /// How many states the driver still refuses.
    pub pad_refuses: u32,
    /// When it refused each.
    pub pad_refused: Vec<Instant>,
    pub pad_gone: bool,
    pub rumble: (u8, u8),
}

impl Default for Pc {
    fn default() -> Self {
        Self {
            screens: None,
            scales: vec![Scale { x: 0, y: 0, percent: 150, recommended: 150, choices: vec![100, 125, 150, 175] }],
            done: Vec::new(),
            input: Vec::new(),
            can_input: true,
            can_stats: true,
            front: None,
            under_pointer: None,
            swapped: false,
            refuses_input: false,
            refused: 0,
            looks: Vec::new(),
            stats: Stats { cpu_percent: Some(12), disk_name: Some("C:".into()), ..Stats::default() },
            reading: (0, 0),
            reads: 0,
            volume_stuck: false,
            volume: Some((40, false)),
            mute_fails: false,
            mic: Some(Mic { volume: 70, muted: false }),
            projection: Some(Projection::Extend),
            black: None,
            output: "speakers",
            tv: false,
            signalrgb: true,
            sessions: None,
            gopeed: None,
            players: None,
            sound_reads: 0,
            start_menu: None,
            hangs: Vec::new(),
            slow: Duration::ZERO,
            shell: Vec::new(),
            opens: Ok(()),
            pad_driver: PadDriver::Missing,
            driver_asks: 0,
            plugs: 0,
            plug_held: false,
            plug_fails: None,
            pad: Vec::new(),
            pad_refuses: 0,
            pad_refused: Vec::new(),
            pad_gone: false,
            rumble: (0, 0),
        }
    }
}

/// The pretend players of the PC.
#[derive(Clone, Default)]
pub struct Players {
    pub plays: Option<(Song, Option<Picture>)>,
    /// Goes up with every event.
    pub events: u64,
    /// How many listen now, how often one began, and how often it was read.
    pub listeners: u32,
    pub begun: u32,
    pub reads: u32,
}

struct FakePlayers {
    pc: FakeMachine,
    seen: u64,
}

impl SongSource for FakePlayers {
    fn read(&mut self) -> Option<(Song, Option<Picture>)> {
        let mut pc = self.pc.pc();
        let players = pc.players.as_mut()?;
        players.reads += 1;
        self.seen = players.events;
        players.plays.clone()
    }
    fn wait(&mut self, most: Duration) -> bool {
        let until = Instant::now() + most;
        while Instant::now() < until {
            if self.pc.pc().players.as_ref().is_some_and(|p| p.events != self.seen) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }
}

impl Drop for FakePlayers {
    fn drop(&mut self) {
        if let Some(players) = &mut self.pc.pc().players {
            players.listeners -= 1;
        }
    }
}

#[derive(Clone, Default)]
pub struct FakeMachine(Arc<Mutex<Pc>>, pub AdminInput, pub CpuHeat);

impl FakeMachine {
    pub fn pc(&self) -> std::sync::MutexGuard<'_, Pc> {
        self.0.lock().unwrap()
    }
    fn note(&self, what: impl Into<String>) -> Result<(), CommandError> {
        self.pc().done.push(what.into());
        Ok(())
    }
    /// The PC plays this from now on.
    pub fn plays(&self, what: Option<(Song, Option<Picture>)>) {
        let mut pc = self.pc();
        let players = pc.players.get_or_insert_default();
        players.plays = what;
        players.events += 1;
    }
    /// Does not return while one of these hangs.
    fn hang(&self, names: &[&str]) {
        while self.pc().hangs.iter().any(|h| names.contains(&h.as_str())) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    pub fn done(&self) -> Vec<String> {
        self.pc().done.clone()
    }
    /// What the mouse and keyboard did since the last look.
    pub fn take_input(&self) -> Vec<String> {
        std::mem::take(&mut self.pc().input)
    }
    pub fn input(&self) -> Vec<String> {
        self.pc().input.clone()
    }
    fn press(&self, what: impl Into<String>) -> Result<(), CommandError> {
        let mut pc = self.pc();
        if pc.refuses_input {
            pc.refused += 1;
            return Err(CommandError::Failed);
        }
        pc.input.push(what.into());
        Ok(())
    }
    /// What Windows would do with the rights of the one that asks.
    fn does(&self, act: &Act) -> Result<(), CommandError> {
        let way = |down: &bool| if *down { "down" } else { "up" };
        let finger = |c: &Contact| format!("{} {:?} {} {}", c.slot, c.phase, c.x, c.y);
        self.press(match act {
            Act::Button { button, down } => format!("{button:?} {}", way(down)),
            Act::Click(button) => format!("{button:?} click"),
            Act::Move { dx, dy } => format!("move {dx} {dy}"),
            Act::Wheel(dy) => format!("wheel {dy}"),
            Act::Key(key) => format!("key {key:?}"),
            Act::Modifier { modifier, down } => format!("{modifier:?} {}", way(down)),
            Act::MaskTap => "mask".into(),
            Act::Text(text) => format!("text {text}"),
            Act::Touch(contacts) => format!("touch {}", contacts.iter().map(finger).collect::<Vec<_>>().join(", ")),
        })
    }
    /// As the real machine does it.
    fn act(&self, act: Act) -> Result<(), CommandError> {
        self.1.act(act, |act| self.does(act))
    }
}

/// A helper with administrator rights as a thread, with a pretend Windows of its own: what it
/// presses is in `0`.
#[derive(Clone, Default)]
pub struct FakeHelper(pub FakeMachine);

struct Ask(Sender<Vec<u8>>, Receiver<u8>);

impl Link for Ask {
    fn ask(&mut self, message: &[u8]) -> Option<u8> {
        self.0.send(message.to_vec()).ok()?;
        self.1.recv().ok()
    }
}

struct Heard(Receiver<Vec<u8>>, Sender<u8>);

impl Line for Heard {
    fn next(&mut self, room: &mut [u8]) -> Option<usize> {
        let message = self.0.recv().ok()?;
        room.get_mut(..message.len())?.copy_from_slice(&message);
        Some(message.len())
    }
    fn answer(&mut self, byte: u8) -> bool {
        self.1.send(byte).is_ok()
    }
}

impl Starter for FakeHelper {
    fn own(&self) -> Own {
        Own::Normal
    }
    fn silent(&self) -> bool {
        true
    }
    fn start(&self) -> Result<Started, StartNo> {
        let ((asks, heard), (says, told)) = (channel(), channel());
        let windows = self.0.clone();
        let thread = std::thread::spawn(move || attend(&mut Heard(heard, says), |act| windows.does(act)));
        let ended = Box::new(move || {
            let _ = thread.join();
        });
        Ok(Started { link: Box::new(Ask(asks, told)), ended })
    }
}

/// A reader with administrator rights as a thread: the processor always has 71 degrees. It
/// counts how often it was started and read. Windows starts it without a question.
#[derive(Clone, Default)]
pub struct FakeReader(pub Arc<(AtomicUsize, AtomicUsize)>);

impl FakeReader {
    /// How often it was started, and how often it was read.
    pub fn used(&self) -> (usize, usize) {
        (self.0 .0.load(Ordering::SeqCst), self.0 .1.load(Ordering::SeqCst))
    }
}

impl Link for FakeReader {
    fn ask(&mut self, message: &[u8]) -> Option<u8> {
        assert_eq!(message, READ);
        self.0 .1.fetch_add(1, Ordering::SeqCst);
        Some(71)
    }
}

impl Starter for FakeReader {
    fn own(&self) -> Own {
        Own::Normal
    }
    fn silent(&self) -> bool {
        true
    }
    fn start(&self) -> Result<Started, StartNo> {
        self.0 .0.fetch_add(1, Ordering::SeqCst);
        Ok(Started { link: Box::new(self.clone()), ended: Box::new(|| {}) })
    }
}

/// A PC with the right processor, and with the driver or without it.
pub struct FakePlace(pub DriverIs);

impl Place for FakePlace {
    fn processor(&self) -> bool {
        true
    }
    fn driver(&self) -> DriverIs {
        self.0
    }
}

/// What the app does around the switch.
pub struct FakeAround(pub Arc<Controller<FakeMachine>>);

impl Around for FakeAround {
    fn swap(&self, change: &mut dyn FnMut()) {
        self.0.swap_input(change);
    }
    fn keep(&self, _: bool) -> bool {
        true
    }
    fn changed(&self) {}
}

/// The pretend Start menu, on the thread that asks it.
struct FakeShell(FakeMachine);

impl FakeShell {
    fn asked(&self, what: &str, key: &str) {
        self.0.pc().shell.push(format!("{what} {key}").trim_end().to_string());
        self.0.hang(&[key, &format!("{what} {key}")]);
    }
    fn find(&self, key: &str) -> Option<StartApp> {
        self.0.pc().start_menu.iter().flatten().find(|a| a.key == key).cloned()
    }
}

impl AppShell for FakeShell {
    fn keys(&mut self) -> Vec<String> {
        self.asked("keys", "");
        self.0.pc().start_menu.iter().flatten().map(|a| a.key.clone()).collect()
    }
    fn read(&mut self, key: &str) -> Option<StartApp> {
        self.asked("read", key);
        let slow = self.0.pc().slow;
        std::thread::sleep(slow);
        self.find(key).filter(|a| a.name != "broken")
    }
    fn icon(&mut self, key: &str) -> Option<Vec<u8>> {
        self.asked("icon", key);
        self.find(key).filter(|a| a.name != "Plain").map(|a| a.look.into_bytes())
    }
    fn open(&mut self, key: &str) -> Result<(), CommandError> {
        self.asked("open", key);
        self.find(key).ok_or(CommandError::Invalid)?;
        self.0.pc().opens
    }
}

/// The pretend controller.
struct FakePad(FakeMachine);

impl Pad for FakePad {
    fn set(&mut self, state: &PadState) -> Result<(), PadError> {
        let mut pc = self.0.pc();
        if pc.pad_gone {
            return Err(PadError::Gone);
        }
        if pc.pad_refuses > 0 {
            pc.pad_refuses -= 1;
            pc.pad_refused.push(Instant::now());
            return Err(PadError::NotTaken);
        }
        let pressed = |buttons| PadState { buttons, ..PadState::default() };
        pc.pad.push(match state {
            s if *s == pressed(0) => "none".into(),
            s if *s == pressed(0x1000) => "A".into(),
            s if *s == pressed(0x2000) => "B".into(),
            s => format!("{s:?}"),
        });
        Ok(())
    }
    fn rumble(&self) -> (u8, u8) {
        self.0.pc().rumble
    }
    fn hush(&self) {
        self.0.pc().rumble = (0, 0);
    }
}

impl Drop for FakePad {
    fn drop(&mut self) {
        self.0.pc().pad.push("out".into());
    }
}

impl Machine for FakeMachine {
    fn pad_driver(&self) -> PadDriver {
        let mut pc = self.pc();
        pc.driver_asks += 1;
        pc.pad_driver
    }
    fn plug_pad(&self) -> Result<Box<dyn Pad>, PadNo> {
        match self.pad_driver() {
            PadDriver::Ready => self.pc().plugs += 1,
            PadDriver::Missing => return Err(PadNo::NoDriver),
            PadDriver::Off => return Err(PadNo::DriverOff),
            PadDriver::Old => return Err(PadNo::DriverOld),
        }
        // Who waits for it although nobody should is let go in the end, and found out.
        let start = Instant::now();
        while self.pc().plug_held && start.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let fails = self.pc().plug_fails;
        if let Some(why) = fails {
            return Err(why);
        }
        self.pc().pad.push("in".into());
        Ok(Box::new(FakePad(self.clone())))
    }
    fn has_apps(&self) -> bool {
        self.pc().start_menu.is_some()
    }
    fn app_shell(&self) -> Option<Box<dyn AppShell>> {
        self.hang(&["shell"]);
        Some(Box::new(FakeShell(self.clone())))
    }
    fn gopeed(&self) -> Option<Arc<dyn tether_control::gopeed::Gopeed>> {
        self.pc().gopeed.clone()
    }
    fn has_song(&self) -> bool {
        self.pc().players.is_some()
    }
    fn song_source(&self) -> Option<Box<dyn SongSource>> {
        let mut pc = self.pc();
        let players = pc.players.as_mut()?;
        players.listeners += 1;
        players.begun += 1;
        Some(Box::new(FakePlayers { pc: self.clone(), seen: 0 }))
    }
    fn previous_track(&self) -> Result<(), CommandError> {
        self.has_song().then_some(()).ok_or(CommandError::Unavailable)?;
        self.note("previous")
    }
    fn has_mixer(&self) -> bool {
        self.pc().sessions.is_some()
    }
    fn sound_sessions(&self) -> Vec<SoundSession> {
        let mut pc = self.pc();
        pc.sound_reads += 1;
        pc.sessions.clone().unwrap_or_default()
    }
    fn set_sound_sessions(&self, app: &str, volume: Option<u8>, muted: Option<bool>) -> Result<(), CommandError> {
        for s in self.pc().sessions.iter_mut().flatten().filter(|s| s.app == app) {
            s.volume = volume.unwrap_or(s.volume);
            s.muted = muted.unwrap_or(s.muted);
        }
        Ok(())
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn adapters(&self) -> Vec<Adapter> {
        vec![Adapter {
            tailscale: false,
            mac: Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]),
            ipv4: vec![(Ipv4Addr::new(192, 168, 1, 10), 24)],
            up: true,
            physical: true,
            ethernet: true,
        }]
    }
    fn sleep(&self) -> Result<(), CommandError> {
        self.note("sleep")
    }
    fn restart(&self) -> Result<(), CommandError> {
        self.note("restart")
    }
    fn shut_down(&self) -> Result<(), CommandError> {
        self.note("shut down")
    }
    fn lock(&self) -> Result<(), CommandError> {
        self.note("lock")
    }
    fn black(&self) -> Option<bool> {
        self.pc().black
    }
    fn set_black(&self, on: bool) -> Result<(), CommandError> {
        self.pc().black = Some(on);
        self.note(if on { "black" } else { "not black" })
    }
    fn volume(&self) -> Option<(u8, bool)> {
        while self.pc().volume_stuck {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.pc().volume
    }
    fn set_volume(&self, percent: u8) -> Result<(), CommandError> {
        if let Some(v) = &mut self.pc().volume {
            v.0 = percent;
        }
        Ok(())
    }
    fn set_muted(&self, muted: bool) -> Result<(), CommandError> {
        if self.pc().mute_fails {
            return Err(CommandError::Failed);
        }
        if let Some(v) = &mut self.pc().volume {
            v.1 = muted;
        }
        Ok(())
    }
    fn play_pause(&self) -> Result<(), CommandError> {
        self.note("play/pause")
    }
    fn next_track(&self) -> Result<(), CommandError> {
        self.note("next")
    }
    fn outputs(&self) -> Vec<AudioOutput> {
        let current = self.pc().output;
        let tv = self.pc().tv;
        ["speakers", "headphones", "tv"]
            .into_iter()
            .filter(|id| tv || *id != "tv")
            .map(|id| AudioOutput { id: id.into(), name: id.to_uppercase(), current: id == current })
            .collect()
    }
    fn set_output(&self, id: &str) -> Result<(), CommandError> {
        self.pc().output = match id {
            "headphones" => "headphones",
            "tv" => "tv",
            _ => "speakers",
        };
        self.note(format!("output {id}"))
    }
    fn mic(&self) -> Option<Mic> {
        self.pc().mic
    }
    fn set_mic_volume(&self, percent: u8) -> Result<(), CommandError> {
        if let Some(m) = &mut self.pc().mic {
            m.volume = percent;
        }
        self.note(format!("mic {percent}"))
    }
    fn set_mic_muted(&self, muted: bool) -> Result<(), CommandError> {
        if let Some(m) = &mut self.pc().mic {
            m.muted = muted;
        }
        self.note(format!("mic muted {muted}"))
    }
    fn projection(&self) -> Option<Projection> {
        self.pc().projection
    }
    fn set_projection(&self, mode: Projection) -> Result<(), CommandError> {
        if self.pc().projection.is_none() {
            return Err(CommandError::Failed);
        }
        self.pc().projection = Some(mode);
        self.note(format!("screens {mode:?}"))
    }
    fn has_signalrgb(&self) -> bool {
        self.pc().signalrgb
    }
    fn open_lights_link(&self, link: &str) -> Result<(), CommandError> {
        self.note(link)
    }
    fn has_input(&self) -> bool {
        self.pc().can_input
    }
    fn input_blocked(&self, at_pointer: bool) -> Option<Blocked> {
        let mut pc = self.pc();
        if !at_pointer {
            pc.looks.push(Instant::now());
        }
        pc.front.or(pc.under_pointer.filter(|_| at_pointer))
    }
    fn admin_windows(&self) -> bool {
        self.1.on()
    }
    fn buttons_swapped(&self) -> bool {
        self.pc().swapped
    }
    fn mouse_button(&self, button: MouseButton, down: bool) -> Result<(), CommandError> {
        self.act(Act::Button { button, down })
    }
    fn mouse_click(&self, button: MouseButton) -> Result<(), CommandError> {
        self.act(Act::Click(button))
    }
    fn mouse_move(&self, dx: i32, dy: i32) -> Result<(), CommandError> {
        self.act(Act::Move { dx, dy })
    }
    fn mouse_wheel(&self, dy: i32) -> Result<(), CommandError> {
        self.act(Act::Wheel(dy))
    }
    fn key(&self, key: Key) -> Result<(), CommandError> {
        self.act(Act::Key(key))
    }
    fn modifier(&self, modifier: Modifier, down: bool) -> Result<(), CommandError> {
        self.act(Act::Modifier { modifier, down })
    }
    fn scales(&self) -> Vec<Scale> {
        let pc = self.pc();
        match &pc.screens {
            Some(all) => all.scales().into_iter().map(|s| s.0).collect(),
            None => pc.scales.clone(),
        }
    }
    fn screen_key(&self, x: i32, y: i32) -> Option<String> {
        let all = self.pc().screens.as_ref()?.scales();
        all.into_iter().find(|(s, _)| (s.x, s.y) == (x, y)).map(|s| s.1)
    }
    fn set_scale(&self, x: i32, y: i32, percent: u16) -> Result<(), CommandError> {
        self.press(format!("scale {x} {y} {percent}"))?;
        if let Some(all) = &self.pc().screens {
            return all.set((x, y), percent).then_some(()).ok_or(CommandError::Invalid);
        }
        for s in self.pc().scales.iter_mut().filter(|s| (s.x, s.y) == (x, y)) {
            s.percent = percent;
        }
        Ok(())
    }
    fn touch(&self, contacts: &[Contact]) -> Result<(), CommandError> {
        self.act(Act::Touch(contacts.to_vec()))
    }
    fn mask_tap(&self) -> Result<(), CommandError> {
        self.act(Act::MaskTap)
    }
    fn type_text(&self, text: &str) -> Result<(), CommandError> {
        self.act(Act::Text(text.into()))
    }
    fn has_stats(&self) -> bool {
        self.pc().can_stats
    }
    fn cpu_celsius(&self) -> Option<i16> {
        self.2.look()
    }
    fn stats(&self) -> Stats {
        {
            let mut pc = self.pc();
            pc.reads += 1;
            pc.reading.0 += 1;
            pc.reading.1 = pc.reading.1.max(pc.reading.0);
        }
        std::thread::sleep(Duration::from_millis(40));
        let mut pc = self.pc();
        pc.reading.0 -= 1;
        pc.stats.clone()
    }
}

#[derive(Clone, Default)]
pub struct FakeApp {
    pub paused: Arc<Mutex<Option<bool>>>,
    pub changes: Arc<AtomicUsize>,
    /// Times told that the phone's sound changed.
    pub media: Arc<AtomicUsize>,
    /// Names asked about; `decline` turns the answer to no.
    pub asked: Arc<Mutex<Vec<String>>>,
    pub decline: Arc<AtomicBool>,
    /// The names a device was to get instead of its own, one for each question.
    pub becomes: Arc<Mutex<Vec<Option<String>>>>,
    /// Asks in the place of the two above, and blocks like the real one.
    pub question: Arc<Mutex<Option<Asks>>>,
    /// Tether was run as administrator.
    pub admin: Arc<AtomicBool>,
    /// Whether the screen may be watched; `None`: this PC cannot show it.
    pub screen: Arc<Mutex<Option<bool>>>,
    /// Whether a monitor may take the phone's shape; what phones asked to watch, and what
    /// they answered to a trial.
    pub shape: Arc<Mutex<Option<bool>>>,
    /// That of a tablet that stands as well.
    pub upright: Arc<AtomicBool>,
    /// Whether a screen may get another size.
    pub size: Arc<Mutex<Option<bool>>>,
    pub watched: Arc<Mutex<Vec<ScreenAsk>>>,
    pub kept: Arc<Mutex<Vec<bool>>>,
    /// The viewing that holds the main screen in another size, and the scales it was told of.
    pub viewing: Arc<Mutex<Option<u64>>>,
    pub scaled: Arc<Mutex<Vec<u16>>>,
    /// What comes back with that screen's own size after all.
    pub unkept: Arc<Mutex<Vec<u16>>>,
    /// The viewing that begins with the next one who asks to watch.
    pub begins: Arc<Mutex<Option<u64>>>,
    /// That size is over by the time a scale is to be set.
    pub over: Arc<AtomicBool>,
    /// What the app does before the PC sleeps or is turned off.
    pub before_power: Arc<Mutex<Option<Does>>>,
    /// Why a phone could not be the gamepad.
    pub refused: Arc<Mutex<Vec<PadNo>>>,
    /// Times told that the timer is not as it was.
    pub timers: Arc<AtomicUsize>,
}

type Does = Box<dyn Fn() + Send>;
type Asks = Arc<dyn Fn(&str) -> bool + Send + Sync>;

impl Hooks for FakeApp {
    fn timer_changed(&self) {
        self.timers.fetch_add(1, Ordering::SeqCst);
    }
    fn before_power(&self) {
        if let Some(does) = &*self.before_power.lock().unwrap() {
            does();
        }
    }
    fn pad_refused(&self, why: PadNo) {
        self.refused.lock().unwrap().push(why);
    }
    fn screen_allowed(&self) -> Option<bool> {
        *self.screen.lock().unwrap()
    }
    fn screen(&self, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        self.watched.lock().unwrap().push(*ask);
        if let Some(id) = self.begins.lock().unwrap().take() {
            *self.viewing.lock().unwrap() = Some(id);
        }
        Err(ScreenNo::Unavailable)
    }
    fn match_shape(&self) -> Option<bool> {
        *self.shape.lock().unwrap()
    }
    fn match_upright(&self) -> bool {
        self.upright.load(Ordering::SeqCst)
    }
    fn pc_size(&self) -> Option<bool> {
        *self.size.lock().unwrap()
    }
    fn screen_sizes(&self, screen: Option<u32>) -> Option<ScreenSizes> {
        let size = ListedSize { width: 1920, height: 1080, rate: 60, saved: false, own: false };
        Some(ScreenSizes { sizes: vec![size; screen.map_or(1, |s| s as usize)], why: None })
    }
    fn viewing(&self, at: (i32, i32)) -> Option<u64> {
        self.viewing.lock().unwrap().filter(|_| at == (0, 0))
    }
    fn scaled(&self, at: (i32, i32), percent: u16) -> bool {
        assert_eq!(at, (0, 0));
        let over = self.over.load(Ordering::SeqCst);
        if !over {
            self.scaled.lock().unwrap().push(percent);
        }
        !over
    }
    fn unkept(&self, at: (i32, i32), percent: u16) -> bool {
        assert_eq!(at, (0, 0));
        let over = self.over.load(Ordering::SeqCst);
        if !over {
            self.unkept.lock().unwrap().push(percent);
        }
        !over
    }
    fn keep_shape(&self, keep: bool) -> Result<(), CommandError> {
        self.kept.lock().unwrap().push(keep);
        Ok(())
    }
    fn input_allowed(&self) -> bool {
        !self.admin.load(Ordering::SeqCst)
    }
    fn phone_audio_paused(&self) -> Option<bool> {
        *self.paused.lock().unwrap()
    }
    fn set_phone_audio_paused(&self, paused: bool) -> Result<(), CommandError> {
        *self.paused.lock().unwrap() = Some(paused);
        Ok(())
    }
    fn approve_pairing_as(&self, name: &str, becomes: Option<&str>) -> bool {
        self.becomes.lock().unwrap().push(becomes.map(Into::into));
        self.approve_pairing(name)
    }
    fn approve_pairing(&self, name: &str) -> bool {
        let question = self.question.lock().unwrap().clone();
        if let Some(asks) = question {
            return asks(name);
        }
        self.asked.lock().unwrap().push(name.to_string());
        !self.decline.load(Ordering::SeqCst)
    }
    fn phones_changed(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }
    fn phone_sound_changed(&self) {
        self.media.fetch_add(1, Ordering::SeqCst);
    }
}

pub const OFF: &str = "signalrgb://effect/apply/Solid%20Color?color=%23000000&-silentlaunch-";
pub const ON: &str = "signalrgb://effect/apply/Solid%20Color?color=%23F6000F&-silentlaunch-";

pub struct Rig {
    _dir: tempfile::TempDir,
    pub state_file: PathBuf,
    pub pc: FakeMachine,
    pub app: FakeApp,
    pub now: Arc<Mutex<SystemTime>>,
    pub controller: Arc<Controller<FakeMachine>>,
    pub server: Server,
    pub store: Arc<Mutex<PhoneStore>>,
    pub pc_key: Fingerprint,
    pub phone: Identity,
    pub record: PcRecord,
    pub session: Session,
}

/// Real time is only waited where a test is about it; the silence that lets go of a
/// button is long unless a test shortens it.
pub fn options(now: &Arc<Mutex<SystemTime>>) -> Options {
    let clock = now.clone();
    Options {
        power_delay: Duration::from_millis(400),
        timer_step: Duration::from_millis(5),
        input_silence: Duration::from_secs(30),
        pickup_wait: Duration::from_secs(2),
        tv_sound_wait: Duration::from_millis(600),
        tv_sound_step: Duration::from_millis(20),
        clock: Arc::new(move || *clock.lock().unwrap()),
        ..Options::default()
    }
}

pub fn controller(
    pc: &FakeMachine,
    app: &FakeApp,
    now: &Arc<Mutex<SystemTime>>,
    state_file: &std::path::Path,
) -> Arc<Controller<FakeMachine>> {
    Arc::new(Controller::with_options(pc.clone(), app.clone(), state_file.to_path_buf(), options(now)))
}

pub fn rig_with(pc: FakeMachine) -> Rig {
    rig_built(pc, |_| {})
}

pub fn rig_built(pc: FakeMachine, change: impl FnOnce(&mut Options)) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("control.json");
    let app = FakeApp::default();
    let now = Arc::new(Mutex::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)));
    let mut options = options(&now);
    change(&mut options);
    let controller = Arc::new(Controller::with_options(pc.clone(), app.clone(), state_file.clone(), options));
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store.clone(), controller.clone()).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&phone, &code.to_text(), "Phone").unwrap();
    let session = Session::open(&phone, &record).unwrap();
    let pc_key = identity.fingerprint();
    Rig { _dir: dir, state_file, pc, app, now, controller, server, store, pc_key, phone, record, session }
}

pub fn rig() -> Rig {
    rig_with(FakeMachine::default())
}

impl Rig {
    pub fn pass(&self, secs: u64) {
        *self.now.lock().unwrap() += Duration::from_secs(secs);
    }
    /// Another connection of the same phone.
    pub fn connect(&self) -> Session {
        Session::open(&self.phone, &self.record).unwrap()
    }
    pub fn refused(&mut self, command: Command) -> CommandError {
        match self.session.run(command).unwrap_err() {
            LinkError::Command(e) => e,
            other => panic!("{other:?}"),
        }
    }
}

pub fn wait_until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
        std::thread::sleep(Duration::from_millis(5));
    }
}
