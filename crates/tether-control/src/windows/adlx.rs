//! The list of screen sizes of an AMD card, through ADLX: the library that comes with the
//! driver. It is loaded for one change of the list and let go right after, and only in the
//! second Tether process. ADLX is made of C tables; the places in them, and the steps, are
//! those of AMD's published headers and of its sample DisplayCustomResolution.

use std::ffi::{c_char, c_void, CStr};

use windows::core::{s, w};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

use super::shape::name_of;
use crate::shape::{Refused, Size, Sizes};

pub struct Driver;

/// `ADLX_CustomResolution`: width, height, rate, scan, standard, clock, and the timing:
/// flags, all columns, all lines, shown columns, shown lines, and six more.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Timing([i32; 17]);

const WIDTH: usize = 0;
const HEIGHT: usize = 1;
const RATE: usize = 2;
const CLOCK: usize = 5;
const COLUMNS: usize = 7;
const LINES: usize = 8;
const SHOWN_COLUMNS: usize = 9;
const SHOWN_LINES: usize = 10;
/// Hz. Every monitor has it, and it is far from AMD's limits.
const LISTED_AT: i32 = 60;

impl Timing {
    /// A timing for another size, with the edges of this one, at [`LISTED_AT`]. It only puts
    /// the size into Windows' list: the monitor keeps getting its own signal. That one cannot
    /// be handed on, as AMD takes no clock over 650000 kHz and fast monitors have more.
    fn showing(mut self, width: i32, height: i32) -> Self {
        self.0[COLUMNS] += width - self.0[SHOWN_COLUMNS];
        self.0[LINES] += height - self.0[SHOWN_LINES];
        (self.0[WIDTH], self.0[HEIGHT], self.0[RATE]) = (width, height, LISTED_AT);
        (self.0[SHOWN_COLUMNS], self.0[SHOWN_LINES]) = (width, height);
        let points = i64::from(self.0[COLUMNS]) * i64::from(self.0[LINES]) * i64::from(LISTED_AT);
        self.0[CLOCK] = i32::try_from((points + 500) / 1000).unwrap_or(i32::MAX);
        self
    }
    fn is(&self, size: &Size) -> bool {
        (self.0[WIDTH], self.0[HEIGHT]) == (size.width, size.height)
    }
}

/// The headers this is written after, 1.0.5.30: the first there were, and the tables used
/// here are the same in all later ones. A driver that does not know them says so.
const HEADERS: u64 = 1 << 48 | 5 << 16 | 30;
/// ADLX's codes: these two are successes as well.
const ALREADY: [i32; 2] = [1, 2];
const BAD_VERSION: i32 = 5;
const NOT_SUPPORTED: i32 = 12;

type Raw = *mut c_void;

type Answer<T> = Result<T, Refused>;

fn no<T>(why: impl Into<String>, never: bool) -> Answer<T> {
    Err(Refused { why: why.into(), reached: false, never })
}

/// One of ADLX's objects; let go of when dropped.
struct Object(Raw);

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: Release is the second of every table.
        unsafe {
            let release: extern "system" fn(Raw) -> i32 = std::mem::transmute(self.slot(1));
            release(self.0);
        }
    }
}

/// What went wrong, and ADLX's code for it.
fn checked(what: &str, code: i32) -> Answer<()> {
    if code == 0 || ALREADY.contains(&code) {
        return Ok(());
    }
    no(format!("ADLX: {what} gave {code}"), [BAD_VERSION, NOT_SUPPORTED].contains(&code))
}

impl Object {
    /// # Safety
    /// The object's table must have more than `n` entries.
    unsafe fn slot(&self, n: usize) -> *const c_void {
        unsafe { *(*(self.0 as *const *const *const c_void)).add(n) }
    }

    /// # Safety
    /// Entry `n` must take one place for a `T`, and nothing else.
    unsafe fn get<T>(&self, n: usize, what: &str, start: T) -> Answer<T> {
        let mut out = start;
        let call: extern "system" fn(Raw, *mut T) -> i32 = unsafe { std::mem::transmute(self.slot(n)) };
        checked(what, call(self.0, &mut out)).map(|()| out)
    }

    /// # Safety
    /// Entry `n` must take one place for an object.
    unsafe fn object(&self, n: usize, what: &str) -> Answer<Object> {
        unsafe { self.get(n, what, std::ptr::null_mut()) }.and_then(|raw| own(raw, what))
    }

