//! The Windows display scale from a phone: a real phone session against the real
//! controller, with a pretend PC that only writes down what it would set.

mod common;

use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use tether_link::screen::{PcSize, ScreenAsk};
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

/// I2: a scale chosen while a phone has the screen in another size is for that size.
#[test]
fn a_scale_for_another_size_ends_with_it() {
    let mut rig = quick();
    let viewing = |rig: &Rig, id| *rig.app.viewing.lock().unwrap() = id;
    // That size is over before the time is up: nothing is set on the screen's own.
    viewing(&rig, Some(1));
    rig.session.run(SET).unwrap();
    assert_eq!(scale(&mut rig).undo.map(|u| u.percent), Some(150));
    viewing(&rig, None);
    assert_eq!(scale(&mut rig).undo, None, "there is nothing to keep any more");
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(rig.pc.take_input(), ["scale 0 0 125"]);
    // It is still on: the scale goes back, and that is not the person's at the PC either.
    viewing(&rig, Some(2));
    rig.session.run(Command::SetScale { x: 0, y: 0, percent: 175 }).unwrap();
    wait_until(|| rig.pc.input().len() == 2);
    assert_eq!(rig.pc.take_input(), ["scale 0 0 175", "scale 0 0 125"]);
    assert_eq!(*rig.app.scaled.lock().unwrap(), [125, 175, 125]);
    // One chosen before the size goes back with that, and is not set on the size.
    viewing(&rig, None);
    rig.session.run(Command::SetScale { x: 0, y: 0, percent: 150 }).unwrap();
    viewing(&rig, Some(3));
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!((rig.pc.take_input(), told(&rig)), (vec!["scale 0 0 150".into()], (vec![125, 175, 125], vec![125])));
}

/// What was told for the size that is on, and for the screen's own.
fn told(rig: &Rig) -> (Vec<u16>, Vec<u16>) {
    (rig.app.scaled.lock().unwrap().clone(), rig.app.unkept.lock().unwrap().clone())
}

/// A phone asks to watch the main screen in another size.
fn watch(rig: &Rig) {
    let size = Some(PcSize { width: 1920, height: 1080 });
    let ask = ScreenAsk { screen: None, height: 720, fps: 30, shape: None, size, over: None };
    assert!(rig.connect().watch(ask).unwrap().is_err());
}

/// N5: whatever comes in between, a scale nobody kept is not what the screen's own size has.
#[test]
fn a_scale_not_kept_before_a_size_comes_back_with_the_screens_own() {
    // Another scale for the size, or none.
    for (another, sets) in
        [(None, vec!["scale 0 0 125"]), (Some(175), vec!["scale 0 0 125", "scale 0 0 175", "scale 0 0 125"])]
    {
        for seen in [true, false] {
            let mut rig = quick();
            *rig.app.size.lock().unwrap() = Some(true);
            *rig.app.screen.lock().unwrap() = Some(true);
            rig.session.run(SET).unwrap();
            if seen {
                *rig.app.begins.lock().unwrap() = Some(1);
                watch(&rig);
                assert_eq!((told(&rig).1, scale(&mut rig).undo), (vec![150], None), "nobody is asked about it");
            } else {
                *rig.app.viewing.lock().unwrap() = Some(1);
            }
            if let Some(percent) = another {
                rig.session.run(Command::SetScale { x: 0, y: 0, percent }).unwrap();
                assert_eq!(scale(&mut rig).undo.map(|u| u.percent), Some(125));
            }
            std::thread::sleep(Duration::from_millis(700));
            assert_eq!((rig.pc.take_input(), told(&rig).1), (sets.iter().map(|s| s.to_string()).collect(), vec![150]));
        }
    }
    // No size has begun: as if nobody had asked for one.
    let mut rig = quick();
    *rig.app.size.lock().unwrap() = Some(true);
    *rig.app.screen.lock().unwrap() = Some(true);
    rig.session.run(SET).unwrap();
    watch(&rig);
    assert_eq!(scale(&mut rig).undo.map(|u| u.percent), Some(150));
    wait_until(|| rig.pc.input().len() == 2);
    assert_eq!(
        (rig.pc.take_input(), told(&rig)),
        (vec!["scale 0 0 125".into(), "scale 0 0 150".into()], (vec![], vec![]))
    );
}

/// N10: between looking and setting, the size may have gone back.
#[test]
fn a_scale_for_a_size_that_is_just_over_is_not_set() {
    let mut rig = quick();
    *rig.app.viewing.lock().unwrap() = Some(1);
    rig.app.over.store(true, Ordering::SeqCst);
    assert!(rig.session.run(SET).is_err());
    assert_eq!((scale(&mut rig).undo, rig.pc.take_input()), (None, vec![]));
    // It goes back by itself, just then.
    rig.app.over.store(false, Ordering::SeqCst);
    rig.session.run(SET).unwrap();
    rig.app.over.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(rig.pc.take_input(), ["scale 0 0 125"]);
}

/// F6: just at its time the size is going back, or whoever has it is busy.
#[test]
fn a_scale_that_cannot_go_back_at_its_time_goes_back_a_little_later() {
    for size_goes in [false, true] {
        let mut rig = quick();
        rig.session.run(SET).unwrap();
        *rig.app.viewing.lock().unwrap() = Some(1);
        rig.app.over.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!((rig.pc.input(), told(&rig).1), (vec!["scale 0 0 125".to_string()], vec![]));
        if size_goes {
            *rig.app.viewing.lock().unwrap() = None;
            wait_until(|| rig.pc.input().len() == 2);
            assert_eq!(rig.pc.take_input(), ["scale 0 0 125", "scale 0 0 150"]);
        } else {
            rig.app.over.store(false, Ordering::SeqCst);
            wait_until(|| told(&rig).1 == [150]);
            assert_eq!(rig.pc.take_input(), ["scale 0 0 125"]);
        }
    }
}

#[test]
fn another_size_begins_with_the_scale_it_has() {
    let mut rig = rig();
    *rig.app.viewing.lock().unwrap() = Some(1);
    rig.session.run(SET).unwrap();
    *rig.app.viewing.lock().unwrap() = Some(2);
    rig.session.run(Command::SetScale { x: 0, y: 0, percent: 175 }).unwrap();
    assert_eq!(scale(&mut rig).undo.map(|u| u.percent), Some(125));
    // Tether ends, and that size is over already.
    *rig.app.viewing.lock().unwrap() = None;
    rig.controller.stop();
    assert_eq!(rig.pc.take_input(), ["scale 0 0 125", "scale 0 0 175"]);
}
