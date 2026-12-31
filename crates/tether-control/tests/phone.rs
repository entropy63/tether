//! Mouse and keyboard, the PC's readings and "Find my phone", against the real
//! controller with a pretend PC: nothing is pressed or read for real.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use tether_link::client::LinkError;
use tether_link::types::{Blocked, InputEvent, Key, MouseButton, Stats, Usage};
use tether_link::{CommandError, Fingerprint, Handler, Identity, Session};

const LEFT_DOWN: InputEvent = InputEvent::Button { button: MouseButton::Left, down: true };
const LEFT_UP: InputEvent = InputEvent::Button { button: MouseButton::Left, down: false };
const LEFT_CLICK: InputEvent = InputEvent::Click { button: MouseButton::Left };

fn text(what: &str) -> InputEvent {
    InputEvent::Text { text: what.into() }
}

fn another_phone() -> Fingerprint {
    Identity::generate().unwrap().fingerprint()
}

fn short_silence(ms: u64) -> Rig {
    rig_built(FakeMachine::default(), |o| o.input_silence = Duration::from_millis(ms))
}

#[test]
fn what_the_pc_can_do_is_in_the_state() {
    let mut rig = rig();
    let state = rig.session.state().unwrap();
    assert!(state.input && state.stats && state.ring.is_none());

    let pc = FakeMachine::default();
    (pc.pc().can_input, pc.pc().can_stats) = (false, false);
    let mut rig = rig_with(pc);
    let state = rig.session.state().unwrap();
    assert!(!state.input && !state.stats);
    let unavailable = LinkError::Command(CommandError::Unavailable);
    assert_eq!(rig.session.input(vec![LEFT_CLICK]).unwrap_err(), unavailable);
    assert_eq!(rig.session.stats().unwrap_err(), unavailable);
    assert!(rig.pc.input().is_empty());
}

/// A PC that can show its screen can in 1440p, also while the switch is off.
#[test]
fn a_pc_that_can_show_its_screen_says_that_it_can_in_1440p() {
    let mut rig = rig();
    for (screen, can) in [(None, false), (Some(false), true), (Some(true), true)] {
        *rig.app.screen.lock().unwrap() = screen;
        let state = rig.session.state().unwrap();
        assert_eq!((state.screen, state.p1440), (screen, can));
    }
}

#[test]
fn mouse_and_keyboard_arrive_in_order() {
    let mut rig = rig();
    let keys = [Key::Escape, Key::Tab, Key::Enter, Key::Delete, Key::Backspace];
    let mut events = vec![
        InputEvent::Move { dx: 3, dy: -4, over: None },
        InputEvent::Scroll { dy: -240 },
        LEFT_CLICK,
        InputEvent::Click { button: MouseButton::Right },
        text("Sample ١٢ مرحبا 👋"),
    ];
    events.extend(keys.map(|key| InputEvent::Key { key }));
    assert_eq!(rig.session.input(events).unwrap(), None);
    assert_eq!(rig.session.input(Vec::new()).unwrap(), None);
    assert_eq!(
        rig.pc.take_input(),
        [
            "move 3 -4",
            "wheel -240",
            "Left click",
            "Right click",
            "text Sample ١٢ مرحبا 👋",
            "key Escape",
            "key Tab",
            "key Enter",
            "key Delete",
            "key Backspace"
        ]
    );
    assert!(!rig.controller.watching(), "nothing is held, so nothing watches");
}

