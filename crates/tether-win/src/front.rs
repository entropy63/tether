//! Which program the person was in, so that pasting from the tray goes back there.
//! The rules only; `watch` feeds them on Windows.

/// What a window that just came to the front says about where the person is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Front {
    /// A program's window: remember it.
    Program,
    /// Passed through on the way somewhere: the taskbar, the hidden icons' box,
    /// Start, or Tether's own popup and menu. Keep what was remembered.
    Passing,
    /// The person went to the desktop or into Tether itself: nothing to paste into.
    Left,
}

/// The class of Tether's own windows (the popup and the settings window).
const OUR_CLASS: &str = "Tauri Window";

/// Explorer's windows that are real places to paste into.
const EXPLORER_PROGRAMS: [&str; 3] = ["CabinetWClass", "ExploreWClass", "#32770"];

const PASSING: [&str; 10] = [
    "",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "ForegroundStaging",
    "MultitaskingViewFrame",
    "TaskListThumbnailWnd",
];

/// `of_shell`: it belongs to the Explorer that draws the desktop. `ours`: it belongs
/// to Tether. `popup`: it is Tether's popup.
pub fn front_kind(class: &str, of_shell: bool, ours: bool, popup: bool) -> Front {
    if ours {
        return if class == OUR_CLASS && !popup { Front::Left } else { Front::Passing };
    }
    if class == "Progman" || class == "WorkerW" {
        Front::Left
    } else if PASSING.contains(&class) || (of_shell && !EXPLORER_PROGRAMS.contains(&class)) {
        Front::Passing
    } else {
        Front::Program
    }
}

/// The last program window that was in front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LastProgram {
    window: isize,
    process: u32,
}

/// What a remembered window is like now.
#[derive(Debug, Clone, Copy)]
pub struct WindowNow {
    pub process: u32,
    pub visible: bool,
    pub minimized: bool,
    /// Kept off screen by Windows, as on another virtual desktop.
    pub cloaked: bool,
}

impl LastProgram {
    pub const NONE: LastProgram = LastProgram { window: 0, process: 0 };

    pub fn came_to_front(&mut self, kind: Front, window: isize, process: u32) {
        match kind {
            Front::Program => *self = LastProgram { window, process },
            Front::Left => *self = Self::NONE,
            Front::Passing => {}
        }
    }

    /// The window to paste into, or 0 when that is not certain: it closed, its
    /// handle now belongs to another process, or it is no longer on screen.
    pub fn target(&self, look: impl FnOnce(isize) -> Option<WindowNow>) -> isize {
        if self.window == 0 {
            return 0;
        }
        match look(self.window) {
            Some(w) if w.process == self.process && w.visible && !w.minimized && !w.cloaked => self.window,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTEPAD: isize = 100;
    const TETHER: isize = 7;

    fn there(_: isize) -> Option<WindowNow> {
        Some(WindowNow { process: 41, visible: true, minimized: false, cloaked: false })
    }

    /// The person is in Notepad, then these windows come to the front.
    fn after(windows: &[(&str, bool, bool, bool)]) -> LastProgram {
        let mut last = LastProgram::NONE;
        last.came_to_front(front_kind("Notepad", false, false, false), NOTEPAD, 41);
        for (i, &(class, of_shell, ours, popup)) in windows.iter().enumerate() {
            last.came_to_front(front_kind(class, of_shell, ours, popup), TETHER + i as isize, 9);
        }
        last
    }

    #[test]
    fn a_program_window_is_the_target() {
        assert_eq!(after(&[]).target(there), NOTEPAD);
        assert_eq!(LastProgram::NONE.target(there), 0);
        // A folder window and the Run box are Explorer's, and are places to paste.
        assert_eq!(front_kind("CabinetWClass", true, false, false), Front::Program);
        assert_eq!(front_kind("#32770", true, false, false), Front::Program);
    }

    #[test]
    fn the_way_to_the_tray_keeps_it() {
        let box_ = ("TopLevelWindowForOverflowXamlIsland", true, false, false);
        let old_box = ("NotifyIconOverflowWindow", true, false, false);
        let taskbar = ("Shell_TrayWnd", true, false, false);
        let popup = ("Tauri Window", false, true, true);
        let menu = ("tray_icon_app", false, true, false);
        let start = ("Windows.UI.Core.CoreWindow", false, false, false);
        let unknown_shell = ("SomethingNew", true, false, false);
        for path in
            [&[box_, popup][..], &[old_box, popup], &[taskbar, box_, popup], &[menu], &[start], &[unknown_shell]]
        {
            assert_eq!(after(path).target(there), NOTEPAD, "{path:?}");
        }
    }

    #[test]
    fn the_desktop_and_tethers_settings_leave_nothing_to_paste_into() {
        for class in ["Progman", "WorkerW"] {
            assert_eq!(after(&[(class, true, false, false), ("Shell_TrayWnd", true, false, false)]).target(there), 0);
        }
        assert_eq!(after(&[("Tauri Window", false, true, false)]).target(there), 0);
    }

    #[test]
    fn a_window_that_is_gone_or_changed_is_not_pasted_into() {
        let last = after(&[]);
        let now = |change: fn(&mut WindowNow)| {
            move |w| {
                let mut n = there(w).unwrap();
                change(&mut n);
                Some(n)
            }
        };
        assert_eq!(last.target(|_| None), 0);
        assert_eq!(last.target(now(|n| n.process = 42)), 0);
        assert_eq!(last.target(now(|n| n.visible = false)), 0);
        assert_eq!(last.target(now(|n| n.minimized = true)), 0);
        assert_eq!(last.target(now(|n| n.cloaked = true)), 0);
    }
}
