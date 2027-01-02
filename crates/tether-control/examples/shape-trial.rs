//! The smallest real test of a monitor in the phone's shape. Only for the owner of the PC, or
//! with his yes: with `--part1` or `--part2` it really changes the monitor for some seconds.
//! Run the built program itself in an ordinary PowerShell window, never through cargo: what
//! ends cargo, or an agent's shell, ends every process it began, the second one too.
//!
//! * `shape-trial`: prints the plan and what it reads of the monitors. Changes nothing.
//! * `shape-trial <monitor> --part1`: 1920x1200, which the driver lists already, drawn in the
//!   middle of the unchanged signal for about 6 seconds, and back.
//! * `shape-trial <monitor> --size 1920x1080`: the same with a size Windows lists, as "PC
//!   resolution" on the phone sets it. Only one that fits the monitor's signal as it is.
//! * `shape-trial <monitor> --part2`: only if part 1 was good. Adds the size of a phone of
//!   3088x1440 to the driver's list, uses it for 5 seconds, goes back and removes it.
//! * `shape-trial <monitor> --tablet`: the shape of a tablet of 2800x1752 that stands, 8 seconds
//!   and back, and then that of one that lies, the same. Each size is added for it and removed
//!   again, unless it is there already.
//! * `shape-trial <monitor> --remove`: takes those sizes off the driver's list again, should part
//!   2 or the tablet have left one there.
//!
//! The monitor is named as the program names it when it only reads. The main one is refused.
//! Before anything changes a second process is there: when the test ends, however it ends, or
//! after 25 seconds, it puts back whatever is left.

#[cfg(windows)]
fn main() {
    std::process::exit(real::main());
}

#[cfg(not(windows))]
fn main() {}

use std::io::Write;
use std::time::Duration;

use tether_control::shape::{
    alike, changed, exactly, is_kept, plan_for, put_back, size_for, standing, with_size, Display, Filled, Held, Layout,
    Monitor, Outcome, Size, Sizes, Spent,
};
use tether_link::screen::PhoneShape;

/// The phone the design was made for, lying down.
const PHONE: PhoneShape = PhoneShape { width: 3088, height: 1440, upright: false };
/// And the tablet. The one that stands is the one nobody has seen on a monitor yet.
const LIES: PhoneShape = PhoneShape { width: 2800, height: 1752, upright: false };
const STANDS: PhoneShape = PhoneShape { upright: true, ..LIES };
/// Listed by the driver already.
const LISTED: (i32, i32) = (1920, 1200);
/// The second process waits this long for the end of the test.
const GUARD: Duration = Duration::from_secs(25);
/// No change is begun later than this, so that the second process is never in its way.
const BEGIN_WITHIN: Duration = Duration::from_secs(12);
const SETTLE: Duration = Duration::from_secs(1);
/// So long is each shape of the tablet shown.
const TABLET: Duration = Duration::from_secs(8);

/// Whether what Windows has saved is as before. Not if it does not tell.
fn is_told_kept(display: &dyn Display, held: &Held) -> bool {
    display.saved().is_some_and(|saved| is_kept(Some(&saved), held))
}

/// So often is it looked at whether everything is back. The screens are changed three times at
/// most for it.
const TRIES: u32 = 5;
/// The part that only removes.
const REMOVE: u8 = 3;
/// And the one that shows the shape of a tablet.
const SHAPED: u8 = 4;

#[derive(Debug, PartialEq)]
enum Asked {
    Plan,
    Part(u8, String),
    Size((i32, i32), String),
    Tablet(String),
    Guard,
}

fn asked(args: &[String]) -> Result<Asked, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => Ok(Asked::Plan),
        ["--guard"] => Ok(Asked::Guard),
        [name, "--part1"] | ["--part1", name] if !name.starts_with("--") => Ok(Asked::Part(1, name.to_string())),
        [name, "--part2"] | ["--part2", name] if !name.starts_with("--") => Ok(Asked::Part(2, name.to_string())),
        [name, "--tablet"] | ["--tablet", name] if !name.starts_with("--") => Ok(Asked::Tablet(name.to_string())),
        [name, "--remove"] | ["--remove", name] if !name.starts_with("--") => Ok(Asked::Part(REMOVE, name.to_string())),
        [name, "--size", listed] | ["--size", listed, name] if !name.starts_with("--") => {
            let sides = listed.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            sides.map(|sides| Asked::Size(sides, name.to_string())).ok_or("Say the size as 1920x1080.".into())
        }
        _ => {
            Err("Say `shape-trial`, or `shape-trial <monitor>` with --part1, --size 1920x1080, --part2, --tablet or --remove."
                .into())
        }
    }
}

/// The one monitor of that name. Never the main one.
fn choose(all: &[(String, Monitor)], name: &str) -> Result<Monitor, String> {
    let same: Vec<&Monitor> = all.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, m)| m).collect();
    match same.as_slice() {
        [m] if (m.x, m.y) == (0, 0) => Err("That is the main monitor: this test never touches it.".into()),
        [m] if !m.able => Err("That monitor cannot: it is upright, duplicated, or on another card than AMD's.".into()),
        [m] => Ok((*m).clone()),
        [] => Err(format!("No monitor is called {name}.")),
        _ => Err(format!("{} monitors are called {name}.", same.len())),
    }
}

