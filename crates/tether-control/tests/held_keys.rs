//! Ctrl, Alt, Shift and Win held by a phone: a real phone session against the real
//! controller, with a pretend PC that only writes down what it would press.

mod common;

use std::time::Duration;

use common::*;
use tether_link::types::{InputEvent, Key, Modifier, MouseButton};
use tether_link::{Fingerprint, Handler, Identity};

fn another_phone() -> Fingerprint {
    Identity::generate().unwrap().fingerprint()
}

fn hold(modifier: Modifier) -> InputEvent {
    InputEvent::Hold { modifier, down: true }
}

fn release(modifier: Modifier) -> InputEvent {
    InputEvent::Hold { modifier, down: false }
}

fn key(key: Key) -> InputEvent {
    InputEvent::Key { key }
}

#[test]
fn a_shortcut_is_the_modifier_the_key_and_the_release() {
    let mut rig = rig();
    assert!(rig.session.state().unwrap().modifiers);
    rig.session.input(vec![hold(Modifier::Ctrl)]).unwrap();
    rig.session.input(vec![key(Key::C)]).unwrap();
    rig.session.input(vec![release(Modifier::Ctrl)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Ctrl down", "key C", "Ctrl up"]);
    wait_until(|| !rig.controller.watching());
}

#[test]
fn pressed_and_let_go_in_one_message_is_a_tap() {
    let mut rig = rig();
    rig.session.input(vec![hold(Modifier::Win), release(Modifier::Win)]).unwrap();
    // Nothing in between: this is what opens the Start menu.
    assert_eq!(rig.pc.take_input(), ["Win down", "Win up"]);
}

#[test]
fn win_or_alt_let_go_later_and_unused_opens_nothing() {
    let mut rig = rig();
    for modifier in [Modifier::Win, Modifier::Alt] {
        rig.session.input(vec![hold(modifier)]).unwrap();
        // Moving the pointer is not using it.
        rig.session.input(vec![InputEvent::Move { dx: 1, dy: 1, over: None }]).unwrap();
        rig.session.input(vec![release(modifier)]).unwrap();
        let name = format!("{modifier:?}");
        assert_eq!(
            rig.pc.take_input(),
            [format!("{name} down"), "move 1 1".into(), "mask".into(), format!("{name} up")]
        );
    }
    // Ctrl and Shift open nothing by themselves.
    rig.session.input(vec![hold(Modifier::Shift)]).unwrap();
    rig.session.input(vec![release(Modifier::Shift)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Shift down", "Shift up"]);
    // Used by a click: the release needs nothing.
    rig.session.input(vec![hold(Modifier::Alt)]).unwrap();
    rig.session.input(vec![InputEvent::Click { button: MouseButton::Left }]).unwrap();
    rig.session.input(vec![release(Modifier::Alt)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Alt down", "Left click", "Alt up"]);
}

#[test]
fn a_silent_or_gone_phone_leaves_nothing_held_and_opens_nothing() {
    let mut rig = rig_built(FakeMachine::default(), |o| o.input_silence = Duration::from_millis(600));
    rig.session.input(vec![hold(Modifier::Win)]).unwrap();
    wait_until(|| rig.pc.input().len() == 3);
    assert_eq!(rig.pc.take_input(), ["Win down", "mask", "Win up"]);

    let mut other = rig.connect();
    other.input(vec![hold(Modifier::Ctrl), hold(Modifier::Shift)]).unwrap();
    drop(other);
    wait_until(|| rig.pc.input().len() == 4);
    assert_eq!(rig.pc.take_input(), ["Ctrl down", "Shift down", "Ctrl up", "Shift up"]);
    wait_until(|| !rig.controller.watching());
}

#[test]
fn removing_the_phone_or_stopping_lets_go() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    rig.controller.input(phone, 1, &[hold(Modifier::Alt)]).unwrap();
    rig.controller.forget_phone(phone);
    assert_eq!(rig.pc.take_input(), ["Alt down", "mask", "Alt up"]);

    let pc = FakeMachine::default();
    let other = controller(&pc, &rig.app, &rig.now, &rig.state_file);
    other.input(another_phone(), 1, &[hold(Modifier::Ctrl)]).unwrap();
    drop(other);
    assert_eq!(pc.input(), ["Ctrl down", "Ctrl up"]);
}

#[test]
fn a_modifier_two_phones_hold_is_let_go_by_the_last() {
    let rig = rig();
    let (first, second) = (rig.phone.fingerprint(), another_phone());
    rig.controller.input(first, 1, &[hold(Modifier::Ctrl)]).unwrap();
    rig.controller.input(second, 2, &[hold(Modifier::Ctrl)]).unwrap();
    rig.controller.input(first, 1, &[release(Modifier::Ctrl)]).unwrap();
    assert_eq!(rig.pc.input(), ["Ctrl down"]);
    rig.controller.input(second, 2, &[release(Modifier::Ctrl)]).unwrap();
    assert_eq!(rig.pc.input(), ["Ctrl down", "Ctrl up"]);
}

#[test]
fn win_and_l_locks_the_pc_as_windows_will_not_type_it() {
    let mut rig = rig();
    rig.session.input(vec![hold(Modifier::Win)]).unwrap();
    rig.session.input(vec![key(Key::L)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Win down", "mask", "Win up"]);
    assert_eq!(rig.pc.done(), ["lock"]);
    // L by itself is a letter.
    rig.session.input(vec![key(Key::L)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["key L"]);
    assert_eq!(rig.pc.done(), ["lock"]);
}

#[test]
fn a_release_behind_the_lock_screen_is_sent_again_afterwards() {
    let mut rig = rig_built(FakeMachine::default(), |o| o.input_silence = Duration::from_millis(600));
    rig.session.input(vec![hold(Modifier::Ctrl)]).unwrap();
    rig.pc.pc().front = Some(tether_link::types::Blocked::LockScreen);
    rig.session.input(vec![release(Modifier::Ctrl)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Ctrl down", "Ctrl up"]);
    rig.pc.pc().front = None;
    wait_until(|| rig.pc.input() == ["Ctrl up"]);
}
