//! What is held while a monitor has the phone's shape, how everything goes back to what it
//! was, and the second Tether process that sees to it when the first one is gone.
//!
//! That process changes the monitor as well, so that whatever hangs or falls there takes
//! nothing of Tether with it. Both sides have the same [`Held`] before anything changes,
//! and both can put it back: Tether when the second process dies, and that one when its
//! input from Tether closes.
//!
//! Until the monitor has been seen in the phone's shape, every difference from before is
//! ours to undo. After that a change that is not ours is someone else's: one that Windows
//! has saved stays, and one that is only for a while, a game's or a remote desktop's, is
//! waited out.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tether_link::screen::PcSize;

use super::keeper::strike;
use super::place::regrown;
use super::{Layout, Mode, Monitor};

/// A window and where it is: left, top, right, bottom. Nothing else of it is known.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub window: i64,
    pub process: u32,
    pub place: [i32; 4],
}

/// What Windows keeps for a monitor beside its size, and may choose anew for another one.
/// `None`: it has no such thing, or does not tell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub key: String,
    /// The display scale.
    pub percent: Option<u16>,
    pub hdr: Option<bool>,
}

/// Whether a program has a whole screen for itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filled {
    No,
    /// It is only as large as the screen: a film, a presentation, a game without borders.
    Window,
    /// A game owns the screen.
    Owned,
}

/// The screens of the PC. The tests have a pretend one.
pub trait Display: Send + Sync + 'static {
    /// The monitors in use, by key; `None` when Windows does not tell.
    fn now(&self) -> Option<Layout>;
    /// What Windows goes back to by itself.
    fn saved(&self) -> Option<Layout>;
    /// Whether Windows would take this layout of the monitors in use. Changes nothing.
    fn takes(&self, layout: &Layout) -> bool;
    /// Change to it, until the next restart unless it is to be `saved`. Fails with
    /// Windows' code.
    fn set(&self, layout: &Layout, saved: bool) -> Result<(), i32>;
    /// Back to what Windows has saved.
    fn set_saved(&self) -> Result<(), i32>;
    /// The scale and the HDR of every monitor in use.
    fn looks(&self) -> Vec<Look>;
    fn set_percent(&self, key: &str, percent: u16) -> bool;
    fn set_hdr(&self, key: &str, on: bool) -> bool;
    fn full_screen(&self) -> Filled;
    /// The windows that can be moved.
    fn windows(&self) -> Vec<Placed>;
    fn move_window(&self, to: &Placed);
    /// Another number with another version of the graphics card's driver.
    fn driver(&self) -> u64;
    /// The sizes Windows lists for a monitor, each once for every rate.
    fn modes(&self, _key: &str) -> Vec<Mode> {
        Vec::new()
    }
    /// The size its maker gave it.
    fn own_size(&self, _key: &str) -> Option<(i32, i32)> {
        None
    }
    /// What its maker calls it.
    fn name(&self, _key: &str) -> Option<String> {
        None
    }
}

/// Why a size could not be added or asked for.
#[derive(Debug)]
pub struct Refused {
    pub why: String,
    /// The driver was asked to add it, so it may be there all the same.
    pub reached: bool,
    /// This monitor takes no sizes from this driver at all.
    pub never: bool,
}

/// The list of sizes the graphics card's driver offers for a monitor.
pub trait Sizes {
    /// Whether someone has added it already. Changes nothing.
    fn listed(&self, size: &Size) -> Result<bool, Refused>;
    fn add(&self, size: &Size) -> Result<(), Refused>;
    /// True when it is not in the list any more.
    fn remove(&self, size: &Size) -> bool;
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Size {
    pub key: String,
    pub width: i32,
    pub height: i32,
}

/// All that is needed to put everything back.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Held {
    /// The monitor.
    pub key: String,
    /// What everything goes back to. It is what Windows had saved then.
    pub before: Layout,
    /// What Windows had saved then, as it tells that itself.
    pub stored: Layout,
    pub ours: Layout,
    /// `ours` is one of the sizes Windows lists, and not a phone's shape.
    pub listed: bool,
    pub looks: Vec<Look>,
    /// The scale a phone has set for the monitor meanwhile. It goes with the size.
    pub from_phone: Option<u16>,
    /// What the monitor's own size had when this began, if that is not what is to come back.
    pub replaced: Option<u16>,
    /// The size is one that Tether added to the driver's list.
    pub added: bool,
    /// It is being added for this, so it goes again if nothing comes of it.
    pub adding: bool,
    /// The monitor was seen in the phone's shape, and nobody has begun to put it back.
    pub on: bool,
    /// Nobody has said yet that the monitor looks right like this.
    pub trial: bool,
    /// It was, and someone has: `before` is by now only what was not someone else's.
    pub begun: bool,
    /// Another program had the monitor for a while, and with it the choice of its looks.
    pub borrowed: bool,
    /// Windows has saved the phone's shape with someone's other change, and `stored` is to
    /// be saved in its place.
    pub save: bool,
    pub spent: Spent,
    /// Left over: going back was given up, or this was read from the disk. A person may have
    /// chosen anything since.
    #[serde(skip)]
    pub old: bool,
    /// What Windows had saved at the last try that did not do. What it has saved otherwise by
    /// now someone has chosen.
    pub last_saved: Option<Layout>,
    /// The screens as that try left them.
    pub last: Option<Layout>,
    /// Of these monitors nobody can tell who chose the looks: they stay unless a person asks.
    #[serde(skip)]
    pub unclear: Vec<String>,
    /// The same for the scale alone of the monitor itself.
    #[serde(skip)]
    pub unclear_scale: bool,
    /// The last viewing is the gamepad's: only a game that owns the screen is waited for. Not in
    /// the note, nor known to the second process before it is told to go back: if Tether itself
    /// dies, whatever fills the screen is waited for.
    #[serde(skip)]
    pub over: bool,
    /// To find this note again in the file.
    pub mark: u64,
    /// The windows before the change; then, once Windows had moved what no longer fitted,
    /// they and the looks again.
    pub windows: Vec<Placed>,
    pub settled: Vec<Placed>,
    pub settled_looks: Vec<Look>,
}

