//! "Allow" for a new device is for the person at the PC: a phone that is paired already
//! must not be able to press it. Real phone sessions against the real controller and the
//! real question, with a pretend PC.

mod common;

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::*;
use std::net::Ipv4Addr;
use tether_control::approval::Approval;
use tether_control::{PadDriver, StartApp};
use tether_link::client::{self, LinkError, PadStream};
use tether_link::pad::PadState;
use tether_link::types::{InputEvent, InviteEnd, InviteNo, InviteNow, Key, Modifier, MouseButton, PadAsk, TouchPhase};
use tether_link::{Command, CommandError, Handler, Identity, PairCode};

const LEFT: InputEvent = InputEvent::Click { button: MouseButton::Left };
const LONG: Duration = Duration::from_secs(600);
const NO: CommandError = CommandError::Unavailable;

fn button(down: bool) -> InputEvent {
    InputEvent::Button { button: MouseButton::Left, down }
}

fn finger(phase: TouchPhase) -> InputEvent {
    InputEvent::Touch { id: 0, phase, x: 5, y: 5 }
}

fn key(key: Key) -> InputEvent {
    InputEvent::Key { key }
}

/// The page with the question. Its button "Allow" lies under the pointer.
struct Window {
    approval: Arc<Approval>,
    /// What had reached Windows when the question could first be seen.
    before: Arc<Mutex<Vec<String>>>,
    second: Option<JoinHandle<Result<(), LinkError>>>,
}

/// A second phone shows the code, and the question is on the screen.
fn second_phone_asks(rig: &Rig) -> Window {
    asks_as(rig, "Second")
}

fn asks_as(rig: &Rig, name: &'static str) -> Window {
    let (approval, before) = (Arc::new(Approval::default()), Arc::new(Mutex::default()));
    approval.open();
    let (asks, seen, pc) = (approval.clone(), Arc::clone(&before), rig.pc.clone());
    *rig.app.question.lock().unwrap() = Some(Arc::new(move |name: &str| {
        asks.ask(name, Duration::from_secs(20), || *seen.lock().unwrap() = pc.take_input())
    }));
    let code = rig.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
    let second = std::thread::spawn(move || client::pair(&Identity::generate().unwrap(), &code, name).map(|_| ()));
    wait_until(|| approval.question().is_some());
    Window { approval, before, second: Some(second) }
}

impl Window {
    /// What a page does with what Windows hands it: a press on the button is an answer.
    fn gets(&self, rig: &Rig) -> bool {
        let presses = ["Left click", "Left down", "touch 0 Down 5 5", "key Enter", "text  "];
        let pressed = rig.pc.take_input().iter().any(|did| presses.contains(&did.as_str()));
        pressed && self.presses_allow(rig)
    }
    /// The button is pressed, by whomever. Whether that counted.
    fn presses_allow(&self, rig: &Rig) -> bool {
        self.approval.question().is_some_and(|q| self.approval.answer(q.id, true, rig.controller.allow_in()))
    }
    fn says_no(&self) -> bool {
        self.approval.question().is_some_and(|q| self.approval.answer(q.id, false, LONG))
    }
    fn is_open(&self) -> bool {
        self.approval.question().is_some()
    }
    fn before(&self) -> Vec<String> {
        self.before.lock().unwrap().clone()
    }
    /// Whether the second phone is paired, once that is settled.
    fn paired(&mut self) -> bool {
        self.second.take().unwrap().join().unwrap().is_ok()
    }
}

