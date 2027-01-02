//! Who may have the monitor take the phone's shape: a real phone session against the real
//! controller, which only writes down what it would do.

mod common;

use std::sync::atomic::Ordering;

use common::*;
use tether_link::screen::{PcSize, PhoneShape, ScreenAsk};
use tether_link::types::Command;
use tether_link::CommandError;

const SHAPE: Option<PhoneShape> = Some(PhoneShape { width: 3088, height: 1440, upright: false });
const ASK: ScreenAsk = ScreenAsk { screen: None, height: 720, fps: 30, shape: SHAPE, size: None, over: None };

fn rig_that(can: Option<bool>) -> Rig {
    let rig = rig();
    *rig.app.screen.lock().unwrap() = Some(true);
    *rig.app.shape.lock().unwrap() = can;
    rig
}

/// What reaches the app of a phone's wish; the pretend app shows no picture.
fn asked(rig: &Rig) -> Option<PhoneShape> {
    assert!(rig.connect().watch(ASK).unwrap().is_err());
    let asked = rig.app.watched.lock().unwrap().pop().unwrap();
    assert_eq!(ScreenAsk { shape: SHAPE, ..asked }, ASK, "the rest is as it was");
    asked.shape
}

#[test]
fn it_is_asked_for_only_while_the_switch_on_the_pc_is_on() {
    let mut rig = rig_that(Some(false));
    assert_eq!(rig.session.state().unwrap().match_shape, Some(false));
    assert_eq!(asked(&rig), None);
    *rig.app.shape.lock().unwrap() = Some(true);
    assert_eq!(rig.session.state().unwrap().match_shape, Some(true));
    assert_eq!(asked(&rig), SHAPE);
}

#[test]
fn a_pc_that_cannot_says_nothing_of_it() {
    let mut rig = rig_that(None);
    assert_eq!(rig.session.state().unwrap().match_shape, None);
    assert_eq!(asked(&rig), None);
    // Nor one that cannot show its screen.
    let mut rig = rig_that(Some(true));
    *rig.app.screen.lock().unwrap() = None;
    assert_eq!(rig.session.state().unwrap().match_shape, None);
}

#[test]
fn it_goes_with_the_mouse_and_keyboard() {
    let mut rig = rig_that(Some(true));
    rig.app.admin.store(true, Ordering::SeqCst);
    assert_eq!(rig.session.state().unwrap().match_shape, None);
    assert_eq!(asked(&rig), None);
    assert_eq!(rig.refused(Command::KeepShape { keep: true }), CommandError::Unavailable);
    assert!(rig.app.kept.lock().unwrap().is_empty());
}

#[test]
fn keep_and_back_reach_the_pc() {
    let mut rig = rig_that(Some(true));
    rig.session.run(Command::KeepShape { keep: true }).unwrap();
    rig.session.run(Command::KeepShape { keep: false }).unwrap();
    assert_eq!(*rig.app.kept.lock().unwrap(), [true, false]);
}

const SIZE: Option<PcSize> = Some(PcSize { width: 1920, height: 1080 });

fn rig_with_sizes(can: Option<bool>) -> Rig {
    let rig = rig();
    *rig.app.screen.lock().unwrap() = Some(true);
    *rig.app.size.lock().unwrap() = can;
    rig
}

fn asked_size(rig: &Rig, shape: Option<PhoneShape>) -> (Option<PhoneShape>, Option<PcSize>) {
    assert!(rig.connect().watch(ScreenAsk { shape, size: SIZE, ..ASK }).unwrap().is_err());
    let asked = rig.app.watched.lock().unwrap().pop().unwrap();
    (asked.shape, asked.size)
}

#[test]
fn a_size_has_the_same_switch_and_needs_no_card_that_takes_a_shape() {
    let mut rig = rig_with_sizes(Some(false));
    assert_eq!(rig.session.state().unwrap().pc_size, Some(false));
    assert_eq!(asked_size(&rig, None), (None, None));
    assert!(rig.session.screen_sizes(None).is_err());
    *rig.app.size.lock().unwrap() = Some(true);
    let state = rig.connect().state().unwrap();
    assert_eq!((state.pc_size, state.match_shape), (Some(true), None));
    assert_eq!(asked_size(&rig, None), (None, SIZE));
    let mut session = rig.connect();
    assert_eq!(session.screen_sizes(None).unwrap().sizes.len(), 1);
    assert_eq!(session.screen_sizes(Some(3)).unwrap().sizes.len(), 3);
}

#[test]
fn a_size_goes_with_the_mouse_and_keyboard_and_the_picture() {
    let mut rig = rig_with_sizes(Some(true));
    rig.app.admin.store(true, Ordering::SeqCst);
    assert_eq!(rig.session.state().unwrap().pc_size, None);
    assert_eq!(asked_size(&rig, None), (None, None));
    assert!(rig.session.screen_sizes(None).is_err());
    let mut rig = rig_with_sizes(Some(true));
    *rig.app.screen.lock().unwrap() = None;
    assert_eq!(rig.session.state().unwrap().pc_size, None);
}

#[test]
fn the_phones_shape_comes_before_a_size() {
    let rig = rig_with_sizes(Some(true));
    assert_eq!(asked_size(&rig, SHAPE), (None, SIZE), "the shape is not to be had here");
    *rig.app.shape.lock().unwrap() = Some(true);
    assert_eq!(asked_size(&rig, SHAPE), (SHAPE, None));
}

/// A tablet that stands has a word of its own in the state, with the same switch.
#[test]
fn the_shape_of_a_standing_tablet_is_to_be_had_only_where_the_pc_says_so() {
    let stands = SHAPE.map(|s| PhoneShape { upright: true, ..s });
    let asked = |rig: &Rig| {
        assert!(rig.connect().watch(ScreenAsk { shape: stands, ..ASK }).unwrap().is_err());
        rig.app.watched.lock().unwrap().pop().unwrap().shape
    };
    let said = |rig: &mut Rig| {
        let state = rig.session.state().unwrap();
        (state.match_shape, state.match_upright)
    };
    // As this PC is without it, and as every older one.
    let mut rig = rig_that(Some(true));
    assert_eq!((said(&mut rig), asked(&rig)), ((Some(true), None), None));
    rig.app.upright.store(true, Ordering::SeqCst);
    assert_eq!((said(&mut rig), asked(&rig)), ((Some(true), Some(true)), stands));
    *rig.app.shape.lock().unwrap() = Some(false);
    assert_eq!((said(&mut rig), asked(&rig)), ((Some(false), Some(false)), None));
    *rig.app.shape.lock().unwrap() = None;
    assert_eq!((said(&mut rig), asked(&rig)), ((None, None), None));
}

#[test]
fn what_the_gamepad_says_of_the_shape_reaches_the_pc() {
    let rig = rig_that(Some(true));
    for over in [None, Some(false), Some(true)] {
        assert!(rig.connect().watch(ScreenAsk { over, ..ASK }).unwrap().is_err());
        let asked = rig.app.watched.lock().unwrap().pop().unwrap();
        assert_eq!((asked.shape, asked.over), (SHAPE, over));
    }
}
