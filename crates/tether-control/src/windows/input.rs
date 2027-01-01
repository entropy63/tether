//! Mouse and keyboard with `SendInput`, fingers with the synthetic touch screen,
//! and whether Windows will take them.
//!
//! Windows drops input meant for a program with administrator rights, or for the
//! lock screen and its permission questions, and `SendInput` does not say so. It is
//! only noticed and told. The same code runs in the helper with administrator rights
//! ([`crate::admin`]), whose input Windows also lets into the windows of such programs.
//! Nothing here logs what is typed.

use std::sync::OnceLock;
use std::time::Duration;

use tether_link::types::{Blocked, Key, Modifier, MouseButton, TouchPhase, MAX_FINGERS};
use tether_link::CommandError;

use crate::admin::Act;
use crate::machine::Contact;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_NOT_READY, HANDLE, HWND, POINT, RECT};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenElevationType, TokenElevationTypeFull,
    TokenElevationTypeLimited, TokenIntegrityLevel, TOKEN_ELEVATION_TYPE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, UOI_NAME,
};
use windows::Win32::System::SystemServices::SECURITY_MANDATORY_HIGH_RID;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Controls::{
    CreateSyntheticPointerDevice, HSYNTHETICPOINTERDEVICE, POINTER_FEEDBACK_DEFAULT, POINTER_TYPE_INFO,
    POINTER_TYPE_INFO_0,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_ESCAPE,
    VK_RETURN, VK_TAB,
};
use windows::Win32::UI::Input::Pointer::{
    InjectSyntheticPointerInput, POINTER_FLAGS, POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT, POINTER_FLAG_INRANGE,
    POINTER_FLAG_UP, POINTER_FLAG_UPDATE, POINTER_INFO, POINTER_TOUCH_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, WindowFromPoint, PT_TOUCH,
    SM_SWAPBUTTON, TOUCH_MASK_CONTACTAREA, TOUCH_MASK_ORIENTATION, TOUCH_MASK_PRESSURE,
};

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    let mi = MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}

fn keyboard(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// All of them in one call, so nothing from the PC's own mouse or keyboard comes
/// in between.
fn send(inputs: &[INPUT]) -> Result<(), CommandError> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: fully filled inputs, with their real size.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(CommandError::Failed)
    }
}

/// Do one thing with the rights of this process.
pub fn act(act: &Act) -> Result<(), CommandError> {
    match act {
        Act::Button { button: which, down } => button(*which, *down),
        Act::Click(button) => click(*button),
        Act::Move { dx, dy } => move_by(*dx, *dy),
        Act::Wheel(dy) => wheel(*dy),
        Act::Key(which) => key(*which),
        Act::Modifier { modifier: which, down } => modifier(*which, *down),
        Act::MaskTap => mask_tap(),
        Act::Text(text) => type_text(text),
        Act::Touch(contacts) => touch(contacts),
    }
}

pub fn swapped() -> bool {
    // SAFETY: reads one setting.
    unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 }
}