#[test]
fn a_paired_phone_cannot_press_allow() {
    let ways: [(&str, Vec<InputEvent>); 6] = [
        ("a click", vec![LEFT]),
        ("a button pressed and let go", vec![button(true), button(false)]),
        ("a finger", vec![finger(TouchPhase::Down), finger(TouchPhase::Up)]),
        ("Tab and Enter", vec![key(Key::Tab), key(Key::Enter)]),
        ("the space bar", vec![key(Key::Tab), InputEvent::Text { text: " ".into() }]),
        ("a move first", vec![InputEvent::Move { dx: 9, dy: 9, over: Some(100) }, LEFT]),
    ];
    for (way, events) in ways {
        let mut rig = rig();
        let mut window = second_phone_asks(&rig);
        // The question can be answered at once: no phone has done anything before it.
        let sent = rig.session.input(events);
        assert!(!window.gets(&rig), "{way} of the paired phone let another one in");
        assert_eq!(sent.unwrap_err(), LinkError::Command(NO), "{way}");
        assert!(window.is_open(), "{way}");
        // The person at the PC still can, and the phone's mouse works again afterwards.
        assert!(window.presses_allow(&rig));
        assert!(window.paired());
        rig.session.input(vec![LEFT]).unwrap();
        assert_eq!(rig.pc.take_input(), ["Left click"], "{way}");
    }
}

/// The way a phone answers about a code of its own is no way to answer here.
#[test]
fn a_paired_phone_cannot_answer_a_question_of_the_pc() {
    let mut rig = rig();
    // Its own code is ended by the one at the PC, and it has the numbers of real questions.
    rig.session.invite().unwrap().unwrap();
    let mut window = second_phone_asks(&rig);
    let over = InviteNow::Over { why: InviteEnd::Replaced };
    let at_pc = window.approval.question().unwrap().id;
    for id in (0..50).chain([at_pc, u64::MAX]) {
        assert_eq!(rig.session.invite_answer(id, true).unwrap(), over);
    }
    // Nor does it get another code to try with, or see the question.
    assert_eq!(rig.session.invite().unwrap().unwrap_err(), InviteNo::Busy);
    assert_eq!(rig.session.invite_wait(0).unwrap(), over);
    assert!(window.is_open());
    assert!(window.says_no());
    assert!(!window.paired());
    assert_eq!(names(&rig), ["Phone"]);
}

/// And the other way round: what a phone is asked never comes up at the PC.
#[test]
fn a_question_on_a_phone_is_not_asked_at_the_pc() {
    let mut rig = rig();
    assert_eq!(rig.session.state().unwrap().invite, Some(true));
    let asked = rig.app.becomes.lock().unwrap().len();
    let (code, _) = rig.session.invite().unwrap().unwrap();
    assert_eq!(code.addresses, [Ipv4Addr::new(192, 168, 1, 10)], "the PC at home");
    let here = PairCode { addresses: vec![Ipv4Addr::LOCALHOST], ..code }.to_text();
    let second = std::thread::spawn(move || client::pair(&Identity::generate().unwrap(), &here, "Tablet"));
    let now = rig.session.invite_wait(10).unwrap();
    let InviteNow::Asks { id, .. } = now else { panic!("{now:?}") };
    // The phone's mouse goes on working: nothing it does there answers this one.
    rig.session.input(vec![LEFT]).unwrap();
    assert_eq!(rig.session.invite_answer(id, true).unwrap(), InviteNow::Added { name: "Tablet".into() });
    second.join().unwrap().unwrap();
    assert_eq!(rig.app.becomes.lock().unwrap().len(), asked);
    assert_eq!(names(&rig), ["Phone", "Tablet"]);
}

fn names(rig: &Rig) -> Vec<String> {
    rig.store.lock().unwrap().phones().iter().map(|p| p.name.clone()).collect()
}

/// The same question, with the words that this one gets another name.
#[test]
fn a_paired_phone_cannot_press_allow_for_one_of_the_same_name() {
    // The wait after a phone has used the PC is another test.
    let mut rig = rig_built(FakeMachine::default(), |o| o.allow_after = Duration::ZERO);
    let first = names(&rig).remove(0);
    let name: &'static str = Box::leak(first.clone().into_boxed_str());
    rig.session.input(vec![button(true)]).unwrap();
    let mut window = asks_as(&rig, name);
    assert_eq!(rig.app.becomes.lock().unwrap().last(), Some(&Some(format!("{first} 2"))));
    assert!(window.before().contains(&"Left up".to_string()), "{:?}", window.before());
    for events in [vec![LEFT], vec![key(Key::Tab), key(Key::Enter)], vec![finger(TouchPhase::Down)]] {
        let sent = rig.session.input(events);
        assert!(!window.gets(&rig), "a paired phone let another one in");
        assert_eq!(sent.unwrap_err(), LinkError::Command(NO));
    }
    assert!(window.presses_allow(&rig), "the person can");
    assert!(window.paired());
    assert_eq!(names(&rig), [first.clone(), format!("{first} 2")]);
}

