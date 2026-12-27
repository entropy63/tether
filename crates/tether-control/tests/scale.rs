//! The Windows display scale from a phone: a real phone session against the real
//! controller, with a pretend PC that only writes down what it would set.

mod common;

use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use tether_link::types::{Command, ScreenScale};

const SET: Command = Command::SetScale { x: 0, y: 0, percent: 125 };

fn scale(rig: &mut Rig) -> ScreenScale {
    rig.session.state().unwrap().scales.remove(0)
}

fn quick() -> Rig {
    rig_built(FakeMachine::default(), |o| o.scale_keep = Duration::from_millis(300))
}

#[test]
fn a_new_scale_goes_back_by_itself_unless_kept() {
    let mut rig = quick();
    rig.session.run(SET).unwrap();
    let now = scale(&mut rig);
    assert_eq!((now.percent, now.undo.map(|u| u.percent)), (125, Some(150)));
    wait_until(|| rig.pc.input().len() == 2);
    assert_eq!(scale(&mut rig).percent, 150);
    assert_eq!(scale(&mut rig).undo, None);
    assert_eq!(rig.pc.take_input(), ["scale 0 0 125", "scale 0 0 150"]);
}

#[test]
fn a_kept_scale_stays() {
    let mut rig = quick();
    rig.session.run(SET).unwrap();
    rig.session.run(Command::KeepScale).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let now = scale(&mut rig);
    assert_eq!((now.percent, now.undo), (125, None));
    assert_eq!(rig.pc.take_input(), ["scale 0 0 125"]);
}

#[test]
fn several_changes_go_back_to_the_first_and_going_back_ends_the_wait() {
    let mut rig = rig();
    rig.session.run(SET).unwrap();
    rig.session.run(Command::SetScale { x: 0, y: 0, percent: 175 }).unwrap();
    assert_eq!(scale(&mut rig).undo.map(|u| u.percent), Some(150));
    rig.session.run(Command::SetScale { x: 0, y: 0, percent: 150 }).unwrap();
    let now = scale(&mut rig);
    assert_eq!((now.percent, now.undo), (150, None));
}

#[test]
fn only_a_listed_scale_of_a_known_screen_is_set() {
    let mut rig = rig();
    assert!(rig.session.run(Command::SetScale { x: 0, y: 0, percent: 225 }).is_err());
    assert!(rig.session.run(Command::SetScale { x: 9, y: 0, percent: 125 }).is_err());
    assert!(rig.pc.take_input().is_empty());
}

#[test]
fn a_pc_that_takes_no_input_shows_and_sets_no_scale() {
    let mut rig = rig();
    rig.app.admin.store(true, Ordering::SeqCst);
    assert!(rig.session.state().unwrap().scales.is_empty());
    assert!(rig.session.run(SET).is_err());
    assert!(rig.pc.take_input().is_empty());
}

#[test]
fn ending_tether_takes_back_what_was_not_kept() {
    let mut rig = rig();
    rig.session.run(SET).unwrap();
    rig.controller.stop();
    assert_eq!(rig.pc.take_input(), ["scale 0 0 125", "scale 0 0 150"]);
}
