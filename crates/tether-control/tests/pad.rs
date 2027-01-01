//! The gamepad: a real phone session against the real controller, with a pretend
//! controller that only writes down what it was given.

mod common;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use common::*;
use tether_control::PadDriver;
use tether_link::client::{LinkError, PadSent, PadStream};
use tether_link::pad::{PadSeat, PadState, LEAVE, LOCKED};
use tether_link::types::{Blocked, InputEvent, MouseButton, PadAsk, PadNo};
use tether_link::{Fingerprint, Handler, Identity, Session};

fn ready() -> FakeMachine {
    let pc = FakeMachine::default();
    pc.pc().pad_driver = PadDriver::Ready;
    pc
}

/// With a short time for the phone to come back.
fn rig_grace(grace: u64) -> Rig {
    rig_built(ready(), |o| o.pad_grace = Duration::from_millis(grace))
}

const A: PadState = PadState { buttons: 0x1000, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 };
const B: PadState = PadState { buttons: 0x2000, ..A };
const NONE: PadState = PadState { buttons: 0, ..A };

fn start(session: Session) -> Result<PadStream, PadNo> {
    session.pad(PadAsk::default()).unwrap()
}

impl Rig {
    fn pad(&self) -> PadStream {
        start(self.connect()).unwrap()
    }
    /// A seat without a link, as the link would hold it.
    fn seat(&self, phone: Fingerprint, connection: u64) -> Result<Box<dyn PadSeat>, PadNo> {
        self.controller.pad(phone, connection, &PadAsk::default(), &|step| {
            step();
            true
        })
    }
    /// What the controller was given since the last look, without what says the same again.
    fn given(&self) -> Vec<String> {
        let mut all = std::mem::take(&mut self.pc.pc().pad);
        all.dedup();
        all
    }
}

fn phone() -> Fingerprint {
    Identity::generate().unwrap().fingerprint()
}

/// Until the PC has answered everything.
fn send(pad: &mut PadStream, state: PadState) -> PadSent {
    let mut sent = pad.send(&state).unwrap();
    wait_until_mut(|| {
        let left = pad.answers().unwrap();
        left == 0
    });
    sent.unanswered = 0;
    sent
}

fn wait_until_mut(mut what: impl FnMut() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn nothing_happens_before_a_phone_asks() {
    let mut rig = rig_with(ready());
    assert!(rig.session.state().unwrap().gamepad);
    rig.session.input(Vec::new()).unwrap();
    assert_eq!(rig.pc.pc().driver_asks, 0, "the state does not look at the driver");
    assert!(rig.given().is_empty());
    assert_eq!(rig.controller.pad_holds(), (false, false));
}

#[test]
fn the_state_goes_with_the_mouse_and_keyboard() {
    let mut rig = rig_with(ready());
    rig.app.admin.store(true, Ordering::SeqCst);
    assert!(!rig.session.state().unwrap().gamepad);
    assert_eq!(start(rig.connect()).err(), Some(PadNo::NotAllowed));
    rig.app.admin.store(false, Ordering::SeqCst);
    rig.pc.pc().can_input = false;
    assert!(!rig.session.state().unwrap().gamepad);
    assert_eq!(start(rig.connect()).err(), Some(PadNo::NotAllowed));
    assert_eq!(rig.pc.pc().driver_asks, 0);
    assert_eq!(*rig.app.refused.lock().unwrap(), [PadNo::NotAllowed, PadNo::NotAllowed]);
}

#[test]
fn a_game_sees_what_is_pressed_and_shakes_the_phone() {
    let rig = rig_with(ready());
    let mut pad = rig.pad();
    let state = PadState { buttons: 0xf7ff, lt: 1, rt: 255, lx: i16::MIN, ly: i16::MAX, rx: 0, ry: -5 };
    send(&mut pad, state);
    rig.pc.pc().rumble = (200, 30);
    send(&mut pad, NONE);
    let sent = send(&mut pad, NONE);
    assert_eq!((sent.large, sent.small, sent.flags), (200, 30, 0));
    assert_eq!(rig.given(), ["in".to_string(), format!("{state:?}"), "none".into()]);
    assert_eq!(rig.controller.pad_holds(), (true, false), "and no thread stands for it");
}

#[test]
fn each_state_of_the_driver_has_its_answer_and_the_app_hears_it() {
    let rig = rig_with(ready());
    let mut told = Vec::new();
    for (driver, why) in
        [(PadDriver::Missing, PadNo::NoDriver), (PadDriver::Off, PadNo::DriverOff), (PadDriver::Old, PadNo::DriverOld)]
    {
        rig.pc.pc().pad_driver = driver;
        assert_eq!(start(rig.connect()).err(), Some(why));
        told.push(why);
    }
    rig.pc.pc().pad_driver = PadDriver::Ready;
    rig.pc.pc().plug_fails = Some(PadNo::Failed);
    assert_eq!(start(rig.connect()).err(), Some(PadNo::Failed));
    told.push(PadNo::Failed);
    assert_eq!(*rig.app.refused.lock().unwrap(), told);
    assert!(rig.given().is_empty());
    assert_eq!(rig.controller.pad_holds(), (false, false));
}

#[test]
fn closing_the_page_takes_it_out_at_once() {
    let rig = rig_with(ready());
    let mut pad = rig.pad();
    send(&mut pad, A);
    pad.send(&PadState { buttons: LEAVE | 0x1000, ..NONE }).unwrap();
    wait_until(|| !rig.controller.pad_holds().0);
    assert_eq!(rig.given(), ["in", "A", "none", "out"]);
    drop(pad);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.controller.pad_holds(), (false, false));
}

