//! When a request for a picture is answered.

use std::time::{Duration, Instant};

/// When the oldest waiting request may be answered: at once with a new picture, but not
/// faster than the camera's rate; with the last one again when nothing new comes.
pub struct Pace {
    period: Duration,
    last: Option<Instant>,
    fresh: bool,
}

impl Pace {
    pub fn new(fps: u16) -> Self {
        Self { period: Duration::from_secs(1) / u32::from(fps.max(1)), last: None, fresh: false }
    }

    /// A picture came that no app has seen.
    pub fn fresh(&mut self) {
        self.fresh = true;
    }

    /// A request was answered.
    pub fn given(&mut self, now: Instant) {
        self.last = Some(now);
        self.fresh = false;
    }

    pub fn due(&self, now: Instant) -> Instant {
        match self.last {
            None => now,
            // Half a period, not a whole one: pictures come unevenly, and a late one
            // must not make the next one late too.
            Some(last) if self.fresh => last + self.period / 2,
            Some(last) => last + self.period * 6 / 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_waits_for_a_new_picture_but_not_for_ever() {
        let t = Instant::now();
        let mut pace = Pace::new(30);
        let micros = |pace: &Pace, now: Instant| pace.due(now).duration_since(t).as_micros();
        assert_eq!(micros(&pace, t), 0); // the first at once
        pace.given(t);
        assert_eq!(micros(&pace, t), 39_999); // nothing new: 1.2 periods, then the last one again
        pace.fresh();
        assert_eq!(micros(&pace, t), 16_666); // new: half a period
        let next = t + Duration::from_millis(17);
        pace.given(next);
        assert_eq!(micros(&pace, next), 56_999);
    }
}
