//! "Let the phone control administrator windows": real phone sessions against the real
//! controller and the real switch, with a pretend PC and a pretend helper.

mod common;

use std::time::Duration;

use common::*;
use tether_control::admin::{AdminSays, AdminSwitch};
use tether_link::types::{InputEvent, Key, Modifier, MouseButton, TouchPhase};
use tether_link::Command;

const LEFT: InputEvent = InputEvent::Click { button: MouseButton::Left };

fn with_switch(rig: &Rig) -> (AdminSwitch, FakeHelper) {
    let helper = FakeHelper::default();
    let switch = AdminSwitch::new(rig.pc.1.clone(), helper.clone(), FakeAround(rig.controller.clone()));
    (switch, helper)
}

fn button(down: bool) -> InputEvent {
    InputEvent::Button { button: MouseButton::Left, down }
}

fn finger(phase: TouchPhase) -> InputEvent {
    InputEvent::Touch { id: 0, phase, x: 5, y: 5 }
}

fn ctrl(down: bool) -> InputEvent {
    InputEvent::Hold { modifier: Modifier::Ctrl, down }
}

#[test]
fn everything_a_phone_does_goes_through_the_helper_in_order() {
    let mut rig = rig();
    let (switch, helper) = with_switch(&rig);
    assert!(!rig.session.state().unwrap().admin_windows);
    rig.session.input(vec![LEFT]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Left click"]);

    switch.turn_on(Duration::ZERO);
    assert!(rig.session.state().unwrap().admin_windows);
    let text = InputEvent::Text { text: "Ä".into() };
    let events = [InputEvent::Move { dx: 3, dy: -4, over: None }, LEFT, InputEvent::Scroll { dy: 120 }, text];
    rig.session.input(events.to_vec()).unwrap();
    rig.session.input(vec![InputEvent::Key { key: Key::Enter }]).unwrap();
    rig.session.input(vec![finger(TouchPhase::Down), finger(TouchPhase::Up)]).unwrap();
    let did = helper.0.take_input();
    assert_eq!(did[..5], ["move 3 -4", "Left click", "wheel 120", "text Ä", "key Enter"]);
    assert!(did[5..].iter().all(|d| d.starts_with("touch ")) && did.len() > 6, "{did:?}");
    assert_eq!(rig.pc.take_input(), [""; 0], "nothing is split over two senders");

    switch.turn_off();
    assert!(!rig.session.state().unwrap().admin_windows);
    rig.session.input(vec![LEFT]).unwrap();
    assert_eq!((rig.pc.take_input(), helper.0.take_input()), (vec!["Left click".to_string()], vec![]));
}

#[test]
fn what_is_held_is_let_go_by_the_one_that_pressed_it() {
    let mut rig = rig();
    let (switch, helper) = with_switch(&rig);
    rig.session.input(vec![button(true)]).unwrap();
    switch.turn_on(Duration::ZERO);
    assert_eq!(rig.pc.take_input(), ["Left down", "Left up"]);
    assert_eq!(helper.0.take_input(), [""; 0]);

    rig.session.input(vec![button(true), ctrl(true)]).unwrap();
    switch.turn_off();
    let did = helper.0.take_input();
    assert_eq!(did[..2], ["Left down", "Ctrl down"]);
    // Once each, and not again when the helper ends.
    let up = |what: &str| did.iter().filter(|d| *d == what).count();
    assert_eq!((up("Left up"), up("Ctrl up"), did.len()), (1, 1, 4), "{did:?}");
    assert_eq!(rig.pc.take_input(), [""; 0]);
    // The phone lifts its finger later.
    rig.session.input(vec![button(false)]).unwrap();
    assert_eq!(helper.0.take_input(), [""; 0]);
}

#[test]
fn a_phone_cannot_have_it_turned_on() {
    let mut rig = rig();
    let (switch, helper) = with_switch(&rig);
    // Its click on the switch: the page passes on how long that does not count yet.
    rig.session.input(vec![LEFT]).unwrap();
    switch.turn_on(rig.controller.allow_in());
    assert_eq!(switch.says(), Some(AdminSays::Off));
    // Turning it off is never kept from anybody.
    switch.turn_on(Duration::ZERO);
    rig.session.input(vec![LEFT]).unwrap();
    switch.turn_off();
    assert_eq!(switch.says(), Some(AdminSays::Off));
    assert_eq!(helper.0.take_input(), ["Left click"]);
}

#[test]
fn with_tether_as_administrator_the_phone_is_not_told_that_it_can() {
    let mut rig = rig();
    let (switch, _helper) = with_switch(&rig);
    switch.turn_on(Duration::ZERO);
    rig.app.admin.store(true, std::sync::atomic::Ordering::SeqCst);
    let state = rig.session.state().unwrap();
    assert!(!state.input && !state.admin_windows);
}

#[test]
fn other_commands_do_not_touch_the_helper() {
    let mut rig = rig();
    let (switch, helper) = with_switch(&rig);
    switch.turn_on(Duration::ZERO);
    rig.session.run(Command::SetVolume { percent: 10 }).unwrap();
    rig.session.run(Command::PlayPause).unwrap();
    assert_eq!(helper.0.take_input(), [""; 0]);
}
