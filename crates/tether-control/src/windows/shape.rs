//! The real screens behind [`crate::shape`]. Windows keeps the monitor's signal as it is
//! and draws a smaller desktop on a part of it; what is not saved ends with a restart.
//! Only [`Display::set`] and [`Display::set_saved`] change anything, and nothing but the
//! shape's own two processes calls them.

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINTL, RECT, RECTL, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsExW, DEVMODEW, ENUM_DISPLAY_SETTINGS_FLAGS, ENUM_DISPLAY_SETTINGS_MODE,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::{
    DefSubclassProc, SHQueryUserNotificationState, SetWindowSubclass, QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, EnumWindows, GetMessageW, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PostThreadMessageW, SetWindowPos, GWL_STYLE, MSG,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_QUIT,
    WS_CAPTION, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::display::{query, Query};
use super::{adlx, scale};
use crate::shape::{guard, leave, near, Display, Filled, Layout, Look, Mode, Monitor, Placed, Waits};

/// The path has a desktop drawn on a part of its signal.
const VIRTUAL: u32 = 8;
const ACTIVE: u32 = 1;

/// The mode of the older calls has every second line at a time.
const DM_INTERLACED: u32 = 2;

pub struct Screens;

fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

/// What Windows calls the monitor of a path, and the name its maker gave it.
fn names(path: &DISPLAYCONFIG_PATH_INFO) -> Option<(String, String)> {
    let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
    name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
    name.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
    (name.header.adapterId, name.header.id) = (path.targetInfo.adapterId, path.targetInfo.id);
    // SAFETY: the header says what the record is and how big.
    let told = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0;
    told.then(|| (text(&name.monitorDevicePath), text(&name.monitorFriendlyDeviceName)))
}

/// The path in use of a monitor.
fn path_of(key: &str) -> Option<DISPLAYCONFIG_PATH_INFO> {
    in_use()?.paths.into_iter().find(|path| names(path).is_some_and(|n| n.0 == key))
}

/// What the older calls name the screen of a path, such as `\\.\DISPLAY1`, with a zero at its end.
fn screen_of(path: &DISPLAYCONFIG_PATH_INFO) -> Option<[u16; 32]> {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    name.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
    (name.header.adapterId, name.header.id) = (path.sourceInfo.adapterId, path.sourceInfo.id);
    // SAFETY: the header says what the record is and how big.
    let told = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0;
    told.then_some(name.viewGdiDeviceName)
}

/// Whether Tether can add a size to the card the path is on: an AMD one, whose library is
/// there. It is not loaded for that.
fn card_can(path: &DISPLAYCONFIG_PATH_INFO) -> bool {
    let mut name = DISPLAYCONFIG_ADAPTER_NAME::default();
    name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME;
    name.header.size = size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32;
    name.header.adapterId = path.targetInfo.adapterId;
    // SAFETY: as above.
    let told = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0;
    told && text(&name.adapterDevicePath).to_uppercase().contains("VEN_1002") && library().exists()
}

fn library() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    std::path::Path::new(&root).join("System32").join("amdadlx64.dll")
}

/// A signal in the numbers of [`Monitor::timing`].
fn timing(signal: &DISPLAYCONFIG_VIDEO_SIGNAL_INFO) -> [u64; 11] {
    let (h, v) = (signal.hSyncFreq, signal.vSyncFreq);
    let (shown, all) = (signal.activeSize, signal.totalSize);
    // SAFETY: both views of the union are plain numbers.
    let standard = unsafe { signal.Anonymous.videoStandard };
    let small = [h.Numerator, h.Denominator, v.Numerator, v.Denominator, shown.cx, shown.cy, all.cx, all.cy, standard];
    let mut numbers = [0; 11];
    numbers[0] = signal.pixelRate;
    for (to, from) in numbers[1..].iter_mut().zip(small.into_iter().chain([signal.scanLineOrdering.0 as u32])) {
        *to = u64::from(from);
    }
    numbers
}

