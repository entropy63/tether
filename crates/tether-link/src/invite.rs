//! Who may let a new device in: the person at the PC, or a paired phone that asked for a
//! code of its own. There is one code at a time for the whole PC, and whoever showed it
//! gets the question about it.
//!
//! The question about a code shown at the PC is never seen here: it goes to
//! [`crate::server::Handler::approve_pairing_as`]. What a phone can answer is only the
//! question in [`Invite`], and only over the connection that asked for that code.

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::identity::Fingerprint;
use crate::pairing::{Claim, Window};
use crate::types::{InviteEnd, InviteNo, InviteNow};

/// How long the person has to answer on the phone, as at the PC.
pub const ANSWER_TIME: Duration = Duration::from_secs(60);
/// So many codes a phone gets in [`OFTEN_IN`].
const OFTEN: usize = 5;
const OFTEN_IN: Duration = Duration::from_secs(600);
/// How often a waiting thread looks whether the other side is still there.
const LOOK: Duration = Duration::from_millis(250);
/// How long an answer waits to hear what became of it: the disk may be slow.
const SETTLE: Duration = Duration::from_secs(5);

/// Whose code was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Pc,
    Phone { phone: Fingerprint, code: u64 },
}

#[derive(Default)]
struct State {
    /// The one code. It is a phone's while [`Invite::stage`] is [`Stage::Code`].
    window: Window,
    /// Questions open at the PC.
    at_pc: u32,
    invite: Option<Invite>,
    /// Numbers codes and questions.
    next: u64,
    /// The codes that phones got lately.
    given: Vec<(Fingerprint, Instant)>,
}

/// What a phone asked for, until its connection ends.
struct Invite {
    phone: Fingerprint,
    connection: u64,
    code: u64,
    stage: Stage,
}

enum Stage {
    Code,
    /// The code was used, and what to ask is being worked out.
    Used,
    Asks {
        id: u64,
        name: String,
        becomes: Option<String>,
        until: Instant,
        answer: Option<bool>,
    },
    /// The person said yes, and the device is being written down.
    Adding,
    Added(String),
    Over(InviteEnd),
}

impl Stage {
    fn is_over(&self) -> bool {
        matches!(self, Stage::Added(_) | Stage::Over(_))
    }
}

#[derive(Default)]
pub struct Door {
    state: Mutex<State>,
    changed: Condvar,
}

/// A question is open at the PC until this is dropped.
pub struct AtPc<'a>(&'a Door);

impl Drop for AtPc<'_> {
    fn drop(&mut self) {
        self.0.state().at_pc -= 1;
    }
}

impl State {
    fn phones_code(&self) -> bool {
        self.invite.as_ref().is_some_and(|i| matches!(i.stage, Stage::Code))
    }

    /// The invitation goes no further: its code does not work, and its question is a no.
    fn stop(&mut self, why: InviteEnd) {
        if self.phones_code() {
            self.window.close();
        }
        if let Some(invite) = &mut self.invite {
            // After the yes it is no longer up to the invitation.
            if !invite.stage.is_over() && !matches!(invite.stage, Stage::Adding) {
                invite.stage = Stage::Over(why);
            }
        }
    }

    fn of(&mut self, code: u64) -> Option<&mut Invite> {
        self.invite.as_mut().filter(|i| i.code == code)
    }
}

impl Door {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The PC shows a code. That ends an earlier one, also a phone's and the question about it.
    pub fn open_at_pc(&self, secret: String, now: Instant) {
        let mut state = self.state();
        state.stop(InviteEnd::Replaced);
        state.window.open(secret, now);
        self.changed.notify_all();
    }

    /// The PC's code ends. A phone's is none of its business.
    pub fn close_at_pc(&self) {
        let mut state = self.state();
        if !state.phones_code() {
            state.window.close();
        }
    }

    /// Seconds left of the code that the PC shows. Nothing of a phone's code is told here.
    pub fn remaining_at_pc(&self, now: Instant) -> Option<u64> {
        let state = self.state();
        if state.phones_code() {
            return None;
        }
        state.window.remaining(now)
    }

    /// Nothing of either works any more.
    pub fn shut(&self) {
        let mut state = self.state();
        state.stop(InviteEnd::Failed);
        state.window.close();
        self.changed.notify_all();
    }

