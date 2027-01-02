//! When a request for a picture is answered.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::FAST;

/// So much later than usual a new picture may come before the last one is given again. The
/// same at every rate: it is the network that makes them uneven.
const LATE: Duration = Duration::from_micros(6_666);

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
            Some(last) => last + self.period + LATE,
        }
    }
}

/// So many pictures tell how fast they come.
const SOME: usize = 30;

/// For an app that takes 30 pictures a second while the phone sends 60 for another one: it gets
/// every second one, so that they are evenly apart. What really comes is counted, not what the phone
/// was asked for: in the dark or when it is hot it sends fewer, and then none is left out.
pub struct Thin {
    fast: bool,
    came: VecDeque<Instant>,
    /// Twice as many come as the app takes.
    twice: bool,
    left_out: bool,
}

impl Thin {
    /// `fps`: what the app takes.
    pub fn new(fps: u16) -> Self {
        Self { fast: fps >= FAST, came: VecDeque::new(), twice: false, left_out: false }
    }

    /// One has come. Whether it is for the app.
    pub fn takes(&mut self, now: Instant) -> bool {
        if self.fast {
            return true;
        }
        self.came.push_back(now);
        if self.came.len() > SOME {
            let took = self.came.pop_front().map_or(Duration::MAX, |first| now.duration_since(first));
            // 60 a second need 500 ms and 30 need 1000. Apart, so that a few late ones change nothing.
            self.twice = took < Duration::from_millis(if self.twice { 800 } else { 660 });
        }
        self.left_out = self.twice && !self.left_out;
        !self.left_out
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

    #[test]
    fn at_sixty_it_is_twice_as_quick_but_not_twice_as_impatient() {
        let t = Instant::now();
        let mut pace = Pace::new(60);
        pace.given(t);
        assert_eq!(pace.due(t).duration_since(t).as_micros(), 23_332);
        pace.fresh();
        assert_eq!(pace.due(t).duration_since(t).as_micros(), 8_333);
    }

    /// Which of the pictures that come at these times the app gets.
    fn taken(thin: &mut Thin, at: impl Iterator<Item = u64>) -> Vec<usize> {
        let t = Instant::now();
        let taken = at.map(|ms| thin.takes(t + Duration::from_millis(ms))).collect::<Vec<_>>();
        taken.iter().enumerate().filter(|(_, takes)| **takes).map(|(i, _)| i).collect()
    }

    #[test]
    fn of_twice_as_many_every_second_one_is_taken() {
        // Each up to 12 ms late, and now and then 150 ms nothing and then all at once.
        let late = |i: u64| if i % 50 > 40 { (50 - i % 50) * 16 } else { i * 7 % 13 };
        let sixty = taken(&mut Thin::new(30), (0..600).map(|i| i * 50 / 3 + late(i)));
        let steady: Vec<_> = sixty.iter().filter(|i| **i > 40).collect();
        assert!(steady.windows(2).all(|two| two[1] - two[0] == 2), "{steady:?}");
        // An app that takes 60 gets them all, and of 30 or fewer none is left out.
        assert_eq!(taken(&mut Thin::new(60), (0..600).map(|i| i * 50 / 3 + late(i))).len(), 600);
        for apart in [33, 41, 66] {
            assert_eq!(taken(&mut Thin::new(30), (0..600).map(|i| i * apart + late(i))).len(), 600, "{apart}");
        }
    }

    /// The phone goes from 60 to 30 and back, as another app comes and goes.
    #[test]
    fn it_follows_the_phone() {
        let mut thin = Thin::new(30);
        let first = (0..120).map(|i| i * 50 / 3);
        let then = (0..120).map(|i| 2_000 + i * 100 / 3);
        let taken = taken(&mut thin, first.chain(then));
        let many = |from, to| taken.iter().filter(|i| (from..to).contains(*i)).count();
        assert_eq!((many(60, 120), many(160, 240)), (30, 80));
    }
}
