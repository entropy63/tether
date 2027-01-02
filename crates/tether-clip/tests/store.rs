//! The store as the app sees it.

// `[a.clone()]` reads better here than `slice::from_ref`.
#![allow(clippy::cloned_ref_to_slice_refs)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tether_clip::{Capture, Content, Item, Kind, Limits, OpenError, Protector, Store, Tab};

const DAY: u64 = 86_400_000;
const NOW: u64 = 1_800_000_000_000;

/// Stands in for DPAPI: only the same user can unseal.
struct Fake(u8);

impl Protector for Fake {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut sealed = vec![self.0];
        sealed.extend(plain.iter().map(|b| b ^ 0xA7 ^ self.0));
        Ok(sealed)
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        match sealed.split_first() {
            Some((&user, rest)) if user == self.0 => Ok(rest.iter().map(|b| b ^ 0xA7 ^ self.0).collect()),
            _ => Err("another user".into()),
        }
    }
}

const ME: Fake = Fake(1);

fn open(dir: &Path) -> Store {
    let (store, report) = Store::open(dir, &ME).unwrap();
    assert_eq!(report.damaged, 0);
    store
}

fn new_store() -> (tempfile::TempDir, PathBuf, Store) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("clips");
    let store = open(&dir);
    (temp, dir, store)
}

fn capture(content: Content) -> Capture {
    Capture { content, private: false }
}

fn plain(text: &str) -> Content {
    Content::Text { text: text.into(), html: None, rtf: None }
}

fn text(t: &str) -> Capture {
    capture(plain(t))
}

fn rich(t: &str, html: &str) -> Content {
    Content::Text { text: t.into(), html: Some(html.into()), rtf: Some(format!("{{\\rtf1 {html}}}").into_bytes()) }
}

fn image(tag: &str) -> Content {
    Content::Image {
        png: format!("PNG-PIXELS-{tag} ").repeat(500).into_bytes(),
        width: 640,
        height: 480,
        thumb: format!("THUMB-PIXELS-{tag}").into_bytes(),
    }
}

fn files(paths: &[&str]) -> Content {
    Content::Files { paths: paths.iter().map(|p| p.to_string()).collect(), bytes: 1234 }
}

fn keep_all() -> Limits {
    Limits { text_days: 0, photo_days: 0, video_days: 0, file_days: 0, max_bytes: 0 }
}

fn ids(s: &Store, tab: Tab, query: &str) -> Vec<String> {
    s.list(tab, query, 0, 1000).items.into_iter().map(|i| i.id).collect()
}

/// Everything about an item that must outlive a restart.
fn facts(i: &Item) -> impl PartialEq + std::fmt::Debug {
    (
        (i.id.clone(), i.kind, i.private, i.saved, i.title.clone(), i.created_ms, i.copied_ms),
        (i.size, i.preview.clone(), i.width, i.height, i.file_count, i.file_bytes, i.thumb.clone()),
    )
}

/// Every file under `dir` and what is in it.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                all.insert(path.clone(), fs::read(path).unwrap());
            }
        }
    }
    all
}

fn blobs(dir: &Path) -> Vec<PathBuf> {
    snapshot(dir).into_keys().filter(|p| p.parent().unwrap().ends_with("blobs")).collect()
}

fn log_of(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("log.bin")).unwrap()
}

fn damaged_copies(dir: &Path) -> Vec<Vec<u8>> {
    snapshot(dir)
        .into_iter()
        .filter(|(p, _)| p.file_name().unwrap().to_str().unwrap().starts_with("log.damaged-"))
        .map(|(_, data)| data)
        .collect()
}

/// One of each sort: plain, rich, long, image, files, a saved one.
fn fill(s: &mut Store) -> Vec<(String, Content)> {
    let long = format!("long text {}", "and on ".repeat(5000));
    let contents = [
        plain("a plain line"),
        rich("bold words", "<b>bold words</b>"),
        plain(&long),
        image("one"),
        files(&["C:\\Users\\me\\Documents\\taxes.pdf", "D:\\film.mkv"]),
        plain("kept for good"),
    ];
    let mut all = Vec::new();
    for (n, content) in contents.into_iter().enumerate() {
        let added = s.add(capture(content.clone()), 1000 + n as u64).unwrap();
        assert!(!added.repeated);
        assert_eq!(added.id.len(), 32);
        all.push((added.id, content));
    }
    assert!(s.pin(&all[5].0, 2000).unwrap());
    all
}

#[test]
fn a_new_store_is_empty() {
    let (_t, dir, s) = new_store();
    assert!(s.is_empty());
    assert_eq!((s.len(), s.stored_bytes()), (0, 0));
    assert_eq!(s.list(Tab::History, "", 0, 10).total, 0);
    assert!(s.item("nothing").is_none());
    assert_eq!(s.content("nothing").unwrap_err().kind(), std::io::ErrorKind::NotFound);
    assert!(dir.join("key.bin").exists() && dir.join("log.bin").exists());
}

