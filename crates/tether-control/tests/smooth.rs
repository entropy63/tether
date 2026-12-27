//! Moves spread over time: a real phone session against the real controller, with a
//! pretend PC that writes down what it would do.

mod common;

use std::time::{Duration, Instant};

use common::*;
use tether_link::types::{Blocked, InputEvent, MouseButton};
use tether_link::{CommandError, Fingerprint, Handler, Identity};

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

#[test]
fn a_held_middle_button_is_let_go_when_the_connection_ends() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    for swapped in [false, true] {
        rig.pc.pc().swapped = swapped;
        rig.controller.input(phone, 1, &[InputEvent::Button { button: MouseButton::Middle, down: true }]).unwrap();
        rig.controller.input_ended(phone, 1);
        assert_eq!(rig.pc.take_input(), ["Middle down", "Middle up"]);
    }
}

fn glide(dx: i32, over: u16) -> InputEvent {
    InputEvent::Move { dx, dy: 0, over: Some(over) }
}

const CLICK: InputEvent = InputEvent::Click { button: MouseButton::Left };
const LEFT_UP: InputEvent = InputEvent::Button { button: MouseButton::Left, down: false };

/// How long the longest one lasts.
const GLIDE: Duration = Duration::from_millis(200);
/// Before this no step of a glide is made.
const FIRST_STEP: Duration = Duration::from_millis(8);

/// Real time passes here, and on a busy PC a test can come too late to see what it is
/// about. `look` asserts what it saw, and says whether the clock shows it was in time:
/// only for that it looks again.
fn in_time(mut look: impl FnMut() -> bool) {
    assert!((0..50).any(|_| look()), "not once in time");
}

/// For what a busy PC and a fault do alike, a late answer or few steps: nothing else
/// here can tell which it was. A busy PC spoils a few of the looks, a fault most of them.
fn mostly(mut look: impl FnMut() -> bool) {
    let right = (0..9).filter(|_| look()).count();
    assert!(right >= 5, "right only {right} times of 9");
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
    mostly(|| {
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
    mostly(|| {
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

/// With nothing left to make, the thread ends when it next wakes, well within 100 ms.
/// `false`: it woke late, or this test did, so that the 100 ms say nothing.
fn ends_soon(rig: &Rig) -> bool {
    let from = Instant::now();
    let (mut last, mut longest) = (from, Duration::ZERO);
    let mut gliding = true;
    while gliding && from.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(5));
        // Waits for a step that is being made, so that shows here too.
        gliding = rig.controller.gliding();
        longest = longest.max(last.elapsed());
        last = Instant::now();
    }
    let ended = last - from;
    let woke = rig.pc.pc().looks.iter().find(|at| **at >= from).map_or(Duration::ZERO, |at| *at - from);
    let on_time = woke < Duration::from_millis(40) && longest < Duration::from_millis(25);
    assert!(!on_time || ended < Duration::from_millis(100), "it ended only after {ended:?}");
    on_time
}

#[test]
fn after_a_removal_the_pointer_stays_where_it_is() {
    in_time(|| {
        let mut rig = rig();
        let asked = Instant::now();
        rig.session.input(vec![glide(4_000, 200)]).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        rig.controller.forget_phone(rig.phone.fingerprint());
        let in_time = asked.elapsed() < GLIDE;
        let then = rig.pc.input();
        let on_time = ends_soon(&rig);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(rig.pc.input(), then);
        assert!(!in_time || way(&then).0 < 4_000);
        in_time && on_time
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
        let asked = Instant::now();
        rig.controller.input(rig.phone.fingerprint(), 1, &[glide(4_000, 200)]).unwrap();
        rig.pc.pc().front = Some(Blocked::LockScreen);
        // Waits for a step that had begun before: every later one sees the lock screen.
        rig.controller.gliding();
        let in_time = asked.elapsed() < GLIDE;
        wait_until(|| !rig.controller.gliding());
        assert!(!in_time || way(&rig.pc.input()).0 < 4_000);
        in_time
    });
}

#[test]
fn what_comes_after_the_lock_does_not_finish_it() {
    in_time(|| {
        let rig = rig();
        let phone = rig.phone.fingerprint();
        let asked = Instant::now();
        rig.controller.input(phone, 1, &[glide(4_000, 200)]).unwrap();
        rig.pc.pc().front = Some(Blocked::LockScreen);
        assert_eq!(rig.controller.input(phone, 1, &[CLICK]), Ok(Some(Blocked::LockScreen)));
        // The click came before any step: it met the whole way, and dropped it.
        let in_time = asked.elapsed() < FIRST_STEP;
        wait_until(|| !rig.controller.gliding());
        let input = rig.pc.input();
        assert!(!input.contains(&"Left click".to_string()));
        assert!(!in_time || input.is_empty(), "{input:?}");
        in_time
    });
}

#[test]
fn a_refused_step_ends_it_and_the_next_move_is_made() {
    in_time(|| {
        let rig = rig();
        let phone = rig.phone.fingerprint();
        let asked = Instant::now();
        rig.controller.input(phone, 1, &[glide(4_000, 200)]).unwrap();
        rig.pc.pc().refuses_input = true;
        if asked.elapsed() >= GLIDE {
            return false;
        }
        wait_until(|| rig.pc.pc().refused > 0);
        let then = {
            let mut pc = rig.pc.pc();
            pc.refuses_input = false;
            pc.input.clone()
        };
        // Time was left, so a glide that went on would move again.
        let in_time = asked.elapsed() < GLIDE;
        wait_until(|| !rig.controller.gliding());
        assert_eq!(rig.pc.take_input(), then, "it moved after the refusal");
        rig.controller.input(phone, 1, &[glide(50, 40)]).unwrap();
        wait_until(|| !rig.controller.gliding());
        assert_eq!(way(&rig.pc.input()).0, 50);
        in_time
    });
}

#[test]
fn a_refused_rest_is_told() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    rig.pc.pc().refuses_input = true;
    assert_eq!(rig.controller.input(phone, 1, &[glide(300, 200), LEFT_UP]), Err(CommandError::Failed));
    wait_until(|| !rig.controller.gliding());
    // Something known is in the way: that is told instead.
    rig.pc.pc().front = Some(Blocked::AdminWindow);
    assert_eq!(rig.controller.input(phone, 1, &[glide(300, 200), LEFT_UP]), Ok(Some(Blocked::AdminWindow)));
    wait_until(|| !rig.controller.gliding());
    rig.pc.pc().front = None;
    // Another phone's glide makes the rest of this one first.
    let other = Identity::generate().unwrap().fingerprint();
    in_time(|| {
        rig.pc.pc().refuses_input = false;
        let asked = Instant::now();
        rig.controller.input(phone, 1, &[glide(300, 200)]).unwrap();
        rig.pc.pc().refuses_input = true;
        let told = rig.controller.input(other, 1, &[glide(50, 200)]);
        let in_time = asked.elapsed() < FIRST_STEP;
        wait_until(|| !rig.controller.gliding());
        assert!(!in_time || told == Err(CommandError::Failed));
        in_time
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
