//! The sleep or shut-down timer, as plain arithmetic on the wall clock.
//!
//! The wall clock is used because a PC that sleeps does not count that time in its
//! waits: after waking, the deadline is compared again.

use std::time::{Duration, SystemTime};

use tether_link::types::TimerState;
use tether_link::TimerAction;

#[derive(Clone, Copy, Debug)]
pub struct Timer {
    pub then: TimerAction,
    total: Duration,
    deadline: SystemTime,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    /// Not yet: this long is left.
    Wait(Duration),
    Due,
    /// Found long after its time (the PC slept through it): forget it.
    Overdue,
}

impl Timer {
    pub fn new(then: TimerAction, total: Duration, now: SystemTime) -> Self {
        Self { then, total, deadline: now + total }
    }

    pub fn check(&self, now: SystemTime, too_late: Duration) -> Check {
        match self.deadline.duration_since(now) {
            Ok(left) if !left.is_zero() => Check::Wait(left),
            Ok(_) => Check::Due,
            Err(e) if e.duration() > too_late => Check::Overdue,
            Err(_) => Check::Due,
        }
    }

    pub fn deadline(&self) -> SystemTime {
        self.deadline
    }

    pub fn state(&self, now: SystemTime) -> TimerState {
        let left = self.deadline.duration_since(now).unwrap_or_default().min(self.total);
        let whole = |d: Duration| u32::try_from(d.as_secs() + u64::from(d.subsec_nanos() > 0)).unwrap_or(u32::MAX);
        TimerState { then: self.then, total_secs: whole(self.total), remaining_secs: whole(left) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATE: Duration = Duration::from_secs(60);

    #[test]
    fn waits_fires_and_drops() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let timer = Timer::new(TimerAction::Sleep, Duration::from_secs(600), start);
        let at = |s| start + Duration::from_secs(s);
        assert_eq!(timer.check(at(0), LATE), Check::Wait(Duration::from_secs(600)));
        assert_eq!(timer.check(at(599), LATE), Check::Wait(Duration::from_secs(1)));
        assert_eq!(timer.check(at(600), LATE), Check::Due);
        assert_eq!(timer.check(at(660), LATE), Check::Due, "a minute late still counts");
        assert_eq!(timer.check(at(661), LATE), Check::Overdue);
        assert_eq!(timer.check(at(90_000), LATE), Check::Overdue);
        let state = timer.state(at(100));
        assert_eq!((state.total_secs, state.remaining_secs), (600, 500));
        // A clock set back never shows more than the whole time.
        assert_eq!(timer.state(start - Duration::from_secs(50)).remaining_secs, 600);
    }
}