#[test]
fn reopening_keeps_everything() {
    let (_t, dir, mut s) = new_store();
    let all = fill(&mut s);
    let saved = s.add_saved("  Greeting ", "Kind regards", 3000).unwrap();
    let private = s.add(Capture { content: plain("hunter2"), private: true }, 4000).unwrap().id;
    let before: Vec<_> = s.list(Tab::History, "", 0, 100).items.iter().map(facts).collect();
    let before_saved: Vec<_> = s.list(Tab::Saved, "", 0, 100).items.iter().map(facts).collect();
    let bytes = s.stored_bytes();
    let key = fs::read(dir.join("key.bin")).unwrap();
    drop(s);

    for _ in 0..3 {
        let s = open(&dir);
        assert_eq!(s.len(), 8);
        assert_eq!(s.stored_bytes(), bytes);
        for (id, content) in &all {
            assert!(&s.content(id).unwrap() == content, "content survives");
        }
        assert_eq!(s.list(Tab::History, "", 0, 100).items.iter().map(facts).collect::<Vec<_>>(), before);
        assert_eq!(s.list(Tab::Saved, "", 0, 100).items.iter().map(facts).collect::<Vec<_>>(), before_saved);
        assert!(s.item(&private).unwrap().private);
        assert_eq!(s.item(&saved).unwrap().title.as_deref(), Some("Greeting"));
    }
    assert_eq!(fs::read(dir.join("key.bin")).unwrap(), key, "the key is written once");
}

#[test]
fn rows_describe_each_kind() {
    let (_t, _d, mut s) = new_store();
    let t = s.add(text("  first line\r\n\tsecond   line  "), 1).unwrap().id;
    let long = s.add(text(&"é".repeat(2000)), 2).unwrap().id;
    let picture = s.add(capture(image("a")), 3).unwrap().id;
    let docs = s.add(capture(files(&["C:\\a\\notes.txt", "C:\\b\\plan.docx", "C:\\b\\folder\\"])), 4).unwrap().id;
    let movie = s.add(capture(files(&["C:\\v\\clip.MP4"])), 5).unwrap().id;
    let photos = s.add(capture(files(&["C:\\p\\a.jpg", "C:\\p\\b.png"])), 6).unwrap().id;

    let row = s.item(&t).unwrap();
    assert_eq!((row.kind, row.preview.as_str()), (Kind::Text, "first line second line"));
    assert_eq!(s.item(&long).unwrap().preview.chars().count(), 300);
    let row = s.item(&picture).unwrap();
    assert_eq!((row.kind, row.width, row.height, row.preview.as_str()), (Kind::Photo, 640, 480, ""));
    assert_eq!(row.thumb.unwrap().as_slice(), b"THUMB-PIXELS-a");
    assert!(row.size > 6500, "the picture counts");
    let row = s.item(&docs).unwrap();
    assert_eq!((row.kind, row.file_count, row.file_bytes), (Kind::File, 3, 1234));
    assert_eq!(row.preview, "notes.txt, plan.docx, folder");
    assert!(row.thumb.is_none());
    assert_eq!(s.item(&movie).unwrap().kind, Kind::Video);
    assert_eq!(s.item(&photos).unwrap().kind, Kind::Photo);
    assert_eq!(s.stored_bytes(), s.list(Tab::History, "", 0, 10).items.iter().map(|i| i.size).sum::<u64>());
}

#[test]
fn the_same_text_again_moves_to_the_top_and_keeps_what_it_was() {
    let (_t, dir, mut s) = new_store();
    let first = s.add(capture(rich("same words", "<i>old</i>")), 10).unwrap();
    let other = s.add(text("other"), 20).unwrap().id;
    s.pin(&first.id, 25).unwrap();
    s.add_saved("A title", "same words", 30).unwrap();

    let again = s.add(Capture { content: rich("same words", "<b>new</b>"), private: true }, 40).unwrap();
    assert_eq!((again.id.as_str(), again.repeated), (first.id.as_str(), true));
    assert_eq!(s.len(), 2);
    assert_eq!(ids(&s, Tab::History, ""), [first.id.clone(), other.clone()]);
    let row = s.item(&first.id).unwrap();
    assert_eq!((row.created_ms, row.copied_ms, row.saved, row.private), (10, 40, true, true));
    assert_eq!(row.title.as_deref(), Some("A title"));
    assert!(s.content(&first.id).unwrap() == rich("same words", "<b>new</b>"), "newer formatting wins");
    assert_eq!(blobs(&dir).len(), 1, "the old formatting is gone from disk");

    // A plain copy replaces the formatting too, and private stays.
    s.add(text("same words"), 50).unwrap();
    assert!(s.content(&first.id).unwrap() == plain("same words"));
    assert!(s.item(&first.id).unwrap().private);
    assert!(blobs(&dir).is_empty());

    let mut s = open(&dir);
    assert!(s.add(text("same words"), 60).unwrap().repeated, "known after a restart");
}

#[test]
fn a_removed_item_comes_back_when_copied_again() {
    let (_t, _d, mut s) = new_store();
    let id = s.add(text("round trip"), 1).unwrap().id;
    s.pin(&id, 2).unwrap();
    s.remove(&id, Tab::History, 3).unwrap();
    assert!(ids(&s, Tab::History, "").is_empty());
    assert_eq!(ids(&s, Tab::Saved, ""), [id.clone()]);
    let again = s.add(text("round trip"), 4).unwrap();
    assert_eq!((again.id, again.repeated), (id.clone(), true));
    assert_eq!(ids(&s, Tab::History, ""), [id.clone()]);
    assert!(s.item(&id).unwrap().saved);

    // Once deleted for good it is a new item.
    s.remove(&id, Tab::History, 5).unwrap();
    s.remove(&id, Tab::Saved, 6).unwrap();
    let fresh = s.add(text("round trip"), 7).unwrap();
    assert!(!fresh.repeated && fresh.id != id);
}

