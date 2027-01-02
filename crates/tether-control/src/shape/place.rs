//! How large the desktop becomes, where on the monitor it is drawn, and where the
//! monitors beside it go: plain arithmetic.

use tether_link::screen::PhoneShape;

use super::{Layout, Monitor};

/// Two monitors that had to be moved together share at least this much of an edge, so
/// that the pointer still finds its way across.
const EDGE: i32 = 100;

/// The size with the phone's shape that keeps the monitor's full width, or its height for
/// a phone that is squarer than the monitor. `None` for a shape no phone has.
pub fn size(phone: (u32, u32), monitor: (i32, i32)) -> Option<(i32, i32)> {
    size_for(&lying(phone), monitor)
}

fn lying((width, height): (u32, u32)) -> PhoneShape {
    PhoneShape { width, height, upright: false }
}

/// The same for a phone or a tablet as it is held. One that stands keeps the height of any
/// monitor that is not as narrow itself.
pub fn size_for(shape: &PhoneShape, monitor: (i32, i32)) -> Option<(i32, i32)> {
    let sides = (i64::from(shape.width), i64::from(shape.height));
    let (long, short) = (sides.0.max(sides.1), sides.0.min(sides.1));
    let (width, height) = (i64::from(monitor.0), i64::from(monitor.1));
    // 1.2 to 3.0.
    let phone_like = short > 0 && long * 10 >= short * 12 && long <= short * 3;
    if !phone_like || width <= 0 || height <= 0 {
        return None;
    }
    let (across, down) = if shape.upright { (short, long) } else { (long, short) };
    // Video has only even sizes: the nearest one.
    let even = |side: i64, of: i64, to: i64| 2 * ((side * of + to) / (2 * to));
    let (width, height) = if across * height >= down * width {
        (width, even(width, down, across))
    } else {
        (even(height, across, down), height)
    };
    Some((i32::try_from(width).ok()?, i32::try_from(height).ok()?))
}

/// The part of the signal a desktop of the `new` size is drawn on: as large as before and
/// in the middle of what was used.
fn region(old: &Monitor, new: (i32, i32)) -> [i32; 4] {
    let side = |from: i32, to: i32, was: i32, is: i32| {
        let length = i64::from(to - from) * i64::from(is) / i64::from(was.max(1));
        let start = from + (to - from - length as i32) / 2;
        (start, start + length as i32)
    };
    let (left, right) = side(old.region[0], old.region[2], old.width, new.0);
    let (top, bottom) = side(old.region[1], old.region[3], old.height, new.1);
    [left, top, right, bottom]
}

/// Less than a hundredth of every side: nobody sees that, and everybody sees a screen go black.
fn nearly(new: (i32, i32), old: (i32, i32)) -> bool {
    let near = |new: i32, old: i32| i64::from(new.abs_diff(old)) * 100 < i64::from(old);
    near(new.0, old.0) && near(new.1, old.1)
}

/// The desktop with the monitor `key` in the shape of `phone` and every other one still
/// beside it. The same layout: it has that shape already, or nearly. `None`: it cannot.
pub fn plan(now: &Layout, key: &str, phone: (u32, u32)) -> Option<Layout> {
    plan_for(now, key, &lying(phone))
}

/// The same for a phone or a tablet as it is held.
pub fn plan_for(now: &Layout, key: &str, shape: &PhoneShape) -> Option<Layout> {
    let monitor = now.iter().find(|m| m.key == key).filter(|m| m.able)?;
    let (width, height) = size_for(shape, (monitor.width, monitor.height))?;
    if nearly((width, height), (monitor.width, monitor.height)) {
        return Some(now.clone());
    }
    let region = region(monitor, (width, height));
    changed(now, &Monitor { width, height, region, ..monitor.clone() })
}

