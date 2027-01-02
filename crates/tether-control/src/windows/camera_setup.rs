//! Putting the camera part in place, taking it away, and looking whether it is there.
//!
//! Looking needs no rights. The other two need administrator rights. Do not count on
//! Windows to ask the person: many PCs are set so that it does not. Whoever calls `add` or
//! `remove` says first what will happen, and goes on only after a clear yes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY,
    RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY,
};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

pub use super::elevate::Error;
use super::elevate::{elevated, system_folder};
use crate::camera_files::{self, FOLDER, KEY, VERSION};

/// Two services of Windows may have to end first, and each may take half a minute.
const PATIENCE: Duration = Duration::from_secs(180);

/// Which version of the camera part is there and registered: [`VERSION`], or an older one that
/// goes on working.
pub fn installed() -> Option<u32> {
    in_place(KEY, &program_files().ok()?)
}

/// Where the file goes, to be shown to the person before.
pub fn file() -> Result<PathBuf, Error> {
    Ok(below(&program_files()?, VERSION))
}

/// Put `dll` in place and register it, also in the place of an older version, which stays in
/// use if that fails. If that very one is there already, nothing is done.
/// `work` is a folder of Tether's own, for the moment between here and the copy.
pub fn add(dll: &[u8], work: &Path) -> Result<(), Error> {
    put(KEY, &program_files()?, dll, work, as_administrator)
}

/// What a removal left.
#[derive(Debug, PartialEq, Eq)]
pub enum Removed {
    All,
    /// The camera is gone, but some program still has the DLL loaded, so its file stays.
    /// It does nothing any more. It goes with the next removal, or is used again by the
    /// next [`add`], once the programs that used the camera are closed.
    FileStays,
}

/// Unregister the camera part and delete its file. It can be asked for again at any time.
pub fn remove() -> Result<Removed, Error> {
    take(KEY, &program_files()?, as_administrator)
}

fn as_administrator(text: &str) -> Result<u32, Error> {
    elevated(&system_folder()?.join("cmd.exe"), text, PATIENCE)
}

/// `run` gets the arguments for `cmd` and gives its exit code.
fn put(
    key: &str,
    programs: &Path,
    dll: &[u8],
    work: &Path,
    run: impl FnOnce(&str) -> Result<u32, Error>,
) -> Result<(), Error> {
    // Of the bytes in memory, not of a file.
    let wanted = sha256(dll)?;
    // Doing it again could only break it: a file that is loaded cannot be written, and what
    // fails is undone.
    if complete(key, programs, &wanted) {
        return Ok(());
    }
    let source = work.join("camera-part.dll");
    let written = || -> std::io::Result<()> {
        // What a crash may have left; then a new file, never one someone else made.
        let _ = fs::remove_file(&source);
        fs::File::create_new(&source)?.write_all(dll)
    };
    let done = written().map_err(|_| Error::Failed).and_then(|()| {
        let text = camera_files::add_arguments(&system_folder()?, programs, &source, &wanted, in_place(key, programs));
        run(&text.ok_or(Error::Failed)?)
    });
    let _ = fs::remove_file(&source);
    match done {
        Err(Error::Refused) => Err(Error::Refused),
        // Failed: also when the wait for it ended too early. What is there decides.
        Ok(0) | Err(Error::Failed) if complete(key, programs, &wanted) => {
            log::info!("camera: part added");
            Ok(())
        }
        other => {
            log::warn!("camera: part not added, {other:?}");
            Err(Error::Failed)
        }
    }
}

fn take(key: &str, programs: &Path, run: impl FnOnce(&str) -> Result<u32, Error>) -> Result<Removed, Error> {
    let files = || (1..=VERSION).any(|version| below(programs, version).exists());
    if !has_key(key) && !programs.join(FOLDER).exists() {
        return Ok(Removed::All);
    }
    let text = camera_files::remove_arguments(&system_folder()?, programs).ok_or(Error::Failed)?;
    let done = run(&text);
    if done == Err(Error::Refused) {
        return Err(Error::Refused);
    }
    // What is there decides, whatever the commands say.
    match (has_key(key), files()) {
        (true, _) => {
            log::warn!("camera: part not removed, {done:?}");
            Err(Error::Failed)
        }
        (false, true) => {
            log::info!("camera: part removed, its file is still in use");
            Ok(Removed::FileStays)
        }
        (false, false) => {
            log::info!("camera: part removed");
            Ok(Removed::All)
        }
    }
}

fn below(programs: &Path, version: u32) -> PathBuf {
    programs.join(FOLDER).join(camera_files::file(version))
}