/// And back.
fn signal(timing: [u64; 11]) -> DISPLAYCONFIG_VIDEO_SIGNAL_INFO {
    let n = |i: usize| timing[i] as u32;
    let mut signal = DISPLAYCONFIG_VIDEO_SIGNAL_INFO {
        pixelRate: timing[0],
        hSyncFreq: DISPLAYCONFIG_RATIONAL { Numerator: n(1), Denominator: n(2) },
        vSyncFreq: DISPLAYCONFIG_RATIONAL { Numerator: n(3), Denominator: n(4) },
        activeSize: DISPLAYCONFIG_2DREGION { cx: n(5), cy: n(6) },
        totalSize: DISPLAYCONFIG_2DREGION { cx: n(7), cy: n(8) },
        scanLineOrdering: DISPLAYCONFIG_SCANLINE_ORDERING(n(10) as i32),
        ..Default::default()
    };
    signal.Anonymous.videoStandard = n(9);
    signal
}

/// Whether the picture of the monitor of a path is in high dynamic range; `None` where it
/// cannot be.
fn hdr(path: &DISPLAYCONFIG_PATH_INFO) -> Option<bool> {
    let mut colour = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
    colour.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
    colour.header.size = size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32;
    (colour.header.adapterId, colour.header.id) = (path.targetInfo.adapterId, path.targetInfo.id);
    // SAFETY: the header says what the record is and how big; the union is a number.
    let bits = unsafe {
        if DisplayConfigGetDeviceInfo(&mut colour.header) != 0 {
            return None;
        }
        colour.Anonymous.value
    };
    // The first says that it can, the second that it is on.
    (bits & 1 != 0).then_some(bits & 2 != 0)
}

/// Where the records of a path are: the desktop, its picture and the signal.
struct Records {
    source: usize,
    image: Option<usize>,
    target: usize,
}

/// `virtual_modes`: how the query was made decides how the numbers are packed.
fn records(path: &DISPLAYCONFIG_PATH_INFO, modes: &[DISPLAYCONFIG_MODE_INFO], virtual_modes: bool) -> Option<Records> {
    // SAFETY: both views of each union are plain numbers.
    let (source, image, target) = unsafe {
        if virtual_modes {
            let source = path.sourceInfo.Anonymous.Anonymous._bitfield >> 16;
            let packed = path.targetInfo.Anonymous.Anonymous._bitfield;
            (source, Some(packed & 0xffff), packed >> 16)
        } else {
            (path.sourceInfo.Anonymous.modeInfoIdx, None, path.targetInfo.Anonymous.modeInfoIdx)
        }
    };
    let of = |i: u32, kind| Some(i as usize).filter(|i| modes.get(*i).is_some_and(|m| m.infoType == kind));
    Some(Records {
        source: of(source, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE)?,
        image: image.and_then(|i| of(i, DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE)),
        target: of(target, DISPLAYCONFIG_MODE_INFO_TYPE_TARGET)?,
    })
}

/// The monitors of a query, each with the number of its path.
fn monitors(all: &Query, virtual_modes: bool) -> Option<Vec<(usize, Monitor)>> {
    let mut found = Vec::new();
    for (i, path) in all.paths.iter().enumerate().filter(|(_, p)| p.flags & ACTIVE != 0) {
        let at = records(path, &all.modes, virtual_modes)?;
        // SAFETY: `records` has looked at the kind of each.
        let (source, sent, image) = unsafe {
            (
                all.modes[at.source].Anonymous.sourceMode,
                all.modes[at.target].Anonymous.targetMode.targetVideoSignalInfo,
                at.image.map(|i| all.modes[i].Anonymous.desktopImageInfo.DesktopImageRegion),
            )
        };
        let signal_size = (sent.activeSize.cx as i32, sent.activeSize.cy as i32);
        let rate = sent.vSyncFreq;
        let able = image.is_some()
            && path.flags & VIRTUAL != 0
            && path.targetInfo.rotation == DISPLAYCONFIG_ROTATION_IDENTITY
            && card_can(path);
        let monitor = Monitor {
            key: names(path)?.0,
            x: source.position.x,
            y: source.position.y,
            width: source.width as i32,
            height: source.height as i32,
            signal: signal_size,
            rate: (u64::from(rate.Numerator) * 1000 / u64::from(rate.Denominator.max(1))) as u32,
            timing: timing(&sent),
            region: image.map_or([0, 0, signal_size.0, signal_size.1], |r| [r.left, r.top, r.right, r.bottom]),
            rotation: path.targetInfo.rotation.0,
            scaling: path.targetInfo.scaling.0,
            able,
        };
        found.push((i, monitor));
    }
    // Duplicated screens show the same part of the desktop.
    let places: Vec<(i32, i32)> = found.iter().map(|(_, m)| (m.x, m.y)).collect();
    for (_, m) in &mut found {
        m.able &= places.iter().filter(|p| **p == (m.x, m.y)).count() == 1;
    }
    found.sort_by(|a, b| a.1.key.cmp(&b.1.key));
    Some(found)
}

