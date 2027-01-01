//! Updating straight from 0.1.0: its settings file is the only data it left (besides
//! its log and the web view's folder). `fixtures/settings-0.1.0.json` was written by
//! 0.1.0's own save code, with every setting changed from its default.

use tether_core::settings::{ClaudeSettings, ClipboardSettings, LoadNote};
use tether_core::SettingsStore;

const OLD: &str = include_str!("fixtures/settings-0.1.0.json");

#[test]
fn a_0_1_0_settings_file_keeps_every_choice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, OLD).unwrap();
    let store = SettingsStore::new(&path);

    let (settings, note) = store.load();
    assert_eq!(note, LoadNote::Loaded);
    assert!(!settings.start_with_windows);
    let phone = settings.audio.phone.as_ref().expect("the chosen phone");
    assert_eq!(phone.name, "Galaxy S23 Ultra");
    assert_eq!(phone.id, r"Bluetooth#Bluetooth00:11:22:33:44:55-aa:bb:cc:dd:ee:ff");
    assert!(!settings.audio.auto_connect && settings.audio.paused);
    // What 0.1.0 did not have starts at the usual values: not the "damaged file" ones.
    assert_eq!(settings.clipboard, ClipboardSettings::default());
    assert_eq!(settings.claude, ClaudeSettings::default());
    assert_eq!(settings.tray_phone, None);

    // Loading alone changes nothing, and saving keeps everything 0.1.0 wrote.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), OLD);
    store.save(&settings).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let old: serde_json::Value = serde_json::from_str(OLD).unwrap();
    assert_eq!(saved["audio"], old["audio"]);
    assert_eq!(saved["start_with_windows"], old["start_with_windows"]);
    assert!(!path.with_extension("json.bad").exists());
}
