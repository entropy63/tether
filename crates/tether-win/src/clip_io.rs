//! Reading and writing the Windows clipboard.

use crate::capture::{Raw, RawData};
use crate::formats::{self, MAX_PNG, MAX_RICH, MAX_TEXT};
use crate::settle::{Next, Settle};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tether_clip::Content;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber,
    GetOpenClipboardWindow, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};

// The standard format numbers.
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;

/// Room for a 100 megapixel picture at 32 bits, with its header.
const MAX_DIB: usize = 400_000_000 + 4096;

/// The formats that have names instead of fixed numbers.
struct Named {
    png: u32,
    html: u32,
    rtf: u32,
    /// Our mark: what carries it came from Tether and is not a new copy.
    own: u32,
    excluded: u32,
    ignored: u32,
    in_history: u32,
    in_cloud: u32,
    drop_effect: u32,
}

fn named() -> &'static Named {
    static NAMED: OnceLock<Named> = OnceLock::new();
    NAMED.get_or_init(|| {
        // SAFETY: each name is a fixed, terminated string.
        let id = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
        Named {
            png: id(w!("PNG")),
            html: id(w!("HTML Format")),
            rtf: id(w!("Rich Text Format")),
            own: id(w!("app.tether.pc.own")),
            excluded: id(w!("ExcludeClipboardContentFromMonitorProcessing")),
            ignored: id(w!("Clipboard Viewer Ignore")),
            in_history: id(w!("CanIncludeInClipboardHistory")),
            in_cloud: id(w!("CanUploadToCloudClipboard")),
            drop_effect: id(w!("Preferred DropEffect")),
        }
    })
}

/// The clipboard, open. Closed again on drop.
struct Open;

