//! The phone's waiting call also tells it that the PC's phone audio pause changed.

mod common;

use std::time::{Duration, Instant};

use common::*;

#[test]
fn a_pause_made_on_the_pc_answers_the_wait() {
    let mut rig = rig();
    *rig.app.paused.lock().unwrap() = Some(false);
    assert!(rig.session.state().unwrap().audio_watch);

    let paused = rig.app.paused.clone();
    let pause = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        *paused.lock().unwrap() = Some(true);
    });
    let started = Instant::now();
    assert_eq!(rig.session.wait_watching(20, 0, false).unwrap(), (None, Some(true)));
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    pause.join().unwrap();
}

#[test]
fn it_answers_at_once_when_it_already_differs_and_waits_when_it_does_not() {
    let mut rig = rig();
    // No phone chosen on the PC.
    *rig.app.paused.lock().unwrap() = None;
    assert_eq!(rig.session.wait_watching(20, 0, true).unwrap(), (None, None));

    *rig.app.paused.lock().unwrap() = Some(true);
    let started = Instant::now();
    assert_eq!(rig.session.wait_watching(1, 0, true).unwrap(), (None, Some(true)));
    assert!(started.elapsed() >= Duration::from_millis(900));
    // The plain wait is as before.
    assert_eq!(rig.session.wait(0, 0).unwrap(), None);
}

#[test]
fn a_call_still_rings_a_phone_that_watches() {
    let mut rig = rig();
    *rig.app.paused.lock().unwrap() = Some(false);
    let phone = rig.phone.fingerprint();
    let controller = rig.controller.clone();
    let call = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        controller.ring(phone);
    });
    let (ring, paused) = rig.session.wait_watching(20, 0, false).unwrap();
    assert!(ring.is_some());
    assert_eq!(paused, Some(false));
    call.join().unwrap();
}
