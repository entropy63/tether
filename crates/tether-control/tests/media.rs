//! The phone's media sound, as the PC sees and controls it: a real phone session
//! against the real controller, on this machine only.

mod common;

use std::time::Duration;

use common::*;
use tether_link::types::{MediaAction, PhoneMedia};
use tether_link::{Fingerprint, Handler};

const PLAYING: PhoneMedia = PhoneMedia { volume: 40, muted: false, playing: true };

fn short() -> Rig {
    rig_built(FakeMachine::default(), |o| {
        o.media_linger = Duration::from_millis(600);
        o.action_valid = Duration::from_millis(250);
    })
}

fn me(rig: &Rig) -> Fingerprint {
    rig.phone.fingerprint()
}

#[test]
fn nothing_is_shown_for_a_phone_that_never_reported() {
    let mut rig = short();
    assert!(rig.session.state().unwrap().phone_sound, "this PC can do it");
    assert_eq!(rig.controller.phone_sound(), None);
    assert!(!rig.controller.phone_media_do(MediaAction::PlayPause));
}

#[test]
fn what_the_person_presses_reaches_the_waiting_phone() {
    let mut rig = short();
    rig.session.media_report(PLAYING).unwrap();
    let seen = rig.controller.phone_sound().unwrap();
    assert_eq!((seen.phone, seen.media, seen.reachable), (me(&rig), Some(PLAYING), false));
    assert!(!rig.controller.phone_media_do(MediaAction::PlayPause), "nobody is waiting");

    let mut waiting = rig.connect();
    let phone = std::thread::spawn(move || waiting.media_wait(30).unwrap());
    wait_until(|| rig.controller.phone_sound().is_some_and(|s| s.reachable));
    let told = rig.app.media.load(std::sync::atomic::Ordering::SeqCst);
    assert!(told >= 2, "told of the report and of the phone becoming reachable: {told}");
    assert!(rig.controller.phone_media_do(MediaAction::PlayPause));
    assert_eq!(phone.join().unwrap(), vec![MediaAction::PlayPause]);
}

#[test]
fn only_the_last_volume_is_sent_and_late_presses_are_dropped() {
    let mut rig = short();
    rig.session.media_report(PLAYING).unwrap();
    assert_eq!(rig.session.media_wait(0).unwrap(), vec![]);
    // Just answered: the phone is about to ask again.
    for action in [
        MediaAction::SetVolume { percent: 10 },
        MediaAction::Next,
        MediaAction::SetMuted { muted: true },
        MediaAction::SetVolume { percent: 20 },
        MediaAction::SetMuted { muted: false },
    ] {
        assert!(rig.controller.phone_media_do(action));
    }
    assert_eq!(
        rig.session.media_wait(0).unwrap(),
        vec![MediaAction::Next, MediaAction::SetVolume { percent: 20 }, MediaAction::SetMuted { muted: false }]
    );
    assert!(rig.controller.phone_media_do(MediaAction::Next));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rig.session.media_wait(0).unwrap(), vec![], "too old to do now");

    std::thread::sleep(Duration::from_millis(700));
    assert!(!rig.controller.phone_sound().unwrap().reachable);
    assert!(!rig.controller.phone_media_do(MediaAction::Next));
}

#[test]
fn the_phone_is_remembered_and_forgotten() {
    let mut rig = short();
    rig.session.media_report(PLAYING).unwrap();
    let again = controller(&rig.pc, &rig.app, &rig.now, &rig.state_file);
    let seen = again.phone_sound().unwrap();
    assert_eq!((seen.phone, seen.media, seen.reachable), (me(&rig), None, false));

    rig.controller.forget_phone(me(&rig));
    assert_eq!(rig.controller.phone_sound(), None);
    assert_eq!(controller(&rig.pc, &rig.app, &rig.now, &rig.state_file).phone_sound(), None);
}

#[test]
fn a_phone_that_closes_its_wait_is_gone_at_once() {
    let mut rig = rig_built(FakeMachine::default(), |o| o.media_linger = Duration::from_secs(60));
    rig.session.media_report(PLAYING).unwrap();
    let mut waiting = rig.connect();
    let closer = waiting.closer().unwrap();
    let phone = std::thread::spawn(move || waiting.media_wait(120));
    wait_until(|| rig.controller.phone_sound().is_some_and(|s| s.reachable));
    let told = rig.app.media.load(std::sync::atomic::Ordering::SeqCst);

    closer.close();
    wait_until(|| rig.controller.phone_sound().is_some_and(|s| !s.reachable));
    assert!(!rig.controller.phone_media_do(MediaAction::PlayPause));
    wait_until(|| rig.app.media.load(std::sync::atomic::Ordering::SeqCst) > told);
    // The phone runs Android, where closing ends its own wait at once. Windows does not wake
    // a read that is already waiting, so there it ends with the PC's last answer instead.
    let ended = phone.join().unwrap();
    assert!(cfg!(windows) || ended.is_err());
}

#[test]
fn a_press_reaches_the_device_it_was_meant_for() {
    let rig = rig_built(FakeMachine::default(), |o| o.media_linger = Duration::from_secs(30));
    let (phone, tablet) = (me(&rig), Fingerprint([2; 32]));
    let c = &rig.controller;
    for device in [phone, tablet] {
        c.media_report(device, PhoneMedia { playing: device == tablet, ..PLAYING });
        c.media_wait(device, Duration::ZERO, &|| false);
    }
    assert_eq!(c.phone_sound().unwrap().phone, tablet, "the one that plays");
    assert_eq!(c.phone_sound_of(phone).unwrap().phone, phone);
    assert!(c.phone_media_do_for(phone, MediaAction::Next));
    assert_eq!(c.media_wait(tablet, Duration::ZERO, &|| false), Some(vec![]));
    assert_eq!(c.media_wait(phone, Duration::ZERO, &|| false), Some(vec![MediaAction::Next]));
    assert_eq!(c.phone_sound_of(Fingerprint([9; 32])), None);
}