#[test]
fn the_phone_holds_and_lets_go() {
    let mut rig = rig();
    // Letting go of what is not held does nothing: the person may be holding it.
    rig.session.input(vec![LEFT_UP]).unwrap();
    assert!(rig.pc.take_input().is_empty());
    rig.session.input(vec![LEFT_DOWN, LEFT_DOWN]).unwrap();
    assert!(rig.controller.watching());
    rig.session.input(vec![InputEvent::Move { dx: 5, dy: 0, over: None }]).unwrap();
    rig.session.input(vec![LEFT_UP]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Left down", "move 5 0", "Left up"]);
    wait_until(|| !rig.controller.watching());

    // A click on a held button is its release.
    rig.session.input(vec![LEFT_DOWN, LEFT_CLICK, LEFT_UP]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Left down", "Left up"]);
}

#[test]
fn a_held_button_is_let_go_when_the_connection_ends() {
    let rig = rig();
    let mut input = rig.connect();
    input.input(vec![LEFT_DOWN, InputEvent::Button { button: MouseButton::Right, down: true }]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Left down", "Right down"]);
    drop(input);
    wait_until(|| rig.pc.input().len() == 2);
    assert_eq!(rig.pc.input(), ["Left up", "Right up"]);
    wait_until(|| !rig.controller.watching());
}

#[test]
fn a_held_button_is_let_go_when_the_phone_falls_silent() {
    let mut rig = short_silence(1200);
    rig.session.input(vec![LEFT_DOWN]).unwrap();
    // "Still here" once in a while keeps it held, well past the silence allowed.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(200));
        rig.session.input(Vec::new()).unwrap();
    }
    assert_eq!(rig.pc.input(), ["Left down"]);
    let silent = Instant::now();
    wait_until(|| rig.pc.input().len() == 2);
    assert!(silent.elapsed() >= Duration::from_millis(900), "not before the silence is over");
    assert_eq!(rig.pc.input(), ["Left down", "Left up"]);
    wait_until(|| !rig.controller.watching());
    // The phone comes back and can hold again.
    rig.session.input(vec![LEFT_DOWN]).unwrap();
    wait_until(|| rig.pc.input().len() == 4);
}

#[test]
fn a_held_button_is_let_go_when_the_phone_is_removed() {
    // As the app does it: the connections are cut and the controller is told.
    let rig_ = rig();
    let mut input = rig_.connect();
    input.input(vec![LEFT_DOWN]).unwrap();
    rig_.server.remove_phone(rig_.phone.fingerprint()).unwrap();
    rig_.controller.forget_phone(rig_.phone.fingerprint());
    wait_until(|| rig_.pc.input() == ["Left down", "Left up"]);

    // Telling the controller alone is enough too.
    let rig = rig();
    rig.controller.input(rig.phone.fingerprint(), 1, &[LEFT_DOWN]).unwrap();
    rig.controller.forget_phone(rig.phone.fingerprint());
    assert_eq!(rig.pc.input(), ["Left down", "Left up"]);
}

#[test]
fn a_held_button_is_let_go_when_tether_stops() {
    let pc = FakeMachine::default();
    let rig = rig();
    let other = controller(&pc, &rig.app, &rig.now, &rig.state_file);
    other.input(another_phone(), 1, &[LEFT_DOWN]).unwrap();
    assert!(other.watching());
    // The watching thread holds its own part, not the controller.
    drop(other);
    assert_eq!(pc.input(), ["Left down", "Left up"]);

    rig.controller.input(rig.phone.fingerprint(), 1, &[LEFT_DOWN]).unwrap();
    rig.controller.stop();
    assert_eq!(rig.pc.input(), ["Left down", "Left up"]);
    assert_eq!(rig.controller.input(rig.phone.fingerprint(), 1, &[LEFT_CLICK]), Err(CommandError::Unavailable));
    wait_until(|| !rig.controller.watching());
}

#[test]
fn a_newer_connection_lets_go_of_what_the_older_one_held() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    rig.controller.input(phone, 1, &[LEFT_DOWN]).unwrap();
    // Wi-Fi blipped: the phone is on a new connection and holds nothing.
    rig.controller.input(phone, 2, &[InputEvent::Move { dx: 1, dy: 0, over: None }]).unwrap();
    assert_eq!(rig.pc.input(), ["Left down", "Left up", "move 1 0"]);
    // The old connection ending later changes nothing on the new one.
    rig.controller.input(phone, 2, &[LEFT_DOWN]).unwrap();
    rig.controller.input_ended(phone, 1);
    assert_eq!(rig.pc.input().len(), 4);
    rig.controller.input_ended(phone, 2);
    assert_eq!(rig.pc.input().last().unwrap(), "Left up");
}

#[test]
fn run_as_administrator_means_no_mouse_or_keyboard() {
    let mut rig = rig();
    rig.app.admin.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(!rig.session.state().unwrap().input);
    let refused = rig.session.input(vec![LEFT_CLICK]).unwrap_err();
    assert_eq!(refused, LinkError::Command(CommandError::Unavailable));
    assert!(rig.pc.input().is_empty());
}

#[test]
fn a_phone_has_only_its_newest_wait() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    let controller = &rig.controller;
    std::thread::scope(|scope| {
        let started = Instant::now();
        let old = scope.spawn(move || controller.wait_ring(phone, 0, Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(200));
        // Asking without waiting leaves the waiting one alone.
        assert_eq!(controller.wait_ring(phone, 0, Duration::ZERO), Some(None));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!old.is_finished());
        assert_eq!(controller.wait_ring(phone, 0, Duration::from_millis(300)), Some(None));
        assert_eq!(old.join().unwrap(), Some(None));
        assert!(started.elapsed() < Duration::from_secs(10));
    });
}

