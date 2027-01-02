//! How many pictures a second the phone really sends. Times come in.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Long enough that pictures which come unevenly over Wi-Fi do not make the number jump.
const WINDOW: Duration = Duration::from_secs(2);
/// Before that there is nothing to say.
const FIRST: Duration = Duration::from_millis(500);
/// Only a longer pause than this counts as one: the next picture is not late before.
const PAUSE: Duration = Duration::from_millis(200);

/// Of one connection.
#[derive(Default)]
pub(super) struct Rate {
    begun: Option<Instant>,
    /// When each picture of the window came.
    came: VecDeque<Instant>,
}

impl Rate {
    pub fn comes(&mut self, now: Instant) {
        // Never back: two threads may have looked at the clock in the other order.
        let now = self.came.back().map_or(now, |last| now.max(*last));
        self.begun.get_or_insert(now);
        while self.came.front().is_some_and(|at| now.duration_since(*at) >= WINDOW) {
            self.came.pop_front();
        }
        self.came.push_back(now);
    }

    /// `None`: it has only just begun.
    pub fn now(&self, now: Instant) -> Option<u16> {
        if now.saturating_duration_since(self.begun?) < FIRST {
            return None;
        }
        let within = |at: &&Instant| now.saturating_duration_since(**at) < WINDOW;
        let mut came = self.came.iter().filter(within);
        let Some(first) = came.next() else { return Some(0) };
        let (steps, last) = came.fold((0u32, first), |(steps, _), at| (steps + 1, at));
        // From picture to picture, so that it does not matter where in between `now` is.
        let pause = now.saturating_duration_since(*last).saturating_sub(PAUSE);
        let all = (last.duration_since(*first) + pause).max(FIRST);
        Some((f64::from(steps) / all.as_secs_f64()).round() as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pictures that come then, in milliseconds.
    struct Line(Instant, Rate);

    impl Line {
        fn new() -> Self {
            Self(Instant::now(), Rate::default())
        }

        fn at(&self, ms: u64) -> Instant {
            self.0 + Duration::from_millis(ms)
        }

        fn comes(&mut self, ms: u64) {
            self.1.comes(self.at(ms));
        }

        fn rate(&self, ms: u64) -> Option<u16> {
            self.1.now(self.at(ms))
        }
    }

    #[test]
    fn a_steady_video_is_one_number_that_stays() {
        for rate in [5, 15, 24, 25, 30, 60] {
            let mut line = Line::new();
            for i in 0..rate * 6 {
                let now = i * 1000 / rate;
                line.comes(now);
                // At every moment until the next one comes.
                for later in [0, 500 / rate, 999 / rate] {
                    if now + later >= 2_000 {
                        assert_eq!(line.rate(now + later), Some(rate as u16), "{rate} at {now} + {later}");
                    }
                }
            }
        }
    }

    #[test]
    fn pictures_that_come_unevenly_hardly_move_it() {
        for rate in [30u64, 60] {
            let mut line = Line::new();
            for i in 0..rate * 10 {
                // Two at once, and now and then one that is late.
                line.comes(i / 2 * 2 * 1000 / rate + if i % 7 == 0 { 600 / rate } else { 0 });
                if i >= rate * 2 {
                    let now = line.rate(i * 1000 / rate + 33).unwrap();
                    assert!(u64::from(now).abs_diff(rate) <= 1, "{now} at {i} of {rate}");
                }
            }
        }
    }

    #[test]
    fn a_change_is_seen_within_two_seconds() {
        let mut line = Line::new();
        (0..180).for_each(|i| line.comes(i * 1000 / 60));
        (0..30).for_each(|i| line.comes(3_000 + i * 1000 / 15));
        assert_eq!(line.rate(4_990), Some(15));
    }

    #[test]
    fn it_falls_to_none_when_nothing_comes() {
        let mut line = Line::new();
        (0..90).for_each(|i| line.comes(i * 1000 / 30));
        let falls: Vec<_> = (0..12).map(|i| line.rate(3_000 + i * 200).unwrap()).collect();
        assert!(falls.is_sorted_by(|a, b| a >= b) && falls[0] == 30 && falls[5] < 20, "{falls:?}");
        assert_eq!(falls[10..], [0, 0]);
        // And goes up again when they come again, from where they come again.
        (0..30).for_each(|i| line.comes(60_000 + i * 1000 / 30));
        assert_eq!(line.rate(60_990), Some(30));
    }

    #[test]
    fn nothing_is_said_at_the_very_beginning() {
        let mut line = Line::new();
        assert_eq!(line.rate(0), None);
        line.comes(1_000);
        line.comes(1_001);
        assert_eq!(line.rate(1_499), None);
        // Two at once are no thousand a second.
        assert_eq!(line.rate(1_500), Some(2));
    }

    #[test]
    fn a_clock_that_jumps_does_no_harm() {
        let mut line = Line::new();
        (0..90).for_each(|i| line.comes(10_000 + i * 1000 / 30));
        // Asked with a time from before, and a picture that says it came before the last one.
        assert_eq!(line.rate(9_000), None);
        line.comes(12_000);
        assert!((29..=31).contains(&line.rate(13_000).unwrap()));
        // The PC slept for an hour.
        assert_eq!(line.rate(3_600_000), Some(0));
        line.comes(3_600_000);
        assert_eq!(line.rate(3_600_001), Some(0));
        assert!(line.1.came.len() == 1, "nothing old is kept");
    }
}