    /// # Safety
    /// Entry `n` must take an object of the kind of `with`, and nothing else.
    unsafe fn give(&self, n: usize, what: &str, with: &Object) -> Answer<()> {
        let call: extern "system" fn(Raw, Raw) -> i32 = unsafe { std::mem::transmute(self.slot(n)) };
        checked(what, call(self.0, with.0))
    }

    /// Everything in a list.
    ///
    /// # Safety
    /// This must be one of ADLX's lists.
    unsafe fn all(&self) -> Vec<Object> {
        unsafe {
            let size: extern "system" fn(Raw) -> u32 = std::mem::transmute(self.slot(3));
            let at: extern "system" fn(Raw, u32, *mut Raw) -> i32 = std::mem::transmute(self.slot(11));
            (0..size(self.0))
                .filter_map(|i| {
                    let mut raw = std::ptr::null_mut();
                    (at(self.0, i, &mut raw) == 0).then(|| own(raw, "an entry").ok()).flatten()
                })
                .collect()
        }
    }
}

fn own(raw: Raw, what: &str) -> Answer<Object> {
    if raw.is_null() {
        no(format!("ADLX: no {what}"), false)
    } else {
        Ok(Object(raw))
    }
}

/// The library while it is loaded.
struct Library {
    dll: HMODULE,
    end: extern "C" fn() -> i32,
}

impl Drop for Library {
    fn drop(&mut self) {
        (self.end)();
        // SAFETY: nothing of it is used after this: every object is gone by then.
        let _ = unsafe { FreeLibrary(self.dll) };
    }
}