/// What was done already to end one viewing: whatever Windows makes of it, the screens do not
/// go on changing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Spent {
    /// So often were the screens changed.
    screens: u32,
    /// Once by what Windows has saved.
    by_saved: bool,
    /// Once for nothing but a rate or a scaling.
    once_more: bool,
    /// So often were scales and HDR set.
    looks: u32,
}

/// No more than this for one ending.
const CHANGES: u32 = 3;
const LOOKS: u32 = 2;

impl Spent {
    /// All but one of each: for a try long after the others.
    pub(super) fn but_one() -> Self {
        Self { screens: CHANGES - 1, looks: LOOKS - 1, ..Self::default() }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Everything is as before.
    Back,
    /// Someone at the PC has changed that monitor: it stays so.
    Theirs,
    /// It is not there. Windows brings its size back by itself, and the rest waits for it.
    Away,
    /// Another program has changed it for a while: to be looked at again.
    Passing,
    /// Windows refused: to be tried again.
    Failed,
    /// Windows took it, and yet something is not as before.
    Off,
}

impl Outcome {
    pub(super) fn is_over(self) -> bool {
        matches!(self, Outcome::Back | Outcome::Theirs | Outcome::Away)
    }
}

pub(super) fn find<'a>(layout: &'a Layout, key: &str) -> Option<&'a Monitor> {
    layout.iter().find(|m| m.key == key)
}

/// The size, whatever else.
fn size_of(all: &Layout, key: &str) -> Option<(i32, i32)> {
    find(all, key).map(|m| (m.width, m.height))
}

/// Whether that monitor has the shape it was given.
pub(super) fn is_ours(now: &Layout, held: &Held) -> bool {
    size_of(now, &held.key).is_some_and(|size| Some(size) == size_of(&held.ours, &held.key))
}

/// The same monitors in the same sizes, places, signals and turns. Their rates and how a
/// picture is brought to its signal are told differently by Windows' two lists.
pub fn alike(a: &Layout, b: &Layout) -> bool {
    let told = |m: &Monitor| (m.key.clone(), m.x, m.y, m.width, m.height, m.signal, m.rotation);
    a.len() == b.len() && a.iter().map(told).eq(b.iter().map(told))
}

/// The same also in where each desktop is drawn on its signal.
pub fn exactly(a: &Layout, b: &Layout) -> bool {
    alike(a, b) && a.iter().map(|m| m.region).eq(b.iter().map(|m| m.region))
}

/// The same rate, but for how Windows rounds it.
pub(crate) fn near(a: u32, b: u32) -> bool {
    u64::from(a.abs_diff(b)) * 2000 <= u64::from(a.max(b))
}

/// The rates and scalings as in `to`, or as Windows has saved them: some monitors change their
/// rate all the time, and Windows tells the scaling of a picture of full size either way.
fn told_right(now: &Layout, to: &Layout, saved: Option<&Layout>) -> bool {
    now.iter().all(|m| {
        let of = [find(to, &m.key), saved.and_then(|s| find(s, &m.key))];
        let any = |same: &dyn Fn(&Monitor) -> bool| of.iter().flatten().any(|o| same(o));
        any(&|o| near(o.rate, m.rate)) && any(&|o| o.scaling == m.scaling)
    })
}

fn right(now: &Layout, to: &Layout, saved: Option<&Layout>) -> bool {
    exactly(now, to) && told_right(now, to, saved)
}

fn same_monitors(a: &Layout, b: &Layout) -> bool {
    a.iter().map(|m| &m.key).eq(b.iter().map(|m| &m.key))
}

/// Whether Windows has saved what it is to have saved. That is what it goes back to by itself,
/// after a game or a restart.
pub fn is_kept(saved: Option<&Layout>, held: &Held) -> bool {
    // With other monitors Windows has another layout, of which nothing is known but this.
    saved.is_none_or(|s| if same_monitors(s, &held.stored) { alike(s, &held.stored) } else { !is_ours(s, held) })
}

/// The rates that were saved. A person may have changed them once the monitor had the shape.
fn rates_kept(saved: Option<&Layout>, held: &Held) -> bool {
    let near = |m: &Monitor| find(&held.stored, &m.key).is_none_or(|o| near(o.rate, m.rate));
    held.begun || saved.is_none_or(|s| s.iter().all(near))
}

/// A saved layout as it is on the screens. Windows tells less of how a saved picture is drawn
/// than there was to see in one of `seen`.
fn drawn(saved: &Layout, seen: [&Layout; 2]) -> Layout {
    let same = |a: &Monitor, b: &Monitor| (a.width, a.height, a.signal) == (b.width, b.height, b.signal);
    let as_seen = |s: &Monitor| {
        let was = seen.iter().filter_map(|all| find(all, &s.key)).find(|w| same(w, s));
        was.map_or(s.clone(), |w| Monitor { region: w.region, scaling: w.scaling, ..s.clone() })
    };
    saved.iter().map(as_seen).collect()
}