#[test]
fn repeats_go_by_kind_and_bytes() {
    let (_t, dir, mut s) = new_store();
    let picture = s.add(capture(image("same")), 1).unwrap().id;
    let docs = s.add(capture(files(&["C:\\x", "C:\\y"])), 2).unwrap().id;
    let words = s.add(text("C:\\x"), 3).unwrap().id;
    assert!(!s.add(capture(image("other")), 4).unwrap().repeated);
    assert!(!s.add(capture(files(&["C:\\x"])), 5).unwrap().repeated);
    assert!(!s.add(capture(files(&["C:\\xC:\\y"])), 6).unwrap().repeated);
    assert_eq!(s.add(capture(image("same")), 7).unwrap().id, picture);
    assert_eq!(s.add(capture(files(&["C:\\x", "C:\\y"])), 8).unwrap().id, docs);
    assert_eq!(s.add(text("C:\\x"), 9).unwrap().id, words);
    assert_eq!(s.len(), 6);
    assert_eq!(blobs(&dir).len(), 4, "two pictures and their thumbnails");
}

#[test]
fn newest_first_also_within_one_millisecond() {
    let (_t, dir, mut s) = new_store();
    let a = s.add(text("a"), 5).unwrap().id;
    let b = s.add(text("b"), 5).unwrap().id;
    let c = s.add(text("c"), 5).unwrap().id;
    assert_eq!(ids(&s, Tab::History, ""), [c.clone(), b.clone(), a.clone()]);
    s.add(text("a"), 5).unwrap();
    assert_eq!(ids(&s, Tab::History, ""), [a.clone(), c.clone(), b.clone()]);
    for id in [&b, &c, &a] {
        s.pin(id, 9).unwrap();
    }
    assert_eq!(ids(&s, Tab::Saved, ""), [a.clone(), c.clone(), b.clone()]);
    let s = open(&dir);
    assert_eq!(ids(&s, Tab::History, ""), [a.clone(), c.clone(), b.clone()]);
    assert_eq!(ids(&s, Tab::Saved, ""), [a, c, b]);
}

#[test]
fn saved_texts() {
    let (_t, dir, mut s) = new_store();
    let picture = s.add(capture(image("p")), 1).unwrap().id;
    let docs = s.add(capture(files(&["C:\\a"])), 2).unwrap().id;
    let words = s.add(text("pin me"), 3).unwrap().id;
    assert!(!s.pin(&picture, 4).unwrap());
    assert!(!s.pin(&docs, 4).unwrap());
    assert!(!s.pin("unknown", 4).unwrap());
    assert!(s.pin(&words, 4).unwrap());
    assert!(s.pin(&words, 100).unwrap());

    let typed = s.add_saved("Address", "1 Long Road", 5).unwrap();
    assert_eq!(ids(&s, Tab::Saved, ""), [typed.clone(), words.clone()], "newest pin first");
    assert!(!ids(&s, Tab::History, "").contains(&typed), "typed in, not copied");
    // The same text again only changes the title when a new one is given.
    assert_eq!(s.add_saved("", "1 Long Road", 6).unwrap(), typed);
    assert_eq!(s.item(&typed).unwrap().title.as_deref(), Some("Address"));
    assert_eq!(s.add_saved("Home", "1 Long Road", 7).unwrap(), typed);
    assert_eq!(s.item(&typed).unwrap().title.as_deref(), Some("Home"));
    assert!(s.add_saved("Nothing", "", 8).is_err());

    // Unpinning a copied text keeps it in history, without its title.
    s.add_saved("Words", "pin me", 9).unwrap();
    s.remove(&words, Tab::Saved, 10).unwrap();
    let row = s.item(&words).unwrap();
    assert!(!row.saved && row.title.is_none());
    assert!(ids(&s, Tab::History, "").contains(&words));
    // Unpinning a typed one deletes it.
    s.remove(&typed, Tab::Saved, 11).unwrap();
    assert!(s.item(&typed).is_none());
    // Nothing to do is not an error.
    s.remove(&typed, Tab::Saved, 12).unwrap();
    s.remove(&words, Tab::Saved, 12).unwrap();
    s.remove("unknown", Tab::History, 12).unwrap();
    let s = open(&dir);
    assert_eq!(s.len(), 3);
    assert!(ids(&s, Tab::Saved, "").is_empty());
}

