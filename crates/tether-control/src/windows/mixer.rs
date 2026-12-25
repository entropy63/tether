//! Each app's volume on the sound output in use, through the sessions Windows'
//! own volume mixer shows.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use tether_link::CommandError;
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_NOT_FOUND, S_OK};
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use super::com::Com;
use super::refused;
use crate::machine::SoundSession;

const MAX_SESSIONS: i32 = 256;
/// Names of programs already read from their files, so a list that is read twice a
/// second does not open them each time.
const MAX_REMEMBERED: usize = 128;

/// Calls `each` with every session that has not ended, with what names its app.
fn for_each(
    mut each: impl FnMut(&str, &IAudioSessionControl2, &ISimpleAudioVolume, bool) -> windows::core::Result<()>,
) -> windows::core::Result<()> {
    // SAFETY: plain COM calls on objects owned here; every index is below the count.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let manager: IAudioSessionManager2 =
            devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()?.min(MAX_SESSIONS) {
            // One app may go while the list is read: the others are still wanted.
            let Ok(control) = sessions.GetSession(index) else { continue };
            let mut one = |control: IAudioSessionControl| -> windows::core::Result<()> {
                if control.GetState()? == AudioSessionStateExpired {
                    return Ok(());
                }
                let more: IAudioSessionControl2 = control.cast()?;
                let volume: ISimpleAudioVolume = control.cast()?;
                let system = more.IsSystemSoundsSession() == S_OK;
                let app = if system {
                    "system".to_string()
                } else {
                    match app_of(more.GetProcessId().unwrap_or(0)) {
                        Some(app) => app,
                        None => return Ok(()),
                    }
                };
                each(&app, &more, &volume, system)
            };
            let _ = one(control);
        }
    }
    Ok(())
}

/// The program's path, small letters; `pid:N` for one Windows will not name.
/// `None` for a process that is gone.
fn app_of(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: the handle is closed below; the buffer is as long as said.
    unsafe {
        let process = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(process) => process,
            Err(e) => return (e.code() == ERROR_ACCESS_DENIED.to_hresult()).then(|| format!("pid:{pid}")),
        };
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        Some(match named {
            Ok(()) => String::from_utf16_lossy(&path[..(length as usize).min(path.len())]).to_lowercase(),
            Err(_) => format!("pid:{pid}"),
        })
    }
}

/// What the program's file calls itself ("Google Chrome"), if it says.
fn description(path: &str) -> Option<String> {
    let file = HSTRING::from(path);
    // SAFETY: the block is as long as Windows asked for; what `VerQueryValueW`
    // points to lies inside it, and is read before it is dropped.
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, block.as_mut_ptr().cast()).ok()?;
        let value = |name: &str| -> Option<(*const u16, usize)> {
            let name = HSTRING::from(name);
            let mut at = std::ptr::null_mut();
            let mut length = 0;
            let found = VerQueryValueW(block.as_ptr().cast(), PCWSTR(name.as_ptr()), &mut at, &mut length);
            (found.as_bool() && !at.is_null() && length > 0).then_some((at.cast_const().cast(), length as usize))
        };
        let (languages, bytes) = value(r"\VarFileInfo\Translation")?;
        if bytes < 4 {
            return None;
        }
        let (language, page) = (languages.read_unaligned(), languages.add(1).read_unaligned());
        let (text, length) = value(&format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"))?;
        let text = std::slice::from_raw_parts(text, length);
        let text = String::from_utf16_lossy(text).trim_end_matches('\0').trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

/// A path's last part without ".exe", with a capital: the path is in small letters.
fn file_name(path: &str) -> Option<String> {
    let stem = std::path::Path::new(path).file_stem()?.to_string_lossy().into_owned();
    let mut letters = stem.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

fn program_name(app: &str) -> String {
    static NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let names = names.get_or_insert_with(HashMap::new);
    if let Some(name) = names.get(app) {
        return name.clone();
    }
    // `pid:N` has no file to ask.
    let name = match app.starts_with("pid:") {
        true => String::new(),
        false => description(app).or_else(|| file_name(app)).unwrap_or_default(),
    };
    if names.len() >= MAX_REMEMBERED {
        names.clear();
    }
    names.insert(app.to_string(), name.clone());
    name
}

/// The name a session was given, if it was given a plain one.
fn display_name(session: &IAudioSessionControl2) -> Option<String> {
    // SAFETY: the string is Windows' to allocate and ours to free.
    let name = unsafe {
        let raw = session.GetDisplayName().ok()?;
        let name = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        name?
    };
    // "@file,-id" points to a text inside a file; the program's name does as well.
    (!name.trim().is_empty() && !name.starts_with('@')).then_some(name)
}

pub fn sessions() -> Vec<SoundSession> {
    let _com = Com::new(COINIT_MULTITHREADED);
    let mut list = Vec::new();
    let read = for_each(|app, session, volume, system| {
        // SAFETY: reads three values.
        let (level, muted, state) = unsafe { (volume.GetMasterVolume()?, volume.GetMute()?, session.GetState()?) };
        list.push(SoundSession {
            app: app.to_string(),
            name: if system { String::new() } else { display_name(session).unwrap_or_else(|| program_name(app)) },
            volume: (level.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted: muted.as_bool(),
            playing: state == AudioSessionStateActive,
            system,
        });
        Ok(())
    });
    if let Err(e) = read {
        // No output at all is an empty list, not a fault. It is read often, so say little.
        if e.code() != ERROR_NOT_FOUND.to_hresult() {
            log::debug!("control: reading the mixer failed, windows code {:#x}", e.code().0);
        }
    }
    list
}

pub fn set(app: &str, volume: Option<u8>, muted: Option<bool>) -> Result<(), CommandError> {
    let _com = Com::new(COINIT_MULTITHREADED);
    let mut found = false;
    let mut failed = None;
    for_each(|of, _, control, _| {
        if of != app {
            return Ok(());
        }
        found = true;
        // SAFETY: a value in range; no event context.
        let done = unsafe {
            volume
                .map_or(Ok(()), |v| control.SetMasterVolume(f32::from(v.min(100)) / 100.0, std::ptr::null()))
                .and_then(|()| muted.map_or(Ok(()), |m| control.SetMute(m, std::ptr::null())))
        };
        if let Err(e) = done {
            failed = Some(e);
        }
        Ok(())
    })
    .map_err(|e| refused("the mixer", e))?;
    match failed {
        Some(e) => Err(refused("an app's volume", e)),
        None if found => Ok(()),
        // It closed between the list and the change.
        None => Err(CommandError::Invalid),
    }
}
