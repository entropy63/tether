//! Which screens show the desktop: the four choices of Win+P.

use std::collections::HashSet;

use tether_link::{CommandError, Projection};
use windows::Win32::Devices::Display::{
    GetDisplayConfigBufferSizes, QueryDisplayConfig, SetDisplayConfig, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_TOPOLOGY_CLONE, DISPLAYCONFIG_TOPOLOGY_EXTEND,
    DISPLAYCONFIG_TOPOLOGY_EXTERNAL, DISPLAYCONFIG_TOPOLOGY_ID, DISPLAYCONFIG_TOPOLOGY_INTERNAL, QDC_ALL_PATHS,
    QDC_DATABASE_CURRENT, QUERY_DISPLAY_CONFIG_FLAGS, SDC_APPLY, SDC_TOPOLOGY_CLONE, SDC_TOPOLOGY_EXTEND,
    SDC_TOPOLOGY_EXTERNAL, SDC_TOPOLOGY_INTERNAL,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};

pub(super) struct Query {
    pub paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    pub modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    topology: DISPLAYCONFIG_TOPOLOGY_ID,
}

/// The screens as Windows has them for `flags`.
pub(super) fn query(flags: QUERY_DISPLAY_CONFIG_FLAGS) -> Option<Query> {
    // The screens can change between asking for the size and reading: try again.
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0u32, 0u32);
        // SAFETY: fills two numbers.
        if unsafe { GetDisplayConfigBufferSizes(flags, &mut path_count, &mut mode_count) } != ERROR_SUCCESS {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let mut topology = DISPLAYCONFIG_TOPOLOGY_ID::default();
        // Windows allows the topology out only when the saved database is asked.
        let wanted = (flags == QDC_DATABASE_CURRENT).then_some(&mut topology as *mut _);
        // SAFETY: both arrays have the counts passed with them.
        let got = unsafe {
            QueryDisplayConfig(flags, &mut path_count, paths.as_mut_ptr(), &mut mode_count, modes.as_mut_ptr(), wanted)
        };
        if got == ERROR_SUCCESS {
            paths.truncate(path_count as usize);
            modes.truncate(mode_count as usize);
            return Some(Query { paths, modes, topology });
        }
        if got != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
    }
    None
}

/// How many screens are plugged in, whether they are used or not.
fn connected() -> usize {
    let Some(all) = query(QDC_ALL_PATHS) else { return 0 };
    all.paths
        .iter()
        .filter(|p| p.targetInfo.targetAvailable.as_bool())
        .map(|p| (p.targetInfo.adapterId.HighPart, p.targetInfo.adapterId.LowPart, p.targetInfo.id))
        .collect::<HashSet<_>>()
        .len()
}

pub fn current() -> Option<Projection> {
    if connected() < 2 {
        return None;
    }
    match query(QDC_DATABASE_CURRENT)?.topology {
        DISPLAYCONFIG_TOPOLOGY_INTERNAL => Some(Projection::PcOnly),
        DISPLAYCONFIG_TOPOLOGY_CLONE => Some(Projection::Duplicate),
        DISPLAYCONFIG_TOPOLOGY_EXTEND => Some(Projection::Extend),
        DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Some(Projection::SecondOnly),
        _ => None,
    }
}

pub fn set(mode: Projection) -> Result<(), CommandError> {
    let topology = match mode {
        Projection::PcOnly => SDC_TOPOLOGY_INTERNAL,
        Projection::Duplicate => SDC_TOPOLOGY_CLONE,
        Projection::Extend => SDC_TOPOLOGY_EXTEND,
        Projection::SecondOnly => SDC_TOPOLOGY_EXTERNAL,
    };
    // SAFETY: no arrays: Windows uses what it remembers for this choice.
    let code = unsafe { SetDisplayConfig(None, None, SDC_APPLY | topology) };
    if code == 0 {
        Ok(())
    } else {
        log::warn!("control: changing the screens failed, windows code {code}");
        Err(CommandError::Failed)
    }
}
