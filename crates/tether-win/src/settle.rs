//! When to press Ctrl+V after putting something on the clipboard.
//!
//! Many programs open the clipboard each time it changes (download managers, remote
//! desktops, the graphics driver's overlay), some of them many times over the next
//! tenth of a second. Only one program can have it open, and an ordinary text box
//! that finds it taken pastes nothing and says nothing. So: wait until nobody has
//! had it open for a moment.

use std::time::Duration;

/// This long with nobody seen holding it, and they are done.
pub const QUIET: Duration = Duration::from_millis(50);
/// Past this, a program that never stops is not waited out: the next free instant will do.
pub const CAP: Duration = Duration::from_millis(250);
/// Held right up to here: pressing Ctrl+V would do nothing, so say so instead.
pub const GIVE_UP: Duration = Duration::from_millis(1500);

#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Look,
    Paste,
    GiveUp,
}

/// Fed with what is seen, many times a millisecond: an opening lasts only a
/// millisecond or two. Times are since the waiting began.
#[derive(Default, Clone, Copy)]
pub struct Settle {
    last_held: Duration,
}

impl Settle {
    pub fn look(&mut self, now: Duration, held: bool) -> Next {
        if held {
            self.last_held = now;
            return if now >= GIVE_UP { Next::GiveUp } else { Next::Look };
        }
        if now.saturating_sub(self.last_held) >= QUIET || now >= CAP {
            Next::Paste
        } else {
            Next::Look
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks every quarter millisecond at a clipboard that is held while `held` says.
    fn run(held: impl Fn(u64) -> bool) -> (Next, u64) {
        let mut settle = Settle::default();
        for step in 0.. {
            let now = Duration::from_micros(step * 250);
            let micros = step * 250;
            match settle.look(now, held(micros)) {
                Next::Look => {}
                end => return (end, micros / 1000),
            }
        }
        unreachable!()
    }

    #[test]
    fn with_nothing_in_the_way_it_takes_only_the_quiet_moment() {
        assert_eq!(run(|_| false), (Next::Paste, 50));
    }

    #[test]
    fn it_waits_until_a_burst_of_openings_is_over() {
        // Opened for 1 ms every 9 ms until 100 ms after the change.
        let (end, at) = run(|us| us < 100_000 && us % 9_000 < 1_000);
        assert_eq!(end, Next::Paste);
        assert!((149..=151).contains(&at), "{at}");
    }

    #[test]
    fn a_program_that_never_stops_is_passed_between_two_openings() {
        let (end, at) = run(|us| us % 10_000 < 2_000);
        assert_eq!(end, Next::Paste);
        assert!((250..=252).contains(&at), "{at}");
        // Never while it is held.
        assert!(at * 1000 % 10_000 >= 2_000 || at == 252);
    }

    #[test]
    fn held_past_the_cap_it_pastes_as_soon_as_it_is_let_go() {
        assert_eq!(run(|us| us < 400_000), (Next::Paste, 400));
    }

    #[test]
    fn held_for_good_it_gives_up() {
        assert_eq!(run(|_| true), (Next::GiveUp, 1500));
    }
}