/// What someone changed meanwhile stays; only the monitor's own size comes back, and the
/// places of those that were moved for it.
fn without_ours(now: &Layout, held: &Held) -> Option<Layout> {
    let (mine, before) = (find(now, &held.key)?, find(&held.before, &held.key)?);
    // Another signal by now: all of it is used.
    let region = if mine.signal == before.signal { before.region } else { [0, 0, mine.signal.0, mine.signal.1] };
    let mut next = now.clone();
    for m in &mut next {
        if let (Some(ours), Some(was)) = (find(&held.ours, &m.key), find(&held.before, &m.key)) {
            if (m.x, m.y) == (ours.x, ours.y) {
                (m.x, m.y) = (was.x, was.y);
            }
        }
    }
    let mut next = regrown(&held.before, &next, &Monitor { region, ..before.clone() })?;
    if let Some(m) = next.iter_mut().find(|m| m.key == held.key) {
        m.scaling = before.scaling;
    }
    Some(next)
}

/// How the monitor stands once it had the phone's shape.
enum Stands {
    Ours,
    /// It has a size of its own again, and Windows means it to.
    Settled,
    Theirs,
    Away,
    Passing,
}

/// Whether what has the screen for itself keeps the monitor as it is until it ends.
fn is_waited_for(display: &dyn Display, held: &Held) -> bool {
    match display.full_screen() {
        Filled::No => false,
        Filled::Window => !held.over,
        Filled::Owned => true,
    }
}

fn stands(display: &dyn Display, now: &Layout, saved: Option<&Layout>, held: &Held) -> Stands {
    let Some(mine) = find(now, &held.key) else { return Stands::Away };
    let entry = saved.and_then(|s| find(s, &held.key));
    let ours_is_saved = saved.is_some_and(|s| is_ours(s, held));
    if is_ours(now, held) {
        // Saved, and not a size of Tether's: the person has chosen it in Windows' settings. One
        // of Windows' own sizes was saved with something else that was changed there.
        return match ours_is_saved && !held.added && !held.listed {
            true => Stands::Theirs,
            // A game may use it as it is. Not while it is on trial: the monitor may be black.
            false if is_waited_for(display, held) && !held.trial => Stands::Passing,
            false => Stands::Ours,
        };
    }
    let Some(entry) = entry else { return Stands::Passing };
    let told = |m: &Monitor| (m.width, m.height, m.signal, m.rotation);
    if !ours_is_saved && find(&held.before, &held.key).map(told) != Some(told(entry)) {
        return Stands::Theirs;
    }
    // A game may have the monitor's own size as well, and give ours back at its end.
    if told(mine) == told(entry) && !is_waited_for(display, held) {
        Stands::Settled
    } else {
        Stands::Passing
    }
}

/// From now on `held` says what everything is to become, and what is someone else's by now
/// is not in it any more.
fn begin_back(display: &dyn Display, held: &mut Held, now: &Layout, saved: Option<&Layout>, how: Stands) {
    let ours_is_saved = saved.is_some_and(|s| is_ours(s, held));
    let stored = saved.and_then(|s| if ours_is_saved { saved_without_ours(held, s) } else { Some(s.clone()) });
    if let Some(stored) = stored {
        held.stored = stored;
    }
    let target = match how {
        // Windows' saved state wins over what is only for a while, also on the others.
        Stands::Settled | Stands::Passing if held.stored.is_empty() => None,
        Stands::Settled | Stands::Passing => Some(drawn(&held.stored, [&held.before, now])),
        _ if alike(now, &held.ours) && !ours_is_saved => None,
        _ => without_ours(now, held),
    };
    if let Some(target) = target {
        held.before = target;
    }
    held.save = ours_is_saved;
    let looks = display.looks();
    let ours = |key: &str| size_of(now, key).is_some_and(|size| Some(size) == size_of(&held.ours, key));
    for look in &mut held.looks {
        let of = |all: &[Look]| all.iter().find(|l| l.key == look.key).cloned();
        if let (Some(settled), Some(stands)) = (of(&held.settled_looks), of(&looks)) {
            // Chosen by Windows for another size, and not by a person.
            if !ours(&look.key) || (held.borrowed && look.key == held.key) {
                continue;
            }
            // Someone has chosen another one since, which Windows may drop with the size.
            let from_phone = look.key == held.key && stands.percent == held.from_phone;
            if differ(settled.percent, stands.percent) && !from_phone {
                look.percent = stands.percent;
            }
            if differ(settled.hdr, stands.hdr) {
                look.hdr = stands.hdr;
            }
        }
    }
    held.windows = moved_by_windows(held, &display.windows());
    (held.on, held.begun) = (false, true);
}

/// Both were told, and are not the same. What Windows does not tell is nobody's choice.
fn differ<T: PartialEq>(a: Option<T>, b: Option<T>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a != b)
}

/// What is saved by now where the size Tether gave it is saved as well: everything else in it is
/// someone's own choice, and stays.
fn saved_without_ours(held: &Held, saved: &Layout) -> Option<Layout> {
    let scaling = find(&held.stored, &held.key).map(|m| m.scaling);
    let mut next = without_ours(saved, held)?;
    if let Some((mine, scaling)) = next.iter_mut().find(|m| m.key == held.key).zip(scaling) {
        mine.scaling = scaling;
    }
    Some(next)
}

/// Two layouts that Windows has saved are the same in all that a person can choose.
fn same_choice(a: &Layout, b: &Layout) -> bool {
    alike(a, b) && a.iter().zip(b).all(|(a, b)| near(a.rate, b.rate) && a.scaling == b.scaling)
}