#[test]
fn each_kind_ages_by_its_own_rule() {
    let (_t, dir, mut s) = new_store();
    let add = |s: &mut Store, content, at| s.add(capture(content), at).unwrap().id;
    let words = add(&mut s, plain("words"), 0);
    let picture = add(&mut s, image("old"), 0);
    let photo_file = add(&mut s, files(&["C:\\a.jpg"]), 0);
    let video = add(&mut s, files(&["C:\\a.mp4"]), 0);
    let doc = add(&mut s, files(&["C:\\a.doc"]), 0);
    let fresh = add(&mut s, plain("fresh"), 9 * DAY);

    let limits = Limits { text_days: 10, photo_days: 5, video_days: 3, file_days: 0, max_bytes: 0 };
    assert_eq!(s.clean(&limits, 3 * DAY).unwrap(), 0, "exactly the age is not yet too old");
    assert_eq!(s.clean(&limits, 3 * DAY + 1).unwrap(), 1);
    assert!(s.item(&video).is_none());
    assert_eq!(s.clean(&limits, 6 * DAY).unwrap(), 2);
    assert!(s.item(&picture).is_none() && s.item(&photo_file).is_none());
    assert!(blobs(&dir).is_empty(), "the picture left the disk");
    assert_eq!(s.clean(&limits, 11 * DAY).unwrap(), 1);
    assert!(s.item(&words).is_none());
    assert_eq!(s.clean(&limits, 1000 * DAY).unwrap(), 1, "files are kept for ever");
    assert!(s.item(&fresh).is_none() && s.item(&doc).is_some());
    // A clock set back removes nothing.
    assert_eq!(s.clean(&Limits { file_days: 1, ..limits }, 0).unwrap(), 0);
    let s = open(&dir);
    assert_eq!(ids(&s, Tab::History, ""), [doc]);
}

#[test]
fn copying_again_restarts_the_age() {
    let (_t, _d, mut s) = new_store();
    s.add(text("again"), 0).unwrap();
    s.add(text("again"), 9 * DAY).unwrap();
    let limits = Limits { text_days: 10, ..keep_all() };
    assert_eq!(s.clean(&limits, 15 * DAY).unwrap(), 0);
}

#[test]
fn saved_items_are_never_cleaned() {
    let (_t, dir, mut s) = new_store();
    let pinned = s.add(text("pinned"), 0).unwrap().id;
    s.pin(&pinned, 0).unwrap();
    let typed = s.add_saved("t", "typed", 0).unwrap();
    s.add(text("loose"), 0).unwrap();

    let limits = Limits { text_days: 1, max_bytes: 1, ..keep_all() };
    assert_eq!(s.clean(&limits, 100 * DAY).unwrap(), 2);
    assert!(ids(&s, Tab::History, "").is_empty(), "it aged out of History");
    assert_eq!(ids(&s, Tab::Saved, ""), [typed.clone(), pinned.clone()]);
    assert_eq!(s.clean(&limits, 200 * DAY).unwrap(), 0);
    assert!(s.stored_bytes() > 1);
    let s = open(&dir);
    assert!(ids(&s, Tab::History, "").is_empty());
    assert_eq!(ids(&s, Tab::Saved, ""), [typed, pinned.clone()]);
    assert!(s.content(&pinned).unwrap() == plain("pinned"));
}

#[test]
fn the_size_limit_takes_the_oldest_until_it_fits() {
    let (_t, dir, mut s) = new_store();
    let saved = s.add_saved("", "saved", 0).unwrap();
    let pictures: Vec<String> = (0..5).map(|n| s.add(capture(image(&n.to_string())), 10 + n).unwrap().id).collect();
    let total = s.stored_bytes();
    let one = s.item(&pictures[0]).unwrap().size;
    assert_eq!(s.clean(&Limits { max_bytes: total, ..keep_all() }, 100).unwrap(), 0);
    assert_eq!(s.clean(&Limits { max_bytes: total - 1, ..keep_all() }, 100).unwrap(), 1);
    assert!(s.item(&pictures[0]).is_none());
    assert_eq!(s.clean(&Limits { max_bytes: total - 3 * one, ..keep_all() }, 100).unwrap(), 2);
    assert_eq!(ids(&s, Tab::History, ""), [pictures[4].clone(), pictures[3].clone()]);
    assert_eq!(blobs(&dir).len(), 4);
    assert!(s.stored_bytes() <= total - 3 * one);
    assert!(s.item(&saved).is_some(), "saved counts but never goes");
}

#[test]
fn one_item_too_big_for_the_limit_does_not_empty_the_history() {
    let (_t, _d, mut s) = new_store();
    let a = s.add(text("a"), 1).unwrap().id;
    let b = s.add(text("b"), 2).unwrap().id;
    let limit = s.stored_bytes() + 100;
    let huge = s.add(capture(image("huge")), 3).unwrap().id;
    assert_eq!(s.clean(&Limits { max_bytes: limit, ..keep_all() }, 4).unwrap(), 1);
    assert!(s.item(&huge).is_none());
    assert!(s.item(&a).is_some() && s.item(&b).is_some());
}

