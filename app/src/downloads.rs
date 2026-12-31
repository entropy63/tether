//! "Downloads on your phones" on the page Phones: the switch, and how the download manager on
//! this PC stands. What a phone sees and does is in `tether_control::downloads`.

use serde::Serialize;
use tauri::{AppHandle, State};
use tether_control::downloads::{Downloads, GopeedView};

use crate::phones::Phones;
use crate::App;

#[derive(Serialize, Debug, PartialEq)]
pub struct DownloadsView {
    on: bool,
    says: &'static str,
    /// The program that is meant. What the person sees here is what turning on confirms.
    path: Option<String>,
}

fn view(on: bool, is: GopeedView) -> DownloadsView {
    // A path that cannot be shown cannot be confirmed either.
    let path = is.program.as_deref().and_then(|p| p.to_str()).map(Into::into);
    let says = match is {
        _ if path.is_none() => "missing",
        GopeedView { another: true, .. } => "another",
        GopeedView { open: true, .. } => "running",
        GopeedView { running: true, .. } => "closed",
        _ => "stopped",
    };
    DownloadsView { on, says, path }
}

fn now(downloads: &Downloads) -> DownloadsView {
    view(downloads.on(), downloads.look())
}

/// At start-up: as it was. No program is looked for and no pipe opened.
pub fn at_start(downloads: Option<&Downloads>, confirmed: Option<String>) {
    if let (Some(downloads), Some(exe)) = (downloads, confirmed) {
        downloads.set(true, Some(exe.into()));
    }
}

/// How it stands now. Only looks, and only when the page asks. `None`: not on this PC.
#[tauri::command(async)]
pub fn phones_downloads(phones: State<'_, Phones>) -> Option<DownloadsView> {
    phones.downloads().map(now)
}

/// The person turned it on for the program with this path, or off without one. If that is not
/// the program any more, nothing changes, and the page shows the one that is there now.
#[tauri::command(async)]
pub fn phones_set_downloads(
    app: AppHandle,
    state: State<'_, App>,
    phones: State<'_, Phones>,
    path: Option<String>,
) -> Result<Option<DownloadsView>, String> {
    let Some(downloads) = phones.downloads() else { return Ok(None) };
    let confirmed = match &path {
        Some(shown) if !downloads.turn_on(shown) => return Ok(Some(now(downloads))),
        Some(shown) => Some(shown.clone()),
        None => {
            downloads.set(false, None);
            None
        }
    };
    let on = confirmed.is_some();
    crate::phones::kept(on, state.update(&app, |s| s.downloads_from = confirmed).is_ok())?;
    Ok(Some(now(downloads)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_it_can_stand_has_a_word() {
        let is =
            |running, open, another| GopeedView { program: Some(r"D:\a\gopeed.exe".into()), running, open, another };
        for (is, says) in [
            (is(true, true, false), "running"),
            (is(true, false, false), "closed"),
            (is(false, false, false), "stopped"),
            (is(true, true, true), "another"),
            (is(false, false, true), "another"),
        ] {
            let path = Some(r"D:\a\gopeed.exe".into());
            assert_eq!(view(true, is), DownloadsView { on: true, says, path });
        }
        assert_eq!(view(false, GopeedView::default()), DownloadsView { on: false, says: "missing", path: None });
    }
}
