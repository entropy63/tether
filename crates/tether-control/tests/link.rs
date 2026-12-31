//! A phone against the real controller over real sockets on this machine, with a
//! pretend PC behind it: nothing sleeps, shuts down or changes.

mod common;

use std::net::Ipv4Addr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use tether_link::client::{self, LinkError};
use tether_link::types::{Mic, Request};
use tether_link::{Command, CommandError, Identity, Projection, Session, TimerAction};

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
fn the_microphone_is_told_muted_and_set() {
    let mut rig = rig();
    assert_eq!(rig.session.state().unwrap().mic, Some(Mic { volume: 70, muted: false }));
    let state = rig.session.run(Command::SetMicMuted { muted: true }).unwrap();
    assert_eq!(state.mic, Some(Mic { volume: 70, muted: true }));
    let state = rig.session.run(Command::SetMicVolume { percent: 55 }).unwrap();
    assert_eq!(state.mic, Some(Mic { volume: 55, muted: true }));
    // The sound output is another matter.
    assert_eq!((state.volume, state.muted), (Some(40), Some(false)));
    assert_eq!(rig.pc.done(), ["mic muted true", "mic 55"]);
    assert_eq!(rig.refused(Command::SetMicVolume { percent: 101 }), CommandError::Invalid);
    assert_eq!(rig.pc.done().len(), 2);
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

/// What a screen has only while a phone watches is not to last until the PC wakes.
#[test]
fn the_screens_go_back_before_the_pc_sleeps_or_is_turned_off() {
    let mut rig = rig();
    let pc = rig.pc.clone();
    *rig.app.before_power.lock().unwrap() = Some(Box::new(move || pc.pc().done.push("screens back".into())));
    for (command, does) in [(Command::Sleep, "sleep"), (Command::Restart, "restart"), (Command::ShutDown, "shut down")]
    {
        rig.session.run(command).unwrap();
        wait_until(|| rig.pc.done().len() == 2);
        assert_eq!(std::mem::take(&mut rig.pc.pc().done), ["screens back", does]);
    }
    for (then, does) in [(TimerAction::Sleep, "sleep"), (TimerAction::ShutDown, "shut down")] {
        rig.session.run(Command::StartTimer { minutes: 1, then }).unwrap();
        rig.pass(61);
        wait_until(|| rig.pc.done().len() == 2);
        assert_eq!(std::mem::take(&mut rig.pc.pc().done), ["screens back", does]);
    }
    rig.session.run(Command::Lock).unwrap();
    assert_eq!(rig.pc.done(), ["lock"], "a locked PC goes on showing its screens");
}

/// Whatever is wrong with the screens, whoever asked for sleep gets it.
#[test]
fn a_pc_whose_screens_do_not_go_back_sleeps_all_the_same() {
    for breaks in [false, true] {
        let mut rig = rig_built(FakeMachine::default(), |o| o.power_wait = Duration::from_millis(300));
        let (hold, held) = std::sync::mpsc::channel::<()>();
        *rig.app.before_power.lock().unwrap() = Some(Box::new(move || {
            assert!(!breaks, "on purpose");
            let _ = held.recv();
        }));
        rig.session.run(Command::Sleep).unwrap();
        wait_until(|| rig.pc.done() == ["sleep"]);
        drop(hold);
    }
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
    assert_eq!(rig.pc.done(), ["signalrgb://effect/apply/Neon%20Shift?-silentlaunch-"]);
    let again = controller(&rig.pc, &rig.app, &rig.now, &rig.state_file);
    assert_eq!(again.lights_setting().unwrap().effect, "Neon Shift");
}

#[test]
fn what_the_pc_cannot_do_is_hidden_and_refused() {
    let pc = FakeMachine::default();
    {
        let mut inner = pc.pc();
        inner.volume = None;
        inner.mic = None;
        inner.projection = None;
        inner.signalrgb = false;
    }
    let mut rig = rig_with(pc);
    let state = rig.session.state().unwrap();
    assert_eq!((state.volume, state.muted, state.projection), (None, None, None));
    assert_eq!(state.mic, None);
    assert_eq!((state.lights, state.tv_mode, state.phone_audio_paused), (None, None, None));
    assert!(rig.controller.lights_setting().is_none());
    for command in [
        Command::SetVolume { percent: 1 },
        Command::SetMuted { muted: true },
        Command::SetMicVolume { percent: 1 },
        Command::SetMicMuted { muted: true },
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

#[test]
fn a_timer_is_cancelled_by_its_number_only_while_it_is_the_one_that_runs() {
    let rig = rig();
    let first = rig.controller.start_timer(30, TimerAction::ShutDown).unwrap();
    let handler: &dyn tether_link::Handler = rig.controller.as_ref();
    handler.run(&Command::StartTimer { minutes: 20, then: TimerAction::Sleep }).unwrap();
    assert!(!rig.controller.cancel_timer_of(first), "another one took its place");
    assert_eq!(handler.state().timer.unwrap().total_secs, 1200);
    let mine = rig.controller.start_timer(5, TimerAction::Sleep).unwrap();
    assert!(rig.controller.cancel_timer_of(mine));
    assert_eq!(handler.state().timer, None);
    assert!(!rig.controller.cancel_timer_of(mine), "it is gone already");
}

#[test]
fn a_timer_is_told_by_its_number_and_every_change_of_it_is_told() {
    let rig = rig();
    let handler: &dyn tether_link::Handler = rig.controller.as_ref();
    let told = || rig.app.timers.load(Ordering::SeqCst);
    let first = rig.controller.start_timer(30, TimerAction::ShutDown).unwrap();
    let ends = *rig.now.lock().unwrap() + Duration::from_secs(1800);
    assert_eq!(rig.controller.timer_of(first), Some((TimerAction::ShutDown, ends)));
    assert_eq!(told(), 1);
    rig.pass(100);
    assert_eq!(rig.controller.timer_of(first), Some((TimerAction::ShutDown, ends)), "the same time later on");

    handler.run(&Command::StartTimer { minutes: 20, then: TimerAction::Sleep }).unwrap();
    assert_eq!((rig.controller.timer_of(first), told()), (None, 2), "another one took its place");
    handler.run(&Command::CancelTimer).unwrap();
    assert_eq!(told(), 3);
    let mine = rig.controller.start_timer(5, TimerAction::Sleep).unwrap();
    assert!(rig.controller.cancel_timer_of(mine));
    assert_eq!((rig.controller.timer_of(mine), told()), (None, 5));

    for (minutes, late) in [(1, 0), (10, 8 * 3600)] {
        let before = told();
        let mine = rig.controller.start_timer(minutes, TimerAction::Sleep).unwrap();
        rig.pass(u64::from(minutes) * 60 + late);
        wait_until(|| told() == before + 2);
        assert_eq!(rig.controller.timer_of(mine), None, "it ran, or was slept through");
    }
}

#[test]
fn removing_a_device_stops_only_the_timer_it_set() {
    let mut rig = rig();
    let phone = rig.phone.fingerprint();
    let tablet = Identity::generate().unwrap().fingerprint();
    let controller = rig.controller.clone();
    let handler: &dyn tether_link::Handler = controller.as_ref();
    rig.session.run(Command::StartTimer { minutes: 30, then: TimerAction::Sleep }).unwrap();
    handler.phone_removed(tablet);
    assert!(handler.state().timer.is_some(), "the phone set it, the tablet went");
    rig.server.remove_phone(phone).unwrap();
    assert_eq!(handler.state().timer, None);

    // One that Claude set stays whoever goes.
    let claudes = rig.controller.start_timer(30, TimerAction::Sleep).unwrap();
    handler.phone_removed(phone);
    assert!(rig.controller.cancel_timer_of(claudes));

    // The phone's was replaced by the tablet's: it is the tablet's now.
    let start = Command::StartTimer { minutes: 5, then: TimerAction::ShutDown };
    handler.run_for(phone, &start).unwrap();
    handler.run_for(tablet, &start).unwrap();
    handler.phone_removed(phone);
    assert!(handler.state().timer.is_some());
}

#[test]
fn the_app_is_told_when_a_removed_device_takes_its_timer_along() {
    let mut rig = rig();
    let phone = rig.phone.fingerprint();
    rig.session.run(Command::StartTimer { minutes: 30, then: TimerAction::Sleep }).unwrap();
    let told = || rig.app.timers.load(Ordering::SeqCst);
    let before = told();
    rig.controller.forget_phone(phone);
    assert_eq!(told(), before + 1);
    rig.controller.forget_phone(phone);
    assert_eq!(told(), before + 1, "nothing changed this time");
}
