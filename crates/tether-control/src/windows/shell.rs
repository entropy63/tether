//! Opening things through the Windows shell: the lights link.

use tether_link::CommandError;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;

use super::com::Com;
use super::{refused, signal_window};
use crate::lights;

/// SignalRGB registers this kind of link when it is installed.
pub fn has_signalrgb() -> bool {
    windows_registry::CLASSES_ROOT.open("signalrgb").is_ok()
}

pub fn open_lights_link(link: &str) -> Result<(), CommandError> {
    // Only ever a link made by `lights`, checked once more before Windows sees it.
    if !lights::is_lights_link(link) {
        return Err(CommandError::Invalid);
    }
    let _com = Com::new(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    let link = HSTRING::from(link);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // NOASYNC: this thread may end right after the call.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(link.as_ptr()),
        nShow: SW_SHOWNOACTIVATE.0,
        ..Default::default()
    };
    // The link asks SignalRGB to stay in the background; watch that it does.
    let screen = signal_window::before();
    // SAFETY: the strings outlive the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| refused("the lights", e))?;
    screen.watch();
    Ok(())
}
