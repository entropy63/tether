//! What the popup and the clipboard settings pages can ask for.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tether_clip::{Content, Item, Kind, Tab};
use tether_core::{ClipboardSettings, Shortcut};
use tether_win::winv;

use crate::history::{limits, now_ms, Clip, Problem};
use crate::phones::{Phones, Seen};
use crate::{
    commands::{self, StateView},
    popup, reading, sync, App,
};

const DAY_MS: u64 = 86_400_000;
/// Between two pastes, so the other program has read the clipboard before it changes.
const BETWEEN_PASTES: Duration = Duration::from_millis(350);

#[derive(Serialize)]
pub struct Row {
    id: String,
    kind: Kind,
    private: bool,
    masked: bool,
    saved: bool,
    title: Option<String>,
    preview: String,
    copied_ms: u64,
    width: u32,
    height: u32,
    file_count: u32,
    file_bytes: u64,
    size: u64,
    thumb: Option<String>,
    days_left: Option<u64>,
    from_phone: bool,
    /// The name of the device it was copied on, where there are several.
    from: Option<String>,
    /// The content is still on the phone.
    away: bool,
    transfer: Option<tether_sync::Transfer>,
    /// The device that has it, where several are paired and it is known.
    home: Option<String>,
    /// That device is connected.
    home_there: bool,
}

#[derive(Serialize)]
pub struct ListView {
    items: Vec<Row>,
    total: usize,
    problem: Option<&'static str>,
    sync: SyncView,
}

#[derive(Serialize)]
pub struct SyncView {
    on: bool,
    paired: bool,
    connected: bool,
    /// What the connected ones are called: phones and tablets alike.
    names: Vec<String>,
    /// More than one device is paired.
    several: bool,
}

/// `devices` is empty unless there are several: only then does a row name them.
fn row(item: Item, s: &ClipboardSettings, now: u64, devices: &[Seen]) -> Row {
    let home = item.home.filter(|_| item.away).and_then(|id| devices.iter().find(|d| d.id == id));
    let masked = item.private && s.mask_private;
    let days = u64::from(limits(s).days(item.kind));
    let days_left = (!item.saved && days > 0)
        .then(|| (item.copied_ms.saturating_add(days * DAY_MS)).saturating_sub(now).div_ceil(DAY_MS));
    let thumb = item
        .thumb
        .filter(|t| !masked && !t.is_empty())
        .map(|t| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(t.as_slice())));
    Row {
        id: item.id,
        kind: item.kind,
        private: item.private,
        masked,
        saved: item.saved,
        title: item.title,
        preview: if masked { String::new() } else { item.preview },
        copied_ms: item.copied_ms,
        width: item.width,
        height: item.height,
        file_count: item.file_count,
        file_bytes: item.file_bytes,
        size: item.size,
        thumb,
        days_left,
        from_phone: item.from_phone,
        from: item.from.filter(|p| !devices.is_empty() && !p.name.is_empty()).map(|p| p.name),
        away: item.away,
        transfer: None,
        home: home.map(|d| d.name.clone()),
        home_there: home.is_some_and(|d| d.connected),
    }
}

#[tauri::command(async)]
pub fn clip_list(
    handle: AppHandle,
    app: State<'_, App>,
    clip: State<'_, Clip>,
    tab: Tab,
    query: String,
    offset: usize,
    limit: usize,
) -> ListView {
    let settings = app.settings().clipboard;
    let now = now_ms();
    let started = std::time::Instant::now();
    // Both asked before the history is locked.
    let devices = handle.try_state::<Phones>().map(|p| p.seen()).unwrap_or_default();
    let sync = sync_view(settings.sync, &devices);
    let named: &[Seen] = if sync.several { &devices } else { &[] };
    let transfers: HashMap<String, tether_sync::Transfer> = sync::transfers(&handle).into_iter().collect();
    let history = clip.history();
    let problem = history.problem.map(Problem::name);
    let Some(store) = &history.store else { return ListView { items: Vec::new(), total: 0, problem, sync } };
    let page = store.list(tab, &query, offset, limit.min(5000));
    let items = page.items.into_iter().map(|i| {
        let mut row = row(i, &settings, now, named);
        row.transfer = transfers.get(&row.id).copied();
        row
    });
    let view = ListView { total: page.total, items: items.collect(), problem, sync };
    // A slow opening is then known to be the list's fault or the page's.
    let took = started.elapsed().as_millis();
    if took >= 50 {
        log::info!("popup list took {took} ms");
    }
    view
}

