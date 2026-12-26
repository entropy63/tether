//! The PC's volume mixer as a phone sees and changes it: a real phone session
//! against the real controller, with a pretend PC, on this machine only.

mod common;

use std::time::{Duration, Instant};

use common::*;
use tether_control::SoundSession;
use tether_link::client::LinkError;
use tether_link::types::Mixer;
use tether_link::{Command, CommandError};

const CHROME: &str = r"c:\users\someone\apps\chrome.exe";
const GAME: &str = r"d:\games\zed.exe";

fn session(app: &str, name: &str, volume: u8, muted: bool, playing: bool) -> SoundSession {
    SoundSession { app: app.into(), name: name.into(), volume, muted, playing, system: false }
}

fn three_apps() -> Vec<SoundSession> {
    vec![
        SoundSession { system: true, ..session("system", "", 100, false, false) },
        session(GAME, "zed game", 70, true, false),
        session(CHROME, "Google Chrome", 90, true, false),
        session(CHROME, "Google Chrome", 55, false, true),
    ]
}

fn mixing() -> Rig {
    let pc = FakeMachine::default();
    pc.pc().sessions = Some(three_apps());
    rig_built(pc, |o| o.mixer_look = Duration::from_millis(30))
}

fn list(rig: &mut Rig) -> Mixer {
    rig.session.mixer_wait(0, 0).unwrap().expect("a list at once")
}

#[test]
fn a_pc_without_a_mixer_offers_none() {
    let mut rig = rig();
    assert!(!rig.session.state().unwrap().mixer);
    assert!(matches!(rig.session.mixer_wait(0, 0), Err(LinkError::Command(CommandError::Unavailable))));
    let refused = rig.session.run(Command::SetAppVolume { id: "a1".into(), percent: 10 });
    assert!(matches!(refused, Err(LinkError::Command(CommandError::Unavailable))), "{refused:?}");
}

#[test]
fn each_app_is_one_row_and_system_sounds_come_last() {
    let mut rig = mixing();
    assert!(rig.session.state().unwrap().mixer);
    let mixer = list(&mut rig);
    let rows: Vec<_> = mixer.apps.iter().map(|a| (a.name.as_str(), a.volume, a.muted, a.playing, a.system)).collect();
    // Chrome: the playing session's volume; muted only if all its sessions are.
    assert_eq!(
        rows,
        vec![
            ("Google Chrome", 55, false, true, false),
            ("zed game", 70, true, false, false),
            ("System sounds", 100, false, false, true),
        ]
    );
    assert!(mixer.rev != 0, "0 means no list");
    for app in &mixer.apps {
        assert!(!app.id.contains('\\') && !app.id.contains("chrome"), "no path leaves the PC: {}", app.id);
    }
}

#[test]
fn a_wait_answers_when_the_list_changes_and_not_before() {
    let mut rig = mixing();
    let first = list(&mut rig);
    let began = Instant::now();
    assert_eq!(rig.session.mixer_wait(1, first.rev).unwrap(), None);
    assert!(began.elapsed() >= Duration::from_millis(900), "held for the time asked");

    let mut waiting = rig.connect();
    let seen = first.rev;
    let phone = std::thread::spawn(move || waiting.mixer_wait(30, seen).unwrap().unwrap());
    std::thread::sleep(Duration::from_millis(100));
    rig.pc.pc().sessions.as_mut().unwrap().retain(|s| s.app != GAME);
    let next = phone.join().unwrap();
    assert_eq!(next.apps.len(), 2);
    assert_ne!(next.rev, first.rev);
}

#[test]
fn volume_and_mute_reach_every_session_of_the_app_and_only_that_app() {
    let mut rig = mixing();
    let chrome = list(&mut rig).apps[0].id.clone();
    rig.session.run(Command::SetAppVolume { id: chrome.clone(), percent: 25 }).unwrap();
    rig.session.run(Command::SetAppMuted { id: chrome.clone(), muted: true }).unwrap();
    let now: Vec<_> =
        rig.pc.pc().sessions.as_ref().unwrap().iter().map(|s| (s.app.clone(), s.volume, s.muted)).collect();
    assert_eq!(
        now,
        vec![
            ("system".into(), 100, false),
            (GAME.into(), 70, true),
            (CHROME.into(), 25, true),
            (CHROME.into(), 25, true),
        ]
    );
    let row = list(&mut rig).apps.into_iter().find(|a| a.id == chrome).unwrap();
    assert_eq!((row.volume, row.muted), (25, true));
}

#[test]
fn an_app_that_closed_is_refused_and_nothing_else_changes() {
    let mut rig = mixing();
    let game = list(&mut rig).apps[1].id.clone();
    rig.pc.pc().sessions.as_mut().unwrap().retain(|s| s.app != GAME);
    let refused = rig.session.run(Command::SetAppVolume { id: game, percent: 5 });
    assert!(matches!(refused, Err(LinkError::Command(CommandError::Invalid))), "{refused:?}");
    assert!(rig.pc.pc().sessions.as_ref().unwrap().iter().all(|s| s.volume != 5));
}

#[test]
fn nothing_reads_the_sessions_once_the_phone_hangs_up() {
    let rig = mixing();
    let mut waiting = rig.connect();
    let closer = waiting.closer().unwrap();
    assert_eq!(rig.pc.pc().sound_reads, 0, "nothing reads them unasked");
    let first = waiting.mixer_wait(0, 0).unwrap().unwrap();
    let phone = std::thread::spawn(move || waiting.mixer_wait(30, first.rev));
    wait_until(|| rig.pc.pc().sound_reads > 5);
    closer.close();
    std::thread::sleep(Duration::from_millis(300));
    let after = rig.pc.pc().sound_reads;
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rig.pc.pc().sound_reads, after);
    // The phone runs Android, where closing ends its own wait at once. Windows does not wake
    // a read that is already waiting, so there it ends with the PC's last answer instead.
    let ended = phone.join().unwrap();
    assert!(cfg!(windows) || ended.is_err());
}

#[test]
fn a_long_list_and_long_names_are_cut() {
    let mut rig = mixing();
    let many = (0..80).map(|i| session(&format!("app{i}"), &"n".repeat(300), 50, false, false)).collect();
    rig.pc.pc().sessions = Some(many);
    let mixer = list(&mut rig);
    assert_eq!(mixer.apps.len(), 32);
    assert!(mixer.apps.iter().all(|a| a.name.chars().count() == 64));
}