/// A note that is left over tells how everything was a while ago. What a person has set since
/// is not touched: `Some` when there is nothing to put back, or when nobody can tell.
pub(super) fn chosen_since(display: &dyn Display, held: &mut Held) -> Option<Outcome> {
    if !held.old {
        return None;
    }
    let now = display.now()?;
    if find(&now, &held.key).is_none() {
        // Switched off, which says nothing about how it is to be.
        return Some(Outcome::Away);
    }
    let saved = display.saved()?;
    if held.on {
        // One of Windows' own sizes may have been chosen since, or saved with something else.
        return (held.listed && is_ours(&saved, held)).then_some(Outcome::Off);
    }
    if is_ours(&saved, held) {
        // One of Windows' own sizes is ours only if it was there at the last try.
        let known = held.save || held.last_saved.as_ref().is_some_and(|last| is_ours(last, held));
        if !(held.added || (held.listed && known)) {
            return Some(Outcome::Theirs);
        }
        held.stored = saved_without_ours(held, &saved)?;
        held.save = true;
    } else if !same_choice(&saved, &held.stored) {
        if held.last_saved.as_ref().is_some_and(|last| same_choice(last, &saved)) {
            // As it was when it was given up: nobody has chosen that.
            return None;
        }
        if !is_ours(&now, held) {
            // While a size was being added the driver may have had it saved.
            return Some(if held.adding && !held.begun { Outcome::Off } else { Outcome::Theirs });
        }
        held.stored = saved;
    }
    held.before = drawn(&held.stored, [&held.before, &now]);
    None
}

/// Whether something else has the screens for a while, a game or a remote desktop, long after a
/// note was left over: what is missing then waits until that is over.
pub(super) fn has_others(display: &dyn Display, held: &Held) -> bool {
    if !held.old {
        return false;
    }
    let now = display.now();
    if display.full_screen() != Filled::No {
        // Nobody has said that it looks right: the monitor may be black, also under a game.
        let on_trial = held.trial && held.last.is_none() && now.is_some_and(|now| is_ours(&now, held));
        return !on_trial;
    }
    let (Some(now), Some(saved)) = (now, display.saved()) else { return false };
    let last = held.last.as_ref();
    // Neither the phone's, unless the last try had ended that, nor as Tether itself had to leave
    // them; and what is there after both
    // processes ended while a size was being added is the driver's doing.
    let known = (is_ours(&now, held) && last.is_none_or(|l| is_ours(l, held))) || last.is_some_and(|l| alike(l, &now));
    !alike(&now, &saved) && !known && (held.on || held.begun || !held.adding)
}

/// The same for the scales and the HDR.
fn looks_since(held: &mut Held, now: &Layout, looks: &[Look]) {
    (held.unclear_scale, held.unclear) = (false, Vec::new());
    for look in &mut held.looks {
        let Some(is) = looks.iter().find(|l| l.key == look.key) else { continue };
        // Chosen by Windows for another size, which goes.
        let own_size = size_of(now, &look.key).is_some_and(|size| Some(size) == size_of(&held.before, &look.key));
        let (scale, hdr) = (differ(look.percent, is.percent), differ(look.hdr, is.hdr));
        if !own_size || !(scale || hdr) {
            continue;
        }
        let settled = held.settled_looks.iter().find(|l| l.key == look.key);
        let settled = settled.filter(|_| !(held.borrowed && look.key == held.key));
        let told = |s: &&Look| (s.percent.is_some() || !scale) && (s.hdr.is_some() || !hdr);
        let Some(settled) = settled.filter(told) else {
            held.unclear.push(look.key.clone());
            continue;
        };
        let from_phone = look.key == held.key && [held.from_phone, held.replaced].contains(&is.percent);
        if scale && differ(settled.percent, is.percent) && !from_phone {
            if look.key == held.key && held.from_phone.is_some() {
                // Windows may tell the phone's as another number for another size, since it keeps
                // the steps from the one it recommends.
                held.unclear_scale = true;
            } else {
                look.percent = is.percent;
            }
        }
        if hdr && differ(settled.hdr, is.hdr) {
            look.hdr = is.hdr;
        }
    }
}

/// Where the windows go that Windows moved and nobody has touched since.
fn moved_by_windows(held: &Held, standing: &[Placed]) -> Vec<Placed> {
    let same = |a: &Placed, b: &Placed| (a.window, a.process) == (b.window, b.process);
    held.windows
        .iter()
        .filter(|was| {
            let settled = held.settled.iter().find(|s| same(s, was));
            settled.is_some_and(|s| s.place != was.place && standing.contains(s))
        })
        .copied()
        .collect()
}

/// Put everything back, unless it is someone else's by now, and look whether it is. `asked`:
/// a person wants it now, whatever another program is doing. Also right when it was put back
/// before. `rest`: what Windows is given to choose a scale for the new size.
pub fn put_back(display: &dyn Display, held: &mut Held, asked: bool, rest: Duration) -> Outcome {
    if !asked && !held.on && has_others(display, held) {
        return Outcome::Passing;
    }
    if let Some(since) = chosen_since(display, held).filter(|since| !asked || *since == Outcome::Away) {
        return since;
    }
    let outcome = put_back_now(display, held, asked, rest);
    if !held.on && !held.unclear_scale {
        // From now on it is not the phone's any more.
        (held.from_phone, held.replaced) = (None, None);
    }
    if !outcome.is_over() && !held.on {
        // Whoever finds something else than this the next time knows that it was chosen.
        held.last_saved = display.saved().or(held.last_saved.take());
        held.last = display.now().or(held.last.take());
        let unclear = std::mem::take(&mut held.unclear);
        for mut look in display.looks().into_iter().filter(|l| !unclear.contains(&l.key)) {
            look.percent = look.percent.filter(|_| !(held.unclear_scale && look.key == held.key));
            match held.settled_looks.iter_mut().find(|l| l.key == look.key) {
                Some(was) => (was.percent, was.hdr) = (look.percent.or(was.percent), look.hdr.or(was.hdr)),
                None => held.settled_looks.push(look),
            }
        }
    }
    outcome
}