/// What the popup says of the sync and the paired devices.
fn sync_view(on: bool, devices: &[Seen]) -> SyncView {
    let names: Vec<String> = devices.iter().filter(|d| d.connected).map(|d| d.name.clone()).collect();
    SyncView { on, paired: !devices.is_empty(), connected: !names.is_empty(), names, several: devices.len() > 1 }
}

fn content(clip: &Clip, id: &str) -> Result<Content, String> {
    let history = clip.history();
    let store = history.store.as_ref().ok_or("The history is not open")?;
    store.content(id).map_err(|_| match store.away(id) {
        Some(_) => "It is still on your phone or tablet. Press Transfer first.".to_string(),
        None => "This item could not be read".to_string(),
    })
}

fn change<T>(clip: &Clip, f: impl FnOnce(&mut tether_clip::Store) -> std::io::Result<T>) -> Result<T, String> {
    let mut history = clip.history();
    let store = history.store.as_mut().ok_or("The history is not open")?;
    f(store).map_err(|e| {
        log::error!("history not changed: {}", e.kind());
        "Could not save the change. Is the disk full?".to_string()
    })
}

#[tauri::command(async)]
pub fn clip_reveal(clip: State<'_, Clip>, id: String) -> Result<String, String> {
    match content(&clip, &id)? {
        Content::Text { text, .. } => Ok(text.chars().take(2000).collect()),
        _ => Err("Only text can be shown".into()),
    }
}

/// The text a file list turns into when pasted as plain text.
fn as_text(c: &Content) -> Option<String> {
    match c {
        Content::Text { text, .. } => Some(text.clone()),
        Content::Files { paths, .. } => Some(paths.join("\r\n")),
        Content::Image { .. } => None,
    }
}

/// Several items become one paste where they can: all text, or all files.
fn combine(contents: Vec<Content>, plain: bool) -> Vec<Content> {
    if contents.len() < 2 {
        return contents;
    }
    let all_files = !plain && contents.iter().all(|c| matches!(c, Content::Files { .. }));
    if all_files {
        let mut paths = Vec::new();
        let mut bytes = 0;
        for c in &contents {
            if let Content::Files { paths: p, bytes: b } = c {
                paths.extend(p.iter().cloned());
                bytes += b;
            }
        }
        return vec![Content::Files { paths, bytes }];
    }
    match contents.iter().map(as_text).collect::<Option<Vec<_>>>() {
        Some(texts) => vec![Content::Text { text: texts.join("\r\n"), html: None, rtf: None }],
        None => contents,
    }
}

