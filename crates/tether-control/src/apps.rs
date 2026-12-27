//! The rows of the PC's Start menu as a phone gets them: which entries are apps, what
//! they are called and in what order. No Windows call and no waiting here: that is
//! [`crate::start_menu`].

use std::collections::{HashMap, HashSet};

use tether_link::types::{AppEntry, AppList};

use crate::machine::StartApp;

/// Why an entry of the Start menu is not an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LeftOut {
    Website,
    Document,
    Uninstaller,
    /// Help, a readme, a licence and the like, going by the name.
    Reading,
}

/// Files that are read, not run.
const DOCUMENTS: [&str; 24] = [
    "cfg", "chm", "doc", "docx", "epub", "hlp", "htm", "html", "ini", "log", "markdown", "md", "mht", "mhtml", "nfo",
    "odt", "pdf", "ps", "rtf", "txt", "url", "webloc", "website", "xps",
];
/// Programs that show what they are given: the entry is that, not the program.
const VIEWERS: [&str; 11] = [
    "chrome", "explorer", "firefox", "hh", "iexplore", "msedge", "notepad", "rundll32", "winhlp32", "wordpad", "write",
];
/// What an entry that is only for reading is called at the end of its name.
const READING: [&[&str]; 18] = [
    &["help"],
    &["readme"],
    &["read", "me"],
    &["licence"],
    &["license"],
    &["licence", "agreement"],
    &["license", "agreement"],
    &["manual"],
    &["manuals"],
    &["user", "guide"],
    &["release", "notes"],
    &["changelog"],
    &["documentation"],
    &["faq"],
    &["website"],
    &["web", "site"],
    &["homepage"],
    &["home", "page"],
];
/// Of those, the words that a program can have as its own name too: "Remote Help".
const PROGRAMS_TOO: [&str; 2] = ["help", "manual"];
/// What may follow that: "Editor Help (64-bit)", "Editor Manual en".
const AFTER: [&str; 6] = ["bit", "en", "english", "pdf", "html", "online"];

/// Whether it is an address that a browser opens. Other schemes are programs' own, such
/// as a game started by its shop's program.
fn is_web(what: &str) -> bool {
    let start = |scheme: &str| what.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme));
    start("http:") || start("https:")
}

/// The file at the end of a path or a `file:` address: its name without the ending,
/// and the ending, both in small letters.
fn file_of(path: &str) -> (String, String) {
    let path = path.trim().trim_matches('"');
    // Only an address has these; in a path they are part of the name.
    let is_address = path.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"));
    let path = if is_address { path.split(['?', '#']).next().unwrap_or("") } else { path };
    let file = path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    match file.rsplit_once('.') {
        Some((stem, ending)) => (stem.into(), ending.into()),
        None => (file, String::new()),
    }
}

fn is_document(path: &str) -> bool {
    DOCUMENTS.contains(&file_of(path).1.as_str())
}

/// The words of a name, in small letters. "Help-Desk" is two, "Helper" is one.
fn words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// Whether the name ends as something to read does, versions left aside. Only at the
/// end: a "Help Desk" and a "License Manager" are programs.
fn reads_like_reading(words: &[String], is_program: bool) -> bool {
    let is_after = |w: &String| AFTER.contains(&w.as_str()) || w.trim_start_matches('v').starts_with(char::is_numeric);
    let ends = |words: &[String]| {
        READING.iter().filter(|e| !is_program || !PROGRAMS_TOO.contains(&e[0])).any(|ending| {
            words.len() >= ending.len() && words[words.len() - ending.len()..].iter().zip(*ending).all(|(a, b)| a == b)
        })
    };
    let mut end = words.len();
    loop {
        if ends(&words[..end]) {
            return true;
        }
        if end == 0 || !is_after(&words[end - 1]) {
            return false;
        }
        end -= 1;
    }
}