fn put_back_now(display: &dyn Display, held: &mut Held, asked: bool, rest: Duration) -> Outcome {
    let Some(now) = display.now() else { return Outcome::Failed };
    let saved = display.saved();
    if held.on {
        match stands(display, &now, saved.as_ref(), held) {
            Stands::Theirs => return Outcome::Theirs,
            Stands::Away => return Outcome::Away,
            Stands::Passing if !asked => {
                // At the size it found, it has no say in the looks.
                held.borrowed |= !is_ours(&now, held);
                return Outcome::Passing;
            }
            how => begin_back(display, held, &now, saved.as_ref(), how),
        }
    } else if held.begun
        && !alike(&now, &held.before)
        && saved.as_ref().is_some_and(|s| {
            // What Tether has written itself a moment ago is no one's choice.
            alike(s, &now) && !is_ours(s, held) && !(held.save && alike(s, &held.stored))
        })
    {
        // Someone has settled it otherwise since the last try.
        return Outcome::Theirs;
    }
    if held.old && !asked {
        looks_since(held, &now, &display.looks());
    } else {
        (held.unclear_scale, held.unclear) = (false, Vec::new());
    }
    let to = if same_monitors(&now, &held.before) {
        held.before.clone()
    } else {
        // Another monitor came or went. Without this one there is nothing to do but to wait.
        let mine = find(&held.before, &held.key).and_then(|m| regrown(&held.before, &now, m));
        let Some(to) = mine else { return Outcome::Off };
        to
    };
    let mut refused = false;
    // Whether the sizes, places and turns are right, then also where each is drawn, the rates
    // and scalings, and what is saved.
    let (is_there, is_drawn, told, kept) = loop {
        let Some(now) = display.now() else { return Outcome::Failed };
        let saved = display.saved();
        let (is_there, is_drawn) = (alike(&now, &to), exactly(&now, &to));
        // What Windows does not tell now, it may the next time.
        let kept = saved.is_some() && is_kept(saved.as_ref(), held);
        let told = told_right(&now, &to, saved.as_ref()) && rates_kept(saved.as_ref(), held);
        let done = is_drawn && kept && (told || held.spent.once_more);
        if done || refused || (is_drawn && saved.is_none()) || held.spent.screens >= CHANGES {
            break (is_there, is_drawn, told, kept);
        }
        held.spent.once_more |= is_drawn && kept;
        if change(display, held, &to, is_drawn, saved.as_ref()) {
            held.spent.screens += 1;
            std::thread::sleep(rest);
            until(rest * 3, || display.now().is_some_and(|now| exactly(&now, &to)));
        } else {
            refused = true;
        }
    };
    let not_yet = if refused { Outcome::Failed } else { Outcome::Off };
    if !is_there {
        return not_yet;
    }
    // From here on nothing holds up anything else.
    let mut set = if held.spent.looks < LOOKS { not_yet_so(display, held) } else { Vec::new() };
    set.retain(|l| !held.unclear.contains(&l.key));
    held.spent.looks += u32::from(!set.is_empty());
    for look in set {
        // HDR first: a scale can depend on it, and not the other way round.
        if let Some(on) = look.hdr {
            display.set_hdr(&look.key, on);
        }
        if let Some(percent) = look.percent.filter(|_| !(held.unclear_scale && look.key == held.key)) {
            display.set_percent(&look.key, percent);
        }
    }
    let looks_right = not_yet_so(display, held).is_empty();
    // Once: after that a person may have moved them.
    for window in std::mem::take(&mut held.windows) {
        display.move_window(&window);
    }
    if !kept || !is_drawn {
        return not_yet;
    }
    if !looks_right {
        return Outcome::Off;
    }
    if !told {
        log::warn!("shape: Windows tells another refresh rate or scaling than before, and keeps to it");
    }
    Outcome::Back
}

/// One change of the screens towards `to`, and towards what is to be saved. False: Windows
/// refuses, and nothing has changed.
fn change(display: &dyn Display, held: &mut Held, to: &Layout, is_drawn: bool, saved: Option<&Layout>) -> bool {
    if !is_kept(saved, held) || !rates_kept(saved, held) {
        // Windows does not tell where a saved picture is drawn. What was seen of it is the better
        // word; without it a picture between black strips would be saved stretched.
        let as_drawn = drawn(&held.stored, [&held.before, to]);
        let placed: Layout =
            held.stored.iter().zip(&as_drawn).map(|(s, d)| Monitor { region: d.region, ..s.clone() }).collect();
        let all = [&placed, &held.stored];
        let save = if !same_monitors(&held.stored, to) {
            to
        } else {
            all.into_iter().find(|l| display.takes(l)).unwrap_or(&as_drawn)
        };
        if display.set(save, true).is_ok() {
            return true;
        }
        if is_drawn {
            return false;
        }
    }
    if !held.spent.by_saved && saved.is_some_and(|s| alike(s, to)) && display.set_saved().is_ok() {
        held.spent.by_saved = true;
        return true;
    }
    display.set(to, false).is_ok()
}

/// The scales and HDR that are not as they are to be, or that Windows does not tell.
fn not_yet_so(display: &dyn Display, held: &Held) -> Vec<Look> {
    let (now, looks) = (display.now().unwrap_or_default(), display.looks());
    let differs = |l: &&Look| {
        let is = looks.iter().find(|n| n.key == l.key).map_or((None, None), |n| (n.percent, n.hdr));
        find(&now, &l.key).is_some()
            && ((l.percent.is_some() && l.percent != is.0) || (l.hdr.is_some() && l.hdr != is.1))
    };
    held.looks.iter().filter(differs).cloned().collect()
}