fn in_use() -> Option<Query> {
    query(QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE)
}

/// Hand Windows the monitors as they are now, with the sizes and places of `layout`; with its
/// signals too where they differ, or without the rates if that is refused.
fn supply(layout: &Layout, how: SET_DISPLAY_CONFIG_FLAGS) -> Result<(), i32> {
    supply_with(layout, how, true).or_else(|code| supply_with(layout, how, false).map_err(|_| code))
}

fn supply_with(layout: &Layout, how: SET_DISPLAY_CONFIG_FLAGS, signals: bool) -> Result<(), i32> {
    /// Windows' own code for what does not go together.
    const BAD_CONFIGURATION: i32 = 1610;
    let mut all = in_use().ok_or(BAD_CONFIGURATION)?;
    let now = monitors(&all, true).filter(|now| now.len() == layout.len()).ok_or(BAD_CONFIGURATION)?;
    for (path, is) in now {
        let to = layout.iter().find(|m| m.key == is.key).ok_or(BAD_CONFIGURATION)?;
        let at = records(&all.paths[path], &all.modes, true).ok_or(BAD_CONFIGURATION)?;
        let target = &mut all.paths[path].targetInfo;
        let other_size = to.signal != is.signal;
        if signals && to.timing != [0; 11] && (other_size || !near(to.rate, is.rate)) {
            let sent = signal(to.timing);
            target.refreshRate = sent.vSyncFreq;
            all.modes[at.target].Anonymous.targetMode.targetVideoSignalInfo = sent;
        } else if other_size {
            return Err(BAD_CONFIGURATION);
        }
        target.rotation = DISPLAYCONFIG_ROTATION(to.rotation);
        target.scaling = DISPLAYCONFIG_SCALING(to.scaling);
        // SAFETY: `records` has looked at the kind of each.
        let source = unsafe { &mut all.modes[at.source].Anonymous.sourceMode };
        (source.position.x, source.position.y) = (to.x, to.y);
        (source.width, source.height) = (to.width as u32, to.height as u32);
        if !other_size && (is.width, is.height, is.region) == (to.width, to.height, to.region) {
            continue;
        }
        // SAFETY: as above.
        let image = unsafe { &mut all.modes[at.image.ok_or(BAD_CONFIGURATION)?].Anonymous.desktopImageInfo };
        let [left, top, right, bottom] = to.region;
        if other_size || right > image.PathSourceSize.x || bottom > image.PathSourceSize.y {
            image.PathSourceSize = POINTL { x: to.signal.0, y: to.signal.1 };
        }
        image.DesktopImageRegion = RECTL { left, top, right, bottom };
        image.DesktopImageClip = RECTL { left: 0, top: 0, right: to.width, bottom: to.height };
    }
    let how = how | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_VIRTUAL_MODE_AWARE;
    // SAFETY: both lists are Windows' own, with other numbers in them.
    match unsafe { SetDisplayConfig(Some(&all.paths), Some(&all.modes), how) } {
        0 => Ok(()),
        code => Err(code),
    }
}

/// Only a game drawn by Direct3D alone owns the screen; one in a window as large as the screen
/// looks like any other program that does that.
fn filled(state: QUERY_USER_NOTIFICATION_STATE) -> Filled {
    match state {
        QUNS_RUNNING_D3D_FULL_SCREEN => Filled::Owned,
        QUNS_BUSY => Filled::Window,
        _ => Filled::No,
    }
}

impl Display for Screens {
    fn now(&self) -> Option<Layout> {
        Some(monitors(&in_use()?, true)?.into_iter().map(|(_, m)| m).collect())
    }