/// The layout with that monitor's desktop so large, enlarged as far as its signal allows and
/// in the middle of it.
fn part1(now: &Layout, m: &Monitor) -> Option<Layout> {
    let (across, down) = (m.signal.0 * LISTED.1, m.signal.1 * LISTED.0);
    let (wide, high) = if across > down {
        (m.signal.1 * LISTED.0 / LISTED.1, m.signal.1)
    } else {
        (m.signal.0, m.signal.0 * LISTED.1 / LISTED.0)
    };
    let (left, top) = ((m.signal.0 - wide) / 2, (m.signal.1 - high) / 2);
    let region = [left, top, left + wide, top + high];
    changed(now, &Monitor { width: LISTED.0, height: LISTED.1, region, ..m.clone() })
}

/// The size that is added for a shape. Reckoned from the signal, so that it is the same one
/// whatever the desktop is like by now.
fn new_size(m: &Monitor, shape: &PhoneShape) -> Option<Size> {
    let (width, height) = size_for(shape, m.signal)?;
    Some(Size { key: m.key.clone(), width, height })
}

/// The same, unless Windows would take it already: then it is not this test's to remove, nor the
/// second process's.
fn to_add(display: &dyn Display, m: &Monitor, shape: &PhoneShape) -> Option<Size> {
    let there = || Some(display.takes(&plan_for(&display.now()?, &m.key, shape)?));
    new_size(m, shape).filter(|_| there() == Some(false))
}

/// What everything goes back to.
fn as_it_is(display: &dyn Display, before: &Layout) -> Held {
    let key = before.first().map(|m| m.key.clone()).unwrap_or_default();
    let standing = standing(display).unwrap_or_default();
    Held { key, before: before.clone(), windows: Vec::new(), ..standing }
}

/// What Windows has saved, or `before` itself where that does not help, until it is seen to be
/// so. The first is how often it was tried.
fn restore(display: &dyn Display, held: &mut Held, rest: Duration, wait: &dyn Fn(Duration)) -> (u32, bool) {
    held.spent = Spent::default();
    for i in 1..=TRIES {
        if put_back(display, held, true, rest) == Outcome::Back {
            return (i, true);
        }
        wait(SETTLE);
    }
    (TRIES, false)
}

fn words(m: &Monitor) -> String {
    let [left, top, right, bottom] = m.region;
    format!(
        "desktop {}x{} at {},{}; signal {}x{} at {}.{:03} Hz, drawn on {left},{top} to {right},{bottom}",
        m.width,
        m.height,
        m.x,
        m.y,
        m.signal.0,
        m.signal.1,
        m.rate / 1000,
        m.rate % 1000
    )
}

/// All the test needs; the tests below give it pretend ones.
struct Trial<'a> {
    display: &'a dyn Display,
    sizes: &'a dyn Sizes,
    /// The driver's own list, as text.
    list: &'a dyn Fn(&str) -> Result<String, String>,
    /// The size the capture sees of the screen at that corner.
    see: &'a dyn Fn((i32, i32)) -> Result<(u32, u32), String>,
    wait: &'a dyn Fn(Duration),
    /// There is time left, and the second process is there.
    go: &'a dyn Fn() -> bool,
    say: &'a dyn Fn(String),
    /// What Windows is given to choose a scale for another size.
    rest: Duration,
}

