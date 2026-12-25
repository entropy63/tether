//! The rows of the PC's volume mixer, made from Windows' sound sessions.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use tether_link::types::{Mixer, MixerApp, MAX_MIXER_APPS};

use crate::machine::SoundSession;

/// Longer names are cut: the phone takes no more.
const MAX_NAME_CHARS: usize = 64;

/// What the phone knows an app by. The app's own name for itself holds a path,
/// which stays on this PC.
fn id_of(app: &str) -> String {
    let mut hash = DefaultHasher::new();
    app.hash(&mut hash);
    format!("a{:016x}", hash.finish())
}

fn name_of(session: &SoundSession) -> String {
    if session.system {
        return "System sounds".into();
    }
    let name: String = session.name.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    match name.trim() {
        "" => "App".into(),
        trimmed => trimmed.into(),
    }
}

/// One row for each app, by name, with Windows' own sounds last.
pub fn rows(sessions: &[SoundSession]) -> Vec<MixerApp> {
    let mut apps: Vec<(&str, Vec<&SoundSession>)> = Vec::new();
    for session in sessions {
        match apps.iter_mut().find(|(app, _)| *app == session.app) {
            Some((_, of_app)) => of_app.push(session),
            None => apps.push((&session.app, vec![session])),
        }
    }
    let mut rows: Vec<MixerApp> = apps
        .into_iter()
        .map(|(app, of_app)| {
            // The slider shows what is heard now.
            let shown = of_app.iter().find(|s| s.playing).unwrap_or(&of_app[0]);
            MixerApp {
                id: id_of(app),
                name: name_of(shown),
                volume: shown.volume.min(100),
                muted: of_app.iter().all(|s| s.muted),
                playing: of_app.iter().any(|s| s.playing),
                system: shown.system,
            }
        })
        .collect();
    // A row does not move when its app starts or stops playing.
    rows.sort_by_cached_key(|row| (row.system, row.name.to_lowercase(), row.id.clone()));
    if rows.len() > MAX_MIXER_APPS {
        // Keep the last row if it is Windows' own sounds.
        let system = rows.pop().filter(|row| row.system);
        rows.truncate(MAX_MIXER_APPS - usize::from(system.is_some()));
        rows.extend(system);
    }
    rows
}

/// The list as the phone gets it. `rev` says only whether two lists are the same;
/// 0 is the phone's word for "none yet".
pub fn list(sessions: &[SoundSession]) -> Mixer {
    let apps = rows(sessions);
    let mut hash = DefaultHasher::new();
    for app in &apps {
        (&app.id, &app.name, app.volume, app.muted, app.playing, app.system).hash(&mut hash);
    }
    apps.len().hash(&mut hash);
    Mixer { rev: hash.finish().max(1), apps }
}

/// The app a row stands for, if it still has a session.
pub fn app_of<'a>(sessions: &'a [SoundSession], id: &str) -> Option<&'a str> {
    sessions.iter().map(|s| s.app.as_str()).find(|app| id_of(app) == id)
}