    fn saved(&self) -> Option<Layout> {
        Some(monitors(&query(QDC_DATABASE_CURRENT)?, false)?.into_iter().map(|(_, m)| m).collect())
    }

    fn takes(&self, layout: &Layout) -> bool {
        supply(layout, SDC_VALIDATE).is_ok()
    }

    fn set(&self, layout: &Layout, saved: bool) -> Result<(), i32> {
        supply(layout, if saved { SDC_APPLY | SDC_SAVE_TO_DATABASE } else { SDC_APPLY })
    }

    fn set_saved(&self) -> Result<(), i32> {
        // SAFETY: no lists: Windows uses what it has saved for these monitors.
        match unsafe { SetDisplayConfig(None, None, SDC_APPLY | SDC_USE_DATABASE_CURRENT) } {
            0 => Ok(()),
            code => Err(code),
        }
    }

    fn looks(&self) -> Vec<Look> {
        let scales = scale::all();
        let Some(all) = in_use() else { return Vec::new() };
        let now = monitors(&all, true).unwrap_or_default();
        now.into_iter()
            .map(|(path, m)| Look {
                percent: scales.iter().find(|s| (s.x, s.y) == (m.x, m.y)).map(|s| s.percent),
                hdr: hdr(&all.paths[path]),
                key: m.key,
            })
            .collect()
    }

    fn set_percent(&self, key: &str, percent: u16) -> bool {
        let now = self.now().unwrap_or_default();
        now.iter().find(|m| m.key == key).is_some_and(|m| scale::set(m.x, m.y, percent).is_ok())
    }

    fn set_hdr(&self, key: &str, on: bool) -> bool {
        let Some(all) = in_use() else { return false };
        let Some((path, _)) = monitors(&all, true).unwrap_or_default().into_iter().find(|(_, m)| m.key == key) else {
            return false;
        };
        let target = all.paths[path].targetInfo;
        let mut colour = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE::default();
        colour.header.r#type = DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE;
        colour.header.size = size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>() as u32;
        (colour.header.adapterId, colour.header.id) = (target.adapterId, target.id);
        colour.Anonymous.value = u32::from(on);
        // SAFETY: a complete record of the size its header says.
        unsafe { DisplayConfigSetDeviceInfo(&colour.header) == 0 }
    }

