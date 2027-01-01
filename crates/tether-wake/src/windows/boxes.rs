//! What a double-click does: a box, and what its buttons start.

use std::net::Ipv4Addr;
use std::path::Path;
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GlobalFree, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Controls::{
    TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_SIZE_TO_CONTENT,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDOK, MB_OK, MB_OKCANCEL, MB_SERVICE_NOTIFICATION, MB_SETFOREGROUND, MESSAGEBOX_STYLE, SW_HIDE,
};

use super::{install, make, own_address};
use crate::pc::Pc;
use crate::setup::{Failure, PORT, PROGRAM, TITLE};
use crate::texts::{self, Button, Text};
use crate::version::{self, Installed, Over};
use crate::{probe, trailer};

/// Above every box, with the version.
fn title() -> HSTRING {
    HSTRING::from(format!("{TITLE} {}", version::OWN))
}

/// The number of the first button. Smaller ones are Windows' own, such as for Esc.
const FIRST: i32 = 100;

pub fn by_hand() {
    // Started from its own folder, that folder could else not be removed.
    if let Some(system) = install::system_folder() {
        let _ = std::env::set_current_dir(system);
    }
    let own = install::Own::open().ok();
    match own.map(|own| (trailer::read(&own.bytes), own)) {
        Some((Ok(Some(pc)), own)) => for_a_pc(own, &pc),
        Some((Ok(None), own)) => for_everybody(&own),
        Some((Err(_), _)) | None => {
            show(&texts::failed(Failure::Broken));
        }
    }
}

/// The program that is installed, if it can be read.
fn installed() -> Option<Vec<u8>> {
    std::fs::read(install::program_folder()?.join(PROGRAM)).ok()
}

/// The file that knows no PC: it makes one that does. It installs itself only in the
/// place of an older one, and takes the PC from that.
fn for_everybody(own: &install::Own) {
    let traces = install::traces();
    let over = match installed() {
        Some(bytes) if traces.whole() => version::over(&bytes, &own.bytes),
        _ => Over::Nothing,
    };
    let after = match show(&texts::for_everybody(traces, &over)) {
        Button::Make => match make::for_this_pc(&own.path, &own.bytes) {
            Ok(made) => texts::made(&made.path, made.only_wifi),
            Err(make::NotMade::Missing(what)) => texts::missing(&what),
            Err(make::NotMade::Folder) => texts::not_written(),
        },
        Button::Update => install(&own.path),
        Button::Remove => remove(&own.path),
        _ => return,
    };
    last(&after, own_address());
}

/// The file for one PC, on the computer that stays at home.
fn for_a_pc(own: install::Own, pc: &Pc) {
    if install::is_the_pc(pc.mac) {
        show(&texts::failed(Failure::ThisIsThePc));
        return;
    }
    let installed = installed().map_or(Installed::Older, |bytes| version::compare(&bytes, &own.bytes));
    let path = own.path.clone();
    // Held to the end, also while Windows asks, so that it starts the very same file.
    // Only the installed one is let go: it is safe where it is, and else could not be
    // removed, by this box or by that of a second copy.
    let _held = (!install::is_the_installed(&path)).then_some(own);
    let traces = install::traces();
    let ip = own_address();
    let answering = installed == Installed::Same && traces.whole() && answers(ip, 1);
    let after = match show(&texts::first(&pc.name, traces, installed, ip, answering)) {
        Button::Install | Button::Update => install(&path),
        Button::Remove => remove(&path),
        Button::Copy => return copy(ip),
        Button::Close | Button::Make => return,
    };
    last(&after, ip);
}

/// `ip`: the address from before, should Tailscale be gone by then.
fn last(text: &Text, ip: Option<Ipv4Addr>) {
    if show(text) == Button::Copy {
        copy(own_address().or(ip));
    }
}

fn install(program: &Path) -> Text {
    match elevated(program, "--install") {
        Ok(()) => {
            let ip = own_address();
            texts::there(true, ip, answers(ip, 5))
        }
        Err(failure) => texts::failed(failure),
    }
}

fn remove(program: &Path) -> Text {
    match elevated(program, "--remove") {
        Ok(()) => texts::removed(),
        Err(failure) => texts::failed(failure),
    }
}

