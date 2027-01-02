//! Writing files that came from the other device. A file appears under its own name
//! only when it is complete, never over another file, and never outside the folder.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Start of the name of a half-received file.
const STAGED: &str = ".tether-";

const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// The other device's name for a file, made safe: a plain name in our folder that
/// Windows and Android both accept.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            // Characters that reorder text can disguise the ending of a name.
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '_',
            c => c,
        })
        .collect();
    let mut out = cleaned.trim_start_matches([' ', '.']).trim_end_matches([' ', '.']).to_owned();
    crate::wire::cut(&mut out, crate::wire::MAX_NAME);
    let stem = out.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
    if RESERVED.contains(&stem.as_str()) {
        out.insert(0, '_');
    }
    if out.is_empty() {
        out.push_str("file");
    }
    out
}

/// Where the pieces of one file collect until it is complete. `id` must be a checked
/// item id.
pub fn staged(dir: &Path, id: &str, n: u32, tag: u64) -> PathBuf {
    dir.join(format!("{STAGED}{id}-{n}-{tag:x}.part"))
}

pub fn staged_len(path: &Path) -> u64 {
    fs::symlink_metadata(path).map_or(0, |m| if m.is_file() { m.len() } else { 0 })
}

/// Open the staged file of this version to add to it, and say how much of it is here already.
pub fn open_staged(dir: &Path, id: &str, n: u32, tag: u64, total: u64) -> io::Result<(fs::File, PathBuf, u64)> {
    fs::create_dir_all(dir)?;
    let path = staged(dir, id, n, tag);
    let mut here = staged_len(&path);
    let mut options = OpenOptions::new();
    options.append(true);
    if here == 0 || here > total {
        match fs::remove_file(&path) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => here = 0,
        }
        options.create_new(true);
    }
    Ok((options.open(&path)?, path, here))
}

/// The most that is here of the `n`-th file of an item: the tag of its version and the length.
pub fn find_staged(dir: &Path, id: &str, n: u32) -> Option<(u64, u64)> {
    let start = format!("{STAGED}{id}-{n}-");
    let of = |entry: fs::DirEntry| {
        let name = entry.file_name();
        let tag = name.to_str()?.strip_prefix(&start)?.strip_suffix(".part")?;
        Some((u64::from_str_radix(tag, 16).ok()?, staged_len(&entry.path())))
    };
    fs::read_dir(dir).ok()?.filter_map(Result::ok).filter_map(of).filter(|f| f.1 > 0).max_by_key(|f| f.1)
}

/// Add a piece at `offset`, which must be where the file ends. Returns the new end.
/// On a failure the whole staged file is removed, so nothing half done stays.
pub fn append(path: &Path, offset: u64, data: &[u8]) -> io::Result<u64> {
    let mut options = OpenOptions::new();
    options.append(true);
    if offset == 0 {
        match fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        options.create_new(true);
    }
    let mut file = options.open(path)?;
    if file.metadata()?.len() != offset {
        return Err(ErrorKind::InvalidInput.into());
    }
    if let Err(e) = file.write_all(data) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(offset + data.len() as u64)
}

/// "photo.jpg", "photo (2).jpg", …
fn numbered(name: &str, n: u32) -> String {
    if n == 1 {
        return name.to_owned();
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{} ({n}){}", &name[..dot], &name[dot..]),
        _ => format!("{name} ({n})"),
    }
}

/// Give a complete staged file its name. A taken name gets a number.
pub fn publish(dir: &Path, staged: &Path, name: &str) -> io::Result<PathBuf> {
    let name = safe_name(name);
    let file = OpenOptions::new().write(true).open(staged)?;
    file.sync_all()?;
    drop(file);
    for n in 1..10_000 {
        let target = dir.join(numbered(&name, n));
        // Claim the name first: renaming onto a file would replace it.
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(claim) => drop(claim),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        if let Err(e) = fs::rename(staged, &target) {
            let _ = fs::remove_file(&target);
            return Err(e);
        }
        mark_from_outside(&target);
        return Ok(target);
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Tell Windows the file came from another device, so that it asks before running a
/// program, as it does for downloads.
fn mark_from_outside(path: &Path) {
    if cfg!(windows) {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        // Not every disk has these streams.
        let _ = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

/// Remove the half-received files of one item.
pub fn discard(dir: &Path, id: &str) {
    remove_staged(dir, |name| name.starts_with(&format!("{STAGED}{id}-")));
}

/// Remove half-received files that nothing has touched for a week.
pub fn discard_old(dir: &Path) {
    let week = std::time::Duration::from_secs(7 * 86_400);
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok) {
        let ours = entry.file_name().to_str().is_some_and(is_staged);
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > week));
        if ours && old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn is_staged(name: &str) -> bool {
    name.starts_with(STAGED) && name.ends_with(".part")
}

fn remove_staged(dir: &Path, which: impl Fn(&str) -> bool) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().to_str().is_some_and(|n| is_staged(n) && which(n)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_the_folder_or_break_windows() {
        let cases = [
            ("..\\..\\Windows\\evil.exe", "evil.exe"),
            ("/etc/passwd", "passwd"),
            ("..", "file"),
            (".", "file"),
            ("", "file"),
            ("C:", "C_"),
            ("a:stream", "a_stream"),
            ("con", "_con"),
            ("NUL.txt", "_NUL.txt"),
            ("Com1 .log", "_Com1 .log"),
            ("name. . .", "name"),
            ("  .hidden", "hidden"),
            ("a<b>c\"d|e?f*g\u{0}h\n", "a_b_c_d_e_f_g_h_"),
            ("invoice\u{202e}gpj.exe", "invoice_gpj.exe"),
            ("Résumé 2026.pdf", "Résumé 2026.pdf"),
        ];
        for (given, safe) in cases {
            assert_eq!(safe_name(given), safe, "{given:?}");
        }
        assert!(safe_name(&"x".repeat(500)).len() <= crate::wire::MAX_NAME);
    }

    #[test]
    fn a_file_appears_only_when_complete_and_never_over_another() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "mine").unwrap();
        let part = staged(dir.path(), &"0".repeat(32), 0, 7);
        assert_eq!(append(&part, 0, b"hel").unwrap(), 3);
        assert_eq!(staged_len(&part), 3);
        assert_eq!(append(&part, 5, b"x").unwrap_err().kind(), ErrorKind::InvalidInput);
        assert_eq!(append(&part, 3, b"lo").unwrap(), 5);
        assert!(!dir.path().join("a (2).txt").exists());
        let done = publish(dir.path(), &part, "a.txt").unwrap();
        assert_eq!(done, dir.path().join("a (2).txt"));
        assert_eq!(fs::read_to_string(done).unwrap(), "hello");
        assert_eq!(fs::read_to_string(dir.path().join("a.txt")).unwrap(), "mine");
        assert!(!part.exists());
    }

    #[test]
    fn discard_removes_only_the_items_own_pieces() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = ("a".repeat(32), "b".repeat(32));
        append(&staged(dir.path(), &a, 0, 1), 0, b"1").unwrap();
        append(&staged(dir.path(), &a, 1, 1), 0, b"1").unwrap();
        append(&staged(dir.path(), &b, 0, 1), 0, b"1").unwrap();
        fs::write(dir.path().join("keep.part"), "").unwrap();
        discard(dir.path(), &a);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