/// What Windows did not put back, though the rest is as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// Another monitor is the main one.
    Main,
    /// This refresh rate, in hertz.
    Rate(u32),
    Hdr(bool),
    /// This display scale, in percent.
    Scale(u16),
    /// How a picture is brought to the signal.
    Scaling,
}

/// The first thing that is not as before, and the monitor it is of. `None` also when it is the
/// size or the place of a monitor, or when there are other monitors by now.
pub(super) fn left_over(display: &dyn Display, held: &Held) -> Option<(Left, String)> {
    let (now, saved) = (display.now()?, display.saved());
    if !same_monitors(&now, &held.before) {
        return None;
    }
    let main = |all: &Layout| all.iter().find(|m| (m.x, m.y) == (0, 0)).map(|m| m.key.clone());
    if let Some(is) = main(&now).filter(|is| Some(is) != main(&held.before).as_ref()) {
        return Some((Left::Main, is));
    }
    if !alike(&now, &held.before) {
        return None;
    }
    let of = |m: &Monitor| [find(&held.before, &m.key).cloned(), saved.as_ref().and_then(|s| find(s, &m.key)).cloned()];
    let hertz = |rate: u32| (rate + 500) / 1000;
    let rate = now.iter().find(|m| !of(m).iter().flatten().any(|o| near(o.rate, m.rate)));
    if let Some(m) = rate {
        return Some((Left::Rate(hertz(m.rate)), m.key.clone()));
    }
    // What Windows goes back to by itself.
    let wrong = |m: &&Monitor| find(&held.stored, &m.key).is_some_and(|o| !near(o.rate, m.rate));
    if let Some(m) = saved.iter().flatten().find(wrong).filter(|_| !rates_kept(saved.as_ref(), held)) {
        return Some((Left::Rate(hertz(m.rate)), m.key.clone()));
    }
    let looks = display.looks();
    let is = |l: &Look| looks.iter().find(|n| n.key == l.key).cloned();
    let clear = || held.looks.iter().filter(|l| !held.unclear.contains(&l.key));
    let hdr =
        clear().find_map(|l| is(l)?.hdr.filter(|is| l.hdr.is_some_and(|was| was != *is)).map(|h| (Left::Hdr(h), l)));
    let scale = || {
        clear().find_map(|l| {
            is(l)?.percent.filter(|is| l.percent.is_some_and(|was| was != *is)).map(|p| (Left::Scale(p), l))
        })
    };
    if let Some((what, look)) = hdr.or_else(scale) {
        return Some((what, look.key.clone()));
    }
    let scaled = now.iter().find(|m| !of(m).iter().flatten().any(|o| o.scaling == m.scaling));
    scaled.map(|m| (Left::Scaling, m.key.clone()))
}

/// Whether everything is as before by now, by whoever's doing. Only looks.
pub(super) fn is_right(display: &dyn Display, held: &Held) -> bool {
    let saved = display.saved();
    display.now().is_some_and(|now| exactly(&now, &held.before))
        && saved.is_some()
        && is_kept(saved.as_ref(), held)
        && left_over(display, held).is_none()
        && not_yet_so(display, held).is_empty()
}

/// How the screens are, for what may change them and is not meant to. `None` when Windows does
/// not tell.
pub fn standing(display: &dyn Display) -> Option<Held> {
    let (before, stored) = (display.now()?, display.saved().unwrap_or_default());
    Some(Held { before, stored, looks: display.looks(), windows: display.windows(), ..Held::default() })
}

/// If the screens are not as they were [`standing`], they are again.
pub(super) fn as_they_stood(display: &dyn Display, mut held: Held, rest: Duration) {
    let same = |now: Layout| right(&now, &held.before, display.saved().as_ref());
    if display.now().is_some_and(same) {
        // Nothing has moved a window but the person.
        held.windows.clear();
    }
    for _ in 0..TRIES {
        if put_back(display, &mut held, true, rest).is_over() {
            return;
        }
        std::thread::sleep(rest);
    }
    log::warn!("shape: the driver's list has changed the screens, and they are not back");
}

/// Take sizes off the driver's list, and see to it that nothing of the screens is changed by
/// that. Those that are still there.
pub(super) fn take_away(display: &dyn Display, sizes: &dyn Sizes, all: Vec<Size>, rest: Duration) -> Vec<Size> {
    if all.is_empty() {
        return all;
    }
    let as_before = standing(display);
    let left = all.into_iter().filter(|s| !sizes.remove(s)).collect();
    if let Some(held) = as_before {
        as_they_stood(display, held, rest);
    }
    left
}

/// From Tether to the second process, one on a line.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "do", rename_all = "snake_case")]
pub(super) enum Order {
    /// Be ready to change to `held.ours`; `add` its size to the driver's list first, once
    /// those in `room` are gone from it.
    Hold {
        held: Box<Held>,
        add: bool,
        room: Vec<Size>,
        note: PathBuf,
    },
    Go,
    /// `asked`: now, whatever another program is doing. `forget`: the size goes as well. `over`:
    /// see [`Held::over`].
    Back {
        asked: bool,
        forget: bool,
        #[serde(default)]
        over: bool,
    },
    /// A person leaves the screen as it is.
    Leave,
    /// The person says that the shape on trial looks right.
    Kept,
    /// See [`Held::scale`].
    Scaled {
        percent: Option<u16>,
        own: Option<u16>,
    },
    /// See [`Held::beside`].
    Beside {
        key: String,
        percent: u16,
    },
    /// Take these sizes off the driver's list.
    Forget {
        sizes: Vec<Size>,
    },
    /// Put this back. Tether could not, and is being closed.
    Finish {
        held: Box<Held>,
        note: PathBuf,
    },
}