    /// `phone` gets a code of its own on `connection`. An older one of the same phone ends:
    /// it may have lost that connection without a word.
    pub fn open_for(&self, phone: Fingerprint, connection: u64, secret: String, now: Instant) -> Result<(), InviteNo> {
        let mut state = self.state();
        let others = state.invite.as_ref().is_some_and(|i| match i.stage {
            Stage::Code => i.phone != phone && state.window.remaining(now).is_some(),
            Stage::Adding => true,
            _ => i.phone != phone && !i.stage.is_over(),
        });
        let at_pc = state.at_pc > 0 || (!state.phones_code() && state.window.remaining(now).is_some());
        if others || at_pc {
            return Err(InviteNo::Busy);
        }
        state.given.retain(|(_, at)| now.saturating_duration_since(*at) < OFTEN_IN);
        if state.given.iter().filter(|(p, _)| *p == phone).count() >= OFTEN {
            return Err(InviteNo::TooOften);
        }
        state.given.push((phone, now));
        state.stop(InviteEnd::Replaced);
        state.next += 1;
        let code = state.next;
        state.invite = Some(Invite { phone, connection, code, stage: Stage::Code });
        state.window.open(secret, now);
        self.changed.notify_all();
        Ok(())
    }

    /// A new device shows a code. `Ok` uses it up, and says who is to be asked.
    pub fn claim(&self, secret: &str, now: Instant) -> Result<(By, Option<AtPc<'_>>), Claim> {
        let mut state = self.state();
        match state.window.claim(secret, now) {
            Claim::Accepted => {}
            no => return Err(no),
        }
        if let Some(invite) = state.invite.as_mut().filter(|i| matches!(i.stage, Stage::Code)) {
            invite.stage = Stage::Used;
            let by = By::Phone { phone: invite.phone, code: invite.code };
            self.changed.notify_all();
            return Ok((by, None));
        }
        state.at_pc += 1;
        Ok((By::Pc, Some(AtPc(self))))
    }

    /// Ask on the phone whose code number `code` was used, and wait. Everything but its yes
    /// is no. `gone` says that the new device has left.
    pub fn ask(&self, code: u64, name: &str, becomes: Option<&str>, limit: Duration, gone: &dyn Fn() -> bool) -> bool {
        let mut state = self.state();
        state.next += 1;
        let (id, until) = (state.next, Instant::now() + limit);
        match state.of(code) {
            Some(invite) if matches!(invite.stage, Stage::Used) => {
                let (name, becomes) = (name.to_string(), becomes.map(Into::into));
                invite.stage = Stage::Asks { id, name, becomes, until, answer: None };
            }
            _ => return false,
        }
        self.changed.notify_all();
        loop {
            // Only this call moves the question on; whatever else did has ended it.
            let Some(invite) = state.of(code) else { return false };
            let Stage::Asks { answer, .. } = &invite.stage else { return false };
            let left = until.saturating_duration_since(Instant::now());
            let end = match answer {
                Some(true) => {
                    invite.stage = Stage::Adding;
                    return true;
                }
                Some(false) => Some(InviteEnd::Declined),
                None if left.is_zero() => Some(InviteEnd::NoAnswer),
                None if gone() => Some(InviteEnd::Left),
                None => None,
            };
            if let Some(why) = end {
                invite.stage = Stage::Over(why);
                self.changed.notify_all();
                return false;
            }
            state = self.changed.wait_timeout(state, left.min(LOOK)).unwrap_or_else(|p| p.into_inner()).0;
        }
    }

    /// What became of the device that code number `code` let in, or did not.
    pub fn settle(&self, code: u64, became: Result<String, InviteEnd>) {
        let mut state = self.state();
        if let Some(invite) = state.of(code).filter(|i| !i.stage.is_over()) {
            invite.stage = match became {
                Ok(name) => Stage::Added(name),
                Err(why) => Stage::Over(why),
            };
        }
        self.changed.notify_all();
    }

    /// The answer to question `id`, which counts only from the connection that asked for the
    /// code. A stale one counts for nothing. Returns how things stand then.
    pub fn answer(&self, connection: u64, id: u64, yes: bool) -> InviteNow {
        {
            let mut state = self.state();
            if let Some(invite) = state.invite.as_mut().filter(|i| i.connection == connection) {
                if let Stage::Asks { id: asked, answer, until, .. } = &mut invite.stage {
                    if *asked == id && Instant::now() < *until {
                        answer.get_or_insert(yes);
                    }
                }
            }
            self.changed.notify_all();
        }
        let settled = |now: &InviteNow| !matches!(now, InviteNow::Asks { id: asked, .. } if *asked == id);
        self.wait_until(connection, SETTLE, &|| false, &settled)
    }