/// The custom sizes of the monitor of that name, for the length of `use_it`.
fn with_sizes<T>(name: &str, use_it: impl FnOnce(&Object) -> Answer<T>) -> Answer<T> {
    // SAFETY: the three functions and the places in the tables are as in AMD's headers
    // (ADLX.h, ISystem.h, IDisplays.h, IDisplaySettings.h). Objects are dropped before the
    // library, which was declared first.
    unsafe {
        let dll = LoadLibraryExW(w!("amdadlx64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .or_else(|_| no("no AMD library", true))?;
        let found = (GetProcAddress(dll, s!("ADLXInitialize")), GetProcAddress(dll, s!("ADLXTerminate")));
        let (Some(begin), Some(end)) = found else {
            let _ = FreeLibrary(dll);
            return no("another AMD library than expected", true);
        };
        let begin: extern "C" fn(u64, *mut Raw) -> i32 = std::mem::transmute(begin);
        let end: extern "C" fn() -> i32 = std::mem::transmute(end);
        let _library = Library { dll, end };
        let mut system = std::ptr::null_mut();
        checked("starting", begin(HEADERS, &mut system))?;
        if system.is_null() {
            return no("ADLX: no system", false);
        }
        // Not counted: it goes with ADLXTerminate.
        let system = std::mem::ManuallyDrop::new(Object(system));
        let displays = system.object(3, "display services")?;
        let same: Vec<Object> = displays
            .object(4, "the displays")?
            .all()
            .into_iter()
            .filter(|d| named(d).as_deref() == Some(name))
            .collect();
        // Two of the same make cannot be told apart by their names.
        let [display] = same.as_slice() else { return no(format!("{} monitors of that name", same.len()), false) };
        let sizes_of: extern "system" fn(Raw, Raw, *mut Raw) -> i32 = std::mem::transmute(displays.slot(18));
        let mut raw = std::ptr::null_mut();
        checked("custom sizes", sizes_of(displays.0, display.0, &mut raw))?;
        let sizes = own(raw, "custom sizes")?;
        if sizes.get(3, "asking for custom sizes", 0u8)? == 0 {
            return no("this monitor takes no custom sizes", true);
        }
        use_it(&sizes)
    }
}

/// # Safety
/// It must be a display.
unsafe fn named(display: &Object) -> Option<String> {
    unsafe {
        let text: *const c_char = display.get(6, "the name", std::ptr::null()).ok()?;
        (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned())
    }
}

/// The custom sizes in the list, with the objects that stand for them.
fn listed(sizes: &Object) -> Answer<Vec<(Object, Timing)>> {
    // SAFETY: the second of the custom sizes' own entries gives a list of sizes, and the
    // first of a size's its timing.
    unsafe {
        let list = sizes.object(4, "the list of sizes")?;
        Ok(list.all().into_iter().filter_map(|o| o.get(3, "a size", Timing::default()).ok().map(|t| (o, t))).collect())
    }
}

fn name(key: &str) -> Answer<String> {
    name_of(key).map_or_else(|| no("no such monitor", false), Ok)
}

impl Sizes for Driver {
    fn listed(&self, size: &Size) -> Answer<bool> {
        with_sizes(&name(&size.key)?, |sizes| Ok(listed(sizes)?.iter().any(|(_, timing)| timing.is(size))))
    }

    fn add(&self, size: &Size) -> Answer<()> {
        with_sizes(&name(&size.key)?, |sizes| {
            // SAFETY: GetCurrentAppliedResolution, GetValue, SetValue (which takes the
            // timing by value) and CreateNewResolution, as in AMD's sample.
            unsafe {
                let new = sizes.object(5, "the size in use")?;
                let timing = new.get(3, "its timing", Timing::default())?.showing(size.width, size.height);
                let set: extern "system" fn(Raw, Timing) -> i32 = std::mem::transmute(new.slot(4));
                checked("changing the timing", set(new.0, timing))?;
                sizes.give(6, "adding the size", &new).map_err(|refused| Refused { reached: true, ..refused })
            }
        })
    }

    fn remove(&self, size: &Size) -> bool {
        // Of a monitor that is not there now nothing can be said.
        let Some(name) = name_of(&size.key) else { return false };
        let left = with_sizes(&name, |sizes| {
            for (one, _) in listed(sizes)?.iter().filter(|(_, timing)| timing.is(size)) {
                // SAFETY: DeleteResolution takes one of the list's own.
                unsafe { sizes.give(7, "removing the size", one)? };
            }
            Ok(listed(sizes)?.iter().any(|(_, timing)| timing.is(size)))
        });
        left.map_err(|e| log::warn!("shape: {}", e.why)).is_ok_and(|left| !left)
    }
}

/// For the trial program: whether the driver takes custom sizes for that monitor, the size
/// in use and those that were added. Reads only.
pub fn report(key: &str) -> Result<String, String> {
    let report = |sizes: &Object| {
        let mut lines = Vec::new();
        // SAFETY: as in `add`, and nothing is changed.
        let now = unsafe { sizes.object(5, "the size in use")?.get(3, "its timing", Timing::default())? };
        lines.push(format!("in use: {:?}", now.0));
        lines.push("custom sizes:".to_string());
        lines.extend(listed(sizes)?.iter().map(|(_, timing)| format!("  {:?}", timing.0)));
        Ok(lines.join("\n"))
    };
    name(key).and_then(|name| with_sizes(&name, report)).map_err(|refused| refused.why)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AMD's header, ADLX_DISPLAY_TIMING_LIMITATION: more than this is refused with code 4.
    const MOST_CLOCK: i32 = 650_000;
    const MOST_RATE: i32 = 200;

    #[test]
    fn a_new_size_keeps_the_edges_of_the_signal_and_stays_within_amds_limits() {
        // Monitors of 2560x1440 at 170 Hz and at 240 Hz: both are over the limits themselves.
        let slow = Timing([2560, 1440, 170, 0, 4, 683670, 0, 2720, 1480, 2560, 1440, 48, 26, 32, 8, 0, 1]);
        let fast = Timing([2560, 1440, 240, 0, 4, 1056750, 0, 2720, 1619, 2560, 1440, 48, 3, 32, 5, 0, 1]);
        assert_eq!(
            slow.showing(2560, 1194).0,
            [2560, 1194, 60, 0, 4, 201389, 0, 2720, 1234, 2560, 1194, 48, 26, 32, 8, 0, 1]
        );
        assert_eq!(
            fast.showing(2560, 1194).0,
            [2560, 1194, 60, 0, 4, 224074, 0, 2720, 1373, 2560, 1194, 48, 3, 32, 5, 0, 1]
        );
        for new in [slow.showing(2560, 1194), fast.showing(2560, 1194), fast.showing(1200, 1440)] {
            assert!(new.0[CLOCK] <= MOST_CLOCK && new.0[RATE] <= MOST_RATE, "{new:?}");
        }
        let size = |height| Size { key: String::new(), width: 2560, height };
        assert!(slow.showing(2560, 1194).is(&size(1194)) && !slow.is(&size(1194)));
        assert_eq!(size_of::<Timing>(), 68);
    }
}
