//! The text of the elevated commands that put the camera part in place and take it away,
//! kept apart so it is checked on every system.
//!
//! The DLL is loaded by a service of Windows with more rights than Tether has, so it
//! lies where only administrators can write, and it is checked after the copy.

use std::path::Path;

use crate::rules::safe;

/// Of the DLL alone: ordinary updates of Tether need no administrator. It goes up
/// with every change of the DLL: one that is loaded cannot be written over. 2 can give apps 60
/// pictures a second. An older one that is in place goes on working: Tether asks it for nothing
/// that it does not know, and only the person puts a new one in its place.
pub const VERSION: u32 = 2;
/// Below "Program Files".
pub const FOLDER: &str = "Tether Camera";
/// Where Windows looks for the camera part. The number is the DLL's class.
pub const KEY: &str = r"HKLM\Software\Classes\CLSID\{A6443FA2-0E27-40CA-82F3-B7F3EFAA21A5}";

/// The DLL's file name. The version is in it, so that a new one can be put beside an
/// old one that Windows still has loaded.
pub fn file(version: u32) -> String {
    format!("tether-camera-{version}.dll")
}

/// `path` as `cmd` can be given it between quotes.
fn quoted(path: &Path) -> Option<String> {
    path.to_str().filter(|p| safe(p)).map(|p| format!("\"{p}\""))
}

/// `folder\name`, always with Windows' separator.
fn below(folder: &Path, name: &str) -> Option<String> {
    let folder = folder.to_str().filter(|p| safe(p))?;
    Some(format!("\"{}\\{name}\"", folder.trim_end_matches('\\')))
}

/// Arguments for `cmd.exe` that copy the DLL to its place, check the copy and only then
/// register it, all in one go, so Windows asks only once. If anything fails, what was
/// done is undone: an older one that `was` registered before is so again. `None` for a path `cmd` could read as something else, or a `sha256`
/// that is none.
pub fn add_arguments(system: &Path, programs: &Path, dll: &Path, sha256: &str, was: Option<u32>) -> Option<String> {
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let source = quoted(dll)?;
    let folder = below(programs, FOLDER)?;
    let place = |version| below(programs, &format!(r"{FOLDER}\{}", file(version)));
    let target = place(VERSION)?;
    let (certutil, findstr, reg) =
        (below(system, "certutil.exe")?, below(system, "findstr.exe")?, below(system, "reg.exe")?);

    // Of the copy, where only administrators can write: changing the source in
    // between gains nothing.
    let check = format!("{certutil} -hashfile {target} SHA256 | {findstr} /i /x /c:\"{sha256}\" >nul");
    // The right one may be there from before and still be loaded: then it cannot be written.
    let copy = format!("(if not exist {folder} mkdir {folder}) && (({check}) || copy /y /b {source} {target} >nul)");
    let register = format!(
        "{reg} add \"{KEY}\" /ve /d \"Tether phone camera\" /f /reg:64 \
         && {reg} add \"{KEY}\\InprocServer32\" /ve /d {target} /f /reg:64 \
         && {reg} add \"{KEY}\\InprocServer32\" /v ThreadingModel /d Both /f /reg:64"
    );
    let undo = match was.filter(|was| *was < VERSION) {
        Some(was) => format!("{reg} add \"{KEY}\\InprocServer32\" /ve /d {} /f /reg:64", place(was)?),
        None => format!("{reg} delete \"{KEY}\" /f /reg:64"),
    };
    let undo = format!("{undo} & del /f /q {target} & rmdir {folder} & exit 1");
    let mut older = String::new();
    for version in (1..=VERSION).rev().skip(1) {
        older += &format!(" & del /f /q {}", place(version)?);
    }
    // One that is still loaded stays until the next time; that is no failure.
    if !older.is_empty() {
        older += " & exit 0";
    }
    // With /s, cmd removes the outer quotes and runs the rest as written.
    Some(format!("/d /s /c \"{copy} && {check} && {register} || ({undo}){older}\""))
}