    fn modes(&self, key: &str) -> Vec<Mode> {
        let Some(screen) = path_of(key).as_ref().and_then(screen_of) else { return Vec::new() };
        let mut found = Vec::new();
        for i in 0.. {
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            let (screen, nth) = (PCWSTR(screen.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i));
            // SAFETY: the name ends with a zero, and the record says its size.
            if !unsafe { EnumDisplaySettingsExW(screen, nth, &mut mode, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool() {
                break;
            }
            // SAFETY: both views of the union are plain numbers.
            let interlaced = unsafe { mode.Anonymous2.dmDisplayFlags } & DM_INTERLACED != 0;
            // 0 and 1 stand for "whatever it is".
            if mode.dmBitsPerPel == 32 && !interlaced && mode.dmDisplayFrequency > 1 {
                let (width, height) = (mode.dmPelsWidth as i32, mode.dmPelsHeight as i32);
                found.push(Mode { width, height, rate: mode.dmDisplayFrequency });
            }
        }
        found
    }

    fn own_size(&self, key: &str) -> Option<(i32, i32)> {
        let path = path_of(key)?;
        let mut best = DISPLAYCONFIG_TARGET_PREFERRED_MODE::default();
        best.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE;
        best.header.size = size_of::<DISPLAYCONFIG_TARGET_PREFERRED_MODE>() as u32;
        (best.header.adapterId, best.header.id) = (path.targetInfo.adapterId, path.targetInfo.id);
        // SAFETY: the header says what the record is and how big.
        let told = unsafe { DisplayConfigGetDeviceInfo(&mut best.header) } == 0;
        told.then_some((best.width as i32, best.height as i32)).filter(|s| s.0 > 0 && s.1 > 0)
    }

    fn name(&self, key: &str) -> Option<String> {
        name_of(key)
    }

    fn driver(&self) -> u64 {
        let changed = std::fs::metadata(library()).and_then(|m| m.modified()).ok();
        changed.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
    }

    fn full_screen(&self) -> Filled {
        // SAFETY: a plain question.
        unsafe { SHQueryUserNotificationState() }.map_or(Filled::No, filled)
    }

    fn windows(&self) -> Vec<Placed> {
        let mut found: Vec<Placed> = Vec::new();
        // SAFETY: the list outlives the call, which ends before it returns.
        let _ = unsafe { EnumWindows(Some(note_window), LPARAM(&mut found as *mut _ as isize)) };
        found
    }

    fn move_window(&self, to: &Placed) {
        let window = HWND(to.window as *mut _);
        // By now it may be another program's.
        if placed(window).is_none_or(|now| now.process != to.process) {
            return;
        }
        let [left, top, right, bottom] = to.place;
        let how = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        // SAFETY: any window may be asked; one of an administrator refuses.
        let _ = unsafe { SetWindowPos(window, None, left, top, right - left, bottom - top, how) };
    }
}

/// An ordinary window with a title that is neither minimized nor maximized: those are
/// placed by Windows.
fn placed(window: HWND) -> Option<Placed> {
    let mut place = RECT::default();
    let mut process = 0;
    // SAFETY: plain questions about a window, which may be gone.
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() || IsZoomed(window).as_bool() {
            return None;
        }
        if GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0 {
            return None;
        }
        GetWindowRect(window, &mut place).ok()?;
        GetWindowThreadProcessId(window, Some(&mut process));
    }
    let place = [place.left, place.top, place.right, place.bottom];
    Some(Placed { window: window.0 as i64, process, place })
}

extern "system" fn note_window(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: the list of `windows` above.
    let list = unsafe { &mut *(list.0 as *mut Vec<Placed>) };
    list.extend(placed(window));
    true.into()
}

/// The monitor with that corner. Of several that show the same, always the same one.
pub(super) fn key_at(x: i32, y: i32) -> Option<String> {
    let all = Screens.now()?;
    all.into_iter().find(|m| (m.x, m.y) == (x, y)).map(|m| m.key)
}

/// The name of a monitor in use, as the driver knows it too.
pub(super) fn name_of(key: &str) -> Option<String> {
    in_use()?.paths.iter().filter_map(names).find(|n| n.0 == key).map(|n| n.1)
}

/// The monitors in use, each with its name, for the trial program.
pub fn named_monitors() -> Vec<(String, Monitor)> {
    let all = Screens.now().unwrap_or_default();
    all.into_iter().filter_map(|m| Some((name_of(&m.key)?, m))).collect()
}

/// Have `tell` called whenever Windows says that a screen has changed, for as long as `window`
/// is there. Only on the thread of that window, which must not be a message-only one. `tell` is
/// not to wait for anything.
pub fn when_changed(window: isize, tell: fn()) {
    /// Any number that no one else uses for this window.
    const OURS: usize = 0x7e74;
    // SAFETY: a window of this process and this thread; the function is a plain one, and
    // Windows lets go of it with the window.
    if !unsafe { SetWindowSubclass(HWND(window as *mut _), Some(hear), OURS, tell as usize) }.as_bool() {
        log::warn!("shape: not told when the screens change");
    }
}

/// Hears the same without a window of Tether's, until it is dropped.
pub struct Listener(u32);

/// See [`when_changed`]; it tells once as it begins, too. By a thread that sleeps in a window of
/// its own, which is never shown.
pub fn listen(tell: fn()) -> Option<Listener> {
    let (sender, started) = std::sync::mpsc::channel();
    let run = move || {
        // SAFETY: a plain window of a class that is always there. This thread owns it, and
        // Windows takes it away with the thread.
        unsafe {
            let made =
                CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None);
            let Ok(window) = made else { return };
            when_changed(window.0 as isize, tell);
            let _ = sender.send(GetCurrentThreadId());
            // For what has changed before it could hear.
            tell();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    };
    std::thread::Builder::new().name("shape-hears".into()).spawn(run).ok()?;
    started.recv().ok().map(Listener)
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: ends the loop of that thread, which has one since before this was made.
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

extern "system" fn hear(window: HWND, what: u32, w: WPARAM, l: LPARAM, _ours: usize, tell: usize) -> LRESULT {
    if what == WM_DISPLAYCHANGE || what == WM_DPICHANGED {
        // SAFETY: the function that `when_changed` was given.
        unsafe { std::mem::transmute::<usize, fn()>(tell)() };
    }
    // SAFETY: hands on what this one was called with.
    unsafe { DefSubclassProc(window, what, w, l) }
}

/// Before any window is asked where it is: in real pixels.
pub fn real_pixels() {
    // SAFETY: refused when it was set before, which is as good.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Tether is being uninstalled: see [`crate::shape::leave`]. The uninstaller waits for this,
/// so it is given up after a few seconds, and nothing new is begun in the last two of them.
pub fn leave_all(note: &std::path::Path) {
    let begun = std::time::Instant::now();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(4500));
        std::process::exit(1);
    });
    real_pixels();
    leave(&Screens, &adlx::Driver, note, &|| begun.elapsed() > std::time::Duration::from_millis(2500));
}

