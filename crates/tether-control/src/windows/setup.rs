//! Getting the driver PawnIO from its maker, when the person presses the button for it. The
//! order of things is in [`crate::heat::DriverInstall`].
//!
//! One version from one address, and nothing else: what is started with administrator rights is
//! byte for byte the file that was looked at when this was written. It is downloaded over HTTPS
//! into a new folder. The file can be written only through the handle that made it; the folder
//! then takes no other file, so that none can lie beside it which the installer would load. From
//! the checks until the installer has ended it is held open so that nobody can change, replace
//! or move it.

use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{GENERIC_WRITE, HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES,
    WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
    WTD_DISABLE_MD2_MD4, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::Security::{SetFileSecurityW, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, GetFinalPathNameByHandleW, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, FILE_NAME_NORMALIZED,
    FILE_SHARE_NONE, FILE_SHARE_READ,
};

use super::{firewall, pipe};
use crate::heat::{FetchNo, Setup, Shop, StartNo, Step};

/// PawnIO 2.2.0, from the maker's own release. Another version needs another Tether.
const ADDRESS: &str = "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe";
const LENGTH: u64 = 3_410_960;
const SHA256: &str = "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032";
/// The certificate of the maker (CN=namazso.eu) that it is signed with, by its SHA-256.
const SIGNER: &str = "8166cb6a0b4d058ecf5e499193e3ee74f1da7b3aaa6fde89ca2111e61f0af792";

const INSTALL: &str = "-install -silent";
const REMOVE: &str = "-uninstall -silent";
/// It ends within seconds. Windows' question is not part of this.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// For the whole download, and for each step of it.
const DOWNLOAD: Duration = Duration::from_secs(120);
const ONE_STEP: i32 = 15_000;
const REDIRECTS: usize = 5;

const FOLDER: &str = "driver-";
const FILE: &str = "PawnIO_setup.exe";

/// The maker's download.
pub struct Maker(PathBuf);

impl Maker {
    /// Puts what it downloads into a new folder in this one of Tether's own.
    pub fn new(folder: &Path) -> Self {
        // Left behind when Tether or the PC ended meanwhile.
        sweep(folder);
        Self(folder.into())
    }
}

impl Shop for Maker {
    fn fetch(&self) -> Result<Box<dyn Setup>, FetchNo> {
        sweep(&self.0);
        let held = hold(&self.0, download)?;
        if !is_the_one(&held.file) {
            log::warn!("driver: not the file that was expected");
            return Err(FetchNo::Wrong);
        }
        match signer(&held.file, &held.path) {
            Some(by) if by == SIGNER => Ok(Box::new(held)),
            other => {
                log::warn!("driver: signed by somebody else, or not at all ({})", other.is_some());
                Err(FetchNo::Wrong)
            }
        }
    }
}

// On the disk.

/// The file, open so that everybody may read it and nobody may change it, and its folder. Both
/// go when this is dropped.
struct Held {
    file: File,
    path: PathBuf,
    _folder: Folder,
}

impl Setup for Held {
    fn run(&self, step: Step) -> Result<u32, StartNo> {
        let arguments = if step == Step::Install { INSTALL } else { REMOVE };
        firewall::elevated(&self.path, arguments, PATIENCE).map_err(|e| match e {
            firewall::Error::Refused => StartNo::Refused,
            firewall::Error::Failed => StartNo::Failed,
        })
    }
}

/// Dropped after the file in it is closed.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// Only what Tether puts there, and nothing that lies deeper.
fn remove(folder: &Path) {
    let _ = std::fs::remove_file(folder.join(FILE));
    let _ = std::fs::remove_dir(folder);
}

fn sweep(base: &Path) {
    let Ok(all) = std::fs::read_dir(base) else { return };
    for one in all.flatten() {
        let name = one.file_name();
        let digits = name.to_str().and_then(|n| n.strip_prefix(FOLDER));
        let ours = digits.is_some_and(|d| d.len() == 32 && d.bytes().all(|b| b.is_ascii_hexdigit()));
        if ours && one.file_type().is_ok_and(|t| t.is_dir()) {
            remove(&one.path());
        }
    }
}

/// Everything for Windows and administrators, and for the person at first everything too.
const OPEN: &str = "FA";
/// Then: read, start and remove. Not write, not add a file, and not change these rights, for the
/// owner either (`OW`).
const SEALED: &str = "0x1300a9";

fn rights(person: &str) -> windows::core::Result<String> {
    let me = pipe::account()?;
    Ok(format!("O:{me}D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;{person};;;{me})(A;;{person};;;OW)"))
}

/// Have the file written into a new folder, and keep both from everybody.
fn hold(base: &Path, write: impl FnOnce(&mut File) -> Result<(), FetchNo>) -> Result<Held, FetchNo> {
    let failed = |e: windows::core::Error| {
        log::warn!("driver: no place for the download, windows code {:#x}", e.code().0);
        FetchNo::Failed
    };
    let _ = std::fs::create_dir_all(base);
    let folder = base.join(format!("{FOLDER}{}", pipe::random()));
    let name = HSTRING::from(folder.as_os_str());
    // SAFETY: the name and the rights live until each call returns.
    pipe::with_rights(&rights(OPEN).map_err(failed)?, |r| unsafe { CreateDirectoryW(&name, Some(r)) })
        .and_then(|made| made)
        .map_err(failed)?;
    let folder = Folder(folder);
    let path = folder.0.join(FILE);
    let file = HSTRING::from(path.as_os_str());
    let sealed = rights(SEALED).map_err(failed)?;
    let mut new = pipe::with_rights(&sealed, |r| unsafe {
        // The only handle that can ever write to it.
        CreateFileW(&file, GENERIC_WRITE.0, FILE_SHARE_NONE, Some(r), CREATE_NEW, FILE_ATTRIBUTE_NORMAL, None)
    })
    .and_then(|made| made)
    // SAFETY: it is ours.
    .map(|made| File::from(unsafe { pipe::own(made) }))
    .map_err(failed)?;
    pipe::with_rights(&sealed, |r| unsafe {
        SetFileSecurityW(&name, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR(r.lpSecurityDescriptor)).ok()
    })
    .and_then(|set| set)
    .map_err(failed)?;
    // Nothing was put there before that.
    let inside = std::fs::read_dir(&folder.0).map(|all| all.count()).map_err(|_| FetchNo::Failed)?;
    if inside != 1 {
        log::warn!("driver: something else is in the new folder");
        return Err(FetchNo::Failed);
    }
    write(&mut new)?;
    new.sync_all().map_err(|_| FetchNo::Failed)?;
    drop(new);
    let read = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&path);
    let file = read.map_err(|_| FetchNo::Failed)?;
    // Where it really is: that is what is started. While it is open nobody can move it, nor any
    // folder on the way to it.
    let path = real_path(&file).ok_or(FetchNo::Failed)?;
    Ok(Held { file, path, _folder: folder })
}

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