#[test]
fn allow_waits_for_one_of_the_same_name_as_well() {
    let mut rig = rig_that_waits(|_| {});
    let name: &'static str = Box::leak(names(&rig).remove(0).into_boxed_str());
    rig.session.input(vec![LEFT]).unwrap();
    let mut window = asks_as(&rig, name);
    assert!(rig.app.becomes.lock().unwrap().last().unwrap().is_some());
    assert!(!rig.controller.allow_in().is_zero());
    assert!(!window.presses_allow(&rig) && window.is_open());
    assert!(window.says_no());
    assert!(!window.paired());
}

#[test]
fn what_a_phone_holds_is_let_go_before_the_question_can_be_seen() {
    let mut rig = rig();
    let tablet = Identity::generate().unwrap().fingerprint();
    rig.session.input(vec![button(true), finger(TouchPhase::Down)]).unwrap();
    rig.controller.input(tablet, 9, &[InputEvent::Hold { modifier: Modifier::Ctrl, down: true }]).unwrap();
    let mut window = second_phone_asks(&rig);
    let before = window.before();
    for up in ["Left up", "touch 0 Up 5 5", "Ctrl up"] {
        assert!(before.iter().any(|did| did == up), "{up}: {before:?}");
    }
    // Neither the phone's release nor its end lets go of it on the window.
    let _ = rig.session.input(vec![button(false), finger(TouchPhase::Up)]);
    rig.controller.input_ended(tablet, 9);
    std::thread::sleep(Duration::from_millis(100));
    assert!(rig.pc.take_input().is_empty());
    assert!(!rig.controller.watching(), "nothing is held");
    assert!(window.says_no());
    assert!(!window.paired());
}

#[test]
fn a_move_on_its_way_stops_when_the_question_comes() {
    let mut rig = rig();
    rig.session.input(vec![InputEvent::Move { dx: 4000, dy: 0, over: Some(200) }]).unwrap();
    let window = second_phone_asks(&rig);
    std::thread::sleep(Duration::from_millis(100));
    assert!(rig.pc.take_input().is_empty(), "the pointer still moves");
    assert!(!rig.controller.gliding());
    assert!(window.says_no());
}