#[test]
fn two_phones_share_the_one_mouse() {
    let rig = rig();
    let (one, two) = (another_phone(), another_phone());
    rig.controller.input(one, 1, &[LEFT_DOWN]).unwrap();
    rig.controller.input(two, 2, &[LEFT_DOWN]).unwrap();
    rig.controller.input(one, 1, &[LEFT_UP]).unwrap();
    assert_eq!(rig.pc.input(), ["Left down"], "the other still holds it");
    rig.controller.input_ended(two, 2);
    assert_eq!(rig.pc.input(), ["Left down", "Left up"]);
}

#[test]
fn left_means_the_primary_button_when_they_are_swapped() {
    let mut rig = rig();
    rig.pc.pc().swapped = true;
    rig.session.input(vec![LEFT_CLICK, InputEvent::Click { button: MouseButton::Right }, LEFT_DOWN]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Right click", "Left click", "Right down"]);
    // Swapped back meanwhile: the button that was pressed is the one let go.
    rig.pc.pc().swapped = false;
    rig.session.input(vec![LEFT_UP]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Right up"]);
}

#[test]
fn an_admin_window_in_front_is_told() {
    let mut rig = rig();
    rig.pc.pc().front = Some(Blocked::AdminWindow);
    for events in [vec![text("x")], vec![InputEvent::Move { dx: 1, dy: 1, over: None }], vec![LEFT_CLICK], Vec::new()] {
        assert_eq!(rig.session.input(events).unwrap(), Some(Blocked::AdminWindow));
    }
    // Sent all the same: Windows decides, and nothing is worked around.
    assert_eq!(rig.pc.take_input(), ["text x", "move 1 1", "Left click"]);
}

#[test]
fn an_admin_window_under_the_pointer_matters_for_clicks_only() {
    let mut rig = rig();
    rig.pc.pc().under_pointer = Some(Blocked::AdminWindow);
    for events in [vec![InputEvent::Move { dx: 1, dy: 1, over: None }], vec![text("x")], Vec::new()] {
        assert_eq!(rig.session.input(events).unwrap(), None);
    }
    for events in [vec![LEFT_CLICK], vec![LEFT_DOWN], vec![InputEvent::Scroll { dy: 120 }]] {
        assert_eq!(rig.session.input(events).unwrap(), Some(Blocked::AdminWindow));
        rig.session.input(vec![LEFT_UP]).unwrap();
    }
}

#[test]
fn nothing_is_typed_behind_the_lock_screen() {
    let mut rig = rig();
    rig.session.input(vec![LEFT_DOWN]).unwrap();
    rig.pc.take_input();
    rig.pc.pc().front = Some(Blocked::LockScreen);
    let events = vec![
        InputEvent::Move { dx: 1, dy: 1, over: None },
        InputEvent::Scroll { dy: 1 },
        InputEvent::Click { button: MouseButton::Right },
        InputEvent::Button { button: MouseButton::Right, down: true },
        InputEvent::Key { key: Key::Enter },
        text("secret"),
    ];
    assert_eq!(rig.session.input(events).unwrap(), Some(Blocked::LockScreen));
    assert!(rig.pc.take_input().is_empty());
    // Letting go is still tried, and once more when the lock screen is gone.
    assert_eq!(rig.session.input(vec![LEFT_UP]).unwrap(), Some(Blocked::LockScreen));
    assert_eq!(rig.pc.take_input(), ["Left up"]);
    assert!(rig.controller.watching(), "the release is not known to have arrived");
    rig.pc.pc().front = None;
    wait_until(|| !rig.controller.watching());
    assert_eq!(rig.pc.take_input(), ["Left up"]);
}

#[test]
fn a_release_windows_refused_is_sent_again() {
    // Long enough that the silence does not come first on a busy machine.
    let rig = short_silence(2000);
    let phone = rig.phone.fingerprint();
    rig.controller.input(phone, 1, &[LEFT_DOWN]).unwrap();
    rig.pc.pc().refuses_input = true;
    rig.controller.input_ended(phone, 1);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(rig.pc.input(), ["Left down"]);
    rig.pc.pc().refuses_input = false;
    wait_until(|| rig.pc.input() == ["Left down", "Left up"]);
    wait_until(|| !rig.controller.watching());
}

#[test]
fn input_windows_refuses_is_an_error() {
    let mut rig = rig();
    rig.pc.pc().refuses_input = true;
    assert_eq!(rig.session.input(vec![text("x")]).unwrap_err(), LinkError::Command(CommandError::Failed));
    assert_eq!(rig.session.input(vec![LEFT_DOWN]).unwrap_err(), LinkError::Command(CommandError::Failed));
    assert!(!rig.controller.watching(), "what was not pressed is not held");
    rig.pc.pc().front = Some(Blocked::AdminWindow);
    assert_eq!(rig.session.input(vec![text("x")]).unwrap(), Some(Blocked::AdminWindow));
}

#[test]
fn input_does_not_wait_for_a_reading_of_the_state() {
    let rig = rig();
    rig.pc.pc().volume_stuck = true;
    let controller = rig.controller.clone();
    let reading = std::thread::spawn(move || controller.state());
    std::thread::sleep(Duration::from_millis(50));
    let mut input = rig.connect();
    let started = Instant::now();
    input.input(vec![LEFT_CLICK]).unwrap();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(!reading.is_finished());
    rig.pc.pc().volume_stuck = false;
    reading.join().unwrap();
}

#[test]
fn the_pc_is_read_once_per_request_and_one_at_a_time() {
    let mut rig = rig();
    let stats = rig.session.stats().unwrap();
    assert_eq!((stats.cpu_percent, stats.disk_name.as_deref()), (Some(12), Some("C:")));
    assert_eq!(rig.pc.pc().reading, (0, 1));
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let controller = rig.controller.clone();
            std::thread::spawn(move || controller.stats())
        })
        .collect();
    let answered = readers.into_iter().filter_map(|r| r.join().unwrap()).count();
    assert_eq!(answered, 4, "nobody is turned away");
    assert_eq!(rig.pc.pc().reading, (0, 1), "never two together");
    // Those who asked during one share it: at most the first one's and one more.
    assert!((2..=3).contains(&rig.pc.pc().reads), "{} readings", rig.pc.pc().reads);
    // Asked after it, it is a new one.
    let before = rig.pc.pc().reads;
    rig.session.stats().unwrap();
    rig.session.stats().unwrap();
    assert_eq!(rig.pc.pc().reads, before + 2);

    // What cannot be right is left out.
    rig.pc.pc().stats = Stats {
        cpu_percent: Some(200),
        cpu_celsius: Some(-100),
        memory: Some(Usage { used: 2, total: 1 }),
        gpu_name: Some(String::new()),
        ..Stats::default()
    };
    let stats = rig.session.stats().unwrap();
    assert_eq!(stats, Stats { cpu_percent: Some(100), ..Stats::default() });
}

