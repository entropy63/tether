//! The clock on the wall.

use windows::Win32::System::SystemInformation::GetLocalTime;

/// Year, month, day, hour, minute and second, as the person sees them.
pub fn local_time() -> [u16; 6] {
    // SAFETY: it only gives a value back.
    let now = unsafe { GetLocalTime() };
    [now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond]
}