/// And back.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "say", rename_all = "snake_case")]
pub(super) enum Word {
    /// The driver can be asked for the size: Tether is to note that before it is.
    Adding,
    /// Everything is as `held` says, with the windows as they are.
    Ready {
        windows: Vec<Placed>,
    },
    /// The monitor was seen in the phone's shape.
    On,
    Settled {
        windows: Vec<Placed>,
        looks: Vec<Look>,
    },
    /// Not back yet, but seen to. `passing`: it is another program's for a while.
    Waiting {
        passing: bool,
    },
    /// `left`: the size that was to go as well is still in the list. `held` says what
    /// everything was to become.
    Back {
        outcome: Outcome,
        left: bool,
        held: Box<Held>,
    },
    /// It cannot. `outcome`: whether everything is as before. `left`: a size that was added
    /// for it is still in the list. `never`: this monitor will never take one.
    No {
        why: String,
        outcome: Outcome,
        left: bool,
        never: bool,
    },
    /// Those that are still in the list.
    Forgotten {
        left: Vec<Size>,
    },
}

/// How long the second process waits for what, so that tests need not.
#[derive(Clone, Copy)]
pub struct Waits {
    /// For Windows to list a size that was added.
    pub listed: Duration,
    /// For the windows to come to rest after the change.
    pub settle: Duration,
    /// Between two tries to put the monitor back, and between two looks at one that another
    /// program has for a while.
    pub retry: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self { listed: Duration::from_secs(4), settle: Duration::from_secs(1), retry: Duration::from_secs(1) }
    }
}

/// Of the time between two tries, what Windows is given to choose a scale.
pub(super) fn rest(retry: Duration) -> Duration {
    retry / 4
}

/// So often is it looked at whether what Windows took is right at last.
const TRIES: u32 = 5;

/// What a person has said between two tries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Said {
    Nothing,
    /// They want it back now.
    Back,
    /// They leave it as it is.
    Leave,
}

/// Try until it is back or not ours any more, at longer and longer intervals: Windows
/// refuses while another person is signed in. `again` waits, and says what a person has said
/// meanwhile. [`Outcome::Off`]: it was tried enough.
pub(super) fn insist(
    display: &dyn Display,
    held: &mut Held,
    first: Duration,
    mut asked: bool,
    mut again: impl FnMut(&mut Held, Duration, Outcome) -> Said,
) -> Outcome {
    let (mut wait, mut off) = (first, 0);
    loop {
        let outcome = put_back(display, held, asked, rest(first));
        off += u32::from(outcome == Outcome::Off);
        if outcome.is_over() {
            return outcome;
        }
        if off == TRIES {
            let gone = display.now().is_some_and(|now| find(&now, &held.key).is_none());
            return if gone { Outcome::Away } else { Outcome::Off };
        }
        let said = again(held, wait, outcome);
        if said == Said::Leave {
            return Outcome::Theirs;
        }
        let pressed = said == Said::Back;
        if pressed {
            (asked, off, held.spent) = (true, 0, Spent::default());
        }
        // Looking costs next to nothing, but not more often than at first. A driver that is asked
        // and refuses may blink all the same, so that is left longer and longer.
        let soon = outcome == Outcome::Passing || pressed;
        wait = if soon { first } else { (wait * 2).min(first * 60) };
    }
}

/// Wait up to `most` until it is so.
fn until(most: Duration, is_so: impl Fn() -> bool) -> bool {
    let end = Instant::now() + most;
    loop {
        if is_so() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(most / 20);
    }
}