/// What the entry opens decides first, its name second.
pub fn left_out(app: &StartApp) -> Option<LeftOut> {
    // From the Store: always an app, also when it is called "Get Help".
    if app.store {
        return None;
    }
    let target = app.target.as_deref().unwrap_or("");
    if is_web(&app.key) || is_web(target) {
        return Some(LeftOut::Website);
    }
    // Windows' name for an entry can be a file, but also "Vendor.Reader.Pdf".
    let by_key = app.target.is_none() && app.key.contains(['\\', '/']) && is_document(&app.key);
    if by_key || is_document(target) {
        return Some(LeftOut::Document);
    }
    let (file, ending) = file_of(target);
    let arguments = app.arguments.as_deref().unwrap_or("").trim();
    if VIEWERS.contains(&file.as_str()) {
        if is_web(arguments.trim_matches('"')) {
            return Some(LeftOut::Website);
        }
        if is_document(arguments) {
            return Some(LeftOut::Document);
        }
    }
    let removes = file == "msiexec" && words(arguments).first().is_some_and(|w| w.starts_with('x') || w == "uninstall");
    // "unins000.exe", "uninst.exe", "Uninstall.exe".
    if removes || (ending == "exe" && file.starts_with("unins")) {
        return Some(LeftOut::Uninstaller);
    }
    // A program's own kind of address, such as a game's: it is what it is called.
    if target.contains("://") && !target.to_lowercase().starts_with("file:") {
        return None;
    }
    // What a program is called counts for less: "Total Uninstall" uninstalls others.
    let is_program = ending == "exe" && !VIEWERS.contains(&file.as_str());
    let words = words(&app.name);
    if words.iter().position(|w| w == "uninstall").is_some_and(|at| at == 0 || !is_program) {
        return Some(LeftOut::Uninstaller);
    }
    reads_like_reading(&words, is_program).then_some(LeftOut::Reading)
}

/// FNV-1a. Its numbers are kept by phones (pins, icons), so it must never change, which
/// the standard library does not promise for its own.
fn hash<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        // 0xff is in no text, so it keeps the parts apart.
        for byte in part.iter().chain(&[0xff]) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// What the phone knows an app by. Windows' own name for it can hold a path, which
/// stays on this PC.
pub fn id_of(key: &str) -> String {
    format!("{:016x}", hash([key.as_bytes()]))
}

fn stamp_of(app: &StartApp) -> u32 {
    let hash = hash([app.look.as_bytes()]);
    (hash ^ (hash >> 32)) as u32
}

/// The list for the phone, and what Windows calls the app behind each id.
pub fn list(entries: &[StartApp]) -> (AppList, HashMap<String, String>) {
    // Windows' order may change; which of two equal ones is kept may not.
    let mut entries: Vec<&StartApp> = entries.iter().filter(|e| left_out(e).is_none()).collect();
    entries.sort_by_cached_key(|e| (e.name.to_lowercase(), &e.key));
    let mut seen = HashSet::new();
    // Without a word on what it opens, only Windows' name for it tells two apart.
    entries.retain(|e| {
        let opens =
            e.target.as_deref().map_or_else(|| (e.key.clone(), None), |t| (t.to_lowercase(), Some(&e.arguments)));
        seen.insert((e.name.to_lowercase(), opens))
    });
    let apps = entries.iter().map(|e| AppEntry { id: id_of(&e.key), name: e.name.clone(), stamp: stamp_of(e) });
    let mut list = AppList { rev: 0, apps: apps.collect() };
    // Also done by the link; here so that `rev` is of what the phone really gets.
    list.fit();
    let numbers = list.apps.iter().flat_map(|a| [a.id.clone(), a.name.clone(), a.stamp.to_string()]);
    let numbers: Vec<String> = numbers.collect();
    // 53 bits: exact in every reader of JSON. 0 is the phone's word for "none yet".
    list.rev = (hash(numbers.iter().map(String::as_bytes)) >> 11).max(1);
    let keys = entries.iter().take(list.apps.len()).map(|e| (id_of(&e.key), e.key.clone())).collect();
    (list, keys)
}

#[cfg(test)]
mod tests {
    use super::LeftOut::*;
    use super::*;

    fn app(name: &str, target: &str) -> StartApp {
        let target = (!target.is_empty()).then(|| target.to_string());
        let key = target.clone().unwrap_or_else(|| format!("Vendor.{name}"));
        StartApp { key, name: name.into(), target, ..StartApp::default() }
    }

    fn names(list: &AppList) -> Vec<&str> {
        list.apps.iter().map(|a| a.name.as_str()).collect()
    }

