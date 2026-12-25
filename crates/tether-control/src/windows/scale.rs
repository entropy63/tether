//! Each screen's display scale. Windows has no published way to change it; these
//! are the two calls its own Settings page makes (DisplayConfig device info -3 and
//! -4, as in github.com/lihas/windows-DPI-scaling-sample). No rights are needed.
//! An answer that is not as expected hides the screen: nothing is guessed.

use tether_link::CommandError;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO,
    QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::LUID;

use super::display::query;
use crate::machine::Scale;

/// The percentages Settings offers. Windows answers in steps along this list.
const STEPS: [u16; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

#[repr(C)]
struct Get {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    /// All three in steps from the recommended one.
    min: i32,
    now: i32,
    max: i32,
}

#[repr(C)]
struct Set {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    steps: i32,
}

struct Source {
    adapter: LUID,
    id: u32,
    x: i32,
    y: i32,
}

/// The parts of the desktop, each once, with its corner.
fn sources() -> Vec<Source> {
    let Some(all) = query(QDC_ONLY_ACTIVE_PATHS) else { return Vec::new() };
    let mut found: Vec<Source> = Vec::new();
    for DISPLAYCONFIG_PATH_INFO { sourceInfo: source, .. } in &all.paths {
        // SAFETY: without virtual modes asked for, the union holds the index.
        let index = unsafe { source.Anonymous.modeInfoIdx } as usize;
        let Some(mode) = all.modes.get(index).filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) else {
            continue;
        };
        // SAFETY: a source mode, as just checked.
        let at = unsafe { mode.Anonymous.sourceMode.position };
        // Duplicated screens share one.
        if !found.iter().any(|f| (f.x, f.y) == (at.x, at.y)) {
            found.push(Source { adapter: source.adapterId, id: source.id, x: at.x, y: at.y });
        }
    }
    found
}

fn header<T>(kind: i32, source: &Source) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(kind),
        size: size_of::<T>() as u32,
        adapterId: source.adapter,
        id: source.id,
    }
}

/// The recommended step's place in [`STEPS`], the one in use and the highest.
fn steps(source: &Source) -> Option<(usize, usize, usize)> {
    let mut get = Get { header: header::<Get>(-3, source), min: 0, now: 0, max: 0 };
    // SAFETY: the header says the size of the whole record, which Windows fills.
    if unsafe { DisplayConfigGetDeviceInfo(&mut get.header) } != 0 {
        return None;
    }
    // The lowest is always 100 %, so it says where the recommended one is.
    let recommended = usize::try_from(get.min.checked_neg()?).ok()?;
    let place = |step: i32| usize::try_from(recommended as i64 + i64::from(step)).ok();
    let (now, max) = (place(get.now)?, place(get.max)?);
    (recommended <= max && now <= max && max < STEPS.len()).then_some((recommended, now, max))
}

pub fn all() -> Vec<Scale> {
    sources()
        .iter()
        .filter_map(|source| {
            let (recommended, now, max) = steps(source)?;
            Some(Scale {
                x: source.x,
                y: source.y,
                percent: STEPS[now],
                recommended: STEPS[recommended],
                choices: STEPS[..=max].to_vec(),
            })
        })
        .collect()
}

pub fn set(x: i32, y: i32, percent: u16) -> Result<(), CommandError> {
    let source = sources().into_iter().find(|s| (s.x, s.y) == (x, y)).ok_or(CommandError::Invalid)?;
    let (recommended, _, max) = steps(&source).ok_or(CommandError::Unavailable)?;
    let wanted = STEPS[..=max].iter().position(|p| *p == percent).ok_or(CommandError::Invalid)?;
    let set = Set { header: header::<Set>(-4, &source), steps: wanted as i32 - recommended as i32 };
    // SAFETY: a complete record of the size its header says.
    match unsafe { DisplayConfigSetDeviceInfo(&set.header) } {
        0 => Ok(()),
        _ => Err(CommandError::Failed),
    }
}
