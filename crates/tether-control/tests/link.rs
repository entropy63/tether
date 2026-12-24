//! A phone against the real controller over real sockets on this machine, with a
//! pretend PC behind it: nothing sleeps, shuts down or changes.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use tether_control::net::Adapter;
use tether_control::{Controller, Hooks, Machine, Options};
use tether_link::client::{self, LinkError};
use tether_link::server::{Server, ServerOptions};
use tether_link::types::{AudioOutput, Request};
use tether_link::{Command, CommandError, Fingerprint, Identity, PhoneStore, Projection, Session, TimerAction};

struct Pc {
    done: Vec<String>,
    volume: Option<(u8, bool)>,
    projection: Option<Projection>,
    output: &'static str,
    signalrgb: bool,
}

impl Default for Pc {
    fn default() -> Self {
        Self {
            done: Vec::new(),
            volume: Some((40, false)),
            projection: Some(Projection::Extend),
            output: "speakers",
            signalrgb: true,
        }
    }
}

#[derive(Clone, Default)]
struct FakeMachine(Arc<Mutex<Pc>>);

impl FakeMachine {
    fn pc(&self) -> std::sync::MutexGuard<'_, Pc> {
        self.0.lock().unwrap()
    }
    fn note(&self, what: impl Into<String>) -> Result<(), CommandError> {
        self.pc().done.push(what.into());
        Ok(())
    }
    fn done(&self) -> Vec<String> {
        self.pc().done.clone()
    }
}

impl Machine for FakeMachine {
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn adapters(&self) -> Vec<Adapter> {
        vec![Adapter {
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
    fn volume(&self) -> Option<(u8, bool)> {
        self.pc().volume
    }
    fn set_volume(&self, percent: u8) -> Result<(), CommandError> {
        if let Some(v) = &mut self.pc().volume {
            v.0 = percent;
        }
        Ok(())
    }
    fn set_muted(&self, muted: bool) -> Result<(), CommandError> {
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
        ["speakers", "headphones"]
            .map(|id| AudioOutput { id: id.into(), name: id.to_uppercase(), current: id == current })
            .into()
    }
    fn set_output(&self, id: &str) -> Result<(), CommandError> {
        self.pc().output = if id == "headphones" { "headphones" } else { "speakers" };
        self.note(format!("output {id}"))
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
}

#[derive(Clone, Default)]
struct FakeApp {
    paused: Arc<Mutex<Option<bool>>>,
    changes: Arc<AtomicUsize>,
    /// Names asked about; `decline` turns the answer to no.
    asked: Arc<Mutex<Vec<String>>>,
    decline: Arc<AtomicBool>,
}

impl Hooks for FakeApp {
    fn phone_audio_paused(&self) -> Option<bool> {
        *self.paused.lock().unwrap()
    }
    fn set_phone_audio_paused(&self, paused: bool) -> Result<(), CommandError> {
        *self.paused.lock().unwrap() = Some(paused);
        Ok(())
    }
    fn approve_pairing(&self, name: &str) -> bool {
        self.asked.lock().unwrap().push(name.to_string());
        !self.decline.load(Ordering::SeqCst)
    }
    fn phones_changed(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }
}

const OFF: &str = "signalrgb://effect/apply/Solid%20Color?color=%23000000";
const ON: &str = "signalrgb://effect/apply/Solid%20Color?color=%23F6000F";

struct Rig {
    _dir: tempfile::TempDir,
    state_file: PathBuf,
    pc: FakeMachine,
    app: FakeApp,
    now: Arc<Mutex<SystemTime>>,
    controller: Arc<Controller<FakeMachine>>,
    server: Server,
    pc_key: Fingerprint,
    phone: Identity,
    session: Session,
}

fn controller(
    pc: &FakeMachine,
    app: &FakeApp,
    now: &Arc<Mutex<SystemTime>>,
    state_file: &std::path::Path,
) -> Arc<Controller<FakeMachine>> {
    let clock = now.clone();
    let options = Options {
        power_delay: Duration::from_millis(400),
        timer_step: Duration::from_millis(5),
        clock: Arc::new(move || *clock.lock().unwrap()),
        ..Options::default()
    };
    Arc::new(Controller::with_options(pc.clone(), app.clone(), state_file.to_path_buf(), options))
}

fn rig_with(pc: FakeMachine) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("control.json");
    let app = FakeApp::default();
    let now = Arc::new(Mutex::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)));
    let controller = controller(&pc, &app, &now, &state_file);
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store, controller.clone()).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&phone, &code.to_text(), "Phone").unwrap();
    let session = Session::open(&phone, &record).unwrap();
    Rig { _dir: dir, state_file, pc, app, now, controller, server, pc_key: identity.fingerprint(), phone, session }
}

