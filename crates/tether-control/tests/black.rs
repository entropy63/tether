//! Black screens: phone sessions against the real controller and a pretend PC. Nothing here makes
//! a screen black.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::*;
use tether_link::types::{Command, TimerAction};
use tether_link::{client, CommandError, Identity, Session};

const BLACK: Command = Command::SetBlack { on: true };

/// A PC that can, and is black already.
fn black_rig() -> Rig {
    let rig = rig();
    rig.pc.pc().black = Some(true);
    rig
}

#[test]
fn a_pc_that_cannot_says_nothing_of_it_and_refuses() {
    let mut rig = rig();
    let state = rig.session.state().unwrap();
    assert_eq!(state.black, None);
    // Not even the word, for a phone that is older than it.
    assert!(!serde_json::to_string(&state).unwrap().contains("black"));
    assert_eq!(rig.refused(BLACK), CommandError::Unavailable);
    assert!(rig.pc.done().is_empty());
}

#[test]
fn every_device_sees_it_and_any_of_them_ends_it() {
    let mut rig = rig();
    rig.pc.pc().black = Some(false);
    let tablet = Identity::generate().unwrap();
    let code = rig.server.open_pairing(vec![std::net::Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&tablet, &code.to_text(), "Tablet").unwrap();
    let mut tablet = Session::open(&tablet, &record).unwrap();
    assert_eq!(tablet.state().unwrap().black, Some(false));
    assert_eq!(rig.session.run(BLACK).unwrap().black, Some(true));
    assert_eq!(tablet.state().unwrap().black, Some(true));
    assert_eq!(tablet.run(Command::SetBlack { on: false }).unwrap().black, Some(false));
    assert_eq!(rig.session.state().unwrap().black, Some(false));
    // And when someone presses Esc at the PC.
    rig.session.run(BLACK).unwrap();
    rig.pc.pc().black = Some(false);
    assert_eq!(tablet.state().unwrap().black, Some(false));
}

#[test]
fn the_screens_are_back_before_the_pc_sleeps_ends_or_is_locked() {
    let orders = [
        (Command::Sleep, "sleep"),
        (Command::Restart, "restart"),
        (Command::ShutDown, "shut down"),
        (Command::Lock, "lock"),
    ];
    for (command, done) in orders {
        let mut rig = black_rig();
        rig.session.run(command).unwrap();
        wait_until(|| rig.pc.done().len() == 2);
        assert_eq!(rig.pc.done(), ["not black", done]);
    }
    let mut rig = black_rig();
    rig.session.run(Command::StartTimer { minutes: 1, then: TimerAction::Sleep }).unwrap();
    rig.pass(61);
    wait_until(|| rig.pc.done().len() == 2);
    assert_eq!(rig.pc.done(), ["not black", "sleep"]);
}

#[test]
fn a_question_at_the_pc_is_not_asked_in_the_dark() {
    let rig = black_rig();
    let (pc, seen) = (rig.pc.clone(), Arc::new(AtomicBool::new(false)));
    let saw = seen.clone();
    *rig.app.question.lock().unwrap() = Some(Arc::new(move |_: &str| {
        saw.store(pc.pc().black == Some(false), Ordering::SeqCst);
        true
    }));
    let code = rig.server.open_pairing(vec![std::net::Ipv4Addr::LOCALHOST]).unwrap();
    client::pair(&Identity::generate().unwrap(), &code.to_text(), "Another").unwrap();
    assert!(seen.load(Ordering::SeqCst));
}

#[test]
fn nothing_stays_black_when_tether_ends_or_when_the_phone_only_leaves() {
    let rig = black_rig();
    drop(rig.session);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.pc.pc().black, Some(true), "the phone may come back");
    rig.controller.stop();
    assert_eq!(rig.pc.done(), ["not black"]);
}
