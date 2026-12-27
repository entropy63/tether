//! Fingers on the PC's screen from a phone: a real phone session against the real
//! controller, with a pretend PC that only writes down what it would touch.

mod common;

use std::time::Duration;

use common::*;
use tether_link::types::{InputEvent, TouchPhase};

fn touch(id: u8, phase: TouchPhase, x: i32, y: i32) -> InputEvent {
    InputEvent::Touch { id, phase, x, y }
}

/// Without the frames a still finger is said again in.
fn changes(mut said: Vec<String>) -> Vec<String> {
    said.dedup();
    said
}

#[test]
fn two_fingers_go_down_move_and_lift() {
    let mut rig = rig();
    use TouchPhase::{Down, Move, Up};
    rig.session.input(vec![touch(7, Down, 10, 20)]).unwrap();
    rig.session.input(vec![touch(9, Down, -30, 40)]).unwrap();
    rig.session.input(vec![touch(7, Move, 11, 21)]).unwrap();
    rig.session.input(vec![touch(7, Up, 11, 21)]).unwrap();
    rig.session.input(vec![touch(9, Up, -30, 40)]).unwrap();
    wait_until(|| !rig.controller.watching());
    assert_eq!(
        changes(rig.pc.take_input()),
        [
            "touch 0 Down 10 20",
            "touch 0 Move 10 20, 1 Down -30 40",
            "touch 0 Move 11 21, 1 Move -30 40",
            "touch 1 Move -30 40, 0 Up 11 21",
            "touch 1 Up -30 40",
        ]
    );
}

#[test]
fn a_still_finger_is_said_again_and_a_silent_phone_loses_it() {
    let mut rig = rig_built(FakeMachine::default(), |o| o.input_silence = Duration::from_millis(600));
    rig.session.input(vec![touch(0, TouchPhase::Down, 5, 6)]).unwrap();
    wait_until(|| !rig.controller.watching());
    let said = rig.pc.take_input();
    // Held by repeating it, then lifted.
    assert!(said.iter().filter(|s| *s == "touch 0 Move 5 6").count() >= 3, "{said:?}");
    assert_eq!(said.last().unwrap(), "touch 0 Up 5 6");
}

#[test]
fn a_dropped_connection_lifts_and_a_stray_lift_does_nothing() {
    let rig = rig();
    let mut other = rig.connect();
    other.input(vec![touch(3, TouchPhase::Up, 1, 1), touch(3, TouchPhase::Move, 1, 1)]).unwrap();
    assert!(rig.pc.input().is_empty());
    other.input(vec![touch(3, TouchPhase::Down, 1, 1)]).unwrap();
    drop(other);
    wait_until(|| !rig.controller.watching());
    assert_eq!(rig.pc.take_input().last().unwrap(), "touch 0 Up 1 1");
}

#[test]
fn a_finger_off_the_desktop_or_the_eleventh_is_not_valid() {
    assert!(!touch(10, TouchPhase::Down, 0, 0).is_valid());
    assert!(!touch(0, TouchPhase::Down, 200_000, 0).is_valid());
    assert!(touch(9, TouchPhase::Down, -3840, 2159).is_valid());
}
