//! Which SignalRGB windows to put away after the lights link was opened.
//!
//! The link asks SignalRGB to stay in the background. This is the safety net for
//! when it shows a window anyway: a window that was not on screen before is
//! minimized; one the person already had open is left alone.

use std::collections::{HashMap, HashSet};

/// A window of SignalRGB that Windows calls visible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: isize,
    pub minimized: bool,
}

/// A window that keeps coming back is the person opening it: stop after this many.
const MOST: u8 = 2;

#[derive(Default)]
pub struct Guard {
    open_before: HashSet<isize>,
    /// Per window we have put away: how often it came on screen, and whether it is
    /// on screen now.
    came: HashMap<isize, (u8, bool)>,
}

impl Guard {
    pub fn new(before: &[Window]) -> Self {
        Self { open_before: before.iter().filter(|w| !w.minimized).map(|w| w.id).collect(), came: HashMap::new() }
    }

    /// True for a window the person had on screen before the link was opened.
    pub fn was_open(&self, id: isize) -> bool {
        self.open_before.contains(&id)
    }

    /// The windows to minimize, given those there are now.
    pub fn put_away(&mut self, now: &[Window]) -> Vec<isize> {
        for (id, (_, on_screen)) in &mut self.came {
            *on_screen &= now.iter().any(|w| w.id == *id && !w.minimized);
        }
        let mut away = Vec::new();
        for window in now.iter().filter(|w| !w.minimized && !self.open_before.contains(&w.id)) {
            let (times, on_screen) = self.came.entry(window.id).or_default();
            if !*on_screen {
                *on_screen = true;
                *times = times.saturating_add(1);
            }
            if *times <= MOST {
                away.push(window.id);
            }
        }
        away
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(id: isize) -> Window {
        Window { id, minimized: false }
    }
    fn small(id: isize) -> Window {
        Window { id, minimized: true }
    }

    #[test]
    fn a_window_that_appears_is_put_away() {
        let mut guard = Guard::new(&[]);
        assert!(guard.put_away(&[]).is_empty());
        assert_eq!(guard.put_away(&[open(1)]), [1]);
        // Until it has gone, it is asked again.
        assert_eq!(guard.put_away(&[open(1)]), [1]);
        assert!(guard.put_away(&[small(1)]).is_empty());
    }

    #[test]
    fn a_window_the_person_had_open_is_left_alone() {
        let mut guard = Guard::new(&[open(1)]);
        assert!(guard.was_open(1));
        assert_eq!(guard.put_away(&[open(1), open(2)]), [2]);
    }

    #[test]
    fn a_window_that_was_minimized_goes_back_to_minimized() {
        let mut guard = Guard::new(&[small(1)]);
        assert!(!guard.was_open(1));
        assert!(guard.put_away(&[small(1)]).is_empty());
        assert_eq!(guard.put_away(&[open(1)]), [1]);
    }

    #[test]
    fn opening_it_again_and_again_wins() {
        let mut guard = Guard::new(&[]);
        for _ in 0..2 {
            assert_eq!(guard.put_away(&[open(1)]), [1]);
            assert!(guard.put_away(&[small(1)]).is_empty());
        }
        assert!(guard.put_away(&[open(1)]).is_empty());
        assert!(guard.put_away(&[open(1)]).is_empty());
    }
}
