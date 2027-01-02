//! Settings: one small JSON file, written safely.
//!
//! * A write goes to a temp file first, is flushed to disk, then replaces the real
//!   file, so a crash or power cut never leaves half a file.
//! * A file that cannot be read (damaged, or hand-edited badly) is moved aside as
//!   `settings.json.bad` and defaults are used, so the app always starts.
//! * Unknown or missing fields are fine, so old and new versions can share a file.

use serde::{Deserialize, Deserializer, Serialize};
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

/// How Tether's own windows look.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// As Windows, also when that changes.
    #[default]
    System,
    Dark,
    /// Dark with a black background.
    Black,
    Light,
}

impl Theme {
    /// Dark or light; `None` leaves it to Windows.
    pub fn dark(self) -> Option<bool> {
        match self {
            Theme::System => None,
            Theme::Dark | Theme::Black => Some(true),
            Theme::Light => Some(false),
        }
    }
}

/// A theme of a later version is no damage: it counts as System.
fn known_theme<'de, D: Deserializer<'de>>(from: D) -> Result<Theme, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(Theme::deserialize(value).unwrap_or_default())
}

/// What Claude on this PC may do with Tether. All of it is off until turned on here.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ClaudeSettings {
    /// "Let Claude use Tether". Without it the other two mean nothing.
    pub on: bool,
    /// "Power too": lock, sleep, restart, shut down, and the timer.
    pub power: bool,
    /// "Clipboard history too": reading what was copied.
    pub clipboard: bool,
}

/// Where the camera's photos and recordings go. Full paths; `None`: the folder "Tether" in the person's
/// pictures and videos.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct CameraKeeps {
    pub photos: Option<String>,
    pub videos: Option<String>,
    /// A recording goes on in one file when the phone is turned, and then lies on its side.
    pub one_file: bool,
    /// From where a recording has its sound: "phone", "pc" or "none". Anything else: the phone.
    pub sound: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    #[serde(deserialize_with = "known_theme")]
    pub theme: Theme,
    pub start_with_windows: bool,
    pub audio: AudioSettings,
    pub clipboard: ClipboardSettings,
    /// The paired phone may watch this PC's screen. Off until turned on here.
    pub screen_share: bool,
    /// The monitor may take the phone's shape while the phone shows it in full. Off until
    /// turned on here.
    pub match_shape: bool,
    /// Phones may use windows with administrator rights. Read only when Tether starts, and
    /// then nobody is asked: see `tether_control::admin`.
    pub admin_windows: bool,
    /// Phones may see the processor's temperature, which a part of Tether with administrator
    /// rights reads. As with the one above: see `tether_control::heat`.
    pub cpu_temperature: bool,
    /// Phones may see and steer the downloads of this program on the PC: its full path, as the
    /// person saw it when turning that on. `None`: off.
    pub downloads_from: Option<String>,
    /// The PC's apps may use a phone or tablet as a webcam. Off until turned on here.
    pub camera: bool,
    pub camera_keeps: CameraKeeps,
    pub claude: ClaudeSettings,
    /// The paired device that the phone controls beside the clock are for: its key in hex.
    /// `None` until the person chooses.
    pub tray_phone: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            theme: Theme::default(),
            start_with_windows: true,
            audio: AudioSettings::default(),
            clipboard: ClipboardSettings::default(),
            screen_share: false,
            match_shape: false,
            admin_windows: false,
            cpu_temperature: false,
            downloads_from: None,
            camera: false,
            camera_keeps: CameraKeeps::default(),
            claude: ClaudeSettings::default(),
            tray_phone: None,
        }
    }
}

/// What a damaged file gives way to: the defaults, except that nothing is cleaned away
/// until the person chooses again, as what they had chosen to keep is not known.
fn keeping_everything() -> Settings {
    let mut settings = Settings::default();
    let clipboard = &mut settings.clipboard;
    (clipboard.text_days, clipboard.photo_days, clipboard.video_days, clipboard.file_days) = (0, 0, 0, 0);
    clipboard.max_mb = 0;
    settings
}