    /// How things stand for `connection`, as soon as its code was used or is over, or after
    /// `timeout`.
    pub fn wait(&self, connection: u64, timeout: Duration, gone: &dyn Fn() -> bool) -> InviteNow {
        self.wait_until(connection, timeout, gone, &|now| !matches!(now, InviteNow::Open { .. }))
    }

    fn wait_until(
        &self,
        connection: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
        enough: &dyn Fn(&InviteNow) -> bool,
    ) -> InviteNow {
        let end = Instant::now() + timeout;
        let mut state = self.state();
        loop {
            let now = Instant::now();
            // Not to be told yet: the person has answered, and it is not written down.
            let (stands, busy) = Self::stands(&state, connection, now);
            let left = end.saturating_duration_since(now);
            if (!busy && enough(&stands)) || left.is_zero() || gone() {
                return stands;
            }
            state = self.changed.wait_timeout(state, left.min(LOOK)).unwrap_or_else(|p| p.into_inner()).0;
        }
    }

    fn stands(state: &State, connection: u64, now: Instant) -> (InviteNow, bool) {
        let over = |why| (InviteNow::Over { why }, false);
        let Some(invite) = state.invite.as_ref().filter(|i| i.connection == connection) else {
            // Another code has taken its place.
            return over(InviteEnd::Replaced);
        };
        match &invite.stage {
            Stage::Code => match state.window.remaining(now) {
                Some(secs) => (InviteNow::Open { secs }, false),
                None => over(InviteEnd::Expired),
            },
            Stage::Used | Stage::Adding => (InviteNow::Open { secs: 1 }, true),
            Stage::Asks { id, name, becomes, until, answer } => {
                let secs = until.saturating_duration_since(now).as_secs().max(1);
                (InviteNow::Asks { id: *id, name: name.clone(), becomes: becomes.clone(), secs }, answer.is_some())
            }
            Stage::Added(name) => (InviteNow::Added { name: name.clone() }, false),
            Stage::Over(why) => over(*why),
        }
    }

    /// The connection is over, and with it its code and its question.
    pub fn ended(&self, connection: u64) {
        self.end(|i| i.connection == connection);
    }

    /// The phone was removed.
    pub fn removed(&self, phone: Fingerprint) {
        self.end(|i| i.phone == phone);
    }