#[test]
fn search_looks_in_text_titles_and_file_names() {
    let (_t, dir, mut s) = new_store();
    let words = s.add(text("Meeting at the Café on Friday"), 1).unwrap().id;
    let docs = s.add(capture(files(&["C:\\Secretfolder\\Budget 2026.xlsx", "C:\\x\\ÅSA.txt"])), 2).unwrap().id;
    let picture = s.add(capture(image("p")), 3).unwrap().id;
    let typed = s.add_saved("Wi-Fi Password", "zebra-42", 4).unwrap();
    let styled = s.add(capture(rich("Visible words", "<span class=hidden>")), 5).unwrap().id;
    let long = s.add(text(&format!("early {} late", "x".repeat(20_000))), 6).unwrap().id;

    for s in [s, open(&dir)] {
        let find = |q: &str| ids(&s, Tab::History, q);
        assert_eq!(find("café"), [words.clone()]);
        assert_eq!(find("CAFÉ ON fri"), [words.clone()]);
        assert_eq!(find("budget 2026"), [docs.clone()]);
        assert_eq!(find("åsa"), [docs.clone()]);
        assert!(find("secretfolder").is_empty(), "file names, not folders");
        assert_eq!(find("visible"), [styled.clone()]);
        assert!(find("hidden").is_empty(), "not the formatting");
        assert_eq!(find("early"), [long.clone()]);
        assert!(find("late").is_empty(), "only the first 16 KB");
        assert_eq!(find(""), [long.clone(), styled.clone(), picture.clone(), docs.clone(), words.clone()]);
        assert_eq!(ids(&s, Tab::Saved, "wi-fi"), [typed.clone()]);
        assert_eq!(ids(&s, Tab::Saved, "ZEBRA"), [typed.clone()]);
        assert!(ids(&s, Tab::Saved, "café").is_empty());

        let page = s.list(Tab::History, "", 1, 2);
        assert_eq!(page.total, 5);
        let got: Vec<_> = page.items.into_iter().map(|i| i.id).collect();
        assert_eq!(got, [styled.clone(), picture.clone()]);
        assert!(s.list(Tab::History, "", 9, 2).items.is_empty());
        assert_eq!(s.list(Tab::History, "e", 0, 0).total, 4);
    }
}

/// Is `needle` in `hay`, as bytes or as UTF-16 of either order, in any case of ASCII?
fn leaks(hay: &[u8], needle: &str) -> bool {
    let wide_le: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let wide_be: Vec<u8> = needle.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let hay = hay.to_ascii_lowercase();
    [needle.as_bytes().to_vec(), wide_le, wide_be]
        .iter()
        .any(|n| hay.windows(n.len()).any(|w| w == n.to_ascii_lowercase()))
}

#[test]
fn nothing_copied_is_on_disk_in_plain() {
    let (_t, dir, mut s) = new_store();
    let long = format!("LONGSECRET {}", "filler ".repeat(4000));
    let password = s.add(Capture { content: plain("Pa55word!private"), private: true }, 1).unwrap().id;
    s.add(capture(rich("RICHSECRET words", "<b>HTMLSECRET</b>")), 2).unwrap();
    s.add(text(&long), 3).unwrap();
    s.add(capture(image("IMAGESECRET")), 4).unwrap();
    let docs = s.add(capture(files(&["C:\\Users\\PERSONNAME\\FILESECRET.pdf"])), 5).unwrap().id;
    s.add_saved("TITLESECRET", "SAVEDSECRET", 6).unwrap();
    s.pin(&password, 7).unwrap();
    s.add_saved("SECONDTITLE", "Pa55word!private", 8).unwrap();
    s.remove(&docs, Tab::History, 9).unwrap();
    s.add(capture(files(&["C:\\OTHERSECRET.txt"])), 10).unwrap();
    s.clean(&keep_all(), 11).unwrap();

    let needles = [
        "Pa55word",
        "RICHSECRET",
        "HTMLSECRET",
        "rtf1",
        "LONGSECRET",
        "filler",
        "IMAGESECRET",
        "PIXELS",
        "PERSONNAME",
        "FILESECRET",
        "TITLESECRET",
        "SECONDTITLE",
        "SAVEDSECRET",
        "OTHERSECRET",
        &password,
    ];
    let check = |dir: &Path| {
        for (path, data) in snapshot(dir) {
            for needle in needles {
                assert!(!leaks(&data, needle), "{needle} is readable in {}", path.display());
                assert!(!leaks(path.to_string_lossy().as_bytes(), needle), "{needle} is in a file name");
            }
        }
    };
    check(&dir);
    drop(s);
    // Also after damage has made the store copy the log aside.
    let mut log = log_of(&dir);
    let at = log.len() / 2;
    log[at] ^= 1;
    fs::write(dir.join("log.bin"), log).unwrap();
    assert!(Store::open(&dir, &ME).unwrap().1.damaged > 0);
    check(&dir);
}

#[test]
fn a_save_cut_off_anywhere_is_dropped_and_saving_goes_on() {
    let (_t, dir, mut s) = new_store();
    let first = s.add(text("first"), 1).unwrap().id;
    let second = s.add(capture(image("second")), 2).unwrap().id;
    let before = log_of(&dir).len();
    s.add(capture(rich("third", "<i>third</i>")), 3).unwrap();
    let full = log_of(&dir);
    drop(s);
    let files_before = snapshot(&dir);

    for cut in before..full.len() {
        for (path, data) in &files_before {
            fs::write(path, data).unwrap();
        }
        fs::write(dir.join("log.bin"), &full[..cut]).unwrap();
        let (mut s, report) = Store::open(&dir, &ME).unwrap();
        assert_eq!(report.damaged, 0, "cut at {cut}");
        assert_eq!(ids(&s, Tab::History, ""), [second.clone(), first.clone()], "cut at {cut}");
        assert!(s.content(&second).unwrap() == image("second"));
        let next = s.add(text("after the crash"), 4).unwrap().id;
        drop(s);
        let s = open(&dir);
        assert_eq!(ids(&s, Tab::History, ""), [next, second.clone(), first.clone()], "cut at {cut}");
        assert!(damaged_copies(&dir).is_empty());
        assert_eq!(blobs(&dir).len(), 2, "what the lost save left is cleared away");
    }
}