/// `None` also for one on another PC.
fn real_path(file: &File) -> Option<PathBuf> {
    let mut room = vec![0u16; 32 * 1024];
    // SAFETY: the file is open and the room is as long as said.
    let length = unsafe { GetFinalPathNameByHandleW(handle(file), &mut room, FILE_NAME_NORMALIZED) } as usize;
    let path = String::from_utf16(room.get(..length).filter(|p| !p.is_empty())?).ok()?;
    let path = path.strip_prefix(r"\\?\")?;
    (path.as_bytes().get(1) == Some(&b':')).then(|| path.into())
}

// The checks.

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every byte is as it was in the file that was looked at.
fn is_the_one(file: &File) -> bool {
    is(file, LENGTH, SHA256)
}

fn is(mut file: &File, length: u64, sum: &str) -> bool {
    if !file.metadata().is_ok_and(|m| m.len() == length) || file.seek(SeekFrom::Start(0)).is_err() {
        return false;
    }
    let (mut hash, mut room) = (Sha256::new(), vec![0u8; 64 * 1024]);
    loop {
        match file.read(&mut room) {
            Ok(0) => return hex(&hash.finalize()) == sum,
            Ok(n) => hash.update(&room[..n]),
            Err(_) => return false,
        }
    }
}

/// Whose signature is in the file, by the certificate's SHA-256. `None`: Windows does not take
/// the signature, or there is none. Shows nothing. Whether the certificate was withdrawn since is
/// not asked: the bytes are known already, and the answer would need one more server.
fn signer(file: &File, path: &Path) -> Option<String> {
    let path = HSTRING::from(path.as_os_str());
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: handle(file),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        pwszURLReference: PWSTR::null(),
        dwProvFlags: WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let nobody = HWND(INVALID_HANDLE_VALUE.0);
    // SAFETY: all of it lives until the second call, which frees what the first one kept. What
    // is read in between is Windows' own, and each step is looked at before it is followed.
    unsafe {
        let place = (&raw mut data).cast::<c_void>();
        let valid = WinVerifyTrust(nobody, &mut action, place) == 0;
        let certificate = || {
            let all = WTHelperProvDataFromStateData(data.hWVTStateData);
            let signer = (!all.is_null()).then(|| WTHelperGetProvSignerFromChain(all, 0, false, 0))?;
            let first = (!signer.is_null()).then(|| WTHelperGetProvCertFromChain(signer, 0))?.as_ref()?;
            let context = first.pCert.as_ref()?;
            let bytes = std::slice::from_raw_parts(context.pbCertEncoded, context.cbCertEncoded as usize);
            Some(hex(&Sha256::digest(bytes)))
        };
        let by = if valid { certificate() } else { None };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(nobody, &mut action, (&raw mut data).cast::<c_void>());
        by
    }
}

// Over the net.

/// Where a file is: only over HTTPS, and only on GitHub's own servers. The name of the server
/// and the rest.
fn place(address: &str) -> Option<(&str, &str)> {
    let rest = address.strip_prefix("https://")?;
    let (server, path) = rest.split_at(rest.find('/')?);
    let plain = server.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'));
    let theirs = server == "github.com" || server.ends_with(".githubusercontent.com");
    let sound = path.bytes().all(|b| b.is_ascii_graphic());
    (plain && theirs && sound).then_some((server, path))
}

enum Answer<B> {
    /// The file: what reads the next piece of it.
    File(B),
    Elsewhere(String),
}

/// Follow it from server to server, and write what comes at the end. Never more than there is to
/// come, and never for longer than `time`.
fn follow<B: FnMut(&mut [u8]) -> Option<usize>>(
    mut get: impl FnMut(&str, &str) -> Option<Answer<B>>,
    to: &mut impl Write,
    length: u64,
    time: Duration,
) -> Result<(), FetchNo> {
    let start = Instant::now();
    let mut address = ADDRESS.to_string();
    for _ in 0..=REDIRECTS {
        let (server, path) = place(&address).ok_or(FetchNo::Wrong)?;
        let mut body = match get(server, path).ok_or(FetchNo::Offline)? {
            Answer::Elsewhere(next) => {
                address = next;
                continue;
            }
            Answer::File(body) => body,
        };
        let (mut room, mut left) = (vec![0u8; 64 * 1024], length);
        loop {
            if start.elapsed() > time {
                return Err(FetchNo::Offline);
            }
            let n = body(&mut room).ok_or(FetchNo::Offline)?;
            if n == 0 {
                // Cut off on the way.
                return if left == 0 { Ok(()) } else { Err(FetchNo::Offline) };
            }
            left = left.checked_sub(n as u64).ok_or(FetchNo::Wrong)?;
            to.write_all(&room[..n]).map_err(|_| FetchNo::Failed)?;
        }
    }
    Err(FetchNo::Wrong)
}

struct Net(*mut c_void);

impl Net {
    fn some(handle: *mut c_void) -> Option<Net> {
        (!handle.is_null()).then_some(Net(handle))
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        // SAFETY: opened once, and closed here.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn download(to: &mut File) -> Result<(), FetchNo> {
    // SAFETY: a new session.
    let session = unsafe { WinHttpOpen(w!("Tether"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0) };
    let session = Net::some(session).ok_or(FetchNo::Offline)?;
    // SAFETY: the session is open.
    unsafe { WinHttpSetTimeouts(session.0, ONE_STEP, ONE_STEP, ONE_STEP, ONE_STEP) }.map_err(|_| FetchNo::Offline)?;
    let done = follow(|server, path| ask(&session, server, path), to, LENGTH, DOWNLOAD);
    if let Err(no) = done {
        log::warn!("driver: not downloaded: {no:?}");
    }
    done
}

/// One question. Windows checks the server's certificate, and refuses what is not right.
fn ask<'a>(
    session: &'a Net,
    server: &str,
    path: &str,
) -> Option<Answer<impl FnMut(&mut [u8]) -> Option<usize> + use<'a>>> {
    let (server, path) = (HSTRING::from(server), HSTRING::from(path));
    // SAFETY: each handle is open while it is used, the text lives until each call returns, and
    // every buffer is as long as said.
    unsafe {
        let connection = Net::some(WinHttpConnect(session.0, &server, 443, 0))?;
        let request =
            WinHttpOpenRequest(connection.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE);
        let request = Net::some(request)?;
        let off = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off.to_ne_bytes())).ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut size) = (0u32, 4u32);
        let number = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let place = Some((&raw mut status).cast::<c_void>());
        WinHttpQueryHeaders(request.0, number, None, place, &mut size, std::ptr::null_mut()).ok()?;
        match status {
            200 => {
                let mut open = (request, connection);
                Some(Answer::File(move |room: &mut [u8]| {
                    let mut count = 0;
                    let request = &mut open.0;
                    WinHttpReadData(request.0, room.as_mut_ptr().cast(), room.len() as u32, &mut count).ok()?;
                    Some(count as usize)
                }))
            }
            301 | 302 | 303 | 307 | 308 => {
                // GitHub's are long: they carry a signature.
                let mut room = vec![0u16; 8 * 1024];
                let mut size = size_of_val(room.as_slice()) as u32;
                let place = Some(room.as_mut_ptr().cast::<c_void>());
                let none = std::ptr::null_mut();
                WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, None, place, &mut size, none).ok()?;
                String::from_utf16(room.get(..size as usize / 2)?).ok().map(Answer::Elsewhere)
            }
            other => {
                log::warn!("driver: the server answered {other}");
                None
            }
        }
    }
}

