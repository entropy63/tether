//! One move of the pointer spread over the time the finger took for it.
//!
//! On a slow link the phone's moves arrive as a few large ones, and the pointer would
//! skip. Plain arithmetic: whoever uses it says what time it is.

use std::time::{Duration, Instant};

/// Under this a move is made at once, so at home nothing trails.
const LEAST: Duration = Duration::from_millis(16);
/// The pointer is never later than this.
const MOST: Duration = Duration::from_millis(200);
pub const STEP: Duration = Duration::from_millis(8);

pub struct Glide {
    all: (i32, i32),
    given: (i32, i32),
    from: Instant,
    time: Duration,
}

impl Glide {
    /// Whether a move that took `over` milliseconds is spread at all.
    pub fn spreads(over: u16) -> bool {
        Duration::from_millis(over.into()) >= LEAST
    }

    pub fn new(all: (i32, i32), over: u16, now: Instant) -> Self {
        Glide { all, given: (0, 0), from: now, time: Duration::from_millis(over.into()).clamp(LEAST, MOST) }
    }

    /// One more move: what is left and what is new share the new time, so the pointer
    /// never falls further behind.
    pub fn add(&mut self, (dx, dy): (i32, i32), over: u16, now: Instant) {
        let (x, y) = self.rest();
        *self = Glide::new((x.saturating_add(dx), y.saturating_add(dy)), over, now);
    }

    /// How far to go now.
    pub fn step(&mut self, now: Instant) -> (i32, i32) {
        let part = (now.saturating_duration_since(self.from).as_secs_f64() / self.time.as_secs_f64()).min(1.0);
        let at = |all: i32| (f64::from(all) * part) as i32;
        let next = (at(self.all.0), at(self.all.1));
        let by = (next.0 - self.given.0, next.1 - self.given.1);
        self.given = next;
        by
    }

    pub fn rest(&self) -> (i32, i32) {
        (self.all.0 - self.given.0, self.all.1 - self.given.1)
    }

    pub fn done(&self) -> bool {
        self.given == self.all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_whole_way_is_made_and_no_pixel_more() {
        let start = Instant::now();
        let mut glide = Glide::new((141, -33), 100, start);
        let mut sum = (0, 0);
        for at in (8..=104).step_by(8) {
            let (x, y) = glide.step(start + ms(at));
            assert!((0..=13).contains(&x) && (-4..=0).contains(&y), "{x} {y} is a jump");
            sum = (sum.0 + x, sum.1 + y);
        }
        assert_eq!(sum, (141, -33));
        assert!(glide.done());
    }

    #[test]
    fn it_never_takes_longer_than_200_ms() {
        let start = Instant::now();
        let mut glide = Glide::new((500, 0), 1_000, start);
        assert_eq!(glide.step(start + ms(200)), (500, 0));
        assert!(glide.done());
    }

    #[test]
    fn what_is_left_and_what_is_new_are_made_together() {
        let start = Instant::now();
        let mut glide = Glide::new((100, 0), 100, start);
        assert_eq!(glide.step(start + ms(50)), (50, 0));
        glide.add((30, 10), 40, start + ms(50));
        assert_eq!(glide.rest(), (80, 10));
        assert_eq!(glide.step(start + ms(90)), (80, 10));
        assert!(glide.done());
    }

    #[test]
    fn a_quick_move_is_not_spread() {
        assert!(!Glide::spreads(0) && !Glide::spreads(15));
        assert!(Glide::spreads(16));
    }
}