fn rig() -> Rig {
    rig_with(FakeMachine::default())
}

impl Rig {
    fn pass(&self, secs: u64) {
        *self.now.lock().unwrap() += Duration::from_secs(secs);
    }
    fn refused(&mut self, command: Command) -> CommandError {
        match self.session.run(command).unwrap_err() {
            LinkError::Command(e) => e,
            other => panic!("{other:?}"),
        }
    }
}

fn wait_until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_phone_hears_the_name_the_card_and_the_state() {
    let mut rig = rig();
    let info = rig.session.info().unwrap();
    assert_eq!(info.pc_name, "Test-PC");
    assert_eq!(info.wake[0].mac, "aa:bb:cc:dd:ee:ff");
    assert_eq!(info.wake[0].broadcast, "192.168.1.255");
    let state = rig.session.state().unwrap();
    assert_eq!((state.volume, state.muted), (Some(40), Some(false)));
    assert_eq!(state.outputs.len(), 2);
    assert_eq!(state.projection, Some(Projection::Extend));
    assert_eq!((state.lights, state.tv_mode), (Some(true), Some(false)));
    assert_eq!((state.timer, state.phone_audio_paused), (None, None));
    assert!(rig.app.changes.load(Ordering::SeqCst) >= 1);
}

#[test]
fn sound_and_media() {
    let mut rig = rig();
    assert_eq!(rig.session.run(Command::SetVolume { percent: 70 }).unwrap().volume, Some(70));
    assert_eq!(rig.session.run(Command::SetMuted { muted: true }).unwrap().muted, Some(true));
    rig.session.run(Command::PlayPause).unwrap();
    rig.session.run(Command::NextTrack).unwrap();
    let state = rig.session.run(Command::SetOutput { id: "headphones".into() }).unwrap();
    assert!(state.outputs.iter().any(|o| o.id == "headphones" && o.current));
    for id in ["tv", "Headphones", "headphones ", "..\\x"] {
        assert_eq!(rig.refused(Command::SetOutput { id: id.into() }), CommandError::Invalid);
    }
    assert_eq!(rig.pc.done(), ["play/pause", "next", "output headphones"]);
}

#[test]
fn power_happens_only_after_the_answer_is_out() {
    let mut rig = rig();
    for command in [Command::Sleep, Command::Restart, Command::ShutDown] {
        rig.pc.pc().done.clear();
        rig.session.run(command).unwrap();
        assert!(rig.pc.done().is_empty(), "the answer came first");
        wait_until(|| rig.pc.done().len() == 1);
    }
    assert_eq!(rig.pc.done(), ["shut down"]);
    rig.session.run(Command::Lock).unwrap();
    assert_eq!(rig.pc.done(), ["shut down", "lock"]);
}

#[test]
fn a_phone_the_person_does_not_allow_stays_out() {
    let rig = rig();
    assert_eq!(*rig.app.asked.lock().unwrap(), ["Phone"]);
    rig.app.decline.store(true, Ordering::SeqCst);
    let stranger = Identity::generate().unwrap();
    let code = rig.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let result = client::pair(&stranger, &code.to_text(), "Other phone");
    assert_eq!(result.unwrap_err(), LinkError::Declined);
    assert_eq!(*rig.app.asked.lock().unwrap(), ["Phone", "Other phone"]);
    let mut session = Session::connect(&stranger, rig.pc_key, rig.session.address).unwrap();
    assert_eq!(session.state().unwrap_err(), LinkError::NotPaired);
    assert!(rig.pc.done().is_empty());
}

