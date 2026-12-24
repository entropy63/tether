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

#[derive(Clone, Debug)]
pub enum HostEvent {
    Copy(tether_clip::Capture),
    /// The shortcut was pressed. The target is what was in front at that moment.
    Hotkey(Target),
}