/// The second process: one order after another from `input`, and it sleeps in between. It
/// ends when the monitor is back.
pub fn guard(
    display: &dyn Display,
    sizes: &dyn Sizes,
    input: impl Read + Send + 'static,
    mut out: impl Write,
    waits: Waits,
) -> i32 {
    // A line of its own, whatever else was printed before.
    let mut say = move |word: Word| {
        let line = serde_json::to_string(&word).unwrap_or_default();
        out.write_all(format!("\n{line}\n").as_bytes()).and_then(|()| out.flush()).is_ok()
    };
    let (sender, orders) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(input).lines() {
            let Ok(line) = line else { break };
            if serde_json::from_str(&line).is_ok_and(|order: Order| sender.send(order).is_err()) {
                break;
            }
        }
    });
    let (mut held, add, room, note) = match orders.recv() {
        Ok(Order::Hold { held, add, room, note }) => (*held, add, room, note),
        Ok(Order::Forget { sizes: all }) => {
            say(Word::Forgotten { left: take_away(display, sizes, all, rest(waits.retry)) });
            return 0;
        }
        Ok(Order::Finish { mut held, note }) => {
            let outcome = insist(display, &mut held, waits.retry, false, |_, wait, _| {
                std::thread::sleep(wait);
                Said::Nothing
            });
            strike(&note, &held, outcome);
            return 0;
        }
        _ => return 1,
    };
    let Some(size) = held.size() else { return 1 };
    // Nothing was touched yet.
    let no = |why: String, never: bool| Word::No { why, outcome: Outcome::Back, left: false, never };
    let stays = |size: &Size| !take_away(display, sizes, vec![size.clone()], rest(waits.retry)).is_empty();
    // From the first change on: everything as before, and then the size out of the list.
    let give_up = |held: &mut Held, why: String, reached: bool, never: bool| {
        let outcome = insist(display, held, waits.retry, false, |_, wait, _| {
            std::thread::sleep(wait);
            Said::Nothing
        });
        // Not while it may be in use.
        Word::No { why, outcome, left: reached && (!outcome.is_over() || stays(&size)), never }
    };
    if add {
        match sizes.listed(&size) {
            Ok(false) => {}
            Ok(true) => {
                say(no("the driver lists the size, and Windows does not take it".into(), false));
                return 1;
            }
            Err(refused) => {
                say(no(refused.why, refused.never));
                return 1;
            }
        }
        say(Word::Adding);
        // Only now, when Tether has noted it.
        let Ok(Order::Go) = orders.recv() else { return 1 };
        if !take_away(display, sizes, room, rest(waits.retry)).is_empty() {
            say(give_up(&mut held, "the driver's list is full".into(), false, false));
            return 1;
        }
        if let Err(refused) = sizes.add(&size) {
            say(give_up(&mut held, refused.why, refused.reached, refused.never));
            return 1;
        }
        // The screen may have gone blank for a moment.
        let as_before = || {
            let saved = display.saved();
            is_kept(saved.as_ref(), &held) && display.now().is_some_and(|now| right(&now, &held.before, saved.as_ref()))
        };
        if !until(waits.listed, || as_before() && display.takes(&held.ours)) {
            say(give_up(&mut held, "Windows does not list the size".into(), true, false));
            return 1;
        }
    } else if !display.now().is_some_and(|now| right(&now, &held.before, display.saved().as_ref())) {
        say(no("the screens changed meanwhile".into(), false));
        return 1;
    }
    held.windows = display.windows();
    say(Word::Ready { windows: held.windows.clone() });
    // Only now, when Tether has them as well.
    let Ok(Order::Go) = orders.recv() else {
        give_up(&mut held, String::new(), add, false);
        return 1;
    };
    let set = display.set(&held.ours, false);
    // What Windows answers is one thing, and what it did another.
    let most = if set.is_ok() { waits.settle } else { Duration::ZERO };
    if !until(most, || display.now().is_some_and(|now| exactly(&now, &held.ours))) {
        let why = set.err().map_or("the monitor did not take it".into(), |code| format!("windows code {code}"));
        say(give_up(&mut held, why, add, false));
        return 1;
    }
    // It was only to be for a while, and no person can have been so quick.
    if !is_kept(display.saved().as_ref(), &held) {
        say(give_up(&mut held, "Windows has saved it".into(), add, false));
        return 1;
    }
    held.on = true;
    say(Word::On);
    let mut settled = false;
    let next = loop {
        let next = if settled {
            orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            let next = orders.recv_timeout(waits.settle);
            // Also when it ends sooner than that: Windows has moved most of them by then.
            (held.settled, held.settled_looks) = (display.windows(), display.looks());
            next
        };
        match next {
            Ok(Order::Kept) => held.trial = false,
            Ok(Order::Scaled { percent, own }) => held.scale(percent, own),
            Ok(Order::Beside { key, percent }) => held.beside(&key, percent),
            Err(RecvTimeoutError::Timeout) => {
                settled = true;
                say(Word::Settled { windows: held.settled.clone(), looks: held.settled_looks.clone() });
            }
            next => break next,
        }
    };
    // Asked to, or Tether is gone.
    let (asked, mut forget) = match next {
        Ok(Order::Back { asked, forget, over }) => {
            held.over = over;
            (asked, forget)
        }
        _ => (false, false),
    };
    let (mut told, mut leave) = (false, false);
    let outcome = insist(display, &mut held, waits.retry, asked, |held, wait, outcome| {
        if !told {
            told = true;
            say(Word::Waiting { passing: outcome == Outcome::Passing });
        }
        match orders.recv_timeout(wait) {
            Ok(Order::Back { asked, forget: also, over }) => {
                (told, forget, held.over) = (false, forget || also, over);
                return if asked { Said::Back } else { Said::Nothing };
            }
            Ok(Order::Scaled { percent, own }) => held.scale(percent, own),
            Ok(Order::Beside { key, percent }) => held.beside(&key, percent),
            Ok(Order::Leave) => {
                leave = true;
                return Said::Leave;
            }
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
            _ => {}
        }
        Said::Nothing
    });
    // Not while it may be in use.
    let left = forget && (leave || !outcome.is_over() || stays(&size));
    let tether = say(Word::Back { outcome, left, held: Box::new(held.clone()) });
    // Whoever hears that writes it down. With nobody there it is done here.
    if !tether || matches!(orders.try_recv(), Err(TryRecvError::Disconnected)) {
        strike(&note, &held, outcome);
    }
    0
}

impl Held {
    /// `percent`: a phone sets this scale for the size it has given the monitor. `own`: and this
    /// is the one that comes back with the monitor's own size.
    pub(super) fn scale(&mut self, percent: Option<u16>, own: Option<u16>) {
        self.from_phone = percent.or(self.from_phone);
        let look = self.looks.iter_mut().find(|l| l.key == self.key);
        if let Some((look, own)) = look.zip(own) {
            self.replaced = look.percent.replace(own);
        }
    }

    /// Another monitor has this scale again: the one it had when this began was not kept.
    pub(super) fn beside(&mut self, key: &str, percent: u16) {
        if let Some(look) = self.looks.iter_mut().find(|l| l.key == key && key != self.key) {
            look.percent = Some(percent);
        }
    }

    /// It is for this one of the sizes Windows lists.
    pub(super) fn is_of(&self, size: PcSize) -> bool {
        self.listed && size_of(&self.ours, &self.key) == Some((size.width as i32, size.height as i32))
    }

    pub(super) fn size(&self) -> Option<Size> {
        let ours = find(&self.ours, &self.key)?;
        Some(Size { key: self.key.clone(), width: ours.width, height: ours.height })
    }
}