/// How often, and how far apart, a settings file that cannot be read is tried again.
const READ_TRIES: u32 = 10;
const READ_PAUSE: std::time::Duration = std::time::Duration::from_millis(300);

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
        let text = match self.read() {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Settings::default(), LoadNote::Missing),
            Err(_) => return (self.set_aside(), LoadNote::Damaged),
        };
        // Some editors put a byte order mark in front.
        match serde_json::from_str::<Settings>(text.trim_start_matches('\u{feff}')) {
            Ok(mut s) => {
                s.version = SCHEMA_VERSION;
                (s, LoadNote::Loaded)
            }
            Err(_) => (self.set_aside(), LoadNote::Damaged),
        }
    }

    /// Another program (a virus scanner, a backup) may hold the file for a moment
    /// just after sign-in: try for a while before giving it up as lost.
    fn read(&self) -> std::io::Result<String> {
        let mut tries = 0;
        loop {
            match fs::read_to_string(&self.path) {
                Err(e)
                    if !matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData)
                        && tries < READ_TRIES =>
                {
                    tries += 1;
                    std::thread::sleep(READ_PAUSE);
                }
                other => return other,
            }
        }
    }

    fn set_aside(&self) -> Settings {
        let mut bad = self.path.clone().into_os_string();
        bad.push(".bad");
        // Best effort: if this fails we simply overwrite the file on the next save.
        let _ = fs::rename(&self.path, PathBuf::from(bad));
        keeping_everything()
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
    fn a_damaged_file_never_leads_to_anything_being_cleaned() {
        let (_dir, store) = store();
        store.save(&Settings::default()).unwrap();
        fs::write(store.path(), "{ not json").unwrap();
        let (s, note) = store.load();
        assert_eq!(note, LoadNote::Damaged);
        let c = &s.clipboard;
        assert_eq!((c.text_days, c.photo_days, c.video_days, c.file_days, c.max_mb), (0, 0, 0, 0, 0));
        // It stays so at the next start, once the app has saved it.
        store.save(&s).unwrap();
        assert_eq!(store.load(), (s, LoadNote::Loaded));
    }

    #[test]
    fn a_byte_order_mark_is_not_damage() {
        let (_dir, store) = store();
        let chosen = Settings { start_with_windows: false, ..Settings::default() };
        store.save(&chosen).unwrap();
        let text = format!("\u{feff}{}", fs::read_to_string(store.path()).unwrap());
        fs::write(store.path(), text).unwrap();
        assert_eq!(store.load(), (chosen, LoadNote::Loaded));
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

    /// Loads settings from a file with this text.
    fn read(text: &str) -> (Settings, LoadNote, bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, text).unwrap();
        let (s, note) = SettingsStore::new(&path).load();
        (s, note, path.exists())
    }

    #[test]
    fn the_theme_is_system_until_chosen_and_comes_back_as_chosen() {
        assert_eq!(Settings::default().theme, Theme::System);
        let (_dir, store) = store();
        for (theme, name) in
            [(Theme::System, "system"), (Theme::Dark, "dark"), (Theme::Black, "black"), (Theme::Light, "light")]
        {
            let chosen = Settings { theme, ..Settings::default() };
            store.save(&chosen).unwrap();
            assert!(fs::read_to_string(store.path()).unwrap().contains(&format!(r#""theme": "{name}""#)));
            assert_eq!(store.load(), (chosen, LoadNote::Loaded));
        }
    }

    #[test]
    fn a_file_of_0_10_has_no_theme_and_reads_as_system() {
        let (s, note, _) = read(r#"{"version":1,"start_with_windows":false,"screen_share":true,"match_shape":true}"#);
        assert_eq!((s.theme, note), (Theme::System, LoadNote::Loaded));
        assert!(!s.start_with_windows && s.screen_share && s.match_shape);
        // Not from before there was such a thing.
        assert!(!read(r#"{"version":1,"screen_share":true}"#).0.match_shape);
        assert!(!read(r#"{"version":1,"screen_share":true}"#).0.admin_windows);
        assert!(!read(r#"{"version":1,"screen_share":true}"#).0.camera);
        assert!(read(r#"{"version":1,"camera":true}"#).0.camera);
        assert!(read(r#"{"version":1,"admin_windows":true}"#).0.admin_windows);
        assert!(!read(r#"{"version":1,"admin_windows":true}"#).0.cpu_temperature);
        assert!(read(r#"{"version":1,"cpu_temperature":true}"#).0.cpu_temperature);
        assert_eq!(read(r#"{"version":1,"cpu_temperature":true}"#).0.downloads_from, None);
        let from = read(r#"{"version":1,"downloads_from":"D:\\Tools\\gopeed.exe"}"#).0.downloads_from;
        assert_eq!(from.as_deref(), Some(r"D:\Tools\gopeed.exe"));
        // Claude may do nothing until somebody says so, and then only that.
        assert_eq!(Settings::default().claude, ClaudeSettings { on: false, power: false, clipboard: false });
        assert_eq!(read(r#"{"version":1,"screen_share":true}"#).0.claude, ClaudeSettings::default());
        let only = read(r#"{"version":1,"claude":{"on":true}}"#).0.claude;
        assert_eq!(only, ClaudeSettings { on: true, power: false, clipboard: false });
    }

    #[test]
    fn an_unknown_theme_is_system_and_costs_nothing_else() {
        for theme in [r#""purple""#, r#""Black""#, "7", "null", r#"{"name":"purple"}"#] {
            let (s, note, there) = read(&format!(
                r#"{{"theme":{theme},"start_with_windows":false,"audio":{{"phone":{{"id":"abc","name":"Phone"}},"paused":true}},"clipboard":{{"text_days":90}},"screen_share":true}}"#
            ));
            assert_eq!((s.theme, note, there), (Theme::System, LoadNote::Loaded, true), "{theme}");
            assert!(!s.start_with_windows && s.screen_share && s.audio.paused);
            assert_eq!(s.audio.phone, Some(PhoneRef { id: "abc".into(), name: "Phone".into() }));
            assert_eq!(s.clipboard, ClipboardSettings { text_days: 90, ..ClipboardSettings::default() });
        }
    }

    #[test]
    fn only_a_chosen_theme_overrules_windows() {
        assert_eq!(Theme::System.dark(), None);
        assert_eq!(Theme::Dark.dark(), Some(true));
        assert_eq!(Theme::Black.dark(), Some(true));
        assert_eq!(Theme::Light.dark(), Some(false));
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
        assert_eq!(cfg, keeping_everything());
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