    fn end(&self, whose: impl Fn(&Invite) -> bool) {
        let mut state = self.state();
        if state.invite.as_ref().is_some_and(whose) {
            state.stop(InviteEnd::Failed);
            state.invite = None;
            self.changed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::pairing::CODE_LIFETIME;

    const ONE: Fingerprint = Fingerprint([1; 32]);
    const TWO: Fingerprint = Fingerprint([2; 32]);
    const LONG: Duration = Duration::from_secs(5);
    const NOW: Duration = Duration::ZERO;

    fn stands(door: &Door, connection: u64) -> InviteNow {
        door.wait(connection, NOW, &|| false)
    }

    fn over(why: InviteEnd) -> InviteNow {
        InviteNow::Over { why }
    }

    /// A door with a code of phone one on connection 7.
    fn open() -> Door {
        let door = Door::default();
        door.open_for(ONE, 7, "abc".into(), Instant::now()).unwrap();
        door
    }

    fn used(door: &Door) -> u64 {
        match door.claim("abc", Instant::now()) {
            Ok((By::Phone { phone, code }, None)) => {
                assert_eq!(phone, ONE);
                code
            }
            _ => panic!("the code is phone one's"),
        }
    }

    /// Runs `then` while the question is open, and says whether the answer was yes.
    fn asked(door: &Door, then: impl FnOnce(u64)) -> bool {
        let code = used(door);
        std::thread::scope(|s| {
            let asks = s.spawn(move || door.ask(code, "Tablet", None, LONG, &|| false));
            let InviteNow::Asks { id, name, .. } = door.wait(7, LONG, &|| false) else { panic!("no question") };
            assert_eq!(name, "Tablet");
            then(id);
            asks.join().unwrap()
        })
    }

    #[test]
    fn the_phone_that_asked_says_yes() {
        let door = open();
        assert!(matches!(stands(&door, 7), InviteNow::Open { secs: 100..=120 }));
        let code = used(&door);
        std::thread::scope(|s| {
            let door = &door;
            s.spawn(move || {
                let yes = door.ask(code, "Phone", Some("Phone 2"), LONG, &|| false);
                std::thread::sleep(Duration::from_millis(50));
                door.settle(code, if yes { Ok("Phone 2".into()) } else { Err(InviteEnd::Declined) });
            });
            let InviteNow::Asks { id, name, becomes, secs } = door.wait(7, LONG, &|| false) else { panic!() };
            assert_eq!((name.as_str(), becomes.as_deref()), ("Phone", Some("Phone 2")));
            assert!((1..=5).contains(&secs));
            // It hears of it when it is so, not before.
            assert_eq!(door.answer(7, id, true), InviteNow::Added { name: "Phone 2".into() });
        });
        assert_eq!(door.claim("abc", Instant::now()).err(), Some(Claim::Expired), "one use");
    }

    #[test]
    fn no_other_connection_sees_or_answers_it() {
        let door = open();
        let yes = asked(&door, |id| {
            for other in [6, 8] {
                assert_eq!(stands(&door, other), over(InviteEnd::Replaced));
                assert_eq!(door.answer(other, id, true), over(InviteEnd::Replaced));
            }
            assert!(matches!(door.answer(7, id + 1, true), InviteNow::Asks { .. }), "not this question");
            assert_eq!(door.answer(7, id, false), over(InviteEnd::Declined));
            assert_eq!(door.answer(7, id, true), over(InviteEnd::Declined), "answered once");
        });
        assert!(!yes);
    }

    #[test]
    fn nobody_answers_and_the_new_device_leaves() {
        let door = open();
        assert!(!door.ask(used(&door), "Tablet", None, Duration::from_millis(30), &|| false));
        assert_eq!(stands(&door, 7), over(InviteEnd::NoAnswer));
        let door = open();
        assert!(!door.ask(used(&door), "Tablet", None, LONG, &|| true));
        assert_eq!(stands(&door, 7), over(InviteEnd::Left));
    }

    #[test]
    fn the_connection_takes_its_code_and_its_question_with_it() {
        let door = open();
        door.ended(8);
        assert!(matches!(stands(&door, 7), InviteNow::Open { .. }), "another connection's end is nothing");
        door.ended(7);
        assert_eq!(door.claim("abc", Instant::now()).err(), Some(Claim::Expired));
        assert!(!asked(open_again(&door), |_| door.ended(7)));
        // As does the phone that is removed.
        assert!(!asked(open_again(&door), |_| door.removed(ONE)));
        door.open_for(ONE, 7, "abc".into(), Instant::now()).unwrap();
        door.removed(TWO);
        assert!(matches!(stands(&door, 7), InviteNow::Open { .. }));
        door.removed(ONE);
        assert_eq!(door.claim("abc", Instant::now()).err(), Some(Claim::Expired));
    }

    fn open_again(door: &Door) -> &Door {
        door.open_for(ONE, 7, "abc".into(), Instant::now()).unwrap();
        door
    }

    #[test]
    fn a_code_at_the_pc_comes_first() {
        let now = Instant::now();
        let door = Door::default();
        door.open_at_pc("pc".into(), now);
        assert_eq!(door.open_for(ONE, 7, "abc".into(), now), Err(InviteNo::Busy));
        // While its question is open too, however many there are.
        let (by, first) = door.claim("pc", now).unwrap();
        assert_eq!(by, By::Pc);
        door.open_at_pc("pc".into(), now);
        let (_, second) = door.claim("pc", now).unwrap();
        drop(first);
        assert_eq!(door.open_for(ONE, 7, "abc".into(), now), Err(InviteNo::Busy));
        drop(second);
        door.open_for(ONE, 7, "abc".into(), now).unwrap();
        // And a new one there ends the phone's.
        door.open_at_pc("pc".into(), now);
        assert_eq!(stands(&door, 7), over(InviteEnd::Replaced));
        assert_eq!(door.claim("abc", now).err(), Some(Claim::Wrong));
        assert_eq!(door.claim("pc", now).unwrap().0, By::Pc);
        // Or its question.
        let door = open();
        assert!(!asked(&door, |_| door.open_at_pc("pc".into(), now)));
        assert_eq!(stands(&door, 7), over(InviteEnd::Replaced));
        assert_eq!(door.claim("pc", now).unwrap().0, By::Pc);
    }

    /// What a phone can send while the question is one of the PC.
    #[test]
    fn a_question_at_the_pc_is_not_to_be_had_here() {
        let now = Instant::now();
        let door = open();
        door.open_at_pc("pc".into(), now);
        let (_, _asking) = door.claim("pc", now).unwrap();
        for id in 0..20 {
            assert_eq!(door.answer(7, id, true), over(InviteEnd::Replaced));
        }
        assert_eq!(door.state().at_pc, 1);
    }

    #[test]
    fn the_page_at_the_pc_does_not_see_or_close_a_phones_code() {
        let door = open();
        assert_eq!(door.remaining_at_pc(Instant::now()), None);
        door.close_at_pc();
        assert!(matches!(stands(&door, 7), InviteNow::Open { .. }));
        door.open_at_pc("pc".into(), Instant::now());
        assert!(door.remaining_at_pc(Instant::now()).is_some());
        door.close_at_pc();
        assert_eq!(door.remaining_at_pc(Instant::now()), None);
    }

    #[test]
    fn one_phone_at_a_time_and_its_newest_connection() {
        let now = Instant::now();
        let door = open();
        assert_eq!(door.open_for(TWO, 9, "two".into(), now), Err(InviteNo::Busy));
        door.open_for(ONE, 8, "new".into(), now).unwrap();
        assert_eq!(door.claim("abc", now).err(), Some(Claim::Wrong));
        assert_eq!(stands(&door, 7), over(InviteEnd::Replaced));
        door.ended(7);
        assert!(matches!(stands(&door, 8), InviteNow::Open { .. }), "the older one takes nothing with it");
        // Its time is over: the place is free.
        let later = now + CODE_LIFETIME;
        assert_eq!(door.claim("new", later).err(), Some(Claim::Expired));
        door.open_for(TWO, 9, "two".into(), later).unwrap();
        // Used: still taken.
        assert!(matches!(door.claim("two", later), Ok((By::Phone { phone: TWO, .. }, None))));
        assert_eq!(door.open_for(ONE, 8, "x".into(), later), Err(InviteNo::Busy));
    }

    #[test]
    fn a_code_is_not_given_too_often() {
        let door = Door::default();
        let start = Instant::now();
        for n in 0..OFTEN as u64 {
            door.open_for(ONE, n, "abc".into(), start).unwrap();
            door.ended(n);
        }
        assert_eq!(door.open_for(ONE, 9, "abc".into(), start), Err(InviteNo::TooOften));
        // That is no code, and nothing of it holds up another phone or the PC.
        assert_eq!(door.claim("abc", start).err(), Some(Claim::Expired));
        door.open_for(TWO, 10, "two".into(), start).unwrap();
        door.ended(10);
        door.open_for(ONE, 11, "abc".into(), start + OFTEN_IN).unwrap();
    }

    #[test]
    fn a_wait_returns_when_the_code_is_used() {
        let door = open();
        let (say, heard) = mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| say.send(door.wait(7, LONG, &|| false)).unwrap());
            assert!(heard.recv_timeout(Duration::from_millis(50)).is_err());
            let code = used(&door);
            // Not before there is something to ask.
            assert!(heard.recv_timeout(Duration::from_millis(50)).is_err());
            let door = &door;
            s.spawn(move || door.ask(code, "Tablet", None, Duration::from_millis(400), &|| false));
            assert!(matches!(heard.recv_timeout(LONG).unwrap(), InviteNow::Asks { .. }));
        });
        assert_eq!(door.wait(8, LONG, &|| false), over(InviteEnd::Replaced), "nothing to wait for");
        // Nor for a phone that has left.
        let door = open();
        assert!(matches!(door.wait(7, LONG, &|| true), InviteNow::Open { .. }));
    }

    #[test]
    fn closing_ends_everything() {
        let door = open();
        assert!(!asked(&door, |_| door.shut()));
        door.open_at_pc("pc".into(), Instant::now());
        door.shut();
        assert_eq!(door.claim("pc", Instant::now()).err(), Some(Claim::Expired));
    }
}