#[test]
fn nobody_unpaired_reaches_the_pc() {
    let mut rig = rig();
    rig.session.state().unwrap();
    // A stranger who has learned the PC's fingerprint.
    let stranger = Identity::generate().unwrap();
    let mut session = Session::connect(&stranger, rig.pc_key, rig.session.address).unwrap();
    let ask = Request::Run { command: Command::ShutDown };
    assert_eq!(session.request(ask).unwrap_err(), LinkError::NotPaired);
    assert!(!rig.server.is_connected(stranger.fingerprint()));
    assert!(rig.server.is_connected(rig.phone.fingerprint()));
    std::thread::sleep(Duration::from_millis(600));
    assert!(rig.pc.done().is_empty());
}

#[test]
fn a_timer_is_replaced_cancelled_and_runs() {
    let mut rig = rig();
    let start = |minutes, then| Command::StartTimer { minutes, then };
    let timer = rig.session.run(start(30, TimerAction::Sleep)).unwrap().timer.unwrap();
    assert_eq!((timer.total_secs, timer.remaining_secs, timer.then), (1800, 1800, TimerAction::Sleep));
    rig.pass(100);
    assert_eq!(rig.session.state().unwrap().timer.unwrap().remaining_secs, 1700);
    let timer = rig.session.run(start(2, TimerAction::ShutDown)).unwrap().timer.unwrap();
    assert_eq!((timer.total_secs, timer.then), (120, TimerAction::ShutDown));
    assert_eq!(rig.session.run(Command::CancelTimer).unwrap().timer, None);
    rig.pass(3600);
    std::thread::sleep(Duration::from_millis(100));
    assert!(rig.pc.done().is_empty(), "replaced and cancelled timers never run");

    rig.session.run(start(1, TimerAction::ShutDown)).unwrap();
    rig.pass(59);
    std::thread::sleep(Duration::from_millis(50));
    assert!(rig.pc.done().is_empty());
    rig.pass(31);
    wait_until(|| !rig.pc.done().is_empty());
    assert_eq!(rig.pc.done(), ["shut down"], "half a minute late still runs");
    assert_eq!(rig.session.state().unwrap().timer, None);
}

#[test]
fn a_timer_slept_through_is_dropped() {
    let mut rig = rig();
    rig.session.run(Command::StartTimer { minutes: 10, then: TimerAction::ShutDown }).unwrap();
    rig.pass(8 * 3600);
    std::thread::sleep(Duration::from_millis(150));
    assert!(rig.pc.done().is_empty());
    assert_eq!(rig.session.state().unwrap().timer, None);
}

#[test]
fn tv_mode_goes_there_and_back_and_survives_a_restart() {
    let mut rig = rig();
    rig.pc.pc().projection = Some(Projection::Duplicate);
    let state = rig.session.run(Command::SetTvMode { on: true }).unwrap();
    assert_eq!((state.tv_mode, state.lights), (Some(true), Some(false)));
    assert_eq!(state.projection, Some(Projection::SecondOnly));
    assert_eq!(rig.pc.done(), ["screens SecondOnly", OFF]);
    // Asking again must not forget where it came from.
    rig.session.run(Command::SetTvMode { on: true }).unwrap();

    // The app restarts.
    let again = controller(&rig.pc, &rig.app, &rig.now, &rig.state_file);
    let handler: &dyn tether_link::Handler = again.as_ref();
    let state = handler.state();
    assert_eq!((state.tv_mode, state.lights), (Some(true), Some(false)));
    rig.pc.pc().done.clear();
    handler.run(&Command::SetTvMode { on: false }).unwrap();
    assert_eq!(rig.pc.done(), ["screens Duplicate", ON]);
    assert_eq!(handler.state().tv_mode, Some(false));
    // Off when it is off does nothing.
    rig.pc.pc().done.clear();
    handler.run(&Command::SetTvMode { on: false }).unwrap();
    assert!(rig.pc.done().is_empty());
}

