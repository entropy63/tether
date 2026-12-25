//! Settings: one small JSON file, written safely.
//!
//! * A write goes to a temp file first, is flushed to disk, then replaces the real
//!   file, so a crash or power cut never leaves half a file.
//! * A file that cannot be read (damaged, or hand-edited badly) is moved aside as
//!   `settings.json.bad` and defaults are used, so the app always starts.
//! * Unknown or missing fields are fine, so old and new versions can share a file.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: u32 = 1;

/// A paired phone as Windows knows it. The id is Windows' own device id.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PhoneRef {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct AudioSettings {
    /// The phone chosen once. `None` until the user picks one.
    pub phone: Option<PhoneRef>,
    /// Connect by itself at start-up, after sleep and when the phone is back in range.
    pub auto_connect: bool,
    /// Stops all connecting until turned off again.
    pub paused: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self { phone: None, auto_connect: true, paused: false }
    }
}

/// A keyboard shortcut: Windows virtual-key code plus the modifier keys held.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Shortcut {
    pub win: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: u32,
}

impl Default for Shortcut {
    /// Win+Alt+V: Windows and Office leave it free.
    fn default() -> Self {
        Self { win: true, ctrl: false, alt: true, shift: false, key: 0x56 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct ClipboardSettings {
    /// Show items that apps mark as private (password managers) as dots.
    pub mask_private: bool,
    /// Days an item is kept after it was last copied. 0 keeps it for ever.
    pub text_days: u32,
    pub photo_days: u32,
    pub video_days: u32,
    pub file_days: u32,
    /// Size limit of the whole history in megabytes. 0 means no limit.
    pub max_mb: u64,
    /// Opens the popup.
    pub shortcut: Shortcut,
    /// Take Win+V over from Windows. Off unless the person asks for it.
    pub use_win_v: bool,
    /// Copies go to the paired phone and come from it.
    pub sync: bool,
    /// A new copy on the phone also becomes the PC's clipboard.
    pub phone_clipboard: bool,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            mask_private: true,
            text_days: 30,
            photo_days: 7,
            video_days: 7,
            file_days: 7,
            max_mb: 2048,
            shortcut: Shortcut::default(),
            use_win_v: false,
            sync: true,
            phone_clipboard: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub start_with_windows: bool,
    pub audio: AudioSettings,
    pub clipboard: ClipboardSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            start_with_windows: true,
            audio: AudioSettings::default(),
            clipboard: ClipboardSettings::default(),
        }
    }
}

/// What happened when settings were loaded. Used for the log, never shown with details.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadNote {
    Loaded,
    Missing,
    /// The file was unreadable and was moved aside.
    Damaged,
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> (Settings, LoadNote) {
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Settings::default(), LoadNote::Missing),
            Err(_) => return (self.set_aside(), LoadNote::Damaged),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut s) => {
                s.version = SCHEMA_VERSION;
                (s, LoadNote::Loaded)
            }
            Err(_) => (self.set_aside(), LoadNote::Damaged),
        }
    }

    fn set_aside(&self) -> Settings {
        let mut bad = self.path.clone().into_os_string();
        bad.push(".bad");
        // Best effort: if this fails we simply overwrite the file on the next save.
        let _ = fs::rename(&self.path, PathBuf::from(bad));
        Settings::default()
    }

    pub fn save(&self, settings: &Settings) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut tmp = self.path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let json = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
        {
            let mut f = File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
        }
        // On Windows `rename` replaces an existing file in one step.
        fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, SettingsStore) {
        let dir = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(dir.path().join("nested").join("settings.json"));
        (dir, s)
    }

    #[test]
    fn settings_of_0_1_0_keep_their_values_and_gain_clipboard_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"version":1,"start_with_windows":false,"audio":{"phone":{"id":"abc","name":"Phone"},"auto_connect":false,"paused":true}}"#,
        )
        .unwrap();
        let (s, note) = SettingsStore::new(&path).load();
        assert_eq!(note, LoadNote::Loaded);
        assert!(!s.start_with_windows);
        assert_eq!(s.audio.phone, Some(PhoneRef { id: "abc".into(), name: "Phone".into() }));
        assert!(!s.audio.auto_connect && s.audio.paused);
        assert_eq!(s.clipboard, ClipboardSettings::default());
    }

    #[test]
    fn missing_file_gives_defaults() {
        let (_d, s) = store();
        let (cfg, note) = s.load();
        assert_eq!(note, LoadNote::Missing);
        assert_eq!(cfg, Settings::default());
        assert!(cfg.audio.auto_connect && !cfg.audio.paused && cfg.audio.phone.is_none());
    }

    #[test]
    fn save_then_load_round_trips_and_creates_folders() {
        let (_d, s) = store();
        let mut cfg = Settings { start_with_windows: false, ..Settings::default() };
        cfg.audio.paused = true;
        cfg.audio.phone = Some(PhoneRef { id: "id1".into(), name: "Pixel".into() });
        s.save(&cfg).unwrap();
        let (back, note) = s.load();
        assert_eq!(note, LoadNote::Loaded);
        assert_eq!(back, cfg);
    }

    #[test]
    fn save_leaves_no_temp_file_and_replaces_old_content() {
        let (_d, s) = store();
        let mut cfg = Settings::default();
        s.save(&cfg).unwrap();
        cfg.audio.auto_connect = false;
        s.save(&cfg).unwrap();
        let names: Vec<_> = fs::read_dir(s.path().parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["settings.json"]);
        assert!(!s.load().0.audio.auto_connect);
    }

    #[test]
    fn damaged_file_is_set_aside_and_defaults_used() {
        let (_d, s) = store();
        fs::create_dir_all(s.path().parent().unwrap()).unwrap();
        fs::write(s.path(), "{ this is not json").unwrap();
        let (cfg, note) = s.load();
        assert_eq!(note, LoadNote::Damaged);
        assert_eq!(cfg, Settings::default());
        assert!(!s.path().exists());
        assert!(s.path().with_extension("json.bad").exists());
        // and it can be saved again straight away
        s.save(&cfg).unwrap();
        assert_eq!(s.load().1, LoadNote::Loaded);
    }

    #[test]
    fn missing_and_unknown_fields_are_tolerated() {
        let (_d, s) = store();
        fs::create_dir_all(s.path().parent().unwrap()).unwrap();
        fs::write(s.path(), r#"{"audio":{"paused":true},"from_the_future":42}"#).unwrap();
        let (cfg, note) = s.load();
        assert_eq!(note, LoadNote::Loaded);
        assert!(cfg.audio.paused);
        assert!(cfg.audio.auto_connect, "missing field keeps its default");
        assert!(cfg.start_with_windows);
    }
}