#[test]
fn a_cut_off_change_keeps_the_state_before_it() {
    let (_t, dir, mut s) = new_store();
    let id = s.add(text("words"), 1).unwrap().id;
    let before = log_of(&dir).len();
    s.pin(&id, 2).unwrap();
    let full = log_of(&dir);
    for cut in before..full.len() {
        fs::write(dir.join("log.bin"), &full[..cut]).unwrap();
        let s = open(&dir);
        assert!(!s.item(&id).unwrap().saved);
        assert_eq!(s.len(), 1);
    }
}

#[test]
fn a_flipped_byte_never_empties_the_store() {
    let (_t, dir, mut s) = new_store();
    let all = fill(&mut s);
    drop(s);
    let good = snapshot(&dir);
    let log = log_of(&dir);
    for at in (0..log.len()).step_by(41).chain([log.len() - 1]) {
        fs::remove_dir_all(&dir).unwrap();
        fs::create_dir_all(dir.join("blobs")).unwrap();
        for (path, data) in &good {
            fs::write(path, data).unwrap();
        }
        let mut bent = log.clone();
        bent[at] ^= 0x20;
        fs::write(dir.join("log.bin"), &bent).unwrap();

        let (s, report) = Store::open(&dir, &ME).unwrap();
        assert!(report.damaged > 0, "byte {at}");
        assert!(s.len() >= all.len() - 1, "byte {at}: {} left", s.len());
        assert_eq!(damaged_copies(&dir), [bent], "byte {at}: the damaged log is kept");
        // Every blob is still there, also the one whose record was lost.
        assert!(blobs(&dir).iter().all(|b| good.contains_key(b)));
        assert_eq!(blobs(&dir).len(), good.keys().filter(|p| p.parent().unwrap().ends_with("blobs")).count());
        for (id, content) in &all {
            if s.item(id).is_some() {
                assert!(&s.content(id).unwrap() == content, "byte {at}");
            }
        }
        let left = s.len();
        drop(s);
        let (s, report) = Store::open(&dir, &ME).unwrap();
        assert_eq!((report.damaged, s.len()), (0, left), "told once");
        assert_eq!(damaged_copies(&dir).len(), 1);
    }
}

#[test]
fn a_ruined_log_is_kept_aside_or_left_alone() {
    let garbage = |n: usize| (0..n).map(|i| (i * 7 + 3) as u8).collect::<Vec<_>>();
    let (_t, dir, mut s) = new_store();
    fill(&mut s);
    drop(s);
    let log = log_of(&dir);

    // Nothing at all opens: it may be the wrong key, so nothing is touched.
    for ruined in [garbage(log.len()), vec![0; 4000], garbage(48)] {
        fs::write(dir.join("log.bin"), &ruined).unwrap();
        let before = snapshot(&dir);
        assert_eq!(Store::open(&dir, &ME).unwrap_err(), OpenError::Locked);
        assert!(snapshot(&dir) == before);
    }

    // The header still proves the key: what is left is copied aside first.
    let mut tail_ruined = log[..48].to_vec();
    tail_ruined.extend(garbage(3000));
    fs::write(dir.join("log.bin"), &tail_ruined).unwrap();
    let count = blobs(&dir).len();
    let (s, report) = Store::open(&dir, &ME).unwrap();
    assert_eq!((report.damaged, s.len()), (1, 0));
    assert!(damaged_copies(&dir).contains(&tail_ruined));
    assert_eq!(blobs(&dir).len(), count);
    drop(s);
    let mut s = open(&dir);
    s.add(text("on we go"), 1).unwrap();
    drop(s);
    open(&dir);
    assert_eq!(blobs(&dir).len(), count, "blobs of lost records stay");

    // A file cut down to less than a header.
    fs::write(dir.join("log.bin"), &log[..10]).unwrap();
    let (_s, report) = Store::open(&dir, &ME).unwrap();
    assert_eq!(report.damaged, 1);
    assert!(damaged_copies(&dir).contains(&log[..10].to_vec()));
}

#[test]
fn a_missing_log_keeps_the_blobs() {
    let (_t, dir, mut s) = new_store();
    fill(&mut s);
    drop(s);
    let count = blobs(&dir).len();
    fs::remove_file(dir.join("log.bin")).unwrap();
    let (mut s, report) = Store::open(&dir, &ME).unwrap();
    assert_eq!((report.damaged, s.len()), (1, 0));
    s.add(text("new"), 1).unwrap();
    drop(s);
    open(&dir);
    assert_eq!(blobs(&dir).len(), count);
}

#[test]
fn a_new_log_that_never_got_its_name_is_used() {
    let (_t, dir, mut s) = new_store();
    fill(&mut s);
    drop(s);
    fs::rename(dir.join("log.bin"), dir.join("log.tmp")).unwrap();
    assert_eq!(open(&dir).len(), 6);
}