/// Run as the second process of [`crate::shape`], on the real screens.
pub fn serve() -> i32 {
    real_pixels();
    guard(&Screens, &adlx::Driver, std::io::stdin(), std::io::stdout(), Waits::default())
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE};

    use super::*;
    use crate::shape::with_size;

    #[test]
    fn a_game_that_owns_the_screen_is_told_from_what_is_only_as_large() {
        assert_eq!(filled(QUNS_RUNNING_D3D_FULL_SCREEN), Filled::Owned);
        assert_eq!(filled(QUNS_BUSY), Filled::Window);
        for other in [QUNS_ACCEPTS_NOTIFICATIONS, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE] {
            assert_eq!(filled(other), Filled::No);
        }
    }

    /// Only looks, and asks Windows whether it would take each size that fits the signal there
    /// is. Changes nothing.
    #[test]
    fn windows_lists_sizes_and_would_take_them() {
        let Some(now) = Screens.now().filter(|now| Screens.takes(now)) else { return };
        for m in &now {
            let modes = Screens.modes(&m.key);
            assert!(modes.iter().all(|s| s.width > 0 && s.height > 0 && s.rate > 1));
            let mut sizes: Vec<_> =
                modes.iter().map(|s| (s.width, s.height)).filter(|s| s.0 >= 1024 && s.1 >= 720).collect();
            sizes.sort_unstable();
            sizes.dedup();
            for size in sizes.iter().filter(|s| **s != (m.width, m.height)) {
                let Some(to) = with_size(&now, &m.key, *size) else { continue };
                println!("{size:?}: {:?}", supply(&to, SDC_VALIDATE));
                assert!(Screens.takes(&to), "{size:?}");
            }
            // What is on now is drawn where Tether would have it drawn.
            println!(
                "own {:?}, now {:?} on {:?} at {:?}",
                Screens.own_size(&m.key),
                (m.width, m.height),
                m.signal,
                m.region
            );
            // Where the proportions differ, a person may have it stretched.
            if m.rotation == DISPLAYCONFIG_ROTATION_IDENTITY.0 && m.width * m.signal.1 == m.height * m.signal.0 {
                assert_eq!(with_size(&now, &m.key, (m.width, m.height)).as_ref(), Some(&now));
            }
        }
    }

    /// N13. Its window is never shown.
    #[test]
    fn whoever_begins_to_listen_looks_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static TOLD: AtomicUsize = AtomicUsize::new(0);
        let hears = listen(|| {
            TOLD.fetch_add(1, Ordering::SeqCst);
        });
        assert!(hears.is_some());
        for _ in 0..200 {
            if TOLD.load(Ordering::SeqCst) > 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("a monitor that came back just before is not seen");
    }

    /// Reads, and asks Windows whether it would take what is on now. Changes nothing.
    #[test]
    fn a_signal_can_be_told_in_full_and_windows_would_take_it_again() {
        let Some(now) = Screens.now().filter(|now| Screens.takes(now)) else { return };
        for m in &now {
            assert_eq!(timing(&signal(m.timing)), m.timing);
            assert_eq!((m.timing[5] as i32, m.timing[6] as i32), m.signal);
        }
        // As if another rate were in use: then the numbers are handed over.
        let other: Layout = now.iter().map(|m| Monitor { rate: m.rate * 2, ..m.clone() }).collect();
        assert_eq!(supply_with(&other, SDC_VALIDATE, true), Ok(()));
    }
}