/// Does the service take connections? Asked a few times, because it has just started.
fn answers(ip: Option<Ipv4Addr>, times: u32) -> bool {
    let Some(ip) = ip else { return false };
    (0..times).any(|time| {
        if time > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        probe::any_opens(&[(ip, PORT).into()], Duration::from_secs(1))
    })
}

/// Show a box and wait for a button.
fn show(text: &Text) -> Button {
    let (title, head, body) = (title(), HSTRING::from(&text.head), HSTRING::from(&text.body));
    let words: Vec<HSTRING> = text.buttons.iter().map(|b| HSTRING::from(b.1)).collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = (FIRST..)
        .zip(&words)
        .map(|(id, word)| TASKDIALOG_BUTTON { nButtonID: id, pszButtonText: PCWSTR(word.as_ptr()) })
        .collect();
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        pszMainInstruction: PCWSTR(head.as_ptr()),
        pszContent: PCWSTR(body.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: FIRST + text.default_button() as i32,
        ..Default::default()
    };
    let mut pressed = 0;
    // SAFETY: the texts and buttons outlive the call.
    let shown = unsafe { TaskDialogIndirect(&config, Some(&mut pressed), None, None) };
    if shown.is_err() {
        return show_plain(text, MB_SETFOREGROUND);
    }
    let button = usize::try_from(pressed - FIRST).ok().and_then(|i| text.buttons.get(i));
    button.map_or(Button::Close, |button| button.0)
}

/// Windows' oldest box, for when the other one does not work.
fn show_plain(text: &Text, how: MESSAGEBOX_STYLE) -> Button {
    let (words, button) = text.plain();
    let kind = if button == Button::Close { MB_OK } else { MB_OKCANCEL };
    // SAFETY: the text outlives the call.
    match unsafe { MessageBoxW(None, &HSTRING::from(words), &title(), kind | how) } {
        IDOK => button,
        _ => Button::Close,
    }
}

/// A box that Windows shows for us, in a process of its own: this one loads nothing
/// for it.
pub fn by_windows(text: &Text) {
    show_plain(text, MB_SERVICE_NOTIFICATION);
}

/// Start this program again with administrator rights and wait for it.
fn elevated(program: &Path, argument: &str) -> Result<(), Failure> {
    let (file, arguments) = (HSTRING::from(program.as_os_str()), HSTRING::from(argument));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the texts outlive the call; the handle is closed below.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let started = ShellExecuteExW(&mut info);
        if com {
            CoUninitialize();
        }
        started.map_err(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                Failure::Refused
            } else {
                Failure::NotStarted
            }
        })?;
        if info.hProcess.is_invalid() {
            return Err(Failure::NotStarted);
        }
        let mut code = u32::MAX;
        let ended = WaitForSingleObject(info.hProcess, 3 * 60_000) == WAIT_OBJECT_0;
        let read = ended && GetExitCodeProcess(info.hProcess, &mut code).is_ok();
        let _ = CloseHandle(info.hProcess);
        match code {
            0 if read => Ok(()),
            code => Err(Failure::from_code(code)),
        }
    }
}

fn copy(ip: Option<Ipv4Addr>) {
    let Some(ip) = ip else { return };
    // Another program may hold the clipboard for a moment.
    let tries = || {
        (0..10).any(|time| {
            if time > 0 {
                std::thread::sleep(Duration::from_millis(100));
            }
            copy_address(ip)
        })
    };
    while !tries() {
        if show(&texts::not_copied(ip)) != Button::Copy {
            return;
        }
    }
    show(&texts::copied(ip));
}

fn copy_address(ip: Ipv4Addr) -> bool {
    const UNICODE_TEXT: u32 = 13;
    let text: Vec<u16> = texts::address(ip).encode_utf16().chain([0]).collect();
    // SAFETY: the memory is as long as the text. Windows owns it once it took it.
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice())) else { return false };
        let place = GlobalLock(memory).cast::<u16>();
        if !place.is_null() {
            place.copy_from_nonoverlapping(text.as_ptr(), text.len());
            let _ = GlobalUnlock(memory);
            if OpenClipboard(None).is_ok() {
                let taken = EmptyClipboard().is_ok() && SetClipboardData(UNICODE_TEXT, Some(HANDLE(memory.0))).is_ok();
                let _ = CloseClipboard();
                if taken {
                    return true;
                }
            }
        }
        let _ = GlobalFree(Some(memory));
        false
    }
}