impl Trial<'_> {
    fn say(&self, line: impl Into<String>) {
        (self.say)(line.into());
    }

    /// Everything as it was saved and nothing in full screen, or no test.
    fn before(&self) -> Option<Layout> {
        let now = self.display.now()?;
        if self.display.full_screen() != Filled::No {
            self.say("STOP: something is in full screen. Nothing was changed.");
            return None;
        }
        if !self.display.saved().is_some_and(|saved| alike(&saved, &now)) {
            self.say("STOP: the monitors are not as Windows has saved them, so there is no sure way back. Nothing was changed.");
            return None;
        }
        Some(now)
    }

    /// Nothing of this is ever to be saved: Windows would go back to it by itself later.
    fn saved(&self, held: &Held) -> bool {
        let kept = is_told_kept(self.display, held);
        self.say(format!("  what Windows has saved is as before: {}", yes(kept)));
        kept
    }

    /// Show `to` for that long, say what is seen, and go back. True if all of it went well.
    fn show(&self, key: &str, before: &Layout, to: &Layout, how_long: Duration) -> bool {
        if !(self.go)() {
            self.say("STOP: too late to begin, or the second process is gone.");
            return false;
        }
        let mut held = as_it_is(self.display, before);
        held.windows = self.display.windows();
        let from = std::time::Instant::now();
        let set = self.display.set(to, false);
        self.say(format!("change: {} in {} ms", outcome(set), from.elapsed().as_millis()));
        let mut good = set.is_ok();
        if good {
            (self.wait)(SETTLE);
            let now = self.display.now().unwrap_or_default();
            let as_asked = exactly(&now, to);
            for m in &now {
                self.say(format!("  {}: {}", if m.key == key { "this monitor" } else { "another" }, words(m)));
            }
            self.say(format!("  as asked for: {}", yes(as_asked)));
            good = as_asked;
            if let Some(m) = now.iter().find(|m| m.key == key) {
                match (self.see)((m.x, m.y)) {
                    Ok((width, height)) => {
                        let same = (width as i32, height as i32) == (m.width, m.height);
                        self.say(format!("  the capture sees {width}x{height}: the desktop's size: {}", yes(same)));
                        good &= same;
                    }
                    Err(why) => {
                        self.say(format!("  the capture sees nothing: {why}"));
                        good = false;
                    }
                }
            }
            good &= self.saved(&held);
            (self.wait)(how_long.saturating_sub(SETTLE));
        }
        let back = self.back(&mut held);
        let moved = self.display.windows().iter().filter(|w| !held.windows.contains(w)).count();
        self.say(format!("windows that are elsewhere than before: {moved}"));
        good && back
    }

    fn back(&self, held: &mut Held) -> bool {
        let from = std::time::Instant::now();
        let (tries, is_back) = restore(self.display, held, self.rest, self.wait);
        let took = from.elapsed().as_millis();
        self.say(format!("back: all monitors as before: {}, at try {tries}, in {took} ms", yes(is_back)));
        is_back
    }

    fn first(&self, m: &Monitor) -> bool {
        let Some(before) = self.before() else { return false };
        let to = part1(&before, m);
        let Some(to) = to.filter(|to| self.display.takes(to)) else {
            self.say("STOP: Windows would not take it. Nothing was changed.");
            return false;
        };
        self.show(&m.key, &before, &to, Duration::from_secs(6))
    }

    /// As "PC resolution" does it.
    fn listed(&self, m: &Monitor, size: (i32, i32)) -> bool {
        let Some(before) = self.before() else { return false };
        if size == (m.width, m.height) {
            self.say("STOP: it has that size already. Nothing was changed.");
            return false;
        }
        let Some(to) = with_size(&before, &m.key, size).filter(|to| self.display.takes(to)) else {
            self.say("STOP: Windows would not take it with the signal as it is. Nothing was changed.");
            return false;
        };
        self.show(&m.key, &before, &to, Duration::from_secs(6))
    }

    fn second(&self, m: &Monitor) -> bool {
        self.shaped(m, &PHONE, Duration::from_secs(5))
    }

    /// As "Match phone" and "Match tablet" do it.
    fn shaped(&self, m: &Monitor, shape: &PhoneShape, how_long: Duration) -> bool {
        let Some(before) = self.before() else { return false };
        let new = new_size(m, shape).filter(|_| (m.width, m.height) == m.signal);
        let (Some(new), Some(to)) = (new, plan_for(&before, &m.key, shape)) else {
            self.say("STOP: this monitor has no such size. Nothing was changed.");
            return false;
        };
        let (width, height) = (new.width, new.height);
        if self.display.takes(&to) {
            self.say(format!("{width}x{height} is there already: it is used as it is, and stays in the list"));
            return self.show(&m.key, &before, &to, how_long);
        }
        let list = match (self.list)(&m.key) {
            Ok(list) => list,
            Err(why) => {
                self.say(format!("STOP: {why}. Nothing was changed."));
                return false;
            }
        };
        self.say(format!("the driver's list before:\n{list}"));
        if !(self.go)() {
            self.say("STOP: the second process is gone. Nothing was changed.");
            return false;
        }
        let mut held = as_it_is(self.display, &before);
        let from = std::time::Instant::now();
        let added = self.sizes.add(&new);
        let took = from.elapsed().as_millis();
        self.say(format!("adding {width}x{height}: {} in {took} ms", added.as_ref().err().map_or("done", |e| &e.why)));
        let mut good = false;
        if added.is_ok() {
            // Windows may need a moment to hear of it.
            let listed = (0..6).any(|i| {
                (self.wait)(Duration::from_millis(if i == 0 { 0 } else { 500 }));
                self.display.takes(&to)
            });
            self.say(format!("  Windows would take it: {}", yes(listed)));
            match (self.list)(&m.key) {
                Ok(list) => self.say(format!("  the driver's list now:\n{list}")),
                Err(why) => self.say(format!("  the driver's list now: {why}")),
            }
            let still = self.display.now().is_some_and(|now| exactly(&now, &before));
            self.say(format!("  the monitors stayed as they were: {}", yes(still)));
            let still = self.saved(&held) && still;
            if !still {
                self.say("STOP: adding the size changed something by itself.");
            }
            good = listed && still && self.show(&m.key, &before, &to, how_long);
        }
        // Also when adding said no: it may be there all the same.
        let back = self.back(&mut held);
        let gone = self.gone(&new);
        let kept = self.saved(&held);
        let same = (self.list)(&m.key).is_ok_and(|now| now == list);
        self.say(format!("the driver's list is as before: {}", yes(same)));
        // Removing it may have changed something as well.
        self.back(&mut held) && good && back && gone && same && kept
    }

    fn gone(&self, new: &Size) -> bool {
        let gone = self.sizes.remove(new);
        self.say(format!("removing {}x{}: gone: {}", new.width, new.height, yes(gone)));
        gone
    }

    fn remove(&self, m: &Monitor) -> bool {
        let Some(before) = self.before() else { return false };
        let mut held = as_it_is(self.display, &before);
        let all = [PHONE, LIES, STANDS].iter().filter_map(|shape| new_size(m, shape));
        // What the driver does not say is tried.
        let there = all.filter(|new| self.sizes.listed(new).unwrap_or(true));
        // One that stays does not keep the others.
        let gone = there.filter(|new| !self.gone(new)).count() == 0;
        let kept = self.saved(&held);
        self.back(&mut held) && gone && kept
    }
}