/// Waits for calls the way the phone does, on its own connection.
fn answering_phone(mut session: Session, calls: usize) -> std::thread::JoinHandle<Vec<u64>> {
    std::thread::spawn(move || {
        let mut rang = Vec::new();
        let mut seen = 0;
        while rang.len() < calls {
            if let Some(id) = session.wait(5, seen).unwrap() {
                rang.push(id);
                seen = id;
            }
        }
        // Asking again is what says the last call arrived.
        let _ = session.wait(1, seen);
        rang
    })
}

#[test]
fn a_call_reaches_a_waiting_phone_and_is_known_to() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    let waiting = answering_phone(rig.connect(), 2);
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..2 {
        let started = Instant::now();
        assert!(rig.controller.ring(phone));
        assert!(started.elapsed() < Duration::from_millis(1500), "told as soon as it is known");
    }
    let rang = waiting.join().unwrap();
    assert!(rang[1] > rang[0], "each call has its own, larger number");
}

#[test]
fn a_call_nobody_picks_up_still_waits_a_minute() {
    let mut rig = rig_built(FakeMachine::default(), |o| o.pickup_wait = Duration::from_millis(200));
    let phone = rig.phone.fingerprint();
    assert_eq!(rig.session.wait(0, 0).unwrap(), None);
    let started = Instant::now();
    assert!(!rig.controller.ring(phone));
    assert!(started.elapsed() >= Duration::from_millis(200));

    // It is in the phone's state, and in nobody else's.
    let id = rig.session.state().unwrap().ring.unwrap();
    assert_eq!(rig.controller.ringing(another_phone()), None);
    assert_eq!(rig.session.wait(0, 0).unwrap(), Some(id), "a phone that asks later still rings");
    assert_eq!(rig.session.wait(0, id - 1).unwrap(), Some(id));
    let started = Instant::now();
    assert_eq!(rig.session.wait(1, id).unwrap(), None, "it rings once");
    assert!(started.elapsed() >= Duration::from_millis(900));

    // The same moment twice still gives a new number.
    rig.controller.ring(phone);
    let next = rig.session.state().unwrap().ring.unwrap();
    assert!(next > id);

    rig.pass(59);
    assert_eq!(rig.session.state().unwrap().ring, Some(next));
    rig.pass(2);
    assert_eq!(rig.session.state().unwrap().ring, None);
    assert_eq!(rig.session.wait(0, 0).unwrap(), None);
}

#[test]
fn removing_a_phone_clears_its_call_and_wakes_its_waiting() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    let controller = rig.controller.clone();
    let waiting = std::thread::spawn(move || controller.wait_ring(phone, 0, Duration::from_secs(20)));
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    rig.controller.forget_phone(phone);
    assert_eq!(waiting.join().unwrap(), Some(None));
    assert!(started.elapsed() < Duration::from_secs(2));

    rig.controller.ring(phone);
    assert!(rig.controller.ringing(phone).is_some());
    rig.controller.forget_phone(phone);
    assert_eq!(rig.controller.ringing(phone), None);

    // Stopping wakes whoever waits, too.
    let controller: Arc<_> = rig.controller.clone();
    let waiting = std::thread::spawn(move || controller.wait_ring(phone, 0, Duration::from_secs(20)));
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    rig.controller.stop();
    assert_eq!(waiting.join().unwrap(), Some(None));
    assert!(started.elapsed() < Duration::from_secs(2));
}