    #[test]
    fn what_is_left_out_and_what_is_not() {
        for (name, target, arguments, expected) in [
            // Programs.
            ("Editor", r"C:\Apps\Editor\editor.exe", "", None),
            ("Editor (64-bit)", r"C:\Apps\Editor\editor.exe", "", None),
            ("Services", r"C:\Windows\System32\services.msc", "", None),
            ("Old Control", r"C:\Windows\System32\old.cpl", "", None),
            ("Builder Prompt", r"C:\Windows\System32\cmd.exe", r"/k C:\Apps\env.bat", None),
            ("Own Name", "", "", None),
            ("Control Things", "::{00000000-0000-0000-0000-000000000000}", "", None),
            // By a real program: the word alone is not enough.
            ("Help Desk", r"C:\Apps\Desk\desk.exe", "", None),
            ("License Manager", r"C:\Apps\L\manager.exe", "", None),
            ("Manual Camera", r"C:\Apps\C\camera.exe", "", None),
            ("Helper", r"C:\Apps\H\helper.exe", "", None),
            ("Website Builder 5", r"C:\Apps\W\builder.exe", "", None),
            ("Clean Uninstaller", r"C:\Apps\Clean\clean.exe", "", None),
            ("Readme Editor", r"C:\Apps\R\r.exe", "", None),
            ("Notes", r"C:\Windows\notepad.exe", "", None),
            ("Web App", r"C:\Apps\Chrome\chrome.exe", "--app-id=abcdef", None),
            // These words can be a program's own.
            ("Remote Help", r"C:\Apps\Remote\remote.exe", "", None),
            ("Help", r"C:\Apps\Remote\remote.exe", "", None),
            ("Shop Manual 2", r"C:\Apps\Shop\shop.exe", "", None),
            ("Total Uninstall", r"C:\Apps\Total\total.exe", "", None),
            ("Editor - Uninstall", r"C:\Apps\Editor\setup.exe", "", None),
            // A game from a shop.
            ("The Manual", "steam://rungameid/1", "", None),
            ("Uninstall", "com.shop.launcher://apps/2", "", None),
            // Websites.
            ("Editor on the Web", "https://editor.test/", "", Some(Website)),
            ("Editor Forum", "HTTP://editor.test/forum", "", Some(Website)),
            ("Forum", r"C:\Apps\Firefox\firefox.exe", "https://editor.test", Some(Website)),
            // Documents.
            ("What is new", r"C:\Apps\Editor\news.txt", "", Some(Document)),
            ("Editor", r"C:\Apps\Editor\EDITOR.CHM", "", Some(Document)),
            ("Start here", r"C:\Apps\Editor\start here.html", "", Some(Document)),
            ("Start here", "file:///C:/Apps/Editor/start.html?page=1#top", "", Some(Document)),
            ("Paper", r"C:\Apps\Editor\paper.pdf", "", Some(Document)),
            ("Link", r"C:\Apps\Editor\Editor.url", "", Some(Document)),
            ("Notes on it", r"C:\Apps\Editor\notes.md", "", Some(Document)),
            ("Editor Reference", r"C:\Windows\hh.exe", r#""C:\Apps\Editor\ref.chm""#, Some(Document)),
            ("Thanks", r"C:\Windows\System32\notepad.exe", r"C:\Apps\Editor\thanks.txt", Some(Document)),
            // Uninstallers.
            ("Uninstall Editor", r"C:\Apps\Editor\setup.exe", "/remove", Some(Uninstaller)),
            ("Uninstall", r"C:\Apps\Editor\setup.exe", "", Some(Uninstaller)),
            ("Editor - Uninstall", "", "", Some(Uninstaller)),
            ("Remove Editor", r"C:\Apps\Editor\uninst.exe", "", Some(Uninstaller)),
            ("Remove Editor", r"C:\Apps\Editor\unins000.exe", "", Some(Uninstaller)),
            ("Remove Editor", r"C:\Apps\Editor\Uninstall.exe", "", Some(Uninstaller)),
            ("Remove Editor", r"C:\Windows\System32\msiexec.exe", "/x {0-0}", Some(Uninstaller)),
            // By name.
            ("Editor Help", "", "", Some(Reading)),
            ("Editor Help", r"C:\Windows\hh.exe", "ref.chm -mapid 10", Some(Reading)),
            ("HELP", "", "", Some(Reading)),
            ("Editor Help 3.2 (64-bit)", "", "", Some(Reading)),
            ("Editor User Manual v2", "", "", Some(Reading)),
            ("Editor Read Me", r"C:\Apps\Editor\viewer.exe", "", Some(Reading)),
            ("Editor README", r"C:\Apps\Editor\viewer.exe", "", Some(Reading)),
            ("Editor Licence", r"C:\Apps\Editor\viewer.exe", "", Some(Reading)),
            ("Editor License Agreement", r"C:\Apps\Editor\viewer.exe", "", Some(Reading)),
            ("Editor Release Notes", r"C:\Apps\Editor\viewer.exe", "", Some(Reading)),
            ("Editor Website", r"C:\Apps\Editor\viewer.exe", "", Some(Reading)),
            ("Editor Web Site", "", "", Some(Reading)),
        ] {
            let app = StartApp { arguments: Some(arguments.into()), ..app(name, target) };
            assert_eq!(left_out(&app), expected, "{name} | {target} | {arguments}");
        }
        // Windows' name for it is a file only when it is a path and nothing else is known.
        let exe = r"C:\Apps\Editor\editor.exe";
        for (key, target, expected) in [
            ("Vendor.Reader.Pdf", exe, None),
            ("Vendor.Reader.Pdf", "", None),
            ("Vendor.Log", exe, None),
            ("Vendor.Log", "", None),
            ("Vendor.Doc", exe, None),
            ("Vendor.Doc", "", None),
            (r"C:\Apps\Editor\news.txt", exe, None),
            (r"C:\Apps\Editor\news.txt", "", Some(Document)),
            (r"{00000000-0000-0000-0000-000000000000}\Editor\news.pdf", "", Some(Document)),
            ("file:///C:/Apps/Editor/news.html", "", Some(Document)),
        ] {
            let app = StartApp { key: key.into(), ..app("Editor", target) };
            assert_eq!(left_out(&app), expected, "{key} | {target}");
        }
        // What comes from the Store is an app, whatever it is called.
        for name in ["Get Help", "Uninstall", "Website"] {
            assert_eq!(left_out(&StartApp { store: true, ..app(name, "") }), None, "{name}");
        }
    }

    #[test]
    fn ids_are_the_same_for_ever() {
        // Phones keep these: another number here loses every pin.
        assert_eq!(id_of("Vendor.App_abc!App"), "f11cbb70cc645904");
        assert_eq!(id_of(""), "af64724c8602eb6e");
        let (list, keys) = list(&[app("Editor", r"C:\Apps\editor.exe")]);
        assert!(tether_link::types::is_app_id(&list.apps[0].id));
        assert_eq!(keys[&list.apps[0].id], r"C:\Apps\editor.exe");
    }

    #[test]
    fn in_order_of_name_whatever_order_windows_has() {
        let mut entries = vec![app("paint", ""), app("Editor", ""), app("Calculator", ""), app("Photos", "")];
        let (first, _) = list(&entries);
        assert_eq!(names(&first), ["Calculator", "Editor", "paint", "Photos"]);
        entries.reverse();
        assert!(list(&entries).0 == first, "the same list, with the same number");
        assert!(first.rev != 0 && first.rev < 1 << 53);
        entries.pop();
        assert_ne!(list(&entries).0.rev, first.rev);
    }

    #[test]
    fn the_same_name_for_the_same_thing_is_one_row() {
        let again = |key: &str, target: &str| StartApp { key: key.into(), ..app("Editor", target) };
        let entries = [
            again("a", r"C:\Apps\Editor.exe"),
            again("b", r"c:\apps\editor.exe"),
            again("c", r"C:\Other\editor.exe"),
            StartApp { arguments: Some("--safe".into()), ..again("d", r"C:\Apps\Editor.exe") },
            again("e", ""),
            again("f", ""),
        ];
        let (list, keys) = list(&entries);
        assert_eq!(list.apps.len(), 5);
        let kept: Vec<&str> = list.apps.iter().map(|a| keys[&a.id].as_str()).collect();
        assert_eq!(kept, ["a", "c", "d", "e", "f"]);
    }

    #[test]
    fn another_stamp_when_the_icon_may_be_another() {
        let of = |look: &str| list(&[StartApp { look: look.into(), ..app("Editor", "") }]).0;
        assert_ne!(of("1.0").apps[0].stamp, of("1.1").apps[0].stamp);
        assert_eq!(of("1.0").apps[0].id, of("1.1").apps[0].id);
        assert_ne!(of("1.0").rev, of("1.1").rev);
    }

    #[test]
    fn at_most_four_hundred_and_only_those_can_be_opened() {
        let many: Vec<StartApp> = (0..450).map(|n| app(&format!("App {n:03}"), "")).collect();
        let (list, keys) = list(&many);
        assert_eq!((list.apps.len(), keys.len()), (400, 400));
        assert!(list.apps.iter().all(|a| keys.contains_key(&a.id)));
    }
}