/// Arguments for `cmd.exe` that take all of it away. Only fixed text: one key by its
/// full name, our own files by theirs, and a folder only when it is empty.
pub fn remove_arguments(system: &Path, programs: &Path) -> Option<String> {
    let folder = below(programs, FOLDER)?;
    let (reg, net) = (below(system, "reg.exe")?, below(system, "net.exe")?);
    let mut text = format!("{reg} delete \"{KEY}\" /f /reg:64");
    for version in 1..=VERSION {
        let file = below(programs, &format!(r"{FOLDER}\{}", file(version)))?;
        // A file that stays is loaded: Windows' camera service has to end first. The outer
        // brackets end the `if`: without them all that follows would belong to it.
        text += &format!(
            " & del /f /q {file} & (if exist {file} ({net} stop FrameServerMonitor /y & {net} stop FrameServer /y \
             & del /f /q {file}))"
        );
    }
    Some(format!("/d /s /c \"{text} & rmdir {folder} & if exist {folder} (exit 1) else (exit 0)\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: &str = r"C:\Windows\System32";
    const PROGRAMS: &str = r"C:\Program Files";

    #[test]
    fn it_is_registered_only_after_the_copy_was_checked() {
        let dll = Path::new(r"C:\Users\A & B\t\c.dll");
        let text = add_arguments(Path::new(SYSTEM), Path::new(PROGRAMS), dll, &"ab".repeat(32), None).unwrap();
        let order = [
            "mkdir",
            "copy /y /b",
            ">nul) && \"C:\\Windows\\System32\\certutil.exe\" -hashfile",
            "findstr.exe\" /i /x",
            "reg.exe\" add",
            "ThreadingModel",
        ];
        let places: Vec<usize> = order.iter().map(|part| text.rfind(part).unwrap()).collect();
        assert!(places.is_sorted(), "{places:?}");
        // The hash is taken of the copy, where only administrators can write.
        assert!(text.contains(r#"-hashfile "C:\Program Files\Tether Camera\tether-camera-2.dll" SHA256"#));
        assert!(text.contains("/reg:64"));
        // An older one goes last, and only after all went well.
        assert!(
            text.ends_with(r#"& exit 1) & del /f /q "C:\Program Files\Tether Camera\tether-camera-1.dll" & exit 0""#)
        );
    }

    /// An update that fails must not take the camera away that was there.
    #[test]
    fn a_failed_update_goes_back_to_the_older_one() {
        let of = |was| {
            let dll = Path::new("c.dll");
            add_arguments(Path::new(SYSTEM), Path::new(PROGRAMS), dll, &"ab".repeat(32), was).unwrap()
        };
        let back = r#"|| ("C:\Windows\System32\reg.exe" add "HKLM\Software\Classes\CLSID\{A6443FA2-0E27-40CA-82F3-B7F3EFAA21A5}\InprocServer32" /ve /d "C:\Program Files\Tether Camera\tether-camera-1.dll" /f /reg:64 & del /f /q "C:\Program Files\Tether Camera\tether-camera-2.dll""#;
        assert!(of(Some(1)).contains(back) && !of(Some(1)).contains("reg.exe\" delete"));
        for was in [None, Some(VERSION)] {
            assert!(of(was).contains(r#"|| ("C:\Windows\System32\reg.exe" delete "#));
        }
        // Some ways to start a program take no more than 2048 letters.
        assert!(of(Some(1)).len() < 2_000, "{}", of(Some(1)).len());
    }

    #[test]
    fn removal_is_exactly_this() {
        let text = remove_arguments(Path::new(SYSTEM), Path::new(PROGRAMS)).unwrap();
        assert_eq!(
            text,
            concat!(
                r#"/d /s /c ""C:\Windows\System32\reg.exe" delete "HKLM\Software\Classes\CLSID\{A6443FA2-0E27-40CA-82F3-B7F3EFAA21A5}" /f /reg:64"#,
                r#" & del /f /q "C:\Program Files\Tether Camera\tether-camera-1.dll""#,
                r#" & (if exist "C:\Program Files\Tether Camera\tether-camera-1.dll" ("C:\Windows\System32\net.exe" stop FrameServerMonitor /y"#,
                r#" & "C:\Windows\System32\net.exe" stop FrameServer /y & del /f /q "C:\Program Files\Tether Camera\tether-camera-1.dll"))"#,
                r#" & del /f /q "C:\Program Files\Tether Camera\tether-camera-2.dll""#,
                r#" & (if exist "C:\Program Files\Tether Camera\tether-camera-2.dll" ("C:\Windows\System32\net.exe" stop FrameServerMonitor /y"#,
                r#" & "C:\Windows\System32\net.exe" stop FrameServer /y & del /f /q "C:\Program Files\Tether Camera\tether-camera-2.dll"))"#,
                r#" & rmdir "C:\Program Files\Tether Camera" & if exist "C:\Program Files\Tether Camera" (exit 1) else (exit 0)""#,
            )
        );
        assert!(text.len() < 2_000, "{}", text.len());
        for never in ["*", "%", "/s ", "rd ", "del /s"] {
            assert!(!text.trim_start_matches("/d /s /c").contains(never), "{never}");
        }
    }

    #[test]
    fn odd_paths_and_hashes_are_refused() {
        let add =
            |dll: &str, hash: &str| add_arguments(Path::new(SYSTEM), Path::new(PROGRAMS), Path::new(dll), hash, None);
        let good = "0".repeat(64);
        assert!(add("a.dll", &good).is_some());
        for bad in ["", "a\"b", "%TEMP%\\x", "a!b", "a\nb"] {
            assert!(add(bad, &good).is_none(), "{bad:?}");
        }
        for bad in ["", "0", &"g".repeat(64), &"0".repeat(65)] {
            assert!(add("a.dll", bad).is_none(), "{bad:?}");
        }
    }
}