#[test]
fn choosing_screens_by_hand_ends_tv_mode() {
    let mut rig = rig();
    rig.session.run(Command::SetTvMode { on: true }).unwrap();
    // Win+P on the PC.
    rig.pc.pc().projection = Some(Projection::PcOnly);
    assert_eq!(rig.session.state().unwrap().tv_mode, Some(false));
    rig.session.run(Command::SetTvMode { on: true }).unwrap();
    // The same from the phone.
    let state = rig.session.run(Command::SetProjection { mode: Projection::Extend }).unwrap();
    assert_eq!((state.tv_mode, state.projection), (Some(false), Some(Projection::Extend)));
    for mode in [Projection::PcOnly, Projection::Duplicate, Projection::SecondOnly] {
        assert_eq!(rig.session.run(Command::SetProjection { mode }).unwrap().projection, Some(mode));
    }
}

#[test]
fn tv_mode_can_be_left_when_the_tv_is_gone() {
    let mut rig = rig();
    rig.session.run(Command::SetTvMode { on: true }).unwrap();
    rig.pc.pc().projection = None;
    assert_eq!(rig.session.state().unwrap().tv_mode, Some(true), "still shown, so it can be turned off");
    let state = rig.session.run(Command::SetTvMode { on: false }).unwrap();
    assert_eq!((state.tv_mode, state.lights), (None, Some(true)));
}

#[test]
fn lights_use_only_the_pc_side_setting() {
    let mut rig = rig();
    assert_eq!(rig.session.run(Command::SetLights { on: false }).unwrap().lights, Some(false));
    assert_eq!(rig.session.run(Command::SetLights { on: true }).unwrap().lights, Some(true));
    assert_eq!(rig.pc.done(), [OFF, ON]);
    rig.controller.set_lights_setting("Neon Shift", "").unwrap();
    assert!(rig.controller.set_lights_setting("x\ny", "").is_err());
    rig.pc.pc().done.clear();
    rig.session.run(Command::SetLights { on: true }).unwrap();
    assert_eq!(rig.pc.done(), ["signalrgb://effect/apply/Neon%20Shift"]);
    let again = controller(&rig.pc, &rig.app, &rig.now, &rig.state_file);
    assert_eq!(again.lights_setting().unwrap().effect, "Neon Shift");
}

#[test]
fn what_the_pc_cannot_do_is_hidden_and_refused() {
    let pc = FakeMachine::default();
    {
        let mut inner = pc.pc();
        inner.volume = None;
        inner.projection = None;
        inner.signalrgb = false;
    }
    let mut rig = rig_with(pc);
    let state = rig.session.state().unwrap();
    assert_eq!((state.volume, state.muted, state.projection), (None, None, None));
    assert_eq!((state.lights, state.tv_mode, state.phone_audio_paused), (None, None, None));
    assert!(rig.controller.lights_setting().is_none());
    for command in [
        Command::SetVolume { percent: 1 },
        Command::SetMuted { muted: true },
        Command::SetProjection { mode: Projection::Extend },
        Command::SetLights { on: false },
        Command::SetTvMode { on: true },
        Command::SetPhoneAudioPaused { paused: true },
    ] {
        assert_eq!(rig.refused(command), CommandError::Unavailable);
    }
    assert!(rig.pc.done().is_empty());
}

#[test]
fn phone_audio_can_be_paused_when_a_phone_is_chosen() {
    let mut rig = rig();
    *rig.app.paused.lock().unwrap() = Some(false);
    let state = rig.session.run(Command::SetPhoneAudioPaused { paused: true }).unwrap();
    assert_eq!(state.phone_audio_paused, Some(true));
}