impl Open {
    /// Only one program can have the clipboard open, so wait a moment for others.
    fn new(owner: Option<HWND>) -> Result<Self, String> {
        let mut wait = 5;
        for attempt in 0.. {
            // SAFETY: `owner` is none or a live window of this thread.
            match unsafe { OpenClipboard(owner) } {
                Ok(()) => return Ok(Open),
                Err(_) if attempt < 14 => std::thread::sleep(Duration::from_millis(wait)),
                Err(e) => return Err(format!("Another program is holding the clipboard (code {:#x})", e.code().0)),
            }
            wait = (wait * 2).min(80);
        }
        unreachable!("the loop only ends by returning")
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: we opened it on this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

fn has(format: u32) -> bool {
    // SAFETY: no pointers involved.
    format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// Wait until no program has had the clipboard open for a moment, and until enough
/// time has passed since our copy at `copied`: see [`Settle`].
///
/// Watching is mostly by asking who has it, which does not get in anyone's way;
/// a program that opens it without a window only shows when we try ourselves, so
/// that is done once, just before saying yes.
pub(crate) fn wait_until_free(copied: Instant) -> Result<(), String> {
    let started = Instant::now();
    let mut settle = Settle::since_copy(started.saturating_duration_since(copied));
    loop {
        // SAFETY: a plain question.
        let mut held = unsafe { GetOpenClipboardWindow() }.is_ok_and(|w| !w.is_invalid());
        if !held {
            let mut ahead = settle;
            if ahead.look(started.elapsed(), false) == Next::Paste {
                // SAFETY: closed again at once.
                held = unsafe { OpenClipboard(None).and_then(|()| CloseClipboard()) }.is_err();
            }
        }
        match settle.look(started.elapsed(), held) {
            Next::Paste => return Ok(()),
            Next::GiveUp => return Err("Another program is holding the clipboard. Press Ctrl+V there.".into()),
            // An opening lasts a millisecond or two and a sleep can last 15, so
            // this keeps looking, giving way to whatever else wants the processor.
            Next::Look => std::thread::yield_now(),
        }
    }
}

/// Whether the clipboard still carries what [`set_clipboard`] put there.
pub(crate) fn still_ours() -> bool {
    has(named().own)
}

struct TooLarge;

/// The bytes of one format. The clipboard must be open.
fn read(format: u32, max: usize) -> Result<Option<Vec<u8>>, TooLarge> {
    if !has(format) {
        return Ok(None);
    }
    // SAFETY: the handle belongs to the clipboard and stays valid while it is open;
    // we only read `GlobalSize` bytes of it under a lock.
    unsafe {
        let Ok(handle) = GetClipboardData(format) else { return Ok(None) };
        let memory = HGLOBAL(handle.0);
        let size = GlobalSize(memory);
        if size > max {
            return Err(TooLarge);
        }
        if size == 0 {
            return Ok(None);
        }
        let start = GlobalLock(memory);
        if start.is_null() {
            return Ok(None);
        }
        let data = std::slice::from_raw_parts(start.cast::<u8>(), size).to_vec();
        let _ = GlobalUnlock(memory);
        Ok(Some(data))
    }
}

/// Which of the two bitmap forms the program itself put there: Windows lists the one
/// it can make from it afterwards.
fn first_dib() -> Option<u32> {
    let mut format = 0;
    loop {
        // SAFETY: walks the list of the open clipboard.
        format = unsafe { EnumClipboardFormats(format) };
        match format {
            0 => return None,
            CF_DIB | CF_DIBV5 => return Some(format),
            _ => {}
        }
    }
}

/// Takes what is on the clipboard now. `last` is the number of the clipboard state
/// taken before, so that one state is never read twice.
pub fn grab(last: &mut u32) -> Option<Raw> {
    let formats = named();
    // SAFETY: no pointers involved.
    let sequence = || unsafe { GetClipboardSequenceNumber() };
    let now = sequence();
    if now != 0 && now == *last {
        return None;
    }
    // Our own writes are recognised without opening the clipboard: the program being
    // pasted into may want to open it at this very moment.
    if has(formats.own) {
        *last = now;
        return None;
    }
    let _open = match Open::new(None) {
        Ok(open) => open,
        Err(_) => {
            log::warn!("copy missed: the clipboard stayed busy");
            return None;
        }
    };
    // It may have changed while we waited.
    let raw = if has(formats.own) { None } else { take(formats) };
    // Asked again: a program that fills formats only when asked may have moved it on.
    *last = sequence();
    match raw {
        Some(Ok(raw)) => Some(raw),
        Some(Err(TooLarge)) => {
            log::info!("copy ignored: too large");
            None
        }
        None => None,
    }
}

/// Files first, then text, then a picture. The clipboard must be open.
fn take(formats: &Named) -> Option<Result<Raw, TooLarge>> {
    let flag = |f| read(f, 64).ok().flatten();
    let private = formats::is_private(
        has(formats.excluded),
        has(formats.ignored),
        flag(formats.in_history).as_deref(),
        flag(formats.in_cloud).as_deref(),
    );
    let done = |data| Some(Ok(Raw { private, data }));

    match read(CF_HDROP, MAX_TEXT) {
        Ok(Some(block)) if !formats::parse_dropfiles(&block).is_empty() => return done(RawData::Files(block)),
        Err(TooLarge) => return Some(Err(TooLarge)),
        _ => {}
    }

    match read(CF_UNICODETEXT, 4 * MAX_TEXT) {
        // More than just the end mark.
        Ok(Some(text)) if text.len() >= 2 && text[..2] != [0, 0] => {
            let rich = |f| read(f, MAX_RICH).ok().flatten();
            return done(RawData::Text { text, html: rich(formats.html), rtf: rich(formats.rtf) });
        }
        Err(TooLarge) => return Some(Err(TooLarge)),
        _ => {}
    }

    // The clipboard rounds sizes up a little, hence the spare room.
    match read(formats.png, MAX_PNG + 4096) {
        Ok(Some(mut data)) => {
            let whole = formats::png_trim(&data).map(|(png, w, h)| (png.len(), u64::from(w) * u64::from(h)));
            if let Some((len, pixels)) = whole {
                if pixels > formats::MAX_PIXELS {
                    return Some(Err(TooLarge));
                }
                data.truncate(len);
                return done(RawData::Png(data));
            }
        }
        Err(TooLarge) => return Some(Err(TooLarge)),
        Ok(None) => {}
    }

    match read(first_dib()?, MAX_DIB) {
        Ok(Some(data)) => done(RawData::Dib(data)),
        Err(TooLarge) => Some(Err(TooLarge)),
        Ok(None) => None,
    }
}

// ---------------------------------------------------------------- writing

/// A hidden window to own what we put on the clipboard (Windows needs one).
struct Owner(HWND);

impl Owner {
    fn new() -> Result<Self, String> {
        // SAFETY: a plain message-only window of a built-in class.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .map(Owner)
        .map_err(|e| format!("Windows could not prepare the clipboard (code {:#x})", e.code().0))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: created on this thread. The data is already on the clipboard in full.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Hands one format to the clipboard, which must be open and emptied.
fn put(format: u32, data: &[u8]) -> Result<(), String> {
    let fail = |e: windows::core::Error| format!("Windows could not fill the clipboard (code {:#x})", e.code().0);
    // SAFETY: the block is at least as long as `data`. Once `SetClipboardData`
    // succeeds Windows owns it; otherwise we free it.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)).map_err(fail)?;
        let start = GlobalLock(memory);
        if start.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("Windows could not fill the clipboard (no memory)".into());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), start.cast::<u8>(), data.len());
        let _ = GlobalUnlock(memory);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(fail(e));
        }
    }
    Ok(())
}

fn with_nul(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    out.push(0);
    out
}

/// Everything to put there, prepared before the clipboard is opened.
fn blocks(content: &Content, plain: bool) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let formats = named();
    let mut out = Vec::new();
    match content {
        Content::Text { text, html, rtf } => {
            if !plain {
                out.extend(html.as_deref().map(|d| (formats.html, with_nul(d))));
                out.extend(rtf.as_deref().map(|d| (formats.rtf, with_nul(d))));
            }
            out.push((CF_UNICODETEXT, formats::utf16z(text)));
        }
        // A picture has no text form, so "plain" changes nothing.
        Content::Image { png, .. } => {
            let img = formats::decode_png(png).map_err(|_| "The picture could not be read".to_string())?;
            out.push((formats.png, png.clone()));
            out.push((CF_DIBV5, formats::rgba_to_dibv5(&img)));
        }
        Content::Files { paths, .. } => {
            if plain {
                out.push((CF_UNICODETEXT, formats::utf16z(&paths.join("\r\n"))));
            } else {
                out.push((CF_HDROP, formats::build_dropfiles(paths)));
                // Paste as a copy, never as a move.
                out.push((formats.drop_effect, 1u32.to_le_bytes().to_vec()));
            }
        }
    }
    Ok(out)
}

/// Put content on the clipboard, marked so that our own listener ignores it.
/// `plain`: only unicode text (for files: their paths, one per line).
pub fn set_clipboard(content: &Content, plain: bool) -> Result<(), String> {
    let formats = named();
    let blocks = blocks(content, plain)?;
    let owner = Owner::new()?;
    let _open = Open::new(Some(owner.0))?;
    // SAFETY: the clipboard is open with our window.
    unsafe { EmptyClipboard() }
        .map_err(|e| format!("Windows could not empty the clipboard (code {:#x})", e.code().0))?;
    put(formats.own, &[1])?;
    // Pasting again from our history must not spread it further: the copy may have
    // been one that asked to stay out of Windows' history and cloud.
    put(formats.in_history, &0u32.to_le_bytes())?;
    put(formats.in_cloud, &0u32.to_le_bytes())?;
    for (format, data) in &blocks {
        put(*format, data)?;
    }
    Ok(())
}
