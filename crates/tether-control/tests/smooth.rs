//! Moves spread over time: a real phone session against the real controller, with a
//! pretend PC that writes down what it would do.

mod common;

use std::time::{Duration, Instant};

use common::*;
use tether_link::types::{Blocked, InputEvent, MouseButton};
use tether_link::{Fingerprint, Handler, Identity};

#[test]
fn the_middle_button_is_clicked_also_when_the_others_are_swapped() {
    let mut rig = rig();
    assert!(rig.session.state().unwrap().middle);
    let middle = InputEvent::Click { button: MouseButton::Middle };
    rig.session.input(vec![middle.clone()]).unwrap();
    rig.pc.pc().swapped = true;
    rig.session.input(vec![middle]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Middle click", "Middle click"]);
}

fn glide(dx: i32, over: u16) -> InputEvent {
    InputEvent::Move { dx, dy: 0, over: Some(over) }
}

const CLICK: InputEvent = InputEvent::Click { button: MouseButton::Left };

/// How long the longest one lasts.
const GLIDE: Duration = Duration::from_millis(200);

/// Real time passes here, and on a busy PC a test can come too late to see what it is
/// about. `look` says whether it was in time; what is wrong in the code is so every time.
fn in_time(mut look: impl FnMut() -> bool) {
    assert!((0..50).any(|_| look()), "not once in time");
}

/// How far the pointer went, and in how many moves.
fn way(input: &[String]) -> (i32, usize) {
    let moves: Vec<i32> = input
        .iter()
        .filter_map(|l| l.strip_prefix("move "))
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    (moves.iter().sum(), moves.len())
}

#[test]
fn a_slow_move_is_spread_and_the_phone_does_not_wait_for_it() {
    let mut rig = rig();
    assert!(rig.session.state().unwrap().smooth);
    in_time(|| {
        let asked = Instant::now();
        rig.session.input(vec![glide(300, 150)]).unwrap();
        let answered = asked.elapsed();
        wait_until(|| !rig.controller.gliding());
        let (far, moves) = way(&rig.pc.take_input());
        assert_eq!(far, 300);
        answered < Duration::from_millis(100) && moves >= 4
    });
}

#[test]
fn without_a_time_or_with_a_short_one_it_is_made_at_once() {
    let mut rig = rig();
    rig.session.input(vec![InputEvent::Move { dx: 9, dy: 0, over: None }, glide(5, 15)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["move 9 0", "move 5 0"]);
    assert!(!rig.controller.gliding());
}

#[test]
fn a_click_lands_where_the_pointer_was_sent() {
    let mut rig = rig();
    rig.session.input(vec![glide(200, 200), CLICK]).unwrap();
    let input = rig.pc.input();
    assert_eq!(input.last().unwrap(), "Left click");
    assert_eq!(way(&input).0, 200);
    wait_until(|| !rig.controller.gliding());
    assert_eq!(rig.pc.input().last().unwrap(), "Left click", "it moved after the click");
}

#[test]
fn moves_that_keep_coming_do_not_pile_up() {
    let mut rig = rig();
    in_time(|| {
        for _ in 0..10 {
            rig.session.input(vec![glide(40, 200)]).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        let last = Instant::now();
        wait_until(|| !rig.controller.gliding());
        let late = last.elapsed();
        assert_eq!(way(&rig.pc.take_input()).0, 400);
        late < Duration::from_millis(350)
    });
}

#[test]
fn after_a_removal_the_pointer_stays_where_it_is() {
    in_time(|| {
        let mut rig = rig();
        let asked = Instant::now();
        rig.session.input(vec![glide(4_000, 200)]).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        rig.controller.forget_phone(rig.phone.fingerprint());
        let removed = asked.elapsed();
        let then = rig.pc.input();
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(rig.pc.input(), then);
        wait_until(|| !rig.controller.gliding());
        let in_time = removed < GLIDE;
        assert!(!in_time || way(&then).0 < 4_000);
        in_time
    });
}

#[test]
fn a_lost_connection_a_newer_one_and_the_end_of_tether_drop_the_rest() {
    let stops: [fn(&Rig, Fingerprint); 3] = [
        |rig, phone| rig.controller.input_ended(phone, 7),
        |rig, phone| assert!(rig.controller.input(phone, 8, &[]).is_ok()),
        |rig, _| rig.controller.stop(),
    ];
    for (i, stop) in stops.iter().enumerate() {
        in_time(|| {
            let rig = rig();
            let phone = rig.phone.fingerprint();
            let asked = Instant::now();
            rig.controller.input(phone, 7, &[glide(4_000, 200)]).unwrap();
            stop(&rig, phone);
            let in_time = asked.elapsed() < GLIDE;
            let then = rig.pc.input();
            wait_until(|| !rig.controller.gliding());
            assert_eq!(rig.pc.input(), then, "it moved after stop {i}");
            assert!(!in_time || way(&then).0 < 4_000, "stop {i} let it finish");
            in_time
        });
    }
}

#[test]
fn a_locked_pc_drops_it() {
    in_time(|| {
        let rig = rig();
        rig.controller.input(rig.phone.fingerprint(), 1, &[glide(4_000, 200)]).unwrap();
        rig.pc.pc().front = Some(Blocked::LockScreen);
        wait_until(|| !rig.controller.gliding());
        way(&rig.pc.input()).0 < 4_000
    });
}

#[test]
fn another_phone_or_a_plain_move_makes_the_rest_first() {
    let rig = rig();
    let first = rig.phone.fingerprint();
    let other = Identity::generate().unwrap().fingerprint();
    rig.controller.input(first, 1, &[glide(300, 200)]).unwrap();
    rig.controller.input(other, 1, &[InputEvent::Move { dx: 0, dy: 7, over: None }]).unwrap();
    let input = rig.pc.take_input();
    assert_eq!((way(&input).0, input.last().unwrap().as_str()), (300, "move 0 7"));
    // Both spread: the first one's rest is made at once, and removing it leaves the other's alone.
    rig.controller.input(first, 1, &[glide(300, 200)]).unwrap();
    rig.controller.input(other, 1, &[glide(-50, 200)]).unwrap();
    rig.controller.forget_phone(first);
    wait_until(|| !rig.controller.gliding());
    assert_eq!(way(&rig.pc.input()).0, 250);
}

#[test]
fn a_drag_is_spread_too_and_let_go_where_it_leads() {
    let mut rig = rig();
    let left = |down| InputEvent::Button { button: MouseButton::Left, down };
    rig.session.input(vec![left(true), glide(120, 200)]).unwrap();
    rig.session.input(vec![left(false)]).unwrap();
    let input = rig.pc.input();
    assert_eq!((input[0].as_str(), input.last().unwrap().as_str()), ("Left down", "Left up"));
    assert_eq!(way(&input).0, 120);
    wait_until(|| !rig.controller.gliding() && !rig.controller.watching());
    assert_eq!(rig.pc.input(), input);
}