/// The desktop with the monitor `key` in a size that Windows lists for it, and every other one
/// still beside it. As Windows' own settings do it: the signal and its rate stay, and the
/// desktop is drawn as large as it goes. `None`: it has more pixels than the signal.
pub fn with_size(now: &Layout, key: &str, (width, height): (i32, i32)) -> Option<Layout> {
    let monitor = now.iter().find(|m| m.key == key).filter(|m| width > 0 && height > 0 && m.fits((width, height)))?;
    let (across, down) = (i64::from(monitor.signal.0), i64::from(monitor.signal.1));
    let (w, h) = (i64::from(width), i64::from(height));
    let (wide, high) = if across * h <= down * w { (across, across * h / w) } else { (down * w / h, down) };
    let (left, top) = ((across - wide) / 2, (down - high) / 2);
    let region = [left, top, left + wide, top + high].map(|side| side as i32);
    changed(now, &Monitor { width, height, region, ..monitor.clone() })
}

/// The desktop with one monitor's size and picture as in `like`, the others still beside it.
pub fn changed(now: &Layout, like: &Monitor) -> Option<Layout> {
    regrown(now, now, like)
}

/// The same, where it is known how the monitors lay before: `was`.
pub fn regrown(was: &Layout, now: &Layout, like: &Monitor) -> Option<Layout> {
    let mut next = now.clone();
    let monitor = next.iter_mut().find(|m| m.key == like.key)?;
    (monitor.width, monitor.height, monitor.region) = (like.width, like.height, like.region);
    arrange(was, next)
}

fn overlap(a: (i32, i32), b: (i32, i32)) -> i32 {
    a.1.min(b.1) - a.0.max(b.0)
}

impl Monitor {
    /// A desktop of this size can be drawn on the signal as it is.
    pub(super) fn fits(&self, size: (i32, i32)) -> bool {
        size.0 <= self.signal.0 && size.1 <= self.signal.1
    }
    fn across(&self) -> (i32, i32) {
        (self.x, self.x + self.width)
    }
    fn down(&self) -> (i32, i32) {
        (self.y, self.y + self.height)
    }
    fn covers(&self, other: &Monitor) -> bool {
        overlap(self.across(), other.across()) > 0 && overlap(self.down(), other.down()) > 0
    }
    /// Whether the pointer can go from one to the other.
    fn touches(&self, other: &Monitor) -> bool {
        let (across, down) = (overlap(self.across(), other.across()), overlap(self.down(), other.down()));
        (across == 0 && down > 0) || (down == 0 && across > 0)
    }
    fn meets_at_a_corner(&self, other: &Monitor) -> bool {
        overlap(self.across(), other.across()) == 0 && overlap(self.down(), other.down()) == 0
    }
}

/// Windows allows a corner alone as well, so whoever has it so keeps it.
fn holds(was: &Layout, a: &Monitor, b: &Monitor) -> bool {
    let before = |m: &Monitor| was.iter().find(|w| w.key == m.key);
    let at_a_corner = || before(a).zip(before(b)).is_some_and(|(a, b)| a.meets_at_a_corner(b));
    a.touches(b) || (a.meets_at_a_corner(b) && at_a_corner())
}

/// The monitor `first` and everything joined to it, but none that lies on another of them
/// and none of `but`.
fn joined(was: &Layout, all: &Layout, first: usize, but: &[usize]) -> Vec<usize> {
    let mut group = vec![first];
    let mut next = 0;
    while let Some(&from) = group.get(next) {
        next += 1;
        for i in 0..all.len() {
            let new = !group.contains(&i) && !but.contains(&i);
            if new && holds(was, &all[i], &all[from]) && !group.iter().any(|&g| all[g].covers(&all[i])) {
                group.push(i);
            }
        }
    }
    group
}

/// The way `it` has to go to lie against `other`, on each of its four sides.
fn ways(it: &Monitor, other: &Monitor) -> [(i32, i32); 4] {
    // As little as gives them enough of an edge.
    let along = |a: (i32, i32), b: (i32, i32)| {
        let enough = EDGE.min(a.1 - a.0).min(b.1 - b.0);
        (enough - (a.1 - b.0)).max(0) - (enough - (b.1 - a.0)).max(0)
    };
    let down = along(it.down(), other.down());
    let across = along(it.across(), other.across());
    [
        (other.across().1 - it.x, down),
        (other.x - it.across().1, down),
        (across, other.down().1 - it.y),
        (across, other.y - it.down().1),
    ]
}

