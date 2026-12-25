//! When to press Ctrl+V after putting something on the clipboard.
//!
//! Many programs open the clipboard each time it changes (download managers, remote
//! desktops, the graphics driver's overlay), some of them many times over the next
//! tenth of a second. Only one program can have it open, and an ordinary text box
//! that finds it taken pastes nothing and says nothing. So: wait until nobody has
//! had it open for a moment.
//!
//! Some of them start late, or come twice: a download manager up to 70 ms after the
//! change, a remote desktop twice some 65 ms apart, a part of Windows as late as
//! 235 ms after it (all measured on a real PC). So a quiet clipboard soon after our
//! copy means nothing yet: the keys also never go earlier than [`NOT_BEFORE`]
//! after it.
//!
//! The keys are sent once and never again. A program may read the clipboard without
//! a window, from another process, or have read it before the keys, so there is no
//! safe way to tell from outside that nothing was pasted.

use std::time::Duration;

/// The least time between our copy and the keys.
pub const NOT_BEFORE: Duration = Duration::from_millis(250);
/// This long with nobody seen holding it, and they are done.
pub const QUIET: Duration = Duration::from_millis(50);
/// Past this, a program that never stops is not waited out: the next free instant will
/// do. Well past [`NOT_BEFORE`], or a late reader's quiet would never be waited for.
pub const CAP: Duration = Duration::from_millis(350);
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
    /// What is left of [`NOT_BEFORE`] when the waiting begins.
    floor: Duration,
}

impl Settle {
    /// For a wait that begins `ago` after the copy.
    pub fn since_copy(ago: Duration) -> Self {
        Self { floor: NOT_BEFORE.saturating_sub(ago), ..Self::default() }
    }

    pub fn look(&mut self, now: Duration, held: bool) -> Next {
        if held {
            self.last_held = now;
            return if now >= GIVE_UP { Next::GiveUp } else { Next::Look };
        }
        let quiet = now.saturating_sub(self.last_held) >= QUIET;
        if (quiet && now >= self.floor) || now >= CAP {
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
    /// The waiting begins `after` the copy; times are since the waiting began.
    fn run_after(after: Duration, held: impl Fn(u64) -> bool) -> (Next, u64) {
        let mut settle = Settle::since_copy(after);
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

    fn run(held: impl Fn(u64) -> bool) -> (Next, u64) {
        run_after(Duration::ZERO, held)
    }

    #[test]
    fn with_nothing_in_the_way_it_waits_out_the_time_a_late_program_needs() {
        assert_eq!(run(|_| false), (Next::Paste, 250));
    }

    #[test]
    fn a_burst_that_starts_late_does_not_meet_the_keys() {
        // As measured with FDM: nothing for up to 67 ms after the copy, then two dozen
        // openings over some 20 ms. The quiet before it must not count as the end.
        for start in [50, 57, 67] {
            let burst = start * 1000..(start + 22) * 1000;
            let (end, at) = run(|us| burst.contains(&us) && us % 900 < 400);
            assert_eq!(end, Next::Paste);
            assert!(at >= 250 && at >= start + 22 + 50, "{start}: {at}");
        }
    }

    #[test]
    fn programs_that_read_late_or_twice_do_not_meet_the_keys() {
        // As measured on a real PC: a remote desktop reads each copy twice, 65 ms
        // apart, and a part of Windows reads it some 200 to 235 ms after it.
        for first in [5, 60, 100, 130] {
            let pair = move |us: u64| [first, first + 65].iter().any(|at| (at * 1000..at * 1000 + 2_000).contains(&us));
            let (end, at) = run(pair);
            assert_eq!(end, Next::Paste);
            assert!(at >= 250, "{first}: {at}");
        }
        for start in [200, 220, 235] {
            let (end, at) = run(|us| (start * 1000..start * 1000 + 2_000).contains(&us));
            assert_eq!(end, Next::Paste);
            // The last look that found it held is just short of 2 ms in.
            assert!(at >= (start + 51).max(250), "{start}: {at}");
        }
    }

    #[test]
    fn the_upper_limit_leaves_room_to_wait_for_quiet() {
        assert!(CAP >= NOT_BEFORE + 2 * QUIET);
    }

    #[test]
    fn time_already_gone_since_the_copy_is_not_waited_again() {
        // Switching to the window took 120 ms of it, or all of it and more.
        assert_eq!(run_after(Duration::from_millis(80), |_| false), (Next::Paste, 170));
        assert_eq!(run_after(Duration::from_millis(400), |_| false), (Next::Paste, 50));
    }

    #[test]
    fn it_waits_until_a_burst_of_openings_is_over() {
        // Opened for 1 ms every 9 ms until 100 ms after the change.
        let (end, at) = run(|us| us < 100_000 && us % 9_000 < 1_000);
        assert_eq!(end, Next::Paste);
        assert!((250..=251).contains(&at), "{at}");
    }

    #[test]
    fn a_program_that_never_stops_is_passed_between_two_openings() {
        let (end, at) = run(|us| us % 10_000 < 2_000);
        assert_eq!(end, Next::Paste);
        assert!((350..=352).contains(&at), "{at}");
        // Never while it is held.
        assert!(at * 1000 % 10_000 >= 2_000 || at == 352);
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
