//! What the clipboard host reports. The same on every OS, so the app always builds.

/// Physical pixels, in the coordinates of the whole desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Where a paste should go and where the popup should appear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The window that was in front, 0 if there was none.
    pub window: isize,
    /// Top of the text caret, or the mouse pointer.
    pub x: i32,
    pub y: i32,
    /// Height of the caret; 0 for the mouse pointer.
    pub height: i32,
    /// Work area (without the taskbar) of the monitor under that point.
    pub work: Rect,
    /// Scale of that monitor: 1.0 is 100%.
    pub scale: f64,
}

/// Where a window of `width` x `height` (at 100% scale) goes for a caret or mouse at
/// `x`,`y`: below it, above when there is no room, always inside the work area.
/// Returns the position in physical pixels and the size at 100% scale.
pub fn place(width: f64, height: f64, x: i32, y: i32, caret: i32, work: Rect, scale: f64) -> (i32, i32, f64, f64) {
    const GAP: f64 = 8.0;
    let gap = (GAP * scale).round() as i32;
    let room_w = f64::from(work.right - work.left) / scale - 2.0 * GAP;
    let room_h = f64::from(work.bottom - work.top) / scale - 2.0 * GAP;
    let (width, height) = (width.min(room_w), height.min(room_h));
    let w = (width * scale).round() as i32;
    let h = (height * scale).round() as i32;
    let left = (x - gap * 3).min(work.right - w - gap).max(work.left + gap);
    let below = y + caret + gap;
    let above = y - h - gap;
    let top = if below + h <= work.bottom - gap {
        below
    } else if above >= work.top + gap {
        above
    } else {
        work.bottom - h - gap
    };
    (left, top.max(work.top + gap), width, height)
}

/// Where a window of `width` x `height` (at 100% scale) goes when opened from the
/// icon at `icon`: beside the taskbar, whichever side it is on, or above the icon when
/// that is inside the work area (the hidden icons' box, or a taskbar that hides).
pub fn place_tray(width: f64, height: f64, icon: Rect, work: Rect, scale: f64) -> (i32, i32, f64, f64) {
    const GAP: f64 = 8.0;
    let gap = (GAP * scale).round() as i32;
    let room_w = f64::from(work.right - work.left) / scale - 2.0 * GAP;
    let room_h = f64::from(work.bottom - work.top) / scale - 2.0 * GAP;
    let (width, height) = (width.min(room_w), height.min(room_h));
    let w = (width * scale).round() as i32;
    let h = (height * scale).round() as i32;
    let across = (icon.left + icon.right - w) / 2;
    let along = (icon.top + icon.bottom - h) / 2;
    let (left, top) = if icon.top >= work.bottom {
        (across, work.bottom)
    } else if icon.bottom <= work.top {
        (across, work.top)
    } else if icon.right <= work.left {
        (work.left, along)
    } else if icon.left >= work.right {
        (work.right, along)
    } else if icon.top - gap - h >= work.top + gap {
        (across, icon.top - gap - h)
    } else {
        (across, icon.bottom + gap)
    };
    // Inside the work area, a gap from its edges.
    let left = left.min(work.right - gap - w).max(work.left + gap);
    let top = top.min(work.bottom - gap - h).max(work.top + gap);
    (left, top, width, height)
}

#[derive(Clone, Debug)]
pub enum HostEvent {
    Copy(tether_clip::Capture),
    /// The shortcut was pressed. The target is what was in front at that moment.
    Hotkey(Target),
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1040 };

    #[test]
    fn below_the_caret_or_above_when_there_is_no_room() {
        let (x, y, ..) = place(400.0, 600.0, 500, 100, 20, WORK, 1.0);
        assert_eq!((x, y), (476, 128));
        let (_, y, ..) = place(400.0, 600.0, 500, 900, 20, WORK, 1.0);
        assert_eq!(y, 292);
    }

    fn icon(x: i32, y: i32) -> Rect {
        Rect { left: x, top: y, right: x + 24, bottom: y + 24 }
    }

    #[test]
    fn beside_the_taskbar_on_any_side() {
        let at = |i: Rect, work: Rect| {
            let (x, y, ..) = place_tray(340.0, 460.0, i, work, 1.0);
            (x, y)
        };
        // Taskbar below, above, left and right of a 1920 x 1080 screen.
        assert_eq!(at(icon(1700, 1048), WORK), (1542, 1040 - 8 - 460));
        let top = Rect { top: 40, bottom: 1080, ..WORK };
        assert_eq!(at(icon(1700, 8), top), (1542, 48));
        let left = Rect { left: 60, bottom: 1080, ..WORK };
        assert_eq!(at(icon(18, 500), left), (68, 282));
        let right = Rect { right: 1860, bottom: 1080, ..WORK };
        assert_eq!(at(icon(1878, 1000), right), (1860 - 8 - 340, 1080 - 8 - 460));
        // The box of hidden icons, inside the work area: above the icon.
        assert_eq!(at(icon(1700, 940), WORK), (1542, 940 - 8 - 460));
        // A screen to the left of the main one.
        let second = Rect { left: -1280, top: 0, right: 0, bottom: 984 };
        assert_eq!(at(icon(-40, 992), second), (-348, 984 - 8 - 460));
    }

    #[test]
    fn from_the_tray_never_off_the_screen() {
        let small = Rect { left: 0, top: 0, right: 800, bottom: 560 };
        for scale in [1.0, 1.5, 2.0, 3.0] {
            for (x, y) in [(0, 0), (776, 570), (400, 300), (-30, 200), (900, 200)] {
                let (left, top, w, h) = place_tray(340.0, 465.0, icon(x, y), small, scale);
                let (w, h) = ((w * scale).round() as i32, (h * scale).round() as i32);
                assert!(left >= 0 && top >= 0 && left + w <= small.right && top + h <= small.bottom, "{scale} {x} {y}");
            }
        }
    }

    #[test]
    fn stays_on_the_screen() {
        for (x, y) in [(0, 0), (1919, 1039), (1919, 0), (960, 520), (-50, -50)] {
            for scale in [1.0, 1.5, 2.0] {
                let (left, top, w, h) = place(400.0, 600.0, x, y, 20, WORK, scale);
                let (w, h) = ((w * scale).round() as i32, (h * scale).round() as i32);
                assert!(left >= 0 && top >= 0 && left + w <= WORK.right && top + h <= WORK.bottom);
            }
        }
    }
}