/// Nothing here goes to the net or starts anything.
#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_SUM: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn hello(to: &mut File) -> Result<(), FetchNo> {
        to.write_all(b"hello").map_err(|_| FetchNo::Failed)
    }

    /// The tests may themselves run with administrator rights, which nothing is kept from.
    fn ordinary() -> bool {
        use windows::Win32::System::SystemServices::SECURITY_MANDATORY_HIGH_RID;
        super::super::input::own_integrity().is_some_and(|l| l < SECURITY_MANDATORY_HIGH_RID as u32)
    }

    fn entries(folder: &Path) -> usize {
        std::fs::read_dir(folder).unwrap().count()
    }

    #[test]
    fn while_it_is_held_nobody_can_change_replace_or_move_it_and_then_it_is_gone() {
        let base = tempfile::tempdir().unwrap();
        let held = hold(base.path(), hello).unwrap();
        assert!(is(&held.file, 5, HELLO_SUM));
        let folder = held.path.parent().unwrap().to_path_buf();
        let other = base.path().join("other.exe");
        std::fs::write(&other, b"other").unwrap();
        let open = |f: &mut std::fs::OpenOptions| f.open(&held.path);
        assert!(open(std::fs::OpenOptions::new().write(true)).is_err());
        assert!(open(std::fs::OpenOptions::new().append(true)).is_err());
        assert!(std::fs::rename(&other, &held.path).is_err() && std::fs::copy(&other, &held.path).is_err());
        assert!(std::fs::remove_file(&held.path).is_err());
        assert!(std::fs::rename(&held.path, folder.join("x")).is_err());
        assert!(std::fs::rename(&folder, base.path().join("moved")).is_err());
        assert!(std::fs::rename(base.path(), base.path().with_extension("moved")).is_err());
        // Everybody may read it, as Windows does to start it.
        assert_eq!(std::fs::read(&held.path).unwrap(), b"hello");
        drop(held);
        assert!(!folder.exists());
        assert_eq!(entries(base.path()), 1);
    }

    #[test]
    fn nothing_can_be_put_beside_it_nor_its_rights_changed_even_by_its_owner() {
        if !ordinary() {
            return;
        }
        let base = tempfile::tempdir().unwrap();
        let mut writes = None;
        let held = hold(base.path(), |file| {
            // While it still comes: the file and the folder are closed to all others already.
            let folder = std::fs::read_dir(base.path()).unwrap().next().unwrap().unwrap().path();
            writes = Some(std::fs::write(folder.join("version.dll"), b"x").is_err());
            hello(file)
        })
        .unwrap();
        assert_eq!(writes, Some(true));
        let folder = held.path.parent().unwrap();
        for name in ["version.dll", "PawnIO_setup.exe.local", "PawnIO_setup.exe.manifest"] {
            assert!(std::fs::write(folder.join(name), b"x").is_err(), "{name}");
        }
        assert!(std::fs::create_dir(folder.join("x")).is_err());
        for path in [folder, &held.path] {
            let name = HSTRING::from(path.as_os_str());
            let set = pipe::with_rights(&rights(OPEN).unwrap(), |r| unsafe {
                SetFileSecurityW(&name, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR(r.lpSecurityDescriptor)).ok()
            });
            assert!(set.unwrap().is_err(), "{path:?}");
        }
    }

    /// With the rights of the test, and one of Windows' own small programs.
    #[test]
    fn windows_can_start_it_while_it_is_held() {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let base = tempfile::tempdir().unwrap();
        let whoami = std::fs::read(r"C:\Windows\System32\whoami.exe").unwrap();
        let held = hold(base.path(), |file| file.write_all(&whoami).map_err(|_| FetchNo::Failed)).unwrap();
        let mut program = std::process::Command::new(&held.path);
        let end = program.creation_flags(NO_WINDOW).output().unwrap();
        assert!(end.status.success() && !end.stdout.is_empty());
    }

    #[test]
    fn a_download_that_fails_leaves_nothing_behind() {
        let base = tempfile::tempdir().unwrap();
        for no in [FetchNo::Offline, FetchNo::Wrong] {
            let end = hold(base.path(), |file| {
                hello(file).unwrap();
                Err(no)
            });
            assert_eq!(end.err(), Some(no));
            assert_eq!(entries(base.path()), 0);
        }
    }

    #[test]
    fn what_was_left_behind_is_removed_and_nothing_else() {
        let base = tempfile::tempdir().unwrap();
        let left = base.path().join(format!("{FOLDER}{}", pipe::random()));
        std::fs::create_dir(&left).unwrap();
        std::fs::write(left.join(FILE), b"x").unwrap();
        // Not Tether's names, and one with something in it that Tether did not put there.
        let others = ["driver-", "driver-mine", "clipboard"].map(|n| base.path().join(n));
        let filled = base.path().join(format!("{FOLDER}{}", pipe::random()));
        for folder in others.iter().chain([&filled]) {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("notes"), b"x").unwrap();
        }
        Maker::new(base.path());
        assert!(!left.exists());
        assert!(others.iter().chain([&filled]).all(|f| f.join("notes").exists()));
        Maker::new(&base.path().join("not there"));
    }

    #[test]
    fn only_the_very_same_bytes_are_taken() {
        let base = tempfile::tempdir().unwrap();
        let held = hold(base.path(), hello).unwrap();
        assert!(is(&held.file, 5, HELLO_SUM) && is(&held.file, 5, HELLO_SUM), "and it can be read again");
        assert!(!is(&held.file, 4, HELLO_SUM) && !is(&held.file, 5, SHA256));
        assert!(!is_the_one(&held.file));
        assert_eq!((SHA256.len(), SIGNER.len()), (64, 64));
    }

    #[test]
    fn a_file_without_a_signature_or_with_another_one_is_not_the_makers() {
        let base = tempfile::tempdir().unwrap();
        let held = hold(base.path(), hello).unwrap();
        assert_eq!(signer(&held.file, &held.path), None);
        // This program itself: signed by nobody.
        let me = std::env::current_exe().unwrap();
        assert_eq!(signer(&File::open(&me).unwrap(), &me), None);
        // One of Windows' own, which has its signature inside: a good one, and not the maker's.
        let theirs = Path::new(r"C:\Windows\explorer.exe");
        let by = signer(&File::open(theirs).unwrap(), theirs).expect("Windows takes its own signature");
        assert!(by.len() == 64 && by != SIGNER);
    }

    /// With the installer that was looked at: `TETHER_DRIVER_SETUP=<path> cargo test
    /// -p tether-control --lib -- --ignored the_installer_that_was_looked_at`. Only reads it.
    #[test]
    #[ignore = "needs a copy of the driver's installer"]
    fn the_installer_that_was_looked_at_passes_and_one_other_byte_does_not() {
        let path = PathBuf::from(std::env::var_os("TETHER_DRIVER_SETUP").unwrap());
        let mut bytes = std::fs::read(&path).unwrap();
        let base = tempfile::tempdir().unwrap();
        let put = |bytes: &[u8]| {
            hold(base.path(), |to| {
                let get = |_: &str, _: &str| {
                    let mut rest = bytes;
                    Some(Answer::File(move |room: &mut [u8]| Some(rest.read(room).unwrap())))
                };
                follow(get, to, LENGTH, DOWNLOAD)
            })
            .unwrap()
        };
        let held = put(&bytes);
        assert!(is_the_one(&held.file));
        assert_eq!(signer(&held.file, &held.path).as_deref(), Some(SIGNER));
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        let held = put(&bytes);
        assert!(!is_the_one(&held.file));
        assert_eq!(signer(&held.file, &held.path), None);
    }

    /// Gets the real one over the net, checks it, and removes it again. Starts nothing.
    #[test]
    #[ignore = "downloads the driver's installer"]
    fn the_real_download_is_the_installer_that_was_looked_at() {
        let base = tempfile::tempdir().unwrap();
        let start = Instant::now();
        assert!(Maker::new(base.path()).fetch().is_ok());
        println!("fetched and checked in {:?}", start.elapsed());
        assert_eq!(entries(base.path()), 0);
    }

    #[test]
    fn only_https_and_only_githubs_servers() {
        assert_eq!(place(ADDRESS).unwrap().0, "github.com");
        assert_eq!(place("https://release-assets.githubusercontent.com/a?b=c%2F").unwrap().1, "/a?b=c%2F");
        for bad in [
            "",
            "http://github.com/x",
            "HTTPS://github.com/x",
            "//github.com/x",
            "/namazso/x",
            "https://github.com",
            "https://github.com.example.com/x",
            "https://notgithub.com/x",
            "https://githubusercontent.com.example/x",
            "https://evilgithubusercontent.com/x",
            "https://github.com:444/x",
            "https://github.com@example.com/x",
            "https://me@github.com/x",
            "https://example.com/github.com/x",
            "https://example.com\\.githubusercontent.com/x",
            "https://github.com/x\r\nHost: y",
            "https://github.com/x y",
        ] {
            assert_eq!(place(bad), None, "{bad}");
        }
    }

    type Body = Box<dyn FnMut(&mut [u8]) -> Option<usize>>;

    /// Pieces of these lengths, then the end; `None`: the line breaks.
    fn body(pieces: &[Option<usize>]) -> Answer<Body> {
        let mut pieces = Vec::from(pieces).into_iter();
        Answer::File(Box::new(move |room| match pieces.next() {
            Some(Some(n)) => {
                room[..n].fill(7);
                Some(n)
            }
            Some(None) => None,
            None => Some(0),
        }))
    }

    fn to(address: &str) -> Answer<Body> {
        Answer::Elsewhere(address.into())
    }

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn it_follows_github_to_its_own_servers_and_nowhere_else() {
        let mut asked = Vec::new();
        let mut file = Vec::new();
        let mut answers = vec![to("https://release-assets.githubusercontent.com/f?sig=1"), body(&[Some(3), Some(2)])];
        let get = |server: &str, path: &str| {
            asked.push(format!("{server}{path}"));
            Some(answers.remove(0))
        };
        assert_eq!(follow(get, &mut file, 5, MINUTE), Ok(()));
        assert_eq!(file, [7; 5]);
        assert_eq!(asked[0], ADDRESS.trim_start_matches("https://"));
        assert_eq!(asked[1], "release-assets.githubusercontent.com/f?sig=1");
        for bad in ["http://github.com/x", "https://example.com/x", "/x", ""] {
            let mut answers = vec![to(bad)];
            let end = follow(|_, _| Some(answers.remove(0)), &mut Vec::new(), 5, MINUTE);
            assert_eq!(end, Err(FetchNo::Wrong), "{bad}: and nobody else is asked");
        }
        let mut times = 0;
        let round = |_: &str, _: &str| {
            times += 1;
            Some(to("https://github.com/x"))
        };
        assert_eq!(follow(round, &mut Vec::new(), 5, MINUTE), Err(FetchNo::Wrong));
        assert_eq!(times, REDIRECTS + 1);
    }

    #[test]
    fn neither_more_nor_less_than_the_file_and_not_for_ever() {
        let end = |pieces: &[Option<usize>], time| {
            let mut file = Vec::new();
            let end = follow(|_, _| Some(body(pieces)), &mut file, 5, time);
            assert!(file.len() <= 5, "never more on the disk");
            end
        };
        assert_eq!(end(&[Some(5)], MINUTE), Ok(()));
        assert_eq!(end(&[Some(5), Some(1)], MINUTE), Err(FetchNo::Wrong));
        assert_eq!(end(&[Some(60_000)], MINUTE), Err(FetchNo::Wrong));
        assert_eq!(end(&[Some(4)], MINUTE), Err(FetchNo::Offline));
        assert_eq!(end(&[Some(4), None], MINUTE), Err(FetchNo::Offline));
        assert_eq!(end(&[Some(5)], Duration::ZERO), Err(FetchNo::Offline));
        let nobody = follow(|_, _| None::<Answer<Body>>, &mut Vec::new(), 5, MINUTE);
        assert_eq!(nobody, Err(FetchNo::Offline));
    }

    #[test]
    fn the_installer_is_told_two_things_and_nothing_that_opens_the_driver_to_others() {
        assert_eq!((INSTALL, REMOVE), ("-install -silent", "-uninstall -silent"));
        let source = include_str!("setup.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!source.contains("unrestricted"));
        assert!(ADDRESS.contains("/namazso/PawnIO.Setup/releases/download/2.2.0/"));
    }
}