fn outcome(set: Result<(), i32>) -> String {
    set.err().map_or("done".into(), |code| format!("REFUSED with {code}"))
}

fn yes(is_so: bool) -> &'static str {
    if is_so {
        "yes"
    } else {
        "NO"
    }
}

/// What the second process does when the test has ended, or has not.
fn clean_up(
    display: &dyn Display,
    sizes: &dyn Sizes,
    held: &mut Held,
    new: Option<&Size>,
    rest: Duration,
    wait: &dyn Fn(Duration),
) -> String {
    let kept = is_told_kept(display, held);
    let (tries, is_back) = restore(display, held, rest, wait);
    let mut said = format!("all monitors as before: {}, at try {tries}", yes(is_back));
    if !kept {
        said += "; what Windows has saved was NOT as before";
    }
    if let Some(new) = new {
        said += &format!("; the added size is gone: {}", yes(sizes.remove(new)));
        said += &format!("; still as before: {}", yes(restore(display, held, rest, wait).1));
    }
    said
}

/// For the second process, whose reader may be gone: that must not stop it.
fn tell(line: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

#[cfg(windows)]
mod real {
    use std::io::{BufRead, BufReader, Read};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::channel;
    use std::time::Instant;

    use tether_control::screens::{named_monitors, real_pixels, Screens};
    use tether_control::{sizes_report, Driver};

    use super::*;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const REST: Duration = Duration::from_millis(250);

    pub fn main() -> i32 {
        real_pixels();
        let args: Vec<String> = std::env::args().skip(1).collect();
        match asked(&args) {
            Ok(Asked::Plan) => {
                reads();
                0
            }
            Ok(Asked::Guard) => guard(),
            Ok(Asked::Part(part, name)) => match choose(&named_monitors(), &name) {
                Ok(m) => i32::from(!test(part, None, &PHONE, &m)),
                Err(why) => {
                    tell(&format!("{why} Nothing was changed."));
                    2
                }
            },
            Ok(Asked::Size(size, name)) => match choose(&named_monitors(), &name) {
                Ok(m) => i32::from(!test(1, Some(size), &PHONE, &m)),
                Err(why) => {
                    tell(&format!("{why} Nothing was changed."));
                    2
                }
            },
            // Each with a second process of its own, and the other only if the first was good.
            Ok(Asked::Tablet(name)) => match choose(&named_monitors(), &name) {
                Ok(m) => i32::from(![STANDS, LIES].iter().all(|shape| test(SHAPED, None, shape, &m))),
                Err(why) => {
                    tell(&format!("{why} Nothing was changed."));
                    2
                }
            },
            Err(why) => {
                tell(&why);
                2
            }
        }
    }

    /// Questions only: to Windows, and to AMD's library.
    fn reads() {
        let now = Screens.now().unwrap_or_default();
        let saved = Screens.saved().unwrap_or_default();
        tell("Nothing is changed by this. What is read:");
        for (name, m) in named_monitors() {
            let main = (m.x, m.y) == (0, 0);
            tell(&format!("{name}{}: {}", if main { " (the main one)" } else { "" }, words(&m)));
            for look in Screens.looks().iter().filter(|l| l.key == m.key) {
                let percent = look.percent.map_or("not told".into(), |p| format!("{p} %"));
                let hdr = look.hdr.map_or("no", |on| if on { "on" } else { "off" });
                tell(&format!("  scale: {percent}; HDR: {hdr}"));
            }
            tell(&format!("  its shape can be changed: {}", yes(m.able)));
            if !m.able {
                continue;
            }
            tell(&format!("  the driver: {}", sizes_report(&m.key).unwrap_or_else(|e| e)));
            if main {
                continue;
            }
            let first = part1(&now, &m).is_some_and(|to| Screens.takes(&to));
            tell(&format!("  part 1: Windows would take 1920x1200 in the middle: {}", yes(first)));
            for (what, shape) in [("part 2", PHONE), ("tablet, standing", STANDS), ("tablet, lying", LIES)] {
                if let (Some(new), Some(to)) = (new_size(&m, &shape), plan_for(&now, &m.key, &shape)) {
                    let there = yes(Screens.takes(&to));
                    tell(&format!("  {what}: {}x{}, listed already: {there}", new.width, new.height));
                }
            }
        }
        tell(&format!("as Windows has saved them: {}", yes(alike(&now, &saved))));
        tell(&format!("something is in full screen: {}", yes(Screens.full_screen() != Filled::No)));
        tell("");
        tell("The plan, each part only when it is asked for, with a second process first that puts");
        tell("everything back at the end or after 25 seconds:");
        tell("  shape-trial <monitor> --part1   1920x1200 in the middle of the same signal, 6 s, and back");
        tell("  shape-trial <monitor> --size 1920x1080   the same with a size Windows lists");
        tell("  shape-trial <monitor> --part2   add the phone's size, use it 5 s, go back, remove it");
        tell("  shape-trial <monitor> --tablet  add a standing tablet's size, use it 8 s, go back, remove it;");
        tell("                                  then the same with that of a lying one");
        tell("  shape-trial <monitor> --remove  only if one of those was left in the driver's list");
    }

    /// `listed`: that size, in place of the one of part 1.
    fn test(part: u8, listed: Option<(i32, i32)>, shape: &PhoneShape, m: &Monitor) -> bool {
        let new = match part {
            1 => None,
            REMOVE => new_size(m, shape),
            _ => to_add(&Screens, m, shape),
        };
        let begun = Instant::now();
        let guard = match start_guard(&new) {
            Ok(guard) => std::cell::RefCell::new(guard),
            Err(why) => {
                tell(&format!("STOP: no second process: {why}. Nothing was changed."));
                return false;
            }
        };
        tell("the second process is there");
        let trial = Trial {
            display: &Screens,
            sizes: &Driver,
            list: &sizes_report,
            see: &tether_win::screen::seen_size,
            wait: &std::thread::sleep,
            go: &|| begun.elapsed() < BEGIN_WITHIN && matches!(guard.borrow_mut().try_wait(), Ok(None)),
            say: &|line| tell(&line),
            rest: REST,
        };
        let good = match (part, listed) {
            (_, Some(size)) => trial.listed(m, size),
            (1, _) => trial.first(m),
            (2, _) => trial.second(m),
            (SHAPED, _) => trial.shaped(m, shape, TABLET),
            _ => trial.remove(m),
        };
        let mut guard = guard.into_inner();
        // Its sign that the test is over.
        drop(guard.stdin.take());
        let mut said = String::new();
        if let Some(mut out) = guard.stdout.take() {
            let _ = out.read_to_string(&mut said);
        }
        let _ = guard.wait();
        tell(&format!("the second process: {}", said.trim()));
        let what = match listed {
            Some((width, height)) => format!("{width}x{height}"),
            None if part == REMOVE => "removing".into(),
            None if part == SHAPED => format!("tablet, {}", if shape.upright { "standing" } else { "lying" }),
            None => format!("part {part}"),
        };
        tell(&format!("{} {what}", if good { "PASS" } else { "FAIL" }));
        good
    }

    /// It is there, and has seen how everything is, when this returns. Without a window, and
    /// so without the console: Ctrl+C or closing that ends only the test.
    fn start_guard(new: &Option<Size>) -> std::io::Result<Child> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--guard")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        let told = child.stdin.as_mut().map(|to| writeln!(to, "{}", serde_json::to_string(new).unwrap_or_default()));
        told.transpose()?;
        let mut ready = [0; 6];
        if let Some(out) = child.stdout.as_mut() {
            out.read_exact(&mut ready)?;
        }
        if &ready == b"ready\n" {
            Ok(child)
        } else {
            Err(std::io::Error::other("it did not begin"))
        }
    }

    fn guard() -> i32 {
        let begun = Instant::now();
        let mut input = BufReader::new(std::io::stdin());
        let mut line = String::new();
        // Started by hand, without a test: there is nothing to guard.
        let new = input.read_line(&mut line).ok().and_then(|_| serde_json::from_str::<Option<Size>>(&line).ok());
        let (Some(new), Some(before)) = (new, Screens.now()) else { return 2 };
        let mut held = as_it_is(&Screens, &before);
        tell("ready");
        let (over, ended) = channel::<()>();
        std::thread::spawn(move || {
            let _ = input.read_to_end(&mut Vec::new());
            drop(over);
        });
        let _ = ended.recv_timeout(GUARD.saturating_sub(begun.elapsed()));
        tell(&clean_up(&Screens, &Driver, &mut held, new.as_ref(), REST, &std::thread::sleep));
        0
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::Mutex;

    use tether_control::shape::{Look, Placed, Refused};

    use super::*;

    fn monitor(key: &str, x: i32) -> Monitor {
        let region = [0, 0, 2560, 1440];
        Monitor {
            key: key.into(),
            x,
            y: 0,
            width: 2560,
            height: 1440,
            signal: (2560, 1440),
            rate: 170_000,
            region,
            able: true,
            ..Monitor::default()
        }
    }

    /// Two pretend monitors and a pretend driver.
    struct Pretend {
        now: Mutex<Layout>,
        saved: Mutex<Layout>,
        /// And Windows saves what the driver has changed.
        saves: bool,
        done: Mutex<Vec<String>>,
        listed: Mutex<bool>,
        /// The driver takes the size and Windows never hears of it.
        deaf: bool,
        refuses: bool,
        game: bool,
        /// Windows says that it went back to what is saved, and did not.
        lies: bool,
        /// Adding a size changes the monitor.
        switches: bool,
    }

    impl Default for Pretend {
        fn default() -> Self {
            let both = vec![monitor("left", -2560), monitor("main", 0)];
            Pretend {
                now: Mutex::new(both.clone()),
                saved: Mutex::new(both),
                saves: false,
                done: Mutex::default(),
                listed: Mutex::default(),
                deaf: false,
                refuses: false,
                game: false,
                lies: false,
                switches: false,
            }
        }
    }

    impl Pretend {
        fn did(&self, what: &str) {
            self.done.lock().unwrap().push(what.into());
        }
        fn done(&self) -> Vec<String> {
            self.done.lock().unwrap().clone()
        }
    }

    impl Display for Pretend {
        fn now(&self) -> Option<Layout> {
            Some(self.now.lock().unwrap().clone())
        }
        fn saved(&self) -> Option<Layout> {
            Some(self.saved.lock().unwrap().clone())
        }
        fn takes(&self, layout: &Layout) -> bool {
            const ADDED: [(i32, i32); 3] = [(2560, 1194), (902, 1440), (2302, 1440)];
            let listed = *self.listed.lock().unwrap() && !self.deaf;
            layout.iter().all(|m| listed || !ADDED.contains(&(m.width, m.height)))
        }
        fn set(&self, layout: &Layout, saved: bool) -> Result<(), i32> {
            let m = layout.iter().find(|m| m.key == "left").unwrap();
            self.did(&format!("set {}x{} at {}{}", m.width, m.height, m.x, if saved { ", saved" } else { "" }));
            if self.refuses {
                return Err(31);
            }
            *self.now.lock().unwrap() = layout.clone();
            if saved {
                *self.saved.lock().unwrap() = layout.clone();
            }
            Ok(())
        }
        fn set_saved(&self) -> Result<(), i32> {
            self.did("set saved");
            if self.lies {
                return Ok(());
            }
            *self.now.lock().unwrap() = self.saved().unwrap();
            Ok(())
        }
        fn looks(&self) -> Vec<Look> {
            Vec::new()
        }
        fn set_percent(&self, _: &str, _: u16) -> bool {
            unreachable!("nothing differs");
        }
        fn set_hdr(&self, _: &str, _: bool) -> bool {
            unreachable!("nothing differs");
        }
        fn driver(&self) -> u64 {
            1
        }
        fn full_screen(&self) -> Filled {
            if self.game {
                Filled::Window
            } else {
                Filled::No
            }
        }
        fn windows(&self) -> Vec<Placed> {
            Vec::new()
        }
        fn move_window(&self, _: &Placed) {
            unreachable!("there are none");
        }
    }

    impl Sizes for Pretend {
        fn listed(&self, _: &Size) -> Result<bool, Refused> {
            Ok(*self.listed.lock().unwrap())
        }
        fn add(&self, size: &Size) -> Result<(), Refused> {
            self.did(&format!("add {}x{}", size.width, size.height));
            *self.listed.lock().unwrap() = true;
            if self.switches {
                self.now.lock().unwrap()[0].width = 1280;
            }
            if self.saves {
                self.saved.lock().unwrap()[0].width = 1280;
            }
            Ok(())
        }
        fn remove(&self, _: &Size) -> bool {
            self.did("remove");
            *self.listed.lock().unwrap() = false;
            true
        }
    }

    /// Runs a part on the left monitor. `goes`: how often there is still time to begin.
    fn run(pc: &Pretend, part: u8, goes: u32) -> (bool, String) {
        run_with(pc, goes, &|trial, m| match part {
            1 => trial.first(m),
            2 => trial.second(m),
            _ => trial.remove(m),
        })
    }

    fn run_with(pc: &Pretend, goes: u32, act: &dyn Fn(&Trial, &Monitor) -> bool) -> (bool, String) {
        let (left, said) = (Cell::new(goes), RefCell::new(Vec::new()));
        let trial = Trial {
            display: pc,
            sizes: pc,
            list: &|_| Ok(format!("listed: {}", *pc.listed.lock().unwrap())),
            see: &|at| {
                let now = pc.now().unwrap();
                let m = now.iter().find(|m| (m.x, m.y) == at).ok_or("no screen there")?;
                Ok((m.width as u32, m.height as u32))
            },
            wait: &|_| {},
            go: &|| left.replace(left.get().saturating_sub(1)) > 0,
            say: &|line| said.borrow_mut().push(line),
            rest: Duration::ZERO,
        };
        let good = act(&trial, &monitor("left", -2560));
        (good, said.into_inner().join("\n"))
    }

    #[test]
    fn without_a_part_it_only_reads_and_the_main_monitor_is_refused() {
        let ask = |line: &str| asked(&line.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(ask(""), Ok(Asked::Plan));
        assert_eq!(ask("Two --part1"), Ok(Asked::Part(1, "Two".into())));
        assert_eq!(ask("--part2 Two"), Ok(Asked::Part(2, "Two".into())));
        assert_eq!(ask("Two --remove"), Ok(Asked::Part(REMOVE, "Two".into())));
        assert_eq!(ask("Two --tablet"), Ok(Asked::Tablet("Two".into())));
        assert_eq!(ask("Two --size 1920x1080"), Ok(Asked::Size((1920, 1080), "Two".into())));
        for no in [
            "Two --size",
            "Two --size 1920",
            "Two --size big",
            "--size 1920x1080",
            "Two",
            "--part1",
            "--remove",
            "--remove --part1",
            "--tablet",
            "Two --tablet --part1",
            "--part1 --part2",
            "Two --part1 --part2",
            "Two --part3",
        ] {
            assert!(ask(no).is_err(), "{no}");
        }
        let all = vec![
            ("One".to_string(), monitor("main", 0)),
            ("Two".to_string(), monitor("left", -2560)),
            ("Same".to_string(), monitor("x", 2560)),
            ("Same".to_string(), monitor("y", 5120)),
            ("Upright".to_string(), Monitor { able: false, ..monitor("z", 7680) }),
        ];
        assert_eq!(choose(&all, "two").unwrap().key, "left");
        for no in ["One", "Same", "Upright", "Three"] {
            assert!(choose(&all, no).is_err(), "{no}");
        }
    }

    #[test]
    fn part_1_is_the_listed_size_in_the_middle_and_goes_back() {
        let now = vec![monitor("left", -2560), monitor("main", 0)];
        let to = part1(&now, &now[0]).unwrap();
        assert_eq!((to[0].x, to[0].width, to[0].height, to[0].region), (-1920, 1920, 1200, [128, 0, 2432, 1440]));
        assert_eq!(to[1], now[1]);
        let pc = Pretend::default();
        let (good, said) = run(&pc, 1, 9);
        assert!(good, "{said}");
        assert!(said.contains("the capture sees 1920x1200"), "{said}");
        assert_eq!(pc.done(), ["set 1920x1200 at -1920", "set saved"]);
        assert_eq!(pc.now(), pc.saved());
    }

    #[test]
    fn a_listed_size_is_shown_with_the_same_signal_and_goes_back() {
        let pc = Pretend::default();
        let (good, said) = run_with(&pc, 9, &|trial, m| trial.listed(m, (1920, 1080)));
        assert!(good, "{said}");
        assert_eq!(pc.done(), ["set 1920x1080 at -1920", "set saved"]);
        assert_eq!(pc.now(), pc.saved());
        // Larger than the signal, none at all, and the one it has.
        for size in [(3840, 2160), (0, 1080), (2560, 1440)] {
            let pc = Pretend::default();
            assert!(!run_with(&pc, 9, &|trial, m| trial.listed(m, size)).0);
            assert!(pc.done().is_empty(), "{:?}", pc.done());
        }
        let game = Pretend { game: true, ..Pretend::default() };
        assert!(!run_with(&game, 9, &|trial, m| trial.listed(m, (1920, 1080))).0);
        assert!(game.done().is_empty());
    }

    #[test]
    fn part_2_adds_uses_goes_back_and_removes() {
        let pc = Pretend::default();
        let (good, said) = run(&pc, 2, 9);
        assert!(good, "{said}");
        assert_eq!(pc.done(), ["add 2560x1194", "set 2560x1194 at -2560", "set saved", "remove"]);
        assert_eq!(pc.now(), pc.saved());
    }

    #[test]
    fn a_size_windows_does_not_hear_of_is_removed_and_never_set() {
        let pc = Pretend { deaf: true, ..Pretend::default() };
        assert!(!run(&pc, 2, 9).0);
        assert_eq!(pc.done(), ["add 2560x1194", "remove"]);
    }

    #[test]
    fn nothing_is_begun_in_a_game_with_other_monitors_than_saved_or_too_late() {
        for part in [1, 2] {
            let game = Pretend { game: true, ..Pretend::default() };
            let other = Pretend { saved: Mutex::new(vec![monitor("main", 0)]), ..Pretend::default() };
            let late = Pretend::default();
            for (pc, goes) in [(&game, 9), (&other, 9), (&late, 0)] {
                assert!(!run(pc, part, goes).0);
                assert!(pc.done().is_empty(), "{:?}", pc.done());
            }
        }
        // Adding took too long: the size goes again, and the monitor was never changed.
        let slow = Pretend::default();
        assert!(!run(&slow, 2, 1).0);
        assert_eq!(slow.done(), ["add 2560x1194", "remove"]);
    }

    #[test]
    fn a_refused_change_is_no_success_and_leaves_no_size() {
        let pc = Pretend { refuses: true, ..Pretend::default() };
        let (good, said) = run(&pc, 2, 9);
        assert!(!good && said.contains("REFUSED with 31"), "{said}");
        assert_eq!(pc.done(), ["add 2560x1194", "set 2560x1194 at -2560", "remove"]);
    }

    #[test]
    fn the_second_process_puts_back_only_what_is_left() {
        let pc = Pretend::default();
        let new = Size { key: "left".into(), width: 2560, height: 1194 };
        let clean_up = |pc: &Pretend, new| {
            let mut held = as_it_is(pc, &pc.saved().unwrap());
            super::clean_up(pc, pc, &mut held, new, Duration::ZERO, &|_| {})
        };
        clean_up(&pc, None);
        assert!(pc.done().is_empty());
        // The test died in the middle.
        pc.now.lock().unwrap()[0].height = 1194;
        *pc.listed.lock().unwrap() = true;
        clean_up(&pc, Some(&new));
        assert_eq!(pc.done(), ["set saved", "remove"]);
        assert_eq!(pc.now(), pc.saved());
        // Windows' own way back does nothing: the same is asked for by its numbers.
        let pc = Pretend { lies: true, ..Pretend::default() };
        pc.now.lock().unwrap()[0].height = 1194;
        let said = clean_up(&pc, None);
        assert_eq!(pc.done(), ["set saved", "set 2560x1440 at -2560"]);
        assert!(said.contains("as before: yes"), "{said}");
        // And when that is refused as well it is tried again, and said.
        let pc = Pretend { lies: true, refuses: true, ..Pretend::default() };
        pc.now.lock().unwrap()[0].height = 1194;
        let said = clean_up(&pc, None);
        assert_eq!(pc.done().len(), 1 + TRIES as usize, "{:?}", pc.done());
        assert!(said.contains("as before: NO"), "{said}");
    }

    #[test]
    fn if_adding_changes_the_monitor_it_goes_back_and_nothing_else_is_tried() {
        let pc = Pretend { switches: true, ..Pretend::default() };
        let (good, said) = run(&pc, 2, 9);
        assert!(!good && said.contains("changed something by itself"), "{said}");
        assert_eq!(pc.done(), ["add 2560x1194", "set saved", "remove"]);
        assert_eq!(pc.now(), pc.saved());
    }

    /// What is on now is as before, and what Windows has saved is not.
    #[test]
    fn what_windows_has_saved_is_looked_at_and_put_right() {
        let pc = Pretend { saves: true, ..Pretend::default() };
        let before = pc.saved();
        let (good, said) = run(&pc, 2, 9);
        assert!(!good && said.contains("what Windows has saved is as before: NO"), "{said}");
        assert_eq!((pc.saved(), pc.now()), (before.clone(), before), "{said}");
        let (good, said) = run(&Pretend::default(), 2, 9);
        assert!(good && said.contains("what Windows has saved is as before: yes"), "{said}");
    }

    #[test]
    fn a_size_that_was_left_is_removed() {
        let pc = Pretend::default();
        *pc.listed.lock().unwrap() = true;
        assert!(run(&pc, REMOVE, 9).0);
        assert_eq!(pc.done(), ["remove"]);
        assert!(!*pc.listed.lock().unwrap());
    }

    /// A driver's list with a phone's size that does not go, and those of the tablet, that do.
    struct Stubborn(Mutex<Vec<i32>>);

    impl Sizes for Stubborn {
        fn listed(&self, size: &Size) -> Result<bool, Refused> {
            Ok(self.0.lock().unwrap().contains(&size.height) || self.0.lock().unwrap().contains(&size.width))
        }
        fn add(&self, _: &Size) -> Result<(), Refused> {
            unreachable!("removing adds nothing")
        }
        fn remove(&self, size: &Size) -> bool {
            self.0.lock().unwrap().retain(|side| *side != size.width);
            !self.listed(size).unwrap()
        }
    }

    #[test]
    fn a_size_that_does_not_go_does_not_keep_the_others() {
        let (pc, sizes) = (Pretend::default(), Stubborn(Mutex::new(vec![1194, 2302, 902])));
        let (good, said) = run_with(&pc, 9, &|trial, m| Trial { sizes: &sizes, ..*trial }.remove(m));
        assert!(!good, "{said}");
        assert_eq!(*sizes.0.lock().unwrap(), [1194], "{said}");
    }

    /// The one that stands and the one that lies.
    const TABLETS: [(PhoneShape, &str, &str); 2] =
        [(STANDS, "902x1440", "set 902x1440 at -902"), (LIES, "2302x1440", "set 2302x1440 at -2302")];

    #[test]
    fn each_shape_of_the_tablet_is_added_shown_for_eight_seconds_and_removed() {
        for (shape, size, set) in TABLETS {
            let pc = Pretend::default();
            let (good, said) = run_with(&pc, 9, &|trial, m| trial.shaped(m, &shape, TABLET));
            assert!(good, "{said}");
            assert_eq!(pc.done(), [&format!("add {size}"), set, "set saved", "remove"]);
            assert_eq!(pc.now(), pc.saved());
        }
        // The second process does not come between, however late it was begun.
        assert!(BEGIN_WITHIN + TABLET + SETTLE * 2 < GUARD);
    }

    /// Tether has added it before, and the person has kept it.
    #[test]
    fn a_shape_that_is_there_already_is_shown_and_stays_in_the_list() {
        for (shape, _, set) in TABLETS {
            let pc = Pretend::default();
            assert!(to_add(&pc, &monitor("left", -2560), &shape).is_some());
            *pc.listed.lock().unwrap() = true;
            assert_eq!(to_add(&pc, &monitor("left", -2560), &shape), None, "so the second process leaves it as well");
            let (good, said) = run_with(&pc, 9, &|trial, m| trial.shaped(m, &shape, TABLET));
            assert!(good, "{said}");
            assert_eq!(pc.done(), [set, "set saved"]);
            assert!(*pc.listed.lock().unwrap());
        }
    }

    #[test]
    fn a_tablets_shape_is_put_back_and_removed_when_the_test_is_killed() {
        for (shape, ..) in TABLETS {
            let pc = Pretend::default();
            let left = monitor("left", -2560);
            let mut held = as_it_is(&pc, &pc.now().unwrap());
            let new = to_add(&pc, &left, &shape).unwrap();
            pc.add(&new).unwrap();
            pc.set(&plan_for(&pc.now().unwrap(), "left", &shape).unwrap(), false).unwrap();
            let said = clean_up(&pc, &pc, &mut held, Some(&new), Duration::ZERO, &|_| {});
            assert!(said.starts_with("all monitors as before: yes") && said.contains("gone: yes"), "{said}");
            assert_eq!(pc.now(), pc.saved());
            assert!(!*pc.listed.lock().unwrap());
        }
    }

    #[test]
    fn a_tablets_shape_is_not_begun_in_a_game_or_too_late() {
        let game = Pretend { game: true, ..Pretend::default() };
        let late = Pretend::default();
        for (pc, goes) in [(&game, 9), (&late, 0)] {
            assert!(!run_with(pc, goes, &|trial, m| trial.shaped(m, &STANDS, TABLET)).0);
            assert!(pc.done().is_empty(), "{:?}", pc.done());
        }
    }
}
