//! Is the PC on, waking, or not answering, and when the next packets are due. Only
//! rules: the time and what was seen are given from outside.

use std::time::Duration;

/// How long after a press the PC counts as waking.
const WAKING: Duration = Duration::from_secs(90);
/// How long packets are sent after a press, and how often.
const SENDING: Duration = Duration::from_secs(30);
const AGAIN: Duration = Duration::from_secs(5);
/// Never more than one round of packets in this time, however often someone presses.
const APART: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Awake,
    /// Asleep, off, or Tether is closed: from here they look the same.
    Asleep,
    Waking,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Awake => "awake",
            State::Asleep => "asleep",
            State::Waking => "waking",
        }
    }
}

#[derive(Debug, Default)]
pub struct Logic {
    /// The state and when it began.
    now: Option<(State, Duration)>,
    asked: Option<Duration>,
    last_round: Option<Duration>,
    /// While packets are being sent: when the next round is due, and the end.
    next: Option<(Duration, Duration)>,
}

impl Logic {
    /// Someone pressed the button.
    pub fn ask(&mut self, now: Duration) {
        if let Some(over) = self.asked.map(|asked| asked + WAKING).filter(|over| *over <= now) {
            self.now = Some((State::Asleep, over));
        }
        self.asked = Some(now);
        let soonest = self.last_round.map_or(now, |last| now.max(last + APART));
        let next = self.next.map_or(soonest, |(next, _)| next.min(soonest));
        self.next = Some((next, now + SENDING));
    }

    /// How long until the next round; `None` when nothing more is to be sent.
    pub fn wait(&mut self, now: Duration) -> Option<Duration> {
        let (next, end) = self.next?;
        if now >= end || next >= end {
            self.next = None;
            return None;
        }
        Some(next.saturating_sub(now))
    }

    /// Whether a round is to be sent now. A yes counts as sent.
    pub fn take(&mut self, now: Duration) -> bool {
        let due = self.wait(now) == Some(Duration::ZERO);
        if let (true, Some((next, _))) = (due, &mut self.next) {
            *next = now + AGAIN;
            self.last_round = Some(now);
        }
        due
    }

    /// The answer after a look at the PC, with the whole seconds since it is so.
    pub fn seen(&mut self, now: Duration, awake: bool) -> (State, u64) {
        let (state, since) = if awake {
            self.asked = None;
            self.next = None;
            (State::Awake, now)
        } else {
            match self.asked {
                Some(asked) if now < asked + WAKING => (State::Waking, asked),
                // It began when the waiting ended, not when somebody looked again.
                Some(asked) => (State::Asleep, asked + WAKING),
                None => (State::Asleep, now),
            }
        };
        let since = match self.now {
            Some((old, since)) if old == state => since,
            _ => since,
        };
        self.now = Some((state, since));
        (state, now.saturating_sub(since).as_secs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn nobody_asked() {
        let mut l = Logic::default();
        assert_eq!(l.seen(s(100), false), (State::Asleep, 0));
        assert_eq!(l.seen(s(110), false), (State::Asleep, 10));
        assert_eq!(l.seen(s(120), true), (State::Awake, 0));
        assert_eq!(l.seen(s(125), true), (State::Awake, 5));
        assert_eq!(l.wait(s(125)), None);
        assert!(!l.take(s(125)));
    }

    #[test]
    fn waking_until_it_answers() {
        let mut l = Logic::default();
        l.seen(s(5), false);
        l.ask(s(10));
        assert!(l.take(s(10)));
        assert_eq!(l.seen(s(11), false), (State::Waking, 1));
        assert_eq!(l.seen(s(40), true), (State::Awake, 0));
        assert_eq!(l.wait(s(40)), None);
        // Asleep again soon after: the old press is over.
        assert_eq!(l.seen(s(50), false), (State::Asleep, 0));
    }

    #[test]
    fn waking_ends_after_ninety_seconds() {
        let mut l = Logic::default();
        l.ask(s(10));
        assert_eq!(l.seen(s(99), false), (State::Waking, 89));
        assert_eq!(l.seen(s(100), false), (State::Asleep, 0));
        assert_eq!(l.seen(s(130), false), (State::Asleep, 30));
        let mut l = Logic::default();
        l.ask(s(10));
        assert_eq!(l.seen(s(130), false), (State::Asleep, 30));
        // A new press starts over, also when nobody looked in between.
        l.ask(s(140));
        assert_eq!(l.seen(s(141), false), (State::Waking, 1));
        l.ask(s(240));
        assert_eq!(l.seen(s(241), false), (State::Waking, 1));
    }

    #[test]
    fn packets_every_five_seconds_for_thirty() {
        let mut l = Logic::default();
        l.ask(s(100));
        let sent: Vec<u64> = (100..200).filter(|t| l.take(s(*t))).collect();
        assert_eq!(sent, [100, 105, 110, 115, 120, 125]);
        assert_eq!(l.wait(s(200)), None);
    }

    #[test]
    fn packets_stop_when_the_pc_answers() {
        let mut l = Logic::default();
        l.ask(s(100));
        assert!(l.take(s(100)));
        assert_eq!(l.wait(s(102)), Some(s(3)));
        l.seen(s(103), true);
        assert_eq!(l.wait(s(105)), None);
        assert!(!l.take(s(105)));
    }

    #[test]
    fn many_presses_never_send_more_than_every_three_seconds() {
        let mut l = Logic::default();
        let mut sent = Vec::new();
        for t in 1000..1100 {
            l.ask(s(t));
            if l.take(s(t)) {
                sent.push(t);
            }
        }
        assert!(sent.windows(2).all(|w| w[1] - w[0] == 3), "{sent:?}");
        assert_eq!(sent[0], 1000);
    }

    #[test]
    fn a_press_while_it_is_on_changes_nothing() {
        let mut l = Logic::default();
        l.seen(s(10), true);
        l.ask(s(20));
        assert_eq!(l.seen(s(21), true), (State::Awake, 11));
    }

    #[test]
    fn a_press_right_after_a_round_is_not_lost() {
        let mut l = Logic::default();
        l.ask(s(10));
        assert!(l.take(s(10)));
        l.seen(s(11), true);
        l.ask(s(11));
        assert!(!l.take(s(11)));
        assert_eq!(l.wait(s(11)), Some(s(2)));
        assert!(l.take(s(13)));
        assert_eq!(l.seen(s(13), false).0, State::Waking);
    }
}
