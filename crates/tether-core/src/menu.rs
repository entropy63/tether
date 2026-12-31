//! The words of the right-click menu that depend on which devices there are.

/// "Phone sound", with the name of the device where there are several.
pub fn sound_title(name: Option<&str>, connected: bool) -> String {
    match (name.map(plain), connected) {
        (None, true) => "Phone sound".into(),
        (None, false) => "Phone sound (not connected)".into(),
        (Some(name), true) => format!("Phone sound ({name})"),
        (Some(name), false) => format!("Phone sound ({name}, not connected)"),
    }
}

/// A name as a Windows menu shows it: "&" would be read as a keyboard shortcut marker.
pub fn plain(name: &str) -> String {
    name.replace('&', "&&")
}

/// The entries of "Find my phone" with several devices, for the connected ones: ids and words.
pub fn find_entries(connected: &[(String, String)]) -> Vec<(String, String)> {
    let mut entries: Vec<_> = connected.iter().map(|(id, name)| (format!("find-{id}"), plain(name))).collect();
    if entries.len() > 1 {
        entries.push(("find".into(), "All".into()));
    }
    entries
}

/// The device, by its id, that an entry of that menu rings; `Some(None)` is all of them.
pub fn to_ring(entry: &str) -> Option<Option<&str>> {
    if entry == "find" {
        return Some(None);
    }
    entry.strip_prefix("find-").filter(|id| !id.is_empty()).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_lists_who_can_be_rung_and_all_only_for_two() {
        let one = ("aa".to_string(), "Mine & yours".to_string());
        let two = ("bb".to_string(), "Tablet".to_string());
        let entry = |id: &str, text: &str| (id.to_string(), text.to_string());
        assert_eq!(find_entries(std::slice::from_ref(&one)), [entry("find-aa", "Mine && yours")]);
        assert_eq!(
            find_entries(&[one, two]),
            [entry("find-aa", "Mine && yours"), entry("find-bb", "Tablet"), entry("find", "All")]
        );
    }

    #[test]
    fn an_entry_rings_its_own_device_and_never_all_of_them() {
        assert_eq!(to_ring("find"), Some(None), "all");
        assert_eq!(to_ring("find-aa"), Some(Some("aa")));
        assert_eq!(to_ring("find-"), None);
        assert_eq!(to_ring("quit"), None);
    }

    #[test]
    fn the_sound_menu_names_the_device_only_where_there_are_several() {
        assert_eq!(sound_title(None, true), "Phone sound");
        assert_eq!(sound_title(None, false), "Phone sound (not connected)");
        assert_eq!(sound_title(Some("Tablet"), true), "Phone sound (Tablet)");
        assert_eq!(sound_title(Some("Mine & yours"), false), "Phone sound (Mine && yours, not connected)");
    }
}