fn in_place(key: &str, programs: &Path) -> Option<u32> {
    let of_the_dll = format!(r"{key}\InprocServer32");
    let found = text(&of_the_dll, "").filter(|_| text(&of_the_dll, "ThreadingModel").as_deref() == Some("Both"))?;
    (1..=VERSION).find(|version| {
        let file = below(programs, *version);
        found.eq_ignore_ascii_case(&file.to_string_lossy()) && file.is_file()
    })
}

/// In place, and the file is the very one with this hash.
fn complete(key: &str, programs: &Path, sha: &str) -> bool {
    in_place(key, programs) == Some(VERSION)
        && fs::read(below(programs, VERSION)).is_ok_and(|bytes| sha256(&bytes).as_deref() == Ok(sha))
}

/// From Windows itself, never from the environment, which other programs can change.
fn program_files() -> Result<PathBuf, Error> {
    // SAFETY: Windows gives a text of its own, freed after the copy.
    unsafe {
        let path: PWSTR = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).map_err(|e| {
            log::warn!("camera: no folder for programs, windows code {:#x}", e.code().0);
            Error::Failed
        })?;
        let copy = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        copy.map(PathBuf::from).map_err(|_| Error::Failed)
    }
}

fn sha256(bytes: &[u8]) -> Result<String, Error> {
    let mut hash = [0; 32];
    // SAFETY: reads `bytes` and fills `hash`.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) }.ok().map_err(|_| Error::Failed)?;
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

fn root(key: &str) -> Option<(HKEY, HSTRING)> {
    let (root, key) = key.split_once('\\')?;
    let root = match root {
        "HKLM" => HKEY_LOCAL_MACHINE,
        "HKCU" => HKEY_CURRENT_USER,
        _ => return None,
    };
    Some((root, HSTRING::from(key)))
}

/// Is this key there at all, with or without values? One that cannot be read is there.
fn has_key(key: &str) -> bool {
    let Some((root, key)) = root(key) else { return false };
    let mut open = HKEY::default();
    // SAFETY: a key that was opened is closed at once.
    unsafe {
        let result = RegOpenKeyExW(root, &key, None, KEY_READ | KEY_WOW64_64KEY, &mut open);
        if result.is_ok() {
            let _ = RegCloseKey(open);
        }
        result != ERROR_FILE_NOT_FOUND && result != ERROR_PATH_NOT_FOUND
    }
}

/// A text value from the 64-bit part of the registry.
fn text(key: &str, name: &str) -> Option<String> {
    let (root, key) = root(key)?;
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: fills the given buffer and says how much of it.
    let found = unsafe {
        RegGetValueW(
            root,
            &key,
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    found.ok().ok()?;
    // The size counts the 0 at the end.
    let length = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buffer[..length]))
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use super::*;

    #[test]
    fn the_hash_is_a_sha256() {
        for bytes in [&b""[..], b"abc", &[7; 100_000]] {
            let wanted = <sha2::Sha256 as sha2::Digest>::digest(bytes);
            let wanted: String = wanted.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(sha256(bytes).unwrap(), wanted);
        }
    }

    /// The elevated text, without rights: in a temporary folder and a key of the test.
    struct Trial {
        folder: tempfile::TempDir,
        key: String,
    }

    impl Trial {
        fn new() -> Self {
            let folder = tempfile::Builder::new().prefix("tether & camera ").tempdir().unwrap();
            let number = folder.path().to_string_lossy().chars().rev().take(6).collect::<String>();
            let key = format!(r"HKCU\Software\app.tether.pc.test\{}-{number}", std::process::id());
            Self { folder, key }
        }

        /// In the place of `elevated`.
        fn run(&self, text: &str) -> u32 {
            // Only where this test may write.
            let text = text.replace(KEY, &self.key);
            // And no service is stopped: another small program of Windows in the place of `net`.
            let text = text.replace("net.exe", "where.exe");
            assert!(!text.contains("HKLM") && !text.contains("Program Files"), "{text}");
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let system = system_folder().unwrap();
            let mut cmd = Command::new(system.join("cmd.exe"));
            cmd.raw_arg(text).creation_flags(CREATE_NO_WINDOW).output().unwrap().status.code().unwrap() as u32
        }

        fn add(&self, source: &Path, hash: &str) -> u32 {
            let system = system_folder().unwrap();
            self.run(&camera_files::add_arguments(&system, self.folder.path(), source, hash, None).unwrap())
        }

        /// All that `add` does, with a program that runs in the place of `cmd` as administrator.
        fn add_with(&self, dll: &[u8], run: impl FnOnce(&str) -> Result<u32, Error>) -> Result<(), Error> {
            put(&self.key, self.folder.path(), dll, self.folder.path(), run)
        }

        fn remove_with(&self, run: impl FnOnce(&str) -> Result<u32, Error>) -> Result<Removed, Error> {
            take(&self.key, self.folder.path(), run)
        }

        fn remove(&self) -> Result<Removed, Error> {
            self.remove_with(|text| Ok(self.run(text)))
        }

        fn file(&self) -> PathBuf {
            self.folder.path().join(FOLDER).join("tether-camera-2.dll")
        }

        /// As 0.19.0 has put version 1 in place.
        fn first_version(&self) -> PathBuf {
            let file = self.file().with_file_name("tether-camera-1.dll");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "the first one").unwrap();
            let key = windows_registry::CURRENT_USER.create(self.key.trim_start_matches(r"HKCU\")).unwrap();
            key.set_string("", "Tether phone camera").unwrap();
            let of_the_dll = key.create("InprocServer32").unwrap();
            of_the_dll.set_string("", file.to_str().unwrap()).unwrap();
            of_the_dll.set_string("ThreadingModel", "Both").unwrap();
            file
        }

        /// As a program that has the DLL loaded.
        fn hold(&self) -> fs::File {
            fs::OpenOptions::new().read(true).share_mode(1).open(self.file()).unwrap()
        }

        fn in_place(&self) -> bool {
            in_place(&self.key, self.folder.path()) == Some(VERSION)
        }

        fn nothing_left(&self) -> bool {
            !has_key(&self.key) && !self.folder.path().join(FOLDER).exists()
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let user = windows_registry::CURRENT_USER;
            let _ = user.remove_tree(self.key.trim_start_matches(r"HKCU\"));
            // Goes only when no other test has a key in it.
            unsafe {
                let parent = HSTRING::from(r"Software\app.tether.pc.test");
                let _ = windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, &parent);
            }
        }
    }

    #[test]
    fn the_elevated_text_works_in_a_folder_of_ours() {
        let trial = Trial::new();
        let source = trial.folder.path().join("a & (b) ^ c.dll");
        let bytes = b"not really a DLL".repeat(1000);
        fs::write(&source, &bytes).unwrap();
        let hash = sha256(&bytes).unwrap();
        assert!(!trial.in_place());

        // Twice: an update over itself.
        for _ in 0..2 {
            assert_eq!(trial.add(&source, &hash), 0);
            assert!(trial.in_place());
        }
        let file = trial.file();
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert_eq!(text(&trial.key, "").as_deref(), Some("Tether phone camera"));
        assert_eq!(text(&format!(r"{}\InprocServer32", trial.key), "ThreadingModel").as_deref(), Some("Both"));

        // Someone else's file is not ours to delete, and no reason to say that ours stayed.
        let foreign = file.with_file_name("foreign.txt");
        fs::write(&foreign, "x").unwrap();
        assert_eq!(trial.remove(), Ok(Removed::All));
        assert!(!trial.in_place() && !file.exists() && !has_key(&trial.key));
        assert!(foreign.exists());

        fs::remove_file(&foreign).unwrap();
        assert_eq!(trial.remove(), Ok(Removed::All));
        assert!(trial.nothing_left());
        // With nothing there any more no rights are asked for.
        assert_eq!(trial.remove_with(|_| panic!("nothing is to be run")), Ok(Removed::All));
    }

    /// A DLL that some program still has loaded cannot be deleted. The camera is gone all the
    /// same, the answer says that a file stays, and the next removal or adding finishes it.
    #[test]
    fn a_file_in_use_stays_and_goes_the_next_time() {
        let trial = Trial::new();
        trial.add_with(b"x", |text| Ok(trial.run(text))).unwrap();
        let held = trial.hold();
        assert_eq!(trial.remove(), Ok(Removed::FileStays));
        assert!(!trial.in_place() && trial.file().exists() && !has_key(&trial.key));
        // Still held: the camera can be put back all the same, with the file as it is.
        trial.add_with(b"x", |text| Ok(trial.run(text))).unwrap();
        assert!(trial.in_place());
        assert_eq!(trial.remove(), Ok(Removed::FileStays));
        // Another DLL cannot take its place; that is said, and nothing is registered.
        assert_eq!(trial.add_with(b"y", |text| Ok(trial.run(text))), Err(Error::Failed));
        assert!(!trial.in_place() && !has_key(&trial.key));
        drop(held);
        assert_eq!(trial.remove(), Ok(Removed::All));
        assert!(trial.nothing_left());
    }

    /// Adding what is there already asks for no rights and cannot break it.
    #[test]
    fn a_good_one_is_left_alone() {
        let trial = Trial::new();
        trial.add_with(b"x", |text| Ok(trial.run(text))).unwrap();
        let _held = trial.hold();
        assert_eq!(trial.add_with(b"x", |_| panic!("nothing is to be run")), Ok(()));
        assert!(trial.in_place());
        drop(_held);
        // But not one that someone changed, or that lost a part of its registration.
        fs::write(trial.file(), "z").unwrap();
        trial.add_with(b"x", |text| Ok(trial.run(text))).unwrap();
        assert_eq!(fs::read(trial.file()).unwrap(), b"x");
    }

    /// The first version stays as it is until the person wants the new one.
    #[test]
    fn a_new_version_takes_the_place_of_the_first() {
        let trial = Trial::new();
        let first = trial.first_version();
        let version = || in_place(&trial.key, trial.folder.path());
        assert_eq!(version(), Some(1));
        // The person says no, a copy goes wrong, or registering does: the first one is there as before.
        let broken_copy = |text: &str| Ok(trial.run(&text.replace("copy /y /b", "where /q")));
        let half_registered = |text: &str| Ok(trial.run(&text.replace("/v ThreadingModel", "/v ThreadingModel /x")));
        assert_eq!(trial.add_with(b"new", |_| Err(Error::Refused)), Err(Error::Refused));
        assert_eq!(version(), Some(1));
        assert_eq!(trial.add_with(b"new", broken_copy), Err(Error::Failed));
        assert_eq!(version(), Some(1));
        assert_eq!(trial.add_with(b"new", half_registered), Err(Error::Failed));
        assert_eq!((version(), fs::read(&first).unwrap()), (Some(1), b"the first one".to_vec()));
        assert!(!trial.file().exists());

        // Windows still has the first one loaded: it is not used any more, and goes with the rest.
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&first).unwrap();
        assert_eq!(trial.add_with(b"new", |text| Ok(trial.run(text))), Ok(()));
        assert_eq!((version(), fs::read(trial.file()).unwrap()), (Some(2), b"new".to_vec()));
        assert!(first.exists());
        assert_eq!(trial.remove(), Ok(Removed::FileStays));
        assert!(!trial.file().exists() && version().is_none());
        drop(held);
        assert_eq!(trial.remove(), Ok(Removed::All));
        assert!(trial.nothing_left());

        // Not loaded: it goes with the update.
        let first = trial.first_version();
        assert_eq!(trial.add_with(b"new", |text| Ok(trial.run(text))), Ok(()));
        assert!(version() == Some(2) && !first.exists());
        assert_eq!(trial.remove(), Ok(Removed::All));
        assert!(trial.nothing_left());
    }

    #[test]
    fn the_first_version_alone_is_taken_away_too() {
        let trial = Trial::new();
        trial.first_version();
        assert_eq!(trial.remove(), Ok(Removed::All));
        assert!(trial.nothing_left());
    }

    /// The answer is what is really there, not only what the commands say.
    #[test]
    fn the_answer_is_looked_up() {
        let trial = Trial::new();
        // It ran, but the wait for it ended too early.
        let late = |text: &str| {
            trial.run(text);
            Err(Error::Failed)
        };
        assert_eq!(trial.add_with(b"x", late), Ok(()));
        // The person said no: nothing changed.
        assert_eq!(trial.remove_with(|_| Err(Error::Refused)), Err(Error::Refused));
        assert!(trial.in_place());
        // The file went, the key did not, and the commands are content.
        let no_key = |text: &str| Ok(trial.run(&text.replace("reg.exe", "where.exe")));
        assert_eq!(trial.remove_with(no_key), Err(Error::Failed));
        assert!(!trial.file().exists() && has_key(&trial.key));
        assert_eq!(trial.remove_with(late), Ok(Removed::All));
        assert_eq!(trial.add_with(b"x", |_| Ok(0)), Err(Error::Failed));
        assert!(trial.nothing_left());
    }

    #[test]
    fn a_swapped_source_leaves_nothing_behind() {
        let trial = Trial::new();
        let source = trial.folder.path().join("c.dll");
        fs::write(&source, "swapped while Windows asked").unwrap();
        assert_eq!(trial.add(&source, &sha256(b"what Tether wrote").unwrap()), 1);
        assert!(trial.nothing_left());
        // The same without a source at all.
        fs::remove_file(&source).unwrap();
        assert_eq!(trial.add(&source, &sha256(b"what Tether wrote").unwrap()), 1);
        assert!(trial.nothing_left());
    }
}