fn flags(button: MouseButton, down: bool) -> MOUSE_EVENT_FLAGS {
    match (button, down) {
        (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
        (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
        (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
    }
}

fn button(button: MouseButton, down: bool) -> Result<(), CommandError> {
    send(&[mouse(0, 0, 0, flags(button, down))])
}

fn click(button: MouseButton) -> Result<(), CommandError> {
    send(&[mouse(0, 0, 0, flags(button, true)), mouse(0, 0, 0, flags(button, false))])
}

fn move_by(dx: i32, dy: i32) -> Result<(), CommandError> {
    send(&[mouse(dx, dy, 0, MOUSEEVENTF_MOVE)])
}

/// Input that does nothing: the pointer stays where it is. Windows then takes Tether for
/// the program that was used last.
pub fn nothing() {
    let _ = send(&[mouse(0, 0, 0, MOUSE_EVENT_FLAGS(0))]);
}

fn wheel(dy: i32) -> Result<(), CommandError> {
    send(&[mouse(0, 0, dy, MOUSEEVENTF_WHEEL)])
}

/// Windows' own pretend touch screen, made at the first touch and kept while
/// Tether runs. No rights and no driver are needed.
fn touch_screen() -> Option<HSYNTHETICPOINTERDEVICE> {
    static DEVICE: OnceLock<Option<isize>> = OnceLock::new();
    DEVICE
        .get_or_init(|| {
            // SAFETY: asks for a device; it is never destroyed while in use.
            let made =
                unsafe { CreateSyntheticPointerDevice(PT_TOUCH, u32::from(MAX_FINGERS), POINTER_FEEDBACK_DEFAULT) };
            made.ok().map(|d| d.0 as isize)
        })
        .map(|d| HSYNTHETICPOINTERDEVICE(d as *mut _))
}

fn finger(contact: &Contact) -> POINTER_TYPE_INFO {
    let flags: POINTER_FLAGS = match contact.phase {
        TouchPhase::Down => POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_DOWN,
        TouchPhase::Move => POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_UPDATE,
        TouchPhase::Up => POINTER_FLAG_UP,
    };
    let at = POINT { x: contact.x, y: contact.y };
    let touch = POINTER_TOUCH_INFO {
        pointerInfo: POINTER_INFO {
            pointerType: PT_TOUCH,
            pointerId: u32::from(contact.slot),
            pointerFlags: flags,
            ptPixelLocation: at,
            ..Default::default()
        },
        touchFlags: 0,
        touchMask: TOUCH_MASK_CONTACTAREA | TOUCH_MASK_ORIENTATION | TOUCH_MASK_PRESSURE,
        rcContact: RECT { left: at.x - 4, top: at.y - 4, right: at.x + 4, bottom: at.y + 4 },
        orientation: 90,
        pressure: 512,
        ..Default::default()
    };
    POINTER_TYPE_INFO { r#type: PT_TOUCH, Anonymous: POINTER_TYPE_INFO_0 { touchInfo: touch } }
}

fn touch(contacts: &[Contact]) -> Result<(), CommandError> {
    let device = touch_screen().ok_or(CommandError::Unavailable)?;
    let frame: Vec<POINTER_TYPE_INFO> = contacts.iter().map(finger).collect();
    for _ in 0..3 {
        // SAFETY: a device that exists and fully filled contacts.
        match unsafe { InjectSyntheticPointerInput(device, &frame) } {
            Ok(()) => return Ok(()),
            // Two frames too close together: say it again a moment later.
            Err(e) if e.code() == ERROR_NOT_READY.to_hresult() => std::thread::sleep(Duration::from_millis(1)),
            Err(e) => {
                log::warn!("control: Windows refused a touch: {e}");
                break;
            }
        }
    }
    Err(CommandError::Failed)
}

/// The virtual key, and whether it is one of the extended ones. Fixed codes, so a
/// shortcut is the same one whatever language the PC's keyboard is set to.
fn codes(key: Key) -> (u16, bool) {
    let code = match key {
        Key::Escape => VK_ESCAPE.0,
        Key::Tab => VK_TAB.0,
        Key::Enter => VK_RETURN.0,
        Key::Delete => return (VK_DELETE.0, true),
        Key::Backspace => VK_BACK.0,
        Key::A => 0x41,
        Key::B => 0x42,
        Key::C => 0x43,
        Key::D => 0x44,
        Key::E => 0x45,
        Key::F => 0x46,
        Key::G => 0x47,
        Key::H => 0x48,
        Key::I => 0x49,
        Key::J => 0x4A,
        Key::K => 0x4B,
        Key::L => 0x4C,
        Key::M => 0x4D,
        Key::N => 0x4E,
        Key::O => 0x4F,
        Key::P => 0x50,
        Key::Q => 0x51,
        Key::R => 0x52,
        Key::S => 0x53,
        Key::T => 0x54,
        Key::U => 0x55,
        Key::V => 0x56,
        Key::W => 0x57,
        Key::X => 0x58,
        Key::Y => 0x59,
        Key::Z => 0x5A,
        Key::Digit0 => 0x30,
        Key::Digit1 => 0x31,
        Key::Digit2 => 0x32,
        Key::Digit3 => 0x33,
        Key::Digit4 => 0x34,
        Key::Digit5 => 0x35,
        Key::Digit6 => 0x36,
        Key::Digit7 => 0x37,
        Key::Digit8 => 0x38,
        Key::Digit9 => 0x39,
        Key::Space => 0x20,
        Key::Minus => 0xBD,
        Key::Equals => 0xBB,
        Key::LeftBracket => 0xDB,
        Key::RightBracket => 0xDD,
        Key::Backslash => 0xDC,
        Key::Semicolon => 0xBA,
        Key::Quote => 0xDE,
        Key::Comma => 0xBC,
        Key::Period => 0xBE,
        Key::Slash => 0xBF,
        Key::Backtick => 0xC0,
    };
    (code, false)
}

fn key(key: Key) -> Result<(), CommandError> {
    let (code, extended) = codes(key);
    send(&[key_input(code, extended, true), key_input(code, extended, false)])
}

/// Press and let go of a key that means nothing to any program.
const VK_NOTHING: u16 = 0xe8;

fn modifier(modifier: Modifier, down: bool) -> Result<(), CommandError> {
    // The left one of each, as on a keyboard.
    let (code, extended) = match modifier {
        Modifier::Ctrl => (0xa2, false),
        Modifier::Alt => (0xa4, false),
        Modifier::Shift => (0xa0, false),
        Modifier::Win => (0x5b, true),
    };
    send(&[key_input(code, extended, down)])
}

fn mask_tap() -> Result<(), CommandError> {
    send(&[key_input(VK_NOTHING, false, true), key_input(VK_NOTHING, false, false)])
}

fn key_input(code: u16, extended: bool, down: bool) -> INPUT {
    // SAFETY: looks up the key's scan code, which some programs read.
    let scan = unsafe { MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_VSC) } as u16;
    let mut flags = if extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    keyboard(VIRTUAL_KEY(code), scan, flags)
}

/// Characters, not keys: any language and emoji (as two units) go through,
/// whatever keyboard layout the PC has.
fn type_text(text: &str) -> Result<(), CommandError> {
    let inputs: Vec<INPUT> = text
        .encode_utf16()
        .flat_map(|unit| {
            [
                keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE),
                keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
            ]
        })
        .collect();
    send(&inputs)
}

/// Whether the desktop that takes input is the everyday one, not the lock screen's
/// or a permission question's.
fn on_everyday_desktop() -> bool {
    // SAFETY: opens the input desktop to read its name, and closes it again.
    unsafe {
        // Refused while the secure desktop is up.
        let Ok(desktop) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else {
            return false;
        };
        let mut name = [0u16; 64];
        let read = GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32,
            None,
        );
        let _ = CloseDesktop(desktop);
        let length = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        read.is_err() || String::from_utf16_lossy(&name[..length]).eq_ignore_ascii_case("default")
    }
}

/// The integrity level of a process: higher means more rights.
///
/// # Safety
/// `process` must be a process handle that may be queried.
unsafe fn integrity(process: HANDLE) -> windows::core::Result<u32> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        // 64-bit units keep the record aligned.
        let mut buffer = [0u64; 16];
        let mut length = 0;
        let read = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        Ok(*GetSidSubAuthority(sid, u32::from(count.saturating_sub(1))))
    }
}

