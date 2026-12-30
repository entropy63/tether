//! What the page "Stats" of the settings window gets: this PC, read only while somebody can see
//! the window. The page asks; nothing here runs by itself.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tether_link::types::Stats;

#[derive(Serialize, Debug, PartialEq)]
pub struct Look {
    /// `false`: nobody can see the window, and nothing was read.
    pub seen: bool,
    /// `None` where this PC cannot be read.
    pub stats: Option<Stats>,
}

/// The page and its window. A page that was sent away waits for word that the window is back.
#[derive(Default)]
pub struct Page {
    waits: AtomicBool,
}

impl Page {
    pub const fn new() -> Self {
        Self { waits: AtomicBool::new(false) }
    }

    pub fn look(&self, seen: impl FnOnce() -> bool, read: impl FnOnce() -> Option<Stats>) -> Look {
        // Before looking: a window that comes back between the two is not missed.
        self.waits.store(true, Ordering::SeqCst);
        if !seen() {
            return Look { seen: false, stats: None };
        }
        self.waits.store(false, Ordering::SeqCst);
        Look { seen: true, stats: read() }
    }

    /// The window changed. Whether the page has to be told that it can be seen again.
    pub fn changed(&self, seen: impl FnOnce() -> bool) -> bool {
        self.waits.load(Ordering::SeqCst) && seen() && self.waits.swap(false, Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_read_while_nobody_can_see_the_window() {
        let page = Page::new();
        assert!(!page.changed(|| unreachable!()), "nobody waits");
        assert_eq!(page.look(|| false, || unreachable!()), Look { seen: false, stats: None });
        assert!(!page.changed(|| false), "still not to be seen");
        assert!(page.changed(|| true));
        assert!(!page.changed(|| unreachable!()), "told once");
        let stats = Stats { cpu_percent: Some(12), ..Stats::default() };
        assert_eq!(page.look(|| true, || Some(stats.clone())), Look { seen: true, stats: Some(stats) });
        assert_eq!(page.look(|| true, || None), Look { seen: true, stats: None });
        assert!(!page.changed(|| unreachable!()), "a page that reads needs no word");
    }

    #[test]
    fn a_window_that_comes_back_during_the_look_is_not_missed() {
        let page = Page::new();
        let mut told = false;
        let look = page.look(
            || {
                told = page.changed(|| true);
                false
            },
            || unreachable!(),
        );
        assert!(!look.seen && told);
    }

    #[test]
    fn the_page_gets_the_names_it_reads() {
        let stats = Stats { cpu_celsius: Some(46), net_down: Some(1), ..Stats::default() };
        let page = serde_json::to_value(Look { seen: true, stats: Some(stats) }).unwrap();
        assert_eq!(page["seen"], true);
        assert_eq!((&page["stats"]["cpu_celsius"], &page["stats"]["net_down"]), (&46.into(), &1.into()));
        for name in ["cpu_percent", "cpu_mhz", "memory", "net_up", "uptime_secs", "gpus", "disks"] {
            assert!(page["stats"].get(name).is_some(), "{name}");
        }
    }
}