#[test]
fn without_the_right_key_nothing_is_touched() {
    let (_t, dir, mut s) = new_store();
    fill(&mut s);
    drop(s);
    let key = fs::read(dir.join("key.bin")).unwrap();
    let locked = |protector: &dyn Protector| {
        let before = snapshot(&dir);
        assert_eq!(Store::open(&dir, protector).unwrap_err(), OpenError::Locked);
        assert!(snapshot(&dir) == before);
    };
    // Another Windows user.
    locked(&Fake(2));
    // A key that unseals but is not the one the history was written with.
    fs::write(dir.join("key.bin"), ME.protect(&[9; 32]).unwrap()).unwrap();
    locked(&ME);
    // Unseals to something that is no key.
    fs::write(dir.join("key.bin"), ME.protect(b"short").unwrap()).unwrap();
    locked(&ME);
    for bytes in [&b""[..], b"garbage"] {
        fs::write(dir.join("key.bin"), bytes).unwrap();
        locked(&ME);
    }
    fs::remove_file(dir.join("key.bin")).unwrap();
    locked(&ME);
    assert!(!dir.join("key.bin").exists(), "no new key over an old history");
    // Blobs alone are history too.
    let log = log_of(&dir);
    fs::remove_file(dir.join("log.bin")).unwrap();
    locked(&ME);

    fs::write(dir.join("log.bin"), log).unwrap();
    fs::write(dir.join("key.bin"), key).unwrap();
    assert_eq!(open(&dir).len(), 6);
}

#[test]
fn a_failing_protector_makes_no_store() {
    struct Broken(bool);
    impl Protector for Broken {
        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            if self.0 {
                Ok(plain.to_vec())
            } else {
                Err("no".into())
            }
        }
        fn unprotect(&self, _: &[u8]) -> Result<Vec<u8>, String> {
            Ok(vec![0; 32])
        }
    }
    for broken in [Broken(false), Broken(true)] {
        let temp = tempfile::tempdir().unwrap();
        let error = Store::open(temp.path(), &broken).unwrap_err();
        assert!(matches!(error, OpenError::Io(_)));
        assert!(snapshot(temp.path()).is_empty());
    }
}

#[test]
fn disk_trouble_is_not_locked() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("a-file");
    fs::write(&file, b"x").unwrap();
    assert!(matches!(Store::open(&file, &ME).unwrap_err(), OpenError::Io(_)));
}

#[test]
fn set_aside_moves_the_folder_and_deletes_nothing() {
    let (temp, dir, mut s) = new_store();
    fill(&mut s);
    drop(s);
    let before: Vec<_> = snapshot(&dir).into_values().collect();
    Store::set_aside(&dir, 77).unwrap();
    assert!(!dir.exists());
    let aside = temp.path().join("clips.aside-77");
    assert_eq!(snapshot(&aside).into_values().collect::<Vec<_>>(), before);

    let mut s = open(&dir);
    assert!(s.is_empty());
    s.add(text("new start"), 1).unwrap();
    drop(s);
    Store::set_aside(&dir, 77).unwrap();
    assert!(temp.path().join("clips.aside-77-1").join("log.bin").exists());
    assert_eq!(snapshot(&aside).len(), before.len(), "the first one is untouched");
    Store::set_aside(&dir, 78).unwrap();
}

#[test]
fn a_missing_or_damaged_blob_hurts_only_its_own_item() {
    let (_t, dir, mut s) = new_store();
    let words = s.add(text("words"), 1).unwrap().id;
    let gone = s.add(capture(image("gone")), 2).unwrap().id;
    let gone_blobs = blobs(&dir);
    let bent = s.add(capture(rich("bent", "<b>bent</b>")), 3).unwrap().id;
    let bent_blob = blobs(&dir).into_iter().find(|b| !gone_blobs.contains(b)).unwrap();
    for blob in &gone_blobs {
        fs::remove_file(blob).unwrap();
    }
    let mut data = fs::read(&bent_blob).unwrap();
    data[30] ^= 1;
    fs::write(&bent_blob, data).unwrap();

    let mut s = open(&dir);
    assert_eq!(s.len(), 3);
    assert!(s.content(&gone).is_err() && s.content(&bent).is_err());
    assert!(s.item(&gone).unwrap().thumb.is_none());
    assert_eq!(s.item(&bent).unwrap().preview, "bent");
    assert!(s.content(&words).unwrap() == plain("words"));
    assert!(bent_blob.exists(), "kept, whatever state it is in");

    // Copying it again mends it.
    assert!(s.add(capture(image("gone")), 4).unwrap().repeated);
    assert!(s.content(&gone).unwrap() == image("gone"));
    s.remove(&bent, Tab::History, 5).unwrap();
    assert!(!bent_blob.exists());
}

#[test]
fn a_blob_cannot_be_passed_off_as_another_items() {
    let (_t, dir, mut s) = new_store();
    let a = s.add(capture(rich("a", "<a>")), 1).unwrap().id;
    let first = blobs(&dir).remove(0);
    s.add(capture(rich("b", "<b>")), 2).unwrap();
    let second = blobs(&dir).into_iter().find(|b| *b != first).unwrap();
    fs::copy(second, &first).unwrap();
    assert!(s.content(&a).is_err());
}