/// Close the gaps a smaller monitor leaves, and make room for one that grows back: Windows
/// takes no desktop in pieces. The main monitor stays where it is, at 0,0, and whatever
/// lost its hold or its room goes the shortest way.
fn arrange(was: &Layout, mut all: Layout) -> Option<Layout> {
    let main = all.iter().position(|m| (m.x, m.y) == (0, 0))?;
    for _ in 0..all.len() {
        let fixed = joined(was, &all, main, &[]);
        let Some(loose) = (0..all.len()).find(|i| !fixed.contains(i)) else { return Some(all) };
        let group = joined(was, &all, loose, &fixed);
        let covers = |(x, y): (i32, i32), i: usize| {
            group.iter().any(|&g| Monitor { x: all[g].x + x, y: all[g].y + y, ..all[g].clone() }.covers(&all[i]))
        };
        let others = || (0..all.len()).filter(|i| !group.contains(i) && !fixed.contains(i));
        let (x, y) = group
            .iter()
            .flat_map(|&g| fixed.iter().flat_map(move |&f| [(g, f)]))
            .flat_map(|(g, f)| ways(&all[g], &all[f]))
            .filter(|way| !fixed.iter().any(|&f| covers(*way, f)))
            // Not onto one that is still to be moved, and straight if it can, so that it
            // stays on the side it was on.
            .min_by_key(|way| {
                let (x, y) = *way;
                (others().any(|i| covers(*way, i)), x != 0 && y != 0, x.abs() + y.abs(), x, y)
            })?;
        for g in group {
            all[g].x += x;
            all[g].y += y;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::monitor;
    use super::*;

    const PHONE: (u32, u32) = (3088, 1440);

    #[test]
    fn the_full_width_is_kept_and_the_height_worked_out() {
        assert_eq!(size(PHONE, (2560, 1440)), Some((2560, 1194)));
        // Held upright it is the same phone.
        assert_eq!(size((1440, 3088), (2560, 1440)), Some((2560, 1194)));
        assert_eq!(size(PHONE, (1920, 1080)), Some((1920, 896)));
        assert_eq!(size(PHONE, (3840, 2160)), Some((3840, 1790)));
        assert_eq!(size(PHONE, (1920, 1200)), Some((1920, 896)));
        assert_eq!(size(PHONE, (1366, 768)), Some((1366, 636)));
        assert_eq!(size((2400, 1080), (2560, 1440)), Some((2560, 1152)));
    }

    #[test]
    fn a_listed_size_is_drawn_as_large_as_it_goes_on_the_signal_there_is() {
        let now = vec![monitor("left", -2560, 0, 2560, 1440), monitor("main", 0, 0, 2560, 1440)];
        let of = |size| with_size(&now, "main", size).map(|all| (all[1].signal, all[1].rate, all[1].region));
        assert_eq!(of((1920, 1080)), Some(((2560, 1440), 240_000, [0, 0, 2560, 1440])));
        // Black at the sides, or above and below.
        assert_eq!(of((1920, 1200)), Some(((2560, 1440), 240_000, [128, 0, 2432, 1440])));
        assert_eq!(of((2560, 1080)), Some(((2560, 1440), 240_000, [0, 180, 2560, 1260])));
        // More than the signal has, either way.
        assert_eq!([of((3840, 2160)), of((2560, 1600)), of((3440, 1440)), of((0, 0))], [None; 4]);
        assert_eq!(with_size(&now, "main", (2560, 1440)).as_ref(), Some(&now), "the same size changes nothing");
        assert_eq!(with_size(&now, "other", (1920, 1080)), None);
        // The one beside a monitor that shrinks stays beside it.
        assert_eq!(with_size(&now, "left", (1920, 1080)).unwrap()[0].x, -1920);
    }

    #[test]
    fn a_squarer_phone_keeps_the_height() {
        assert_eq!(size((2208, 1768), (2560, 1440)), Some((1798, 1440)));
        assert_eq!(size((1920, 1200), (2560, 1440)), Some((2304, 1440)));
        // Also a usual phone beside a very wide monitor.
        assert_eq!(size(PHONE, (5120, 1440)), Some((3088, 1440)));
        assert_eq!(size((1920, 1080), (2560, 1440)), Some((2560, 1440)), "the same shape: nothing changes");
    }

    #[test]
    fn only_shapes_of_phones_are_taken() {
        assert!(size((1200, 1000), (2560, 1440)).is_some());
        assert!(size((3000, 1000), (2560, 1440)).is_some());
        for no in [(1199, 1000), (3001, 1000), (0, 0), (1000, 0), (u32::MAX, 1)] {
            assert_eq!(size(no, (2560, 1440)), None, "{no:?}");
        }
        assert_eq!(size(PHONE, (0, 0)), None);
    }

    /// The sizes of the design, by tablet and by monitor.
    #[test]
    fn a_lying_tablet_keeps_the_height_of_every_usual_monitor() {
        const MONITORS: [(i32, i32); 4] = [(2560, 1440), (1920, 1080), (3840, 2160), (2560, 1600)];
        for (tablet, widths) in [
            ((2800, 1752), [2302, 1726, 3452, 2558]),
            ((2560, 1600), [2304, 1728, 3456, 2560]),
            ((2048, 1536), [1920, 1440, 2880, 2134]),
        ] {
            for (monitor, width) in MONITORS.into_iter().zip(widths) {
                assert_eq!(size(tablet, monitor), Some((width, monitor.1)), "{tablet:?} on {monitor:?}");
            }
        }
    }

    const fn standing(width: u32, height: u32) -> PhoneShape {
        PhoneShape { width, height, upright: true }
    }

    #[test]
    fn a_standing_tablet_keeps_the_height_and_is_far_narrower() {
        const MONITORS: [(i32, i32); 4] = [(2560, 1440), (1920, 1080), (3840, 2160), (2560, 1600)];
        for ((long, short), widths) in [
            ((2800, 1752), [902, 676, 1352, 1002]),
            ((2560, 1600), [900, 676, 1350, 1000]),
            ((2048, 1536), [1080, 810, 1620, 1200]),
        ] {
            for (monitor, width) in MONITORS.into_iter().zip(widths) {
                let is = size_for(&standing(long, short), monitor);
                assert_eq!(is, Some((width, monitor.1)), "{long}x{short} on {monitor:?}");
                // Whichever side it names first.
                assert_eq!(size_for(&standing(short, long), monitor), is);
            }
        }
        // One that lies is as it always was, and no other shape is taken either way.
        let lying = PhoneShape { upright: false, ..standing(2800, 1752) };
        assert_eq!(size_for(&lying, (2560, 1440)), size((2800, 1752), (2560, 1440)));
        assert_eq!(size_for(&standing(1199, 1000), (2560, 1440)), None);
        assert_eq!(size_for(&standing(3001, 1000), (2560, 1440)), None);
        assert_eq!(size_for(&standing(0, 0), (2560, 1440)), None);
    }

    /// Also on a monitor that is narrow itself.
    #[test]
    fn a_standing_shape_is_even_and_never_larger_than_the_monitor() {
        for monitor in [(1080, 1920), (1200, 1000), (1366, 768), (2560, 1440), (5120, 1440)] {
            for long in 1200..=3000u32 {
                let (w, h) = size_for(&standing(long, 1000), monitor).unwrap();
                assert!(w % 2 == 0 && h % 2 == 0 && w <= monitor.0 && h <= monitor.1, "{long} on {monitor:?}: {w}x{h}");
                assert!(w == monitor.0 || h == monitor.1);
                let off = f64::from(h) * 1000.0 / f64::from(long) - f64::from(w);
                assert!(off.abs() <= 1.01, "{long} on {monitor:?}: {w}x{h}");
            }
        }
    }

    #[test]
    fn a_standing_shape_is_drawn_in_the_middle_and_the_others_come_to_it() {
        let now = vec![monitor("main", 0, 0, 2560, 1440), monitor("left", -2560, 0, 2560, 1440)];
        let next = plan_for(&now, "main", &standing(2800, 1752)).unwrap();
        assert_eq!((at(&next, "main"), at(&next, "left")), ((0, 0, 902, 1440), (-2560, 0, 2560, 1440)));
        assert_eq!((next[0].signal, next[0].region), ((2560, 1440), [829, 0, 1731, 1440]));
        let next = plan_for(&now, "left", &standing(2800, 1752)).unwrap();
        assert_eq!((at(&next, "main"), at(&next, "left")), ((0, 0, 2560, 1440), (-902, 0, 902, 1440)));
        for along in (-1000..2500).step_by(70) {
            for (x, y) in [(2560, along), (-1920, along), (along, 1440), (along, -1080)] {
                let now = vec![monitor("a", 0, 0, 2560, 1440), monitor("b", x, y, 1920, 1080)];
                if now[0].touches(&now[1]) {
                    let next = plan_for(&now, "a", &standing(2800, 1752)).unwrap();
                    assert!(!next[0].covers(&next[1]) && next[0].touches(&next[1]), "{now:?}");
                }
            }
        }
    }

    /// For two columns nobody is to see the screen go black.
    #[test]
    fn a_shape_within_a_hundredth_of_the_monitors_own_changes_nothing() {
        let now = vec![monitor("a", 0, 0, 2560, 1600), monitor("b", 2560, 0, 1920, 1080)];
        assert_eq!(plan(&now, "a", (2800, 1752)).as_ref(), Some(&now));
        assert_eq!(plan(&now, "a", (2560, 1600)).as_ref(), Some(&now));
        // 24 columns are less, 26 are more.
        assert_eq!(size((2536, 1600), (2560, 1600)), Some((2536, 1600)));
        assert_eq!(plan(&now, "a", (2536, 1600)).as_ref(), Some(&now));
        assert_eq!(plan(&now, "a", (2534, 1600)).unwrap()[0].width, 2534);
        // And so for lines.
        assert_eq!(plan(&now, "a", (2560, 1586)).as_ref(), Some(&now));
        assert_eq!(plan(&now, "a", (2560, 1584)).unwrap()[0].height, 1584);
    }

    #[test]
    fn every_size_is_even_no_larger_than_the_monitor_and_of_the_phones_shape() {
        for monitor in [
            (1280, 800),
            (1366, 768),
            (1920, 1080),
            (2560, 1440),
            (2560, 1600),
            (3440, 1440),
            (3840, 2160),
            (5120, 1440),
        ] {
            for long in 1200..=3000u32 {
                let (w, h) = size((long, 1000), monitor).unwrap();
                assert!(w % 2 == 0 && h % 2 == 0 && w <= monitor.0 && h <= monitor.1, "{long} on {monitor:?}: {w}x{h}");
                assert!(w == monitor.0 || h == monitor.1);
                // Not off by more than one line or column.
                let off = f64::from(w) * 1000.0 / f64::from(long) - f64::from(h);
                assert!(off.abs() <= f64::from(long) / 1000.0 * 1.01, "{long} on {monitor:?}: {w}x{h}");
            }
        }
    }

    fn at(all: &Layout, key: &str) -> (i32, i32, i32, i32) {
        let m = all.iter().find(|m| m.key == key).unwrap();
        (m.x, m.y, m.width, m.height)
    }

    #[test]
    fn it_is_drawn_in_the_middle_of_the_unchanged_signal() {
        let now = vec![monitor("a", 0, 0, 2560, 1440)];
        let next = plan(&now, "a", PHONE).unwrap();
        assert_eq!(next[0].region, [0, 123, 2560, 1317]);
        assert_eq!(next[0].signal, (2560, 1440));
        let next = plan(&now, "a", (1920, 1200)).unwrap();
        assert_eq!(next[0].region, [128, 0, 2432, 1440]);
        // A smaller desktop that Windows enlarges stays as much enlarged.
        let small = Monitor { signal: (2560, 1440), region: [0, 0, 2560, 1440], ..monitor("a", 0, 0, 1280, 720) };
        let next = plan(&vec![small], "a", PHONE).unwrap();
        assert_eq!((next[0].height, next[0].region), (596, [0, 124, 2560, 1316]));
    }

    #[test]
    fn the_owners_two_monitors_stay_side_by_side() {
        let now = vec![monitor("main", 0, 0, 2560, 1440), monitor("left", -2560, 0, 2560, 1440)];
        let next = plan(&now, "main", PHONE).unwrap();
        assert_eq!(at(&next, "main"), (0, 0, 2560, 1194));
        assert_eq!(at(&next, "left"), (-2560, 0, 2560, 1440));
        let next = plan(&now, "left", PHONE).unwrap();
        assert_eq!(at(&next, "left"), (-2560, 0, 2560, 1194));
        assert_eq!(at(&next, "main"), (0, 0, 2560, 1440));
    }

    #[test]
    fn a_monitor_below_comes_up_and_one_above_comes_down() {
        let below = vec![monitor("a", 0, 0, 2560, 1440), monitor("b", 300, 1440, 1920, 1080)];
        let next = plan(&below, "a", PHONE).unwrap();
        assert_eq!(at(&next, "b"), (300, 1194, 1920, 1080));
        // The main one never moves: the one above it does, though it is the one changed.
        let above = vec![monitor("a", 0, -1440, 2560, 1440), monitor("main", 0, 0, 1920, 1080)];
        let next = plan(&above, "a", PHONE).unwrap();
        assert_eq!(at(&next, "a"), (0, -1194, 2560, 1194));
        assert_eq!(at(&next, "main"), (0, 0, 1920, 1080));
    }

    #[test]
    fn a_monitor_beside_follows_a_narrower_one() {
        let squarer = (1920, 1200);
        let now = vec![
            monitor("a", 0, 0, 2560, 1440),
            monitor("b", 2560, 0, 1920, 1080),
            monitor("c", 4480, 0, 1920, 1080),
            monitor("d", -1920, 0, 1920, 1080),
        ];
        let next = plan(&now, "a", squarer).unwrap();
        assert_eq!(at(&next, "a"), (0, 0, 2304, 1440));
        assert_eq!((at(&next, "b").0, at(&next, "c").0, at(&next, "d").0), (2304, 4224, -1920));
        // The changed one is left of the main one: it goes to it.
        let now = vec![monitor("a", -2560, 0, 2560, 1440), monitor("main", 0, 0, 1920, 1080)];
        assert_eq!(at(&plan(&now, "a", squarer).unwrap(), "a"), (-2304, 0, 2304, 1440));
    }

    #[test]
    fn one_that_was_level_with_the_lower_edge_is_not_left_hanging() {
        let now = vec![monitor("a", 0, 0, 2560, 1440), monitor("b", 2560, 1300, 1920, 1080)];
        let next = plan(&now, "a", PHONE).unwrap();
        assert_eq!(at(&next, "b"), (2560, 1094, 1920, 1080));
        // Still beside it: not moved.
        let now = vec![monitor("a", 0, 0, 2560, 1440), monitor("b", 2560, 1000, 1920, 1080)];
        assert_eq!(at(&plan(&now, "a", PHONE).unwrap(), "b"), (2560, 1000, 1920, 1080));
    }

    #[test]
    fn one_below_two_that_still_holds_on_to_the_other_stays() {
        let now = vec![
            monitor("a", 0, 0, 2560, 1440),
            monitor("b", 2560, 0, 2560, 1440),
            monitor("c", 1280, 1440, 2560, 1440),
        ];
        let next = plan(&now, "a", PHONE).unwrap();
        assert_eq!(at(&next, "c"), (1280, 1440, 2560, 1440));
    }

    #[test]
    fn nothing_overlaps_or_comes_apart_wherever_the_neighbour_is() {
        for phone in [PHONE, (1920, 1200), (3000, 1000), (1200, 1000)] {
            for along in (-1000..2500).step_by(70) {
                for (x, y) in [(2560, along), (-1920, along), (along, 1440), (along, -1080)] {
                    let now = vec![monitor("a", 0, 0, 2560, 1440), monitor("b", x, y, 1920, 1080)];
                    if !now[0].touches(&now[1]) {
                        continue;
                    }
                    // Whichever of the two is the main one.
                    let mut other = now.clone();
                    for m in &mut other {
                        (m.x, m.y) = (m.x - x, m.y - y);
                    }
                    for (now, key) in [(&now, "a"), (&now, "b"), (&other, "a"), (&other, "b")] {
                        let next = plan(now, key, phone).unwrap();
                        assert!(!next[0].covers(&next[1]) && next[0].touches(&next[1]), "{phone:?} {key} {now:?}");
                        assert!(next.iter().any(|m| (m.x, m.y) == (0, 0)));
                    }
                }
            }
        }
    }

    /// Windows allows it, so a monitor that lies so is not moved for another one's sake.
    #[test]
    fn a_monitor_that_met_another_only_at_a_corner_stays() {
        let now = vec![
            monitor("main", 0, 0, 2560, 1440),
            monitor("corner", 2560, 1440, 1920, 1080),
            monitor("left", -2560, 0, 2560, 1440),
        ];
        let next = plan(&now, "left", PHONE).unwrap();
        assert_eq!(at(&next, "corner"), (2560, 1440, 1920, 1080));
        // Where the corner itself goes there is a gap to close, and going back opens it again.
        let next = plan(&now, "main", PHONE).unwrap();
        assert!(next[0].touches(&next[1]), "{next:?}");
        let mut back = next;
        (back[1].x, back[1].y) = (2560, 1440);
        assert_eq!(regrown(&now, &back, &now[0]).unwrap(), now);
    }

    /// What the person arranged around the smaller desktop has to make room when it grows.
    #[test]
    fn nothing_is_covered_when_it_grows_back_among_others() {
        let small = |x, y| Monitor { region: [0, 123, 2560, 1317], ..monitor("a", x, y, 2560, 1194) };
        let large = |x, y| monitor("a", x, y, 2560, 1440);
        // It holds on to the one on the right, and would lie under the one that grows.
        let now = vec![small(0, 0), monitor("b", 0, 1194, 2560, 1440), monitor("c", 2560, 0, 2560, 1440)];
        let next = changed(&now, &large(0, 0)).unwrap();
        assert_eq!(at(&next, "a"), (0, 0, 2560, 1440));
        assert_eq!(at(&next, "b"), (0, 1440, 2560, 1440));
        assert_eq!(at(&next, "c"), (2560, 0, 2560, 1440));
        for bx in (-1800..2500).step_by(430) {
            for cy in (-1000..1100).step_by(210) {
                for main in 0..3 {
                    let mut now =
                        vec![small(0, 0), monitor("b", bx, 1194, 1920, 1080), monitor("c", 2560, cy, 1920, 1080)];
                    let (x, y) = (now[main].x, now[main].y);
                    for m in &mut now {
                        (m.x, m.y) = (m.x - x, m.y - y);
                    }
                    if now[1].covers(&now[2]) {
                        continue;
                    }
                    let next = changed(&now, &large(0, 0)).unwrap_or_else(|| panic!("{now:?}"));
                    for (i, one) in next.iter().enumerate() {
                        assert!(next[i + 1..].iter().all(|m| !one.covers(m)), "{now:?}: {next:?}");
                    }
                    assert_eq!(joined(&now, &next, 0, &[]).len(), 3, "{now:?}: {next:?}");
                    assert_eq!((next[main].x, next[main].y), (0, 0));
                }
            }
        }
    }

    #[test]
    fn a_monitor_that_cannot_is_left_alone() {
        let now = vec![Monitor { able: false, ..monitor("a", 0, 0, 1440, 2560) }];
        assert_eq!(plan(&now, "a", PHONE), None);
        assert_eq!(plan(&now, "gone", PHONE), None);
    }
}