#[tauri::command(async)]
pub fn clip_paste(handle: AppHandle, clip: State<'_, Clip>, ids: Vec<String>, plain: bool) -> Result<(), String> {
    let contents = ids.iter().map(|id| content(&clip, id)).collect::<Result<Vec<_>, _>>()?;
    let target = handle.state::<popup::Popup>().target();
    // No program that is certainly the one the person was in.
    if target == 0 {
        if let Some(c) = combine(contents, plain).first() {
            tether_win::set_clipboard(c, plain)?;
        }
        return Err("Copied. Press Ctrl+V where you want it.".into());
    }
    // The popup stays up while switching: only the program in front may hand focus on.
    for (i, c) in combine(contents, plain).iter().enumerate() {
        if i > 0 {
            std::thread::sleep(BETWEEN_PASTES);
        }
        let copy = || tether_win::set_clipboard(c, plain);
        let sent = copy().and_then(|()| tether_win::paste_into(target, copy));
        if let Err(e) = sent {
            log::warn!("paste failed: {e}");
            popup::show(&handle);
            return Err("Could not paste there. It is copied: press Ctrl+V yourself.".into());
        }
    }
    popup::hide(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn clip_pin(handle: AppHandle, clip: State<'_, Clip>, id: String) -> Result<(), String> {
    change(&clip, |s| s.pin(&id, now_ms()))?;
    sync::changed(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn clip_remove(handle: AppHandle, clip: State<'_, Clip>, id: String, tab: Tab) -> Result<(), String> {
    change(&clip, |s| s.remove(&id, tab, now_ms()))?;
    sync::changed(&handle);
    commands::push_state(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn clip_add_saved(handle: AppHandle, clip: State<'_, Clip>, title: String, text: String) -> Result<(), String> {
    change(&clip, |s| s.add_saved(&title, &text, now_ms()))?;
    sync::changed(&handle);
    commands::push_state(&handle);
    Ok(())
}

/// A free file name in `dir` for a saved picture.
fn picture_path(dir: &std::path::Path) -> PathBuf {
    let stamp = tether_core::logfile::utc_stamp(now_ms() / 1000).replace(':', ".").replace('T', " ");
    let stamp = stamp.trim_end_matches('Z');
    let mut path = dir.join(format!("Tether image {stamp}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("Tether image {stamp} ({n}).png"));
        n += 1;
    }
    path
}

#[tauri::command(async)]
pub fn clip_save_image(handle: AppHandle, clip: State<'_, Clip>, id: String) -> Result<String, String> {
    let Content::Image { png, .. } = content(&clip, &id)? else { return Err("Not a picture".into()) };
    let dir = handle.path().picture_dir().map_err(|_| "No Pictures folder".to_string())?.join("Tether");
    let failed = |_| "Could not save the picture".to_string();
    std::fs::create_dir_all(&dir).map_err(failed)?;
    tether_core::files::replace(&picture_path(&dir), &png).map_err(failed)?;
    Ok("Pictures\\Tether".into())
}

#[tauri::command(async)]
pub fn clip_start_fresh(handle: AppHandle, clip: State<'_, Clip>) -> Result<(), String> {
    clip.start_fresh()?;
    sync::changed(&handle);
    Ok(())
}

/// Delete the clipboard from before the update, or with `after` the one it took the place of.
/// The page has asked.
#[tauri::command(async)]
pub fn clip_delete_old(
    handle: AppHandle,
    app: State<'_, App>,
    clip: State<'_, Clip>,
    after: bool,
) -> Result<StateView, String> {
    clip.delete_kept(after)?;
    Ok(commands::current(&handle, &app))
}

/// Put the clipboard from before the update back. The page has asked.
#[tauri::command(async)]
pub fn clip_go_back(handle: AppHandle, app: State<'_, App>, clip: State<'_, Clip>) -> Result<StateView, String> {
    let done = clip.go_back();
    reading::wake(&handle);
    sync::changed(&handle);
    popup::history_changed(&handle);
    // Also when it waits: the row says so.
    commands::push_state(&handle);
    done.map(|()| commands::current(&handle, &app))
}

/// Ask the phone for content that is still there.
#[tauri::command(async)]
pub fn clip_transfer(handle: AppHandle, id: String) -> Result<(), String> {
    sync::fetch(&handle, &id)
}

#[tauri::command(async)]
pub fn clip_cancel_transfer(handle: AppHandle, id: String) {
    sync::stop(&handle, &id);
}

#[tauri::command]
pub fn popup_hide(handle: AppHandle) {
    popup::hide(&handle);
}

#[tauri::command]
pub fn popup_ready(handle: AppHandle) {
    popup::ready(&handle);
}

#[tauri::command]
pub fn popup_enter(items: usize, busy: bool, repeat: bool, alt: bool, win: bool) {
    popup::enter_seen(items, busy, repeat, alt, win);
}

#[tauri::command(async)]
pub fn set_clipboard_option(
    handle: AppHandle,
    app: State<'_, App>,
    clip: State<'_, Clip>,
    name: String,
    value: serde_json::Value,
) -> Result<commands::StateView, String> {
    let bad = || "Unknown setting".to_string();
    let flag = value.as_bool();
    let number = value.as_u64();
    let days = number.and_then(|n| u32::try_from(n).ok()).filter(|n| *n <= 36_500);
    match name.as_str() {
        "mask_private" => {
            let v = flag.ok_or_else(bad)?;
            app.update(&handle, |s| s.clipboard.mask_private = v)?;
        }
        "sync" => {
            let v = flag.ok_or_else(bad)?;
            app.update(&handle, |s| s.clipboard.sync = v)?;
        }
        "phone_clipboard" => {
            let v = flag.ok_or_else(bad)?;
            app.update(&handle, |s| s.clipboard.phone_clipboard = v)?;
        }
        "max_mb" => {
            let v = number.ok_or_else(bad)?;
            app.update(&handle, |s| s.clipboard.max_mb = v.min(1024 * 1024))?;
        }
        "text_days" | "photo_days" | "video_days" | "file_days" => {
            let v = days.ok_or_else(bad)?;
            app.update(&handle, |s| {
                let c = &mut s.clipboard;
                *match name.as_str() {
                    "text_days" => &mut c.text_days,
                    "photo_days" => &mut c.photo_days,
                    "video_days" => &mut c.video_days,
                    _ => &mut c.file_days,
                } = v;
            })?;
        }
        _ => return Err(bad()),
    }
    clip.clean(&limits(&app.settings().clipboard));
    // The popup can change a setting too: an open settings window must follow.
    commands::push_state(&handle);
    Ok(commands::current(&handle, &app))
}

#[tauri::command(async)]
pub fn set_shortcut(
    handle: AppHandle,
    app: State<'_, App>,
    clip: State<'_, Clip>,
    shortcut: Shortcut,
) -> Result<commands::StateView, String> {
    clip.try_shortcut(shortcut)?;
    let saved = app.update(&handle, |s| s.clipboard.shortcut = shortcut);
    // Also on failure: the registered keys must match what is stored.
    clip.apply_shortcut(&app.settings().clipboard);
    saved?;
    Ok(commands::current(&handle, &app))
}

#[tauri::command(async)]
pub fn set_win_v(
    handle: AppHandle,
    app: State<'_, App>,
    clip: State<'_, Clip>,
    on: bool,
) -> Result<commands::StateView, String> {
    if on {
        winv::enable()?;
    } else {
        winv::disable()?;
    }
    app.update(&handle, |s| s.clipboard.use_win_v = on)?;
    clip.apply_shortcut(&app.settings().clipboard);
    Ok(commands::current(&handle, &app))
}

#[tauri::command(async)]
pub fn restart_explorer(
    handle: AppHandle,
    app: State<'_, App>,
    clip: State<'_, Clip>,
) -> Result<commands::StateView, String> {
    winv::restart_explorer()?;
    clip.apply_shortcut(&app.settings().clipboard);
    Ok(commands::current(&handle, &app))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(name: &str, connected: bool) -> Seen {
        Seen { id: name.to_lowercase(), name: name.into(), connected }
    }

    #[test]
    fn the_popup_hears_the_names_of_the_devices_that_are_connected() {
        let view = sync_view(true, &[seen("Phone", false), seen("Tablet", true)]);
        assert!(view.on && view.paired && view.connected && view.several);
        assert_eq!(view.names, ["Tablet"]);
        let none = sync_view(false, &[seen("Phone", false)]);
        assert!(!none.on && none.paired && !none.connected && !none.several);
        assert!(none.names.is_empty());
    }
}