#[test]
fn a_gamepad_presses_nothing_while_the_question_is_open() {
    const A: PadState = PadState { buttons: 0x1000, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 };
    let pc = FakeMachine::default();
    pc.pc().pad_driver = PadDriver::Ready;
    let rig = rig_with(pc);
    let mut pad = rig.connect().pad(PadAsk::default()).unwrap().unwrap();
    let send = |pad: &mut PadStream| {
        pad.send(&A).unwrap();
        while pad.answers().unwrap() > 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let given = || std::mem::take(&mut rig.pc.pc().pad);
    send(&mut pad);
    assert_eq!(given(), ["in", "A"]);
    let mut window = second_phone_asks(&rig);
    assert_eq!(given(), ["none"]);
    send(&mut pad);
    assert!(given().is_empty(), "a program can make a click of it");
    assert!(rig.controller.pad_holds().0, "the game keeps its controller");
    assert!(window.says_no());
    assert!(!window.paired());
    send(&mut pad);
    assert_eq!(given(), ["A"]);
}

#[test]
fn no_app_is_opened_while_the_question_is_open() {
    let pc = FakeMachine::default();
    pc.pc().start_menu = Some(vec![StartApp { key: "Paint".into(), name: "Paint".into(), ..StartApp::default() }]);
    let mut rig = rig_with(pc);
    let id = rig.session.apps(0).unwrap().unwrap().apps[0].id.clone();
    let mut window = second_phone_asks(&rig);
    let open = Command::OpenApp { id };
    assert_eq!(rig.refused(open.clone()), NO);
    assert_eq!(rig.controller.run(&open), Err(NO), "nor by Claude, who has the same way in");
    assert!(!rig.pc.pc().shell.iter().any(|did| did.starts_with("open")));
    assert!(window.says_no());
    assert!(!window.paired());
    rig.session.run(open).unwrap();
}

/// A PC on which "Allow" waits so long that no test sees the end of it.
fn rig_that_waits(change: impl FnOnce(&mut Pc)) -> Rig {
    let pc = FakeMachine::default();
    change(&mut pc.pc());
    rig_built(pc, |o| o.allow_after = LONG)
}

#[test]
fn a_phone_that_only_looks_does_not_make_the_person_wait() {
    let mut rig = rig_that_waits(|pc| pc.pad_driver = PadDriver::Ready);
    rig.session.input(Vec::new()).unwrap();
    rig.session.run(Command::SetVolume { percent: 20 }).unwrap();
    let mut pad = rig.connect().pad(PadAsk::default()).unwrap().unwrap();
    pad.send(&PadState::default()).unwrap();
    while pad.answers().unwrap() > 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut window = second_phone_asks(&rig);
    assert_eq!(rig.controller.allow_in(), Duration::ZERO);
    assert!(window.presses_allow(&rig));
    assert!(window.paired());
}

#[test]
fn allow_does_not_count_soon_after_a_phone_has_used_the_pc() {
    type Use = fn(&mut Rig);
    let uses: [(&str, Use); 4] = [
        ("the mouse", |rig| {
            rig.session.input(vec![InputEvent::Move { dx: 1, dy: 1, over: None }]).unwrap();
        }),
        ("the keyboard", |rig| {
            rig.session.input(vec![key(Key::A)]).unwrap();
        }),
        ("the gamepad", |rig| {
            let mut pad = rig.connect().pad(PadAsk::default()).unwrap().unwrap();
            pad.send(&PadState { lx: 9000, ..PadState::default() }).unwrap();
            wait_until(|| rig.pc.pc().pad.len() == 2);
        }),
        ("an app", |rig| {
            let id = rig.session.apps(0).unwrap().unwrap().apps[0].id.clone();
            rig.session.run(Command::OpenApp { id }).unwrap();
        }),
    ];
    for (what, uses) in uses {
        let mut rig = rig_that_waits(|pc| {
            pc.pad_driver = PadDriver::Ready;
            pc.start_menu = Some(vec![StartApp { key: "Paint".into(), name: "Paint".into(), ..StartApp::default() }]);
        });
        uses(&mut rig);
        let mut window = second_phone_asks(&rig);
        assert!(!rig.controller.allow_in().is_zero(), "{what}");
        assert!(!window.presses_allow(&rig), "{what}");
        assert!(window.is_open(), "{what}: a press too soon does not end the question");
        assert!(window.says_no(), "{what}");
        assert!(!window.paired());
    }
}

#[test]
fn what_was_held_until_the_question_counts_from_then() {
    let mut rig = rig_that_waits(|_| {});
    rig.session.input(vec![button(true)]).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let asked = Instant::now();
    let window = second_phone_asks(&rig);
    assert!(rig.controller.allow_in() + asked.elapsed() >= LONG);
    assert!(window.says_no());
}

#[test]
fn a_phone_that_never_stops_moving_the_mouse_cannot_keep_allow_shut() {
    let mut rig = rig_built(FakeMachine::default(), |o| o.allow_after = Duration::from_millis(300));
    let step = || vec![InputEvent::Move { dx: 1, dy: 1, over: None }];
    rig.session.input(step()).unwrap();
    let mut window = second_phone_asks(&rig);
    let start = Instant::now();
    while !window.presses_allow(&rig) {
        assert!(start.elapsed() < Duration::from_secs(5), "the person is locked out");
        let _ = rig.session.input(step());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(window.paired());
}