#[test]
fn half_a_second_of_silence_lets_go_and_no_more() {
    let rig = rig_with(ready());
    let mut pad = rig.pad();
    send(&mut pad, A);
    let start = Instant::now();
    wait_until(|| rig.pc.pc().pad.last().is_some_and(|l| l == "none"));
    assert!((Duration::from_millis(440)..Duration::from_millis(800)).contains(&start.elapsed()));
    send(&mut pad, B);
    assert_eq!(rig.given(), ["in", "A", "none", "B"]);
}

#[test]
fn a_locked_pc_lets_go_says_so_and_is_asked_twice_a_second() {
    let rig = rig_with(ready());
    let mut pad = rig.pad();
    send(&mut pad, A);
    rig.pc.pc().front = Some(Blocked::LockScreen);
    rig.pc.pc().looks.clear();
    let start = Instant::now();
    let mut flags = 0;
    while start.elapsed() < Duration::from_millis(1600) {
        flags = send(&mut pad, A).flags;
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(flags, LOCKED);
    let looks = rig.pc.pc().looks.len();
    assert!((2..=4).contains(&looks), "{looks}");
    assert_eq!(rig.given(), ["in", "A", "none"]);
    // An administrator window does not stop a game, only the lock screen does.
    rig.pc.pc().front = Some(Blocked::AdminWindow);
    std::thread::sleep(Duration::from_millis(510));
    send(&mut pad, A);
    assert_eq!(send(&mut pad, A).flags, 0);
    assert_eq!(rig.given(), ["A"]);
}

/// Also what the game asked meanwhile is over by then.
#[test]
fn a_locked_pc_does_not_shake_the_phone_until_the_game_asks_again() {
    let rig = rig_with(ready());
    let mut seat = rig.seat(phone(), 5).unwrap();
    let mut shakes = || seat.set(&NONE).map(|r| (r.large, r.small, r.flags)).unwrap();
    rig.pc.pc().rumble = (200, 30);
    assert_eq!(shakes(), (200, 30, 0));
    // Longer than an answer about the lock counts.
    let look_again = || std::thread::sleep(Duration::from_millis(510));
    rig.pc.pc().front = Some(Blocked::LockScreen);
    look_again();
    assert_eq!(shakes(), (0, 0, LOCKED));
    rig.pc.pc().rumble = (90, 0);
    assert_eq!(shakes(), (0, 0, LOCKED));
    rig.pc.pc().front = None;
    look_again();
    assert_eq!(shakes(), (0, 0, 0));
    rig.pc.pc().rumble = (90, 0);
    assert_eq!(shakes(), (90, 0, 0));
}

#[test]
fn a_lost_link_lets_go_and_keeps_it_in_for_a_while() {
    let rig = rig_grace(600);
    let mut pad = rig.pad();
    send(&mut pad, A);
    let start = Instant::now();
    drop(pad);
    wait_until(|| rig.controller.pad_holds() == (true, true));
    assert_eq!(rig.given(), ["in", "A", "none"]);
    assert!(start.elapsed() < Duration::from_millis(300), "let go at once");
    wait_until(|| rig.controller.pad_holds() == (false, false));
    assert!((Duration::from_millis(550)..Duration::from_millis(900)).contains(&start.elapsed()));
    assert_eq!(rig.given(), ["out"]);
}

#[test]
fn the_same_phone_back_at_the_last_moment_keeps_it() {
    let rig = rig_grace(1000);
    let mut pad = rig.pad();
    send(&mut pad, A);
    let lost = Instant::now();
    drop(pad);
    wait_until(|| rig.controller.pad_holds() == (true, true));
    let session = rig.connect();
    std::thread::sleep(Duration::from_millis(900).saturating_sub(lost.elapsed()));
    let mut pad = start(session).unwrap();
    // The thread that waited is not needed any more.
    wait_until(|| rig.controller.pad_holds() == (true, false));
    while lost.elapsed() < Duration::from_millis(1400) {
        send(&mut pad, B);
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(rig.given(), ["in", "A", "none", "B"], "never out, and in only once");
    // Lost again, it has its whole time again.
    let lost = Instant::now();
    drop(pad);
    wait_until(|| !rig.controller.pad_holds().0);
    assert!(lost.elapsed() > Duration::from_millis(900));
}

#[test]
fn a_second_phone_hears_taken_while_it_is_used_and_while_it_waits() {
    let rig = rig_grace(500);
    let (one, two) = (phone(), phone());
    let mut seat = rig.seat(one, 5).unwrap();
    seat.set(&A).unwrap();
    assert_eq!(rig.seat(two, 6).err(), Some(PadNo::Taken));
    drop(seat);
    assert_eq!(rig.controller.pad_holds(), (true, true));
    assert_eq!(rig.seat(two, 7).err(), Some(PadNo::Taken));
    assert_eq!(rig.given(), ["in", "A", "none"]);
    wait_until(|| !rig.controller.pad_holds().0);
    // Then it is the other's turn.
    rig.seat(two, 8).unwrap().set(&B).unwrap();
    assert_eq!(rig.given(), ["out", "in", "B", "none"]);
}

#[test]
fn what_an_older_connection_still_sends_never_gets_in() {
    let rig = rig_with(ready());
    let me = phone();
    let mut old = rig.seat(me, 5).unwrap();
    old.set(&A).unwrap();
    let mut new = rig.seat(me, 6).unwrap();
    assert_eq!(rig.given(), ["in", "A", "none"], "taken over with nothing pressed");
    new.set(&B).unwrap();
    assert_eq!(old.set(&A).err(), Some(PadNo::Taken));
    assert_eq!(old.quiet().err(), Some(PadNo::Taken));
    // Nor does its end let go or take out anything.
    old.leave();
    assert_eq!(rig.given(), ["B"]);
    // An older question that arrives late takes nothing either.
    assert_eq!(rig.seat(me, 5).err(), Some(PadNo::Taken));
    new.set(&B).unwrap();
    drop(new);
    // With nobody on it, any connection of the phone will do.
    rig.seat(me, 5).unwrap().leave();
    assert_eq!(rig.given(), ["B", "none", "out"]);
}

#[test]
fn two_connections_at_once_never_mix() {
    let rig = rig_with(ready());
    let me = phone();
    let mut old = rig.seat(me, 1).unwrap();
    let writing = std::thread::spawn(move || {
        let start = Instant::now();
        while old.set(&A).is_ok() {
            assert!(start.elapsed() < Duration::from_secs(5));
        }
    });
    std::thread::sleep(Duration::from_millis(30));
    let mut new = rig.seat(me, 2).unwrap();
    for _ in 0..200 {
        new.set(&B).unwrap();
    }
    writing.join().unwrap();
    assert_eq!(rig.given(), ["in", "A", "none", "B"]);
}

#[test]
fn a_removed_phone_is_out_while_it_plays_and_while_it_is_waited_for() {
    let rig = rig_with(ready());
    let me = rig.phone.fingerprint();
    let mut pad = rig.pad();
    send(&mut pad, A);
    // As the app does it.
    rig.server.remove_phone(me).unwrap();
    rig.controller.forget_phone(me);
    assert_eq!(rig.given(), ["in", "A", "none", "out"]);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(rig.controller.pad_holds(), (false, false), "and nobody waits for it");

    let me = phone();
    drop(rig.seat(me, 90).unwrap());
    assert_eq!(rig.controller.pad_holds(), (true, true));
    rig.controller.forget_phone(phone());
    assert_eq!(rig.controller.pad_holds(), (true, true), "another phone is not this one");
    rig.controller.forget_phone(me);
    assert_eq!(rig.given(), ["in", "out"]);
    wait_until(|| rig.controller.pad_holds() == (false, false));
}

/// A phone that has asked for a controller, which takes until [`Rig::up`] to come up.
fn plugging(grace: u64) -> (Rig, Asking) {
    let rig = rig_grace(grace);
    rig.pc.pc().plug_held = true;
    let asking = ask(rig.connect());
    wait_until(|| rig.pc.pc().plugs == 1);
    (rig, asking)
}

impl Rig {
    fn up(&self) {
        self.pc.pc().plug_held = false;
    }
    /// `what` must be over while the controller is still not there.
    fn at_once<T>(&self, what: impl FnOnce() -> T) -> T {
        let done = what();
        assert!(self.pc.pc().pad.is_empty(), "it waited for the controller");
        done
    }
    /// Another connection asks, and is the one the controller is for.
    fn newer(&self) -> Asking {
        let before = self.controller.pad_awaited();
        assert!(before.is_some());
        let newer = ask(self.connect());
        wait_until(|| self.controller.pad_awaited() > before);
        newer
    }
}

type Asking = std::thread::JoinHandle<Result<Result<PadStream, PadNo>, LinkError>>;

fn ask(session: Session) -> Asking {
    std::thread::spawn(move || session.pad(PadAsk::default()))
}

#[test]
fn removed_while_it_is_being_plugged_in() {
    let (rig, asking) = plugging(10_000);
    let me = rig.phone.fingerprint();
    rig.at_once(|| {
        rig.server.remove_phone(me).unwrap();
        rig.controller.forget_phone(me);
    });
    // Until it is out again, a second controller would be the second player of a game.
    assert_eq!(rig.at_once(|| rig.seat(phone(), 90).err()), Some(PadNo::Taken));
    rig.up();
    assert!(!matches!(asking.join().unwrap(), Ok(Ok(_))));
    wait_until(|| rig.pc.pc().pad.len() == 2);
    assert_eq!(rig.given(), ["in", "out"]);
    assert_eq!(rig.controller.pad_holds(), (false, false));
    wait_until(|| rig.seat(phone(), 91).is_ok());
}

/// It hears at once that it gets nothing, not that another phone has it.
#[test]
fn removed_while_a_second_connection_waits() {
    let (rig, asking) = plugging(10_000);
    let me = rig.phone.fingerprint();
    std::thread::scope(|s| {
        let newer = s.spawn(|| rig.seat(me, u64::MAX).err());
        wait_until(|| rig.controller.pad_awaited() == Some(u64::MAX));
        rig.server.remove_phone(me).unwrap();
        rig.controller.forget_phone(me);
        assert_eq!(rig.at_once(|| newer.join().unwrap()), Some(PadNo::NotAllowed));
    });
    rig.up();
    assert!(!matches!(asking.join().unwrap(), Ok(Ok(_))));
    wait_until(|| rig.pc.pc().pad.len() == 2);
    assert_eq!(rig.given(), ["in", "out"]);
    assert_eq!(rig.controller.pad_holds(), (false, false));
}

/// The phone says nothing more, and the disk is busy: that is not to keep a button down.
#[test]
fn what_a_removed_phone_holds_is_let_go_before_the_disk_is_done() {
    let rig = rig_with(ready());
    let mut pad = rig.pad();
    send(&mut pad, A);
    let mut mouse = rig.connect();
    mouse.input(vec![InputEvent::Button { button: MouseButton::Left, down: true }]).unwrap();
    let (free, busy) = std::sync::mpsc::channel::<()>();
    let busy = std::sync::Mutex::new(busy);
    rig.store.lock().unwrap().on_write(move || {
        let _ = busy.lock().unwrap().recv_timeout(Duration::from_secs(10));
        Ok(())
    });
    std::thread::scope(|s| {
        let removing = s.spawn(|| rig.server.remove_phone(rig.phone.fingerprint()));
        wait_until(|| rig.controller.pad_holds() == (false, false));
        wait_until(|| rig.pc.input() == ["Left down", "Left up"]);
        assert!(!removing.is_finished(), "and it is not written yet");
        free.send(()).unwrap();
        assert!(removing.join().unwrap().unwrap());
    });
    assert_eq!(rig.given(), ["in", "A", "none", "out"]);
}

/// What it asked for before the removal does not come back with the new pairing.
#[test]
fn removed_and_paired_again_while_it_is_being_plugged_in() {
    let (rig, asking) = plugging(10_000);
    let me = rig.phone.fingerprint();
    rig.server.remove_phone(me).unwrap();
    rig.controller.forget_phone(me);
    let code = rig.server.open_pairing(vec![std::net::Ipv4Addr::LOCALHOST]).unwrap();
    tether_link::client::pair(&rig.phone, &code.to_text(), "Phone").unwrap();
    rig.at_once(|| ());
    rig.up();
    drop(asking.join().unwrap());
    wait_until(|| rig.controller.pad_awaited().is_none());
    assert_eq!(rig.given(), ["in", "out"]);
    assert_eq!(rig.controller.pad_holds(), (false, false));
}

/// The server's list alone is enough: a phone that is not on it is not seated.
#[test]
fn no_longer_paired_when_it_is_plugged_in() {
    let rig = rig_with(ready());
    let asked = std::cell::Cell::new(0);
    let seat = rig.controller.pad(phone(), 90, &PadAsk::default(), &|step| {
        let still = asked.replace(asked.get() + 1) == 0;
        if still {
            step();
        }
        still
    });
    assert_eq!(seat.err(), Some(PadNo::NotAllowed));
    assert_eq!(rig.given(), ["in", "out"]);
    assert_eq!(rig.controller.pad_holds(), (false, false));
}

#[test]
fn the_right_taken_away_while_it_is_being_plugged_in() {
    let (rig, asking) = plugging(10_000);
    rig.app.admin.store(true, Ordering::SeqCst);
    rig.up();
    assert_eq!(asking.join().unwrap().unwrap().err(), Some(PadNo::NotAllowed));
    assert_eq!(rig.given(), ["in", "out"]);
    assert_eq!(*rig.app.refused.lock().unwrap(), [PadNo::NotAllowed]);
}

#[test]
fn stopped_while_it_is_being_plugged_in() {
    let (rig, asking) = plugging(10_000);
    // Another connection waits for the same controller.
    let newer = rig.newer();
    rig.at_once(|| rig.controller.stop());
    assert_eq!(rig.at_once(|| newer.join().unwrap()).unwrap().err(), Some(PadNo::Failed), "nobody waits on");
    assert_eq!(rig.seat(phone(), 90).err(), Some(PadNo::Failed));
    rig.up();
    assert_eq!(asking.join().unwrap().unwrap().err(), Some(PadNo::Failed));
    assert_eq!(rig.given(), ["in", "out"]);
    assert_eq!(rig.controller.pad_holds(), (false, false));
}

#[test]
fn a_second_phone_hears_taken_while_the_first_is_being_plugged_in() {
    let (rig, asking) = plugging(10_000);
    assert_eq!(rig.at_once(|| rig.seat(phone(), 90).err()), Some(PadNo::Taken));
    rig.up();
    let mut pad = asking.join().unwrap().unwrap().unwrap();
    send(&mut pad, A);
    assert_eq!(rig.given(), ["in", "A"]);
}

#[test]
fn a_newer_connection_gets_what_the_older_one_had_plugged_in() {
    let (rig, asking) = plugging(10_000);
    let newer = rig.newer();
    // One that is older than both has lost its turn already.
    assert_eq!(rig.at_once(|| rig.seat(rig.phone.fingerprint(), 0).err()), Some(PadNo::Taken));
    rig.up();
    let mut pad = newer.join().unwrap().unwrap().unwrap();
    assert_eq!(asking.join().unwrap().unwrap().err(), Some(PadNo::Taken));
    send(&mut pad, B);
    assert_eq!(rig.given(), ["in", "B"], "one controller, and never out");
    assert_eq!(rig.pc.pc().plugs, 1);
}

#[test]
fn a_newer_connection_hears_why_it_could_not_be_plugged_in() {
    let (rig, asking) = plugging(10_000);
    rig.pc.pc().plug_fails = Some(PadNo::DriverOff);
    let newer = rig.newer();
    rig.up();
    assert_eq!(newer.join().unwrap().unwrap().err(), Some(PadNo::DriverOff));
    assert_eq!(asking.join().unwrap().unwrap().err(), Some(PadNo::DriverOff));
    assert_eq!(rig.pc.pc().plugs, 1, "it is not tried a second time");
    // Nor is anything left of it that would stand in the way.
    rig.pc.pc().plug_fails = None;
    rig.pad();
}

#[test]
fn the_link_lost_while_it_is_being_plugged_in() {
    let rig = rig_grace(500);
    rig.pc.pc().plug_held = true;
    let session = rig.connect();
    let closer = session.closer().unwrap();
    let asking = ask(session);
    wait_until(|| rig.pc.pc().plugs == 1);
    closer.close();
    rig.up();
    drop(asking.join().unwrap());
    // It comes in for a phone that may be back in a moment, and goes out as for any other.
    wait_until(|| rig.controller.pad_holds() == (true, true));
    wait_until(|| rig.controller.pad_holds() == (false, false));
    assert_eq!(rig.given(), ["in", "out"]);
}

#[test]
fn another_phones_mouse_works_while_one_is_being_plugged_in() {
    let (rig, asking) = plugging(10_000);
    let other = Identity::generate().unwrap();
    let code = rig.server.open_pairing(vec![std::net::Ipv4Addr::LOCALHOST]).unwrap();
    let record = tether_link::client::pair(&other, &code.to_text(), "Other").unwrap();
    let mut session = Session::open(&other, &record).unwrap();
    rig.at_once(|| session.input(Vec::new()).unwrap());
    // Whoever removes the first phone does not stand in the way either.
    std::thread::scope(|s| {
        s.spawn(|| rig.server.remove_phone(rig.phone.fingerprint()).unwrap());
        std::thread::sleep(Duration::from_millis(50));
        rig.at_once(|| session.input(Vec::new()).unwrap());
    });
    rig.up();
    let _ = asking.join().unwrap();
}

#[test]
fn stopping_takes_it_out_and_lets_none_in() {
    let rig = rig_with(ready());
    let mut pad = rig.pad();
    send(&mut pad, A);
    rig.controller.stop();
    assert_eq!(rig.given(), ["in", "A", "none", "out"]);
    assert_eq!(rig.seat(phone(), 90).err(), Some(PadNo::Failed));

    let rig = rig_with(ready());
    drop(rig.seat(phone(), 90).unwrap());
    assert_eq!(rig.controller.pad_holds(), (true, true));
    rig.controller.stop();
    assert_eq!(rig.given(), ["in", "out"]);
    wait_until(|| rig.controller.pad_holds() == (false, false));
}

#[test]
fn the_right_taken_away_takes_it_out_whatever_the_phone_does() {
    let rig = rig_with(ready());
    let bar = |on| rig.app.admin.store(on, Ordering::SeqCst);
    // While it plays.
    let mut pad = rig.pad();
    send(&mut pad, A);
    bar(true);
    let _ = pad.send(&A);
    wait_until(|| rig.controller.pad_holds() == (false, false));
    assert_eq!(rig.given(), ["in", "A", "none", "out"]);
    // While it is silent.
    bar(false);
    let mut pad = rig.pad();
    send(&mut pad, A);
    bar(true);
    wait_until(|| rig.controller.pad_holds() == (false, false));
    assert_eq!(rig.given(), ["in", "A", "none", "out"]);
    // While it is waited for.
    bar(false);
    let mut pad = rig.pad();
    send(&mut pad, A);
    drop(pad);
    wait_until(|| rig.controller.pad_holds() == (true, true));
    bar(true);
    wait_until(|| rig.controller.pad_holds() == (false, false));
    assert_eq!(rig.given(), ["in", "A", "none", "out"]);
}

#[test]
fn a_refused_state_is_repeated_and_comes_again_with_the_next_message() {
    let rig = rig_with(ready());
    let mut seat = rig.seat(phone(), 1).unwrap();
    rig.pc.pc().pad_refuses = 1;
    seat.set(&A).unwrap();
    assert_eq!(rig.given(), ["in", "A"], "within the same message");
    // Refused for longer than it is tried.
    rig.pc.pc().pad_refuses = u32::MAX;
    rig.pc.pc().pad_refused.clear();
    let start = Instant::now();
    seat.set(&NONE).unwrap();
    let tried = std::mem::take(&mut rig.pc.pc().pad_refused);
    // By the tries and not by how long it all took: on a busy PC a pause may take any time. Each
    // but the last was made within the three milliseconds, and the last one after them.
    assert!(tried.len() > 1, "{} tries", tried.len());
    let (first, before, last) = (tried[0], tried[tried.len() - 2], tried[tried.len() - 1]);
    assert!(before - first < Duration::from_millis(3), "{:?}", before - first);
    assert!(last - start >= Duration::from_millis(3), "{:?}", last - start);
    assert!(rig.given().is_empty());
    rig.pc.pc().pad_refuses = 0;
    seat.set(&NONE).unwrap();
    assert_eq!(rig.given(), ["none"]);
}

#[test]
fn letting_go_that_was_refused_is_not_forgotten() {
    // In silence.
    let rig = rig_grace(2000);
    let mut pad = rig.pad();
    send(&mut pad, A);
    rig.pc.pc().pad_refuses = u32::MAX;
    std::thread::sleep(Duration::from_millis(650));
    rig.pc.pc().pad_refuses = 0;
    let start = Instant::now();
    wait_until(|| rig.pc.pc().pad.last().is_some_and(|l| l == "none"));
    assert!(start.elapsed() < Duration::from_millis(250));
    // With the link lost.
    send(&mut pad, B);
    rig.pc.pc().pad_refuses = u32::MAX;
    drop(pad);
    wait_until(|| rig.controller.pad_holds() == (true, true));
    std::thread::sleep(Duration::from_millis(100));
    rig.pc.pc().pad_refuses = 0;
    let start = Instant::now();
    wait_until(|| rig.pc.pc().pad.last().is_some_and(|l| l == "none"));
    assert!(start.elapsed() < Duration::from_millis(250));
    assert_eq!(rig.given(), ["in", "A", "none", "B", "none"]);
}

#[test]
fn a_controller_that_vanished_is_plugged_in_anew() {
    let rig = rig_with(ready());
    let me = phone();
    let mut seat = rig.seat(me, 1).unwrap();
    rig.pc.pc().pad_gone = true;
    assert_eq!(seat.set(&A).err(), Some(PadNo::Failed));
    assert_eq!(rig.controller.pad_holds(), (false, false));
    drop(seat);
    rig.pc.pc().pad_gone = false;
    // Also when that shows only as the phone comes back.
    let mut seat = rig.seat(me, 2).unwrap();
    seat.set(&A).unwrap();
    rig.pc.pc().pad_gone = true;
    let again = rig.seat(me, 3);
    assert!(again.is_ok());
    assert_eq!(rig.pc.pc().driver_asks, 3);
}