#[test]
fn a_failed_save_changes_nothing() {
    let (_t, dir, mut s) = new_store();
    let id = s.add(text("there"), 1).unwrap().id;
    let log = log_of(&dir);
    fs::remove_file(dir.join("log.bin")).unwrap();
    assert!(s.add(capture(image("lost")), 2).is_err());
    assert!(s.pin(&id, 3).is_err());
    assert!(s.remove(&id, Tab::History, 3).is_err());
    assert!(s.clean(&Limits { text_days: 1, ..keep_all() }, 9 * DAY).is_err());
    assert_eq!(s.len(), 1);
    assert!(blobs(&dir).is_empty(), "no leftovers");
    assert!(!dir.join("log.bin").exists(), "no log without a header");

    // With the log back, and rubbish after it as a failed write might leave, all is well.
    let mut with_rubbish = log.clone();
    with_rubbish.extend(b"rubbish");
    fs::write(dir.join("log.bin"), with_rubbish).unwrap();
    let next = s.add(text("next"), 4).unwrap().id;
    let s = open(&dir);
    assert_eq!(ids(&s, Tab::History, ""), [next, id]);
}

#[test]
fn the_shared_types_keep_quiet_about_content() {
    let (_t, _d, mut s) = new_store();
    s.add(text("do not print me"), 1).unwrap();
    assert!(!format!("{s:?}").contains("print"));
    assert_eq!(format!("{s:?}"), "Store(1 items)");
}

fn picture(n: u8) -> Content {
    // The store never looks inside the bytes.
    Content::Image { png: vec![n; 100], width: 4, height: 2, thumb: vec![n; 10] }
}

#[test]
fn text_read_from_a_picture_is_found_and_kept() {
    let (_temp, dir, mut store) = new_store();
    let old = store.add(capture(picture(1)), 1000).unwrap().id;
    let new = store.add(capture(picture(2)), 2000).unwrap().id;
    let private = store.add(Capture { content: picture(3), private: true }, 3000).unwrap().id;
    store.add(text("a text"), 4000).unwrap();
    // Newest first, and never a private one.
    assert_eq!(store.next_unread(), Some(new.clone()));
    store.set_seen(&new, "Invoice 4821 TOTAL", 5000).unwrap();
    assert_eq!(store.next_unread(), Some(old.clone()));
    store.set_seen(&old, "", 5000).unwrap();
    assert_eq!(store.next_unread(), None);
    store.set_seen(&private, "secret words", 5000).unwrap();
    let found = |store: &Store, q: &str| -> Vec<String> {
        store.list(Tab::History, q, 0, 10).items.into_iter().map(|i| i.id).collect()
    };
    assert_eq!(found(&store, "total"), [new.clone()]);
    assert!(found(&store, "secret words").is_empty());
    // Reading it did not move the item or change what it shows.
    assert_eq!(found(&store, "")[2], new);
    assert_eq!(store.item(&new).unwrap().preview, "");

    drop(store);
    let mut store = open(&dir);
    assert_eq!(found(&store, "4821"), [new.clone()]);
    assert_eq!(store.next_unread(), None);
    // Copying the same picture again keeps what was read.
    assert!(store.add(capture(picture(2)), 6000).unwrap().repeated);
    assert_eq!(store.next_unread(), None);
    assert_eq!(found(&store, "invoice"), [new.clone()]);
    // Deleted means gone from search too.
    store.remove(&new, Tab::History, 7000).unwrap();
    assert!(found(&store, "invoice").is_empty());
}

#[test]
fn text_read_from_a_picture_is_encrypted_and_capped() {
    let (_temp, dir, mut store) = new_store();
    let id = store.add(capture(picture(1)), 1000).unwrap().id;
    let long = format!("needle-in-picture {}é{}", "x".repeat(8170), "y".repeat(5000));
    store.set_seen(&id, &long, 2000).unwrap();
    assert_eq!(store.list(Tab::History, "needle-in-picture", 0, 10).total, 1);
    assert_eq!(store.list(Tab::History, "yyyy", 0, 10).total, 0);
    drop(store);
    let mut paths = vec![dir.clone()];
    while let Some(path) = paths.pop() {
        if path.is_dir() {
            paths.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
        } else {
            let data = fs::read(&path).unwrap();
            assert!(!data.windows(6).any(|w| w == b"needle"), "{path:?}");
        }
    }
}

/// Within one piece of work the log stays open, also over the moments when it is replaced by a
/// new one. What is there afterwards is what the same work leaves without that.
#[test]
fn with_the_log_kept_open_all_is_written_and_read_as_ever() {
    let (_tmp, dir, mut s) = new_store();
    let work = |s: &mut Store| {
        let mut left = Vec::new();
        for n in 0..40u64 {
            let id = s.add(text(&format!("words {n}")), NOW + n).unwrap().id;
            if n % 3 == 0 {
                // The log is written anew without it.
                s.remove(&id, Tab::History, NOW + n).unwrap();
            } else {
                s.pin(&id, NOW + n).unwrap();
                left.push((id, format!("words {n}")));
            }
            for (id, words) in &left {
                assert!(matches!(s.content(id).unwrap(), Content::Text { text, .. } if text == *words));
            }
        }
        left
    };
    let first = s.with_log(|s| s.batch(work).unwrap());
    let second = s.with_log(work);
    drop(s);
    let s = open(&dir);
    assert_eq!(s.len(), 26);
    assert_eq!(ids(&s, Tab::History, ""), second.iter().rev().map(|(id, _)| id.clone()).collect::<Vec<_>>());
    assert_eq!(first, second, "copied again, they keep their ids");
}