/// Ours never changes while Tether runs.
pub(super) fn own_integrity() -> Option<u32> {
    static OWN: OnceLock<Option<u32>> = OnceLock::new();
    // SAFETY: the current process may always be queried.
    *OWN.get_or_init(|| unsafe { integrity(GetCurrentProcess()) }.ok())
}

/// Whether someone chose "Run as administrator" for this program. With Windows'
/// permission questions turned off there is no such choice, and this is `false`.
pub fn run_as_administrator() -> bool {
    elevation() == Some(TokenElevationTypeFull)
}

/// Whether the person is an administrator, and this program has only a part of their
/// rights: then "runas" gives the rest to the same person.
pub(super) fn could_be_administrator() -> bool {
    elevation() == Some(TokenElevationTypeLimited)
}

fn elevation() -> Option<TOKEN_ELEVATION_TYPE> {
    let mut token = HANDLE::default();
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut length = 0;
    // SAFETY: the current process may always be queried; the buffer is as long as
    // said and the token is closed below.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let read = GetTokenInformation(
            token,
            TokenElevationType,
            Some((&mut kind as *mut TOKEN_ELEVATION_TYPE).cast()),
            std::mem::size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read.is_ok().then_some(kind)
    }
}

/// What is in the way of input to this window from a process of that level.
fn in_the_way(window: HWND, level: Option<u32>) -> Option<Blocked> {
    if window.is_invalid() {
        return None;
    }
    let mut pid = 0;
    // SAFETY: a window that is gone gives 0.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let denied = |e: &windows::core::Error| e.code() == ERROR_ACCESS_DENIED.to_hresult();
    // SAFETY: the handle is closed below; the name buffer is as long as said.
    unsafe {
        let process = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(process) => process,
            // Not even this much may be asked: it is above us.
            Err(e) => return denied(&e).then_some(Blocked::AdminWindow),
        };
        let mut name = [0u16; 512];
        let mut length = name.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length);
        let locked = named.is_ok()
            && String::from_utf16_lossy(&name[..(length as usize).min(name.len())])
                .to_ascii_lowercase()
                .ends_with("\\lockapp.exe");
        let above = match integrity(process) {
            Ok(theirs) => level.is_some_and(|ours| theirs > ours),
            Err(e) => denied(&e),
        };
        let _ = CloseHandle(process);
        if locked {
            Some(Blocked::LockScreen)
        } else {
            above.then_some(Blocked::AdminWindow)
        }
    }
}

/// `helper`: input goes through the one with administrator rights. What belongs to Windows
/// itself, such as its question about those rights, is above that one too.
pub fn blocked(at_pointer: bool, helper: bool) -> Option<Blocked> {
    let level = if helper { Some(SECURITY_MANDATORY_HIGH_RID as u32) } else { own_integrity() };
    if !on_everyday_desktop() {
        return Some(Blocked::LockScreen);
    }
    // SAFETY: plain reads of which window has the keyboard.
    let front = in_the_way(unsafe { GetForegroundWindow() }, level);
    if front.is_some() || !at_pointer {
        return front;
    }
    let mut point = POINT::default();
    // SAFETY: reads the pointer's place and the window there.
    unsafe {
        GetCursorPos(&mut point).ok()?;
        in_the_way(WindowFromPoint(point), level)
    }
}
