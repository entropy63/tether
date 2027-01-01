//! The part that runs as administrator: files, firewall rule and service.
//!
//! It shows nothing; the exit code tells the program that started it what happened.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{Owned, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_EXISTS, ERROR_SERVICE_MARKED_FOR_DELETE,
    ERROR_SERVICE_NOT_ACTIVE, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ, MOVEFILE_DELAY_UNTIL_REBOOT, MOVE_FILE_FLAGS,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, ControlService, CreateServiceW, DeleteService, OpenSCManagerW,
    OpenServiceW, QueryServiceStatus, StartServiceW, ENUM_SERVICE_TYPE, SC_ACTION, SC_ACTION_RESTART, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG,
    SERVICE_CONFIG, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_CONFIG_DESCRIPTION, SERVICE_CONFIG_FAILURE_ACTIONS,
    SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, SERVICE_CONTROL_STOP,
    SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DESCRIPTIONW, SERVICE_ERROR, SERVICE_ERROR_NORMAL,
    SERVICE_FAILURE_ACTIONSW, SERVICE_FAILURE_ACTIONS_FLAG, SERVICE_NO_CHANGE, SERVICE_QUERY_STATUS,
    SERVICE_REQUIRED_PRIVILEGES_INFOW, SERVICE_RUNNING, SERVICE_START_TYPE, SERVICE_STATUS,
    SERVICE_STATUS_CURRENT_STATE, SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS,
};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

use super::adapters;
use crate::pc::Pc;
use crate::setup::{self, Computer, Failure, Traces, FOLDER, PROGRAM, SERVICE, TITLE};
use crate::trailer;

const NO_WINDOW: u32 = 0x0800_0000;

/// Install or remove. The result is the exit code.
pub fn as_administrator(install: bool) -> i32 {
    let done = (|| {
        let folder = program_folder().ok_or(Failure::Folder)?;
        if install {
            let own = Own::open().map_err(|_| Failure::Copy)?;
            let bytes = to_install(own.bytes, &folder.join(PROGRAM))?;
            setup::install(&mut Real::with(folder, bytes)?)
        } else {
            // Any copy may do this, also one that knows no PC.
            setup::remove(&mut Real::only(folder))
        }
    })();
    done.map_or_else(|failure| failure as i32, |()| 0)
}

/// The file for everybody can only take the place of an `installed` program, and goes on
/// with the PC of that one. Any other file is installed as it is.
fn to_install(own: Vec<u8>, installed: &Path) -> Result<Vec<u8>, Failure> {
    if !matches!(trailer::read(&own), Ok(None)) {
        return Ok(own);
    }
    // Only administrators can have changed it, unless it is somewhere else.
    if has_link(installed) {
        return Err(Failure::NoPc);
    }
    let old = fs::read(installed).map_err(|_| Failure::NoPc)?;
    let pc = pc_in(&old).map_err(|_| Failure::NoPc)?;
    trailer::made_for(&own, &pc).map_err(|_| Failure::Broken)
}

/// The file this program was started from. While this is held nobody can change,
/// replace or rename it, so what is copied is what was started.
pub struct Own {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    _held: File,
}

impl Own {
    pub fn open() -> io::Result<Own> {
        Own::of(std::env::current_exe()?)
    }

    fn of(path: PathBuf) -> io::Result<Own> {
        let mut held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&path)?;
        let mut bytes = Vec::new();
        held.read_to_end(&mut bytes)?;
        Ok(Own { path, bytes, _held: held })
    }
}

/// The PC in this program's own file.
pub fn own_pc() -> Option<Pc> {
    pc_in(&Own::open().ok()?.bytes).ok()
}

fn pc_in(bytes: &[u8]) -> Result<Pc, Failure> {
    trailer::read(bytes).map_err(|_| Failure::Broken)?.ok_or(Failure::NoPc)
}

fn from_windows(fill: impl Fn(&mut [u16]) -> u32) -> Option<PathBuf> {
    let mut buffer = [0u16; 260];
    let length = fill(&mut buffer) as usize;
    (length > 0 && length < buffer.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
}

/// System32, asked from Windows and not from the environment.
pub fn system_folder() -> Option<PathBuf> {
    // SAFETY: fills the given buffer.
    from_windows(|buffer| unsafe { GetSystemDirectoryW(Some(buffer)) })
}

/// `C:\Program Files\Tether Wake`.
pub fn program_folder() -> Option<PathBuf> {
    // SAFETY: the text is Windows' own and is freed after copying it.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string();
        CoTaskMemFree(Some(text.0.cast::<c_void>()));
        Some(PathBuf::from(path.ok()?).join(FOLDER))
    }
}

/// Is anything on the way to `path`, or `path` itself, a link to another place?
fn has_link(path: &Path) -> bool {
    path.ancestors().any(|part| {
        // Not the drive itself. What is missing is no link; other doubts count as one.
        part.parent().is_some()
            && match fs::symlink_metadata(part) {
                Ok(data) => data.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0,
                Err(e) => e.kind() != io::ErrorKind::NotFound,
            }
    })
}

/// Delete a file. One that is still running is moved out of the way, and Windows
/// deletes it at its next start.
fn discard(file: &Path) -> bool {
    for _ in 0..10 {
        match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => thread::sleep(Duration::from_millis(200)),
            _ => return true,
        }
    }
    // SAFETY: fills the given buffer.
    let Some(windows) = from_windows(|buffer| unsafe { GetSystemWindowsDirectoryW(Some(buffer)) }) else {
        return false;
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let away = windows.join("Temp").join(format!("tether-wake-{}-{now}.old", std::process::id()));
    let (from, to) = (HSTRING::from(file.as_os_str()), HSTRING::from(away.as_os_str()));
    // SAFETY: the texts outlive the calls.
    unsafe {
        // Without leave to replace: a file somebody put there stays untouched.
        MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)).is_ok()
            && MoveFileExW(&to, PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT).is_ok()
    }
}

type Handle = Owned<SC_HANDLE>;

fn manager(rights: u32) -> windows::core::Result<Handle> {
    // SAFETY: a plain call; the handle is closed when dropped.
    unsafe { Ok(Owned::new(OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), rights)?)) }
}

/// The service, or `None` when there is none.
fn service(rights: u32) -> windows::core::Result<Option<Handle>> {
    let manager = manager(SC_MANAGER_CONNECT)?;
    // SAFETY: as above.
    match unsafe { OpenServiceW(*manager, &HSTRING::from(SERVICE), rights) } {
        Ok(handle) => Ok(Some(unsafe { Owned::new(handle) })),
        Err(e) if is(&e, ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
        Err(e) => Err(e),
    }
}

fn is(error: &windows::core::Error, code: WIN32_ERROR) -> bool {
    error.code() == code.to_hresult()
}

/// What is here of an install. Needs no rights.
pub fn traces() -> Traces {
    program_folder().map_or_else(Traces::default, |folder| Real::only(folder).traces())
}

/// Is `file` the installed program? Only administrators can exchange that one.
pub fn is_the_installed(file: &Path) -> bool {
    program_folder().is_some_and(|folder| same_file(file, &folder.join(PROGRAM)))
}

fn same_file(a: &Path, b: &Path) -> bool {
    // Both in Windows' own spelling, without short names and links.
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Has Windows only marked the service for deletion? Asked by changing nothing.
fn is_leaving() -> bool {
    let error = match service(SERVICE_CHANGE_CONFIG) {
        Ok(None) => return false,
        // SAFETY: the handle is open.
        Ok(Some(service)) => unsafe {
            let none = PCWSTR::null();
            ChangeServiceConfigW(
                *service,
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                SERVICE_START_TYPE(SERVICE_NO_CHANGE),
                SERVICE_ERROR(SERVICE_NO_CHANGE),
                none,
                none,
                None,
                none,
                none,
                none,
                none,
            )
        }
        .err(),
        Err(e) => Some(e),
    };
    error.is_some_and(|e| is(&e, ERROR_SERVICE_MARKED_FOR_DELETE))
}

fn rule_is_there() -> bool {
    let mut show = setup::remove_rule();
    show[2] = "show".into();
    netsh(&show)
}

fn comes_to(service: &Handle, state: SERVICE_STATUS_CURRENT_STATE, within: Duration) -> bool {
    let end = Instant::now() + within;
    loop {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: the handle is open.
        let read = unsafe { QueryServiceStatus(**service, &mut status) };
        if read.is_ok() && status.dwCurrentState == state {
            return true;
        }
        // Stopped again while it should start: it will not come.
        let over = read.is_err() || (state == SERVICE_RUNNING && status.dwCurrentState == SERVICE_STOPPED);
        if over || Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// One of Windows' own tools, hidden. True when it says it worked.
fn netsh(arguments: &[String]) -> bool {
    let Some(system) = system_folder() else { return false };
    let mut command = Command::new(system.join("netsh.exe"));
    command.args(arguments).current_dir(&system).creation_flags(NO_WINDOW);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.status().is_ok_and(|s| s.success())
}

struct Real {
    folder: PathBuf,
    bytes: Vec<u8>,
    /// The card of the PC that `bytes` are made for.
    mac: Option<[u8; 6]>,
}

impl Real {
    /// To install these bytes. Which PC they are for comes from nowhere else.
    fn with(folder: PathBuf, bytes: Vec<u8>) -> Result<Real, Failure> {
        let mac = Some(pc_in(&bytes)?.mac);
        Ok(Real { folder, bytes, mac })
    }

    /// To look and to remove.
    fn only(folder: PathBuf) -> Real {
        Real { folder, bytes: Vec::new(), mac: None }
    }

    fn program(&self) -> PathBuf {
        self.folder.join(PROGRAM)
    }
    fn waiting(&self) -> PathBuf {
        self.folder.join("tether-wake.new")
    }
    fn aside(&self) -> PathBuf {
        self.folder.join("tether-wake.old")
    }

    fn set_up(&self, service: &Handle) -> windows::core::Result<()> {
        let set = |what: SERVICE_CONFIG, info: *const c_void| {
            // SAFETY: each `info` below is of the kind that belongs to `what`, and
            // its texts and lists outlive the call.
            unsafe { ChangeServiceConfig2W(**service, what, Some(info)) }
        };
        let mut text = wide(setup::DESCRIPTION);
        let description = SERVICE_DESCRIPTIONW { lpDescription: PWSTR(text.as_mut_ptr()) };
        set(SERVICE_CONFIG_DESCRIPTION, (&raw const description).cast())?;
        let delayed = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: BOOL(1) };
        set(SERVICE_CONFIG_DELAYED_AUTO_START_INFO, (&raw const delayed).cast())?;
        // A list of texts ends with an empty one.
        let mut list = wide(setup::PRIVILEGES);
        list.push(0);
        let privileges = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(list.as_mut_ptr()) };
        set(SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, (&raw const privileges).cast())?;
        let mut again = setup::RESTARTS.map(|delay| SC_ACTION { Type: SC_ACTION_RESTART, Delay: delay });
        let actions = SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 24 * 60 * 60,
            cActions: again.len() as u32,
            lpsaActions: again.as_mut_ptr(),
            ..Default::default()
        };
        set(SERVICE_CONFIG_FAILURE_ACTIONS, (&raw const actions).cast())?;
        let always = SERVICE_FAILURE_ACTIONS_FLAG { fFailureActionsOnNonCrashFailures: BOOL(1) };
        set(SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, (&raw const always).cast())
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

impl Computer for Real {
    fn is_the_pc(&mut self) -> bool {
        self.mac.is_some_and(is_the_pc)
    }

    fn traces(&mut self) -> Traces {
        let there = |path: &Path| fs::symlink_metadata(path).is_ok();
        Traces {
            // Not being told counts as there: then it can at least be removed.
            service: !matches!(service(SERVICE_QUERY_STATUS), Ok(None)),
            rule: rule_is_there(),
            folder: there(&self.folder),
            program: there(&self.program()) || there(&self.aside()),
        }
    }

    fn settled(&mut self) -> bool {
        let end = Instant::now() + Duration::from_secs(8);
        while is_leaving() {
            if Instant::now() >= end {
                return false;
            }
            thread::sleep(Duration::from_millis(250));
        }
        true
    }

    fn lay_down(&mut self) -> Result<(), Failure> {
        if has_link(&self.folder) {
            return Err(Failure::Folder);
        }
        match fs::create_dir(&self.folder) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(Failure::Folder),
            _ => {}
        }
        if has_link(&self.program()) || !fs::metadata(&self.folder).is_ok_and(|m| m.is_dir()) {
            return Err(Failure::Folder);
        }
        self.swap_back()?;
        if !discard(&self.waiting()) {
            return Err(Failure::Copy);
        }
        // `create_new` never writes into something that is there, nor through a link.
        let write = || {
            let mut file = OpenOptions::new().write(true).create_new(true).share_mode(0).open(self.waiting())?;
            file.write_all(&self.bytes)?;
            file.sync_all()
        };
        write().map_err(|_: io::Error| Failure::Copy)
    }

    fn stop(&mut self) -> Result<(), Failure> {
        let rights = SERVICE_QUERY_STATUS | windows::Win32::System::Services::SERVICE_STOP;
        let Some(service) = service(rights).map_err(|_| Failure::Stop)? else { return Ok(()) };
        let mut status = SERVICE_STATUS::default();
        // SAFETY: the handle is open.
        match unsafe { ControlService(*service, SERVICE_CONTROL_STOP, &mut status) } {
            Err(e) if is(&e, ERROR_SERVICE_NOT_ACTIVE) => return Ok(()),
            // Whatever it says, what counts is whether it stops.
            _ => {}
        }
        if comes_to(&service, SERVICE_STOPPED, Duration::from_secs(20)) {
            Ok(())
        } else {
            Err(Failure::Stop)
        }
    }

    fn swap(&mut self) -> Result<(), Failure> {
        let done = match fs::rename(self.program(), self.aside()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => fs::rename(self.waiting(), self.program()),
        };
        done.map_err(|_| Failure::Copy)
    }

    fn swap_back(&mut self) -> Result<(), Failure> {
        if !self.aside().exists() {
            return Ok(());
        }
        if discard(&self.program()) && fs::rename(self.aside(), self.program()).is_ok() {
            Ok(())
        } else {
            Err(Failure::Copy)
        }
    }

    fn add_rule(&mut self) -> Result<(), Failure> {
        // Without this an update would add a second one. It says no when there is none.
        netsh(&setup::remove_rule());
        netsh(&setup::add_rule(&self.program())).then_some(()).ok_or(Failure::Firewall)
    }

    fn remove_rule(&mut self) -> Result<(), Failure> {
        // "No" can also mean that there is none: then it cannot be shown either.
        if netsh(&setup::remove_rule()) || !rule_is_there() {
            Ok(())
        } else {
            Err(Failure::Left)
        }
    }

    fn add_service(&mut self) -> Result<(), Failure> {
        let make = || -> windows::core::Result<()> {
            let manager = manager(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
            let (name, title) = (HSTRING::from(SERVICE), HSTRING::from(TITLE));
            let command = HSTRING::from(setup::command_line(&self.program()));
            let account = HSTRING::from(setup::ACCOUNT);
            let none = PCWSTR::null();
            let (kind, start, error) = (SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL);
            // SAFETY: the texts outlive the calls; the handles are closed when dropped.
            unsafe {
                let made = CreateServiceW(
                    *manager,
                    &name,
                    &title,
                    SERVICE_ALL_ACCESS,
                    kind,
                    start,
                    error,
                    &command,
                    none,
                    None,
                    none,
                    &account,
                    none,
                );
                let service = match made {
                    Ok(handle) => Owned::new(handle),
                    Err(e) if is(&e, ERROR_SERVICE_EXISTS) => {
                        let old = Owned::new(OpenServiceW(*manager, &name, SERVICE_ALL_ACCESS)?);
                        ChangeServiceConfigW(
                            *old, kind, start, error, &command, none, None, none, &account, none, &title,
                        )?;
                        old
                    }
                    Err(e) => return Err(e),
                };
                self.set_up(&service)
            }
        };
        make().map_err(|e| if is(&e, ERROR_SERVICE_MARKED_FOR_DELETE) { Failure::Leaving } else { Failure::Service })
    }

    fn remove_service(&mut self) -> Result<(), Failure> {
        const DELETE: u32 = 0x0001_0000;
        match service(DELETE) {
            Ok(None) => Ok(()),
            // SAFETY: the handle is open.
            Ok(Some(service)) => match unsafe { DeleteService(*service) } {
                Err(e) if !is(&e, ERROR_SERVICE_MARKED_FOR_DELETE) => Err(Failure::Left),
                _ => Ok(()),
            },
            Err(_) => Err(Failure::Left),
        }
    }

    fn start(&mut self) -> Result<(), Failure> {
        let rights = SERVICE_QUERY_STATUS | windows::Win32::System::Services::SERVICE_START;
        let Ok(Some(service)) = service(rights) else { return Err(Failure::Start) };
        // SAFETY: the handle is open.
        match unsafe { StartServiceW(*service, None) } {
            Err(e) if !is(&e, ERROR_SERVICE_ALREADY_RUNNING) => return Err(Failure::Start),
            _ => {}
        }
        if comes_to(&service, SERVICE_RUNNING, Duration::from_secs(15)) {
            Ok(())
        } else {
            Err(Failure::Start)
        }
    }

    fn tidy(&mut self) {
        if !has_link(&self.folder) {
            discard(&self.waiting());
            discard(&self.aside());
        }
    }

    fn remove_files(&mut self) -> Result<(), Failure> {
        // Behind a link would be somebody else's files.
        if has_link(&self.folder) {
            return Err(Failure::Left);
        }
        let gone = [self.waiting(), self.aside(), self.program()].iter().all(|file| discard(file));
        match fs::remove_dir(&self.folder) {
            Ok(()) if gone => Ok(()),
            Err(e) if gone && e.kind() == io::ErrorKind::NotFound => Ok(()),
            _ => Err(Failure::Left),
        }
    }
}

/// Does this computer have the network card that is to be woken?
pub fn is_the_pc(mac: [u8; 6]) -> bool {
    adapters::list().iter().any(|card| card.mac == Some(mac))
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// A folder of its own for one test, gone afterwards.
    pub struct Place(pub PathBuf);

    impl Place {
        pub fn new(name: &str) -> Place {
            let path = std::env::temp_dir().join(format!("tether-wake-test-{}-{name}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Place(path)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Place;
    use super::*;
    use crate::pc::pretend;
    use crate::trailer::{made_for, pretend_program};
    use crate::version::{self, Version};

    impl Place {
        fn computer(&self, bytes: &[u8]) -> Real {
            Real { bytes: bytes.to_vec(), ..Real::only(self.0.join(FOLDER)) }
        }
    }

    fn link(from: &Path, to: &Path) {
        let mut command = Command::new(system_folder().unwrap().join("cmd.exe"));
        command.args(["/d", "/c", "mklink", "/J"]).arg(from).arg(to).creation_flags(NO_WINDOW).stdout(Stdio::null());
        assert!(command.status().unwrap().success());
    }

    #[test]
    fn the_folder_is_in_program_files() {
        let folder = program_folder().unwrap();
        assert!(folder.ends_with("Tether Wake") && folder.parent().unwrap().ends_with("Program Files"), "{folder:?}");
        assert!(!has_link(&folder));
    }

    #[test]
    fn files_come_go_and_come_back() {
        let place = Place::new("files");
        let mut first = place.computer(b"one");
        let program = first.program();
        first.lay_down().unwrap();
        assert!(!program.exists());
        first.swap().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"one");
        // An update that is taken back.
        let mut second = place.computer(b"two");
        second.lay_down().unwrap();
        second.swap().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"two");
        second.swap_back().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"one");
        second.swap_back().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"one");
        // One whose taking back did not work: the old file is still aside, and the
        // next install begins by bringing it back.
        second.lay_down().unwrap();
        second.swap().unwrap();
        assert_eq!(fs::read(second.aside()).unwrap(), b"one");
        second.lay_down().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"one");
        assert!(!second.aside().exists());
        // And one that stays.
        second.lay_down().unwrap();
        second.swap().unwrap();
        second.tidy();
        assert_eq!(fs::read_dir(&second.folder).unwrap().count(), 1);
        second.remove_files().unwrap();
        assert!(!second.folder.exists());
        second.remove_files().unwrap();
    }

    #[test]
    fn what_is_installed_knows_its_pc() {
        let place = Place::new("knows");
        let file = made_for(&pretend_program(), &pretend()).unwrap();
        let mut computer = Real::with(place.0.join(FOLDER), file.clone()).unwrap();
        assert_eq!(computer.mac, Some(pretend().mac));
        computer.lay_down().unwrap();
        computer.swap().unwrap();
        // As the service finds it.
        let installed = Own::of(computer.program()).unwrap();
        assert_eq!(installed.bytes, file);
        assert_eq!(pc_in(&installed.bytes), Ok(pretend()));
    }

    #[test]
    fn only_a_whole_file_with_a_pc_is_installed() {
        let refused = |bytes: Vec<u8>| Real::with(PathBuf::new(), bytes).err();
        let mut file = made_for(&pretend_program(), &pretend()).unwrap();
        assert_eq!(refused(pretend_program()), Some(Failure::NoPc));
        assert_eq!(refused(file.clone()), None);
        file.pop();
        assert_eq!(refused(file), Some(Failure::Broken));
        assert_eq!(own_pc(), None, "the tests are for everybody");
    }

    #[test]
    fn the_file_for_everybody_goes_on_with_the_pc_of_the_older_one() {
        let place = Place::new("goes-on");
        let installed = place.0.join(PROGRAM);
        let (old, new) = (pretend_program(), version::pretend_program(Version(1, 1, 0)));
        // Nothing there, or the first version of all.
        assert_eq!(to_install(new.clone(), &installed), Err(Failure::NoPc));
        fs::write(&installed, &old).unwrap();
        assert_eq!(to_install(new.clone(), &installed), Err(Failure::NoPc));
        fs::write(&installed, made_for(&old, &pretend()).unwrap()).unwrap();
        assert_eq!(to_install(new.clone(), &installed), Ok(made_for(&new, &pretend()).unwrap()));
        // A file for a PC stays what it is, whatever is installed. So does a broken one.
        let other = made_for(&new, &Pc { name: "Other".into(), ..pretend() }).unwrap();
        assert_eq!(to_install(other.clone(), &installed), Ok(other));
        assert_eq!(to_install(b"broken".to_vec(), &installed), Ok(b"broken".to_vec()));
    }

    /// The real files. Service and rules are only written down, as Windows keeps them.
    struct Half {
        files: Real,
        service: Option<String>,
        rules: Vec<Vec<String>>,
        running: bool,
        /// A program that does not start.
        bad: Vec<u8>,
    }

    impl Half {
        /// What the first version of 27 December 2026 (f6c2c6a) left on a computer, word
        /// for word from its code and not from today's. Its program has no PC behind it.
        fn first_version(place: &Place) -> Half {
            let folder = place.0.join("Tether Wake");
            let program = folder.join("tether-wake.exe");
            fs::create_dir(&folder).unwrap();
            fs::write(&program, pretend_program()).unwrap();
            let program = program.display().to_string();
            let mut rule: Vec<String> =
                ["advfirewall", "firewall", "add", "rule", "name=Tether Wake"].map(str::to_owned).into();
            rule.push(format!("program={program}"));
            rule.extend(["dir=in", "action=allow", "enable=yes", "profile=any", "protocol=TCP"].map(str::to_owned));
            rule.extend(["localport=47830", "localip=100.64.0.0/10", "remoteip=100.64.0.0/10"].map(str::to_owned));
            Half {
                files: Real::only(folder),
                service: Some(format!("TetherWake NT AUTHORITY\\LocalService \"{program}\" --service")),
                rules: vec![rule],
                running: true,
                bad: Vec::new(),
            }
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.files.folder)
                .map(|all| all.map(|f| f.unwrap().file_name().into_string().unwrap()).collect())
                .unwrap_or_default();
            names.sort();
            names
        }
    }

    impl Computer for Half {
        fn is_the_pc(&mut self) -> bool {
            self.files.is_the_pc()
        }
        fn traces(&mut self) -> Traces {
            let Traces { folder, program, .. } = self.files.traces();
            Traces { service: self.service.is_some(), rule: !self.rules.is_empty(), folder, program }
        }
        fn settled(&mut self) -> bool {
            true
        }
        fn lay_down(&mut self) -> Result<(), Failure> {
            self.files.lay_down()
        }
        fn stop(&mut self) -> Result<(), Failure> {
            self.running = false;
            Ok(())
        }
        fn swap(&mut self) -> Result<(), Failure> {
            assert!(!self.running);
            self.files.swap()
        }
        fn swap_back(&mut self) -> Result<(), Failure> {
            self.files.swap_back()
        }
        fn add_rule(&mut self) -> Result<(), Failure> {
            self.remove_rule()?;
            self.rules.push(setup::add_rule(&self.files.program()));
            Ok(())
        }
        fn remove_rule(&mut self) -> Result<(), Failure> {
            // Windows deletes every rule of this name.
            let name = setup::remove_rule().pop().unwrap();
            self.rules.retain(|rule| !rule.contains(&name));
            Ok(())
        }
        fn add_service(&mut self) -> Result<(), Failure> {
            let command = setup::command_line(&self.files.program());
            // One of another name would stay beside this one.
            let other = self.service.take().is_some_and(|old| !old.starts_with(&format!("{SERVICE} ")));
            assert!(!other);
            self.service = Some(format!("{SERVICE} {} {command}", setup::ACCOUNT));
            Ok(())
        }
        fn remove_service(&mut self) -> Result<(), Failure> {
            self.service = self.service.take().filter(|old| !old.starts_with(&format!("{SERVICE} ")));
            Ok(())
        }
        fn start(&mut self) -> Result<(), Failure> {
            let program = fs::read(self.files.program()).map_err(|_| Failure::Start)?;
            self.running = self.service.is_some() && program != self.bad;
            self.running.then_some(()).ok_or(Failure::Start)
        }
        fn tidy(&mut self) {
            self.files.tidy();
        }
        fn remove_files(&mut self) -> Result<(), Failure> {
            self.files.remove_files()
        }
    }

    #[test]
    fn over_the_very_first_version() {
        let file = made_for(&version::pretend_program(Version(1, 1, 0)), &pretend()).unwrap();
        // As it was installed, and with what its own failed update may have left beside it.
        for left in [&[][..], &["tether-wake.new"], &["tether-wake.new", "tether-wake.old"]] {
            let place = Place::new(&format!("first-version-{}", left.len()));
            let mut computer = Half::first_version(&place);
            for name in left {
                fs::write(computer.files.folder.join(name), pretend_program()).unwrap();
            }
            let (service, rules) = (computer.service.clone(), computer.rules.clone());
            assert!(computer.traces().whole());
            let old = fs::read(computer.files.program()).unwrap();
            assert_eq!(version::compare(&old, &file), version::Installed::Older);

            // The new one does not start: the old one is back and runs.
            computer.files = Real::with(computer.files.folder.clone(), file.clone()).unwrap();
            computer.bad = file.clone();
            assert_eq!(setup::install(&mut computer), Err(Failure::Start));
            assert_eq!((&computer.service, &computer.rules, computer.running), (&service, &rules, true));
            assert_eq!(computer.names(), ["tether-wake.exe"]);
            assert_eq!(fs::read(computer.files.program()).unwrap(), old);

            // It starts: the same service, one rule, the same port, and nothing of the old one.
            computer.bad.clear();
            assert_eq!(setup::install(&mut computer), Ok(()));
            assert_eq!((&computer.service, &computer.rules, computer.running), (&service, &rules, true));
            assert_eq!(computer.names(), ["tether-wake.exe"]);
            assert_eq!(fs::read(computer.files.program()).unwrap(), file);

            assert_eq!(setup::remove(&mut computer), Ok(()));
            assert_eq!(computer.traces(), Traces::default());
            assert!(!computer.files.folder.exists());
        }
    }

    #[test]
    fn the_first_version_can_be_removed_by_any_file() {
        let place = Place::new("first-version-removed");
        let mut computer = Half::first_version(&place);
        assert_eq!(setup::remove(&mut computer), Ok(()));
        assert_eq!(computer.traces(), Traces::default());
        assert_eq!(fs::read_dir(&place.0).unwrap().count(), 0);
    }

    #[test]
    fn links_are_not_followed() {
        let place = Place::new("links");
        let elsewhere = place.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join(PROGRAM), b"not ours").unwrap();
        let mut computer = place.computer(b"one");
        link(&computer.folder, &elsewhere);
        assert!(has_link(&computer.folder) && has_link(&computer.program()));
        assert_eq!(computer.lay_down(), Err(Failure::Folder));
        assert_eq!(computer.remove_files(), Err(Failure::Left));
        computer.tidy();
        assert_eq!(fs::read(elsewhere.join(PROGRAM)).unwrap(), b"not ours");
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 1);
        assert!(!has_link(&elsewhere) && !has_link(&place.0.join("missing")));
        fs::remove_dir(&computer.folder).unwrap();
    }

    #[test]
    fn a_file_in_place_of_the_folder_is_refused() {
        let place = Place::new("file");
        let mut computer = place.computer(b"one");
        fs::write(&computer.folder, b"a file").unwrap();
        assert_eq!(computer.lay_down(), Err(Failure::Folder));
        assert_eq!(fs::read(&computer.folder).unwrap(), b"a file");
    }

    #[test]
    fn the_started_file_cannot_be_exchanged() {
        let place = Place::new("own");
        let (path, other) = (place.0.join("a.exe"), place.0.join("b.exe"));
        fs::write(&path, b"mine").unwrap();
        fs::write(&other, b"evil").unwrap();
        let own = Own::of(path.clone()).unwrap();
        assert_eq!(own.bytes, b"mine");
        assert!(fs::write(&path, b"evil").is_err());
        assert!(fs::rename(&path, place.0.join("c.exe")).is_err());
        assert!(fs::rename(&other, &path).is_err());
        assert!(fs::rename(&place.0, place.0.with_extension("moved")).is_err());
        // The part with administrator rights opens it too, at the same time.
        assert_eq!(Own::of(path.clone()).unwrap().bytes, b"mine");
        drop(own);
        fs::write(&path, b"free").unwrap();
    }

    #[test]
    fn every_file_is_a_trace() {
        let place = Place::new("traces");
        let mut computer = place.computer(b"one");
        let mut files = || {
            let traces = computer.traces();
            (traces.folder, traces.program)
        };
        let folder = place.0.join(FOLDER);
        assert_eq!(files(), (false, false));
        fs::create_dir(&folder).unwrap();
        assert_eq!(files(), (true, false));
        fs::write(folder.join("tether-wake.old"), b"old").unwrap();
        assert_eq!(files(), (true, true));
        fs::remove_file(folder.join("tether-wake.old")).unwrap();
        fs::write(folder.join(PROGRAM), b"one").unwrap();
        assert_eq!(files(), (true, true));
    }

    #[test]
    fn one_file_by_two_names() {
        let place = Place::new("Names");
        let file = place.0.join("A.exe");
        fs::write(&file, b"a").unwrap();
        fs::write(place.0.join("b.exe"), b"a").unwrap();
        assert!(same_file(&file, Path::new(&file.to_string_lossy().to_uppercase())));
        assert!(!same_file(&file, &place.0.join("b.exe")));
        assert!(!same_file(&file, &place.0.join("missing.exe")));
        assert!(!is_the_installed(&file));
    }

    /// Only questions, which need no rights and change nothing.
    #[test]
    fn there_is_nothing_of_it_here() {
        assert_eq!(traces(), Traces::default());
        assert!(!is_leaving());
        assert!(!is_the_pc(pretend().mac), "the tests use a made-up card");
    }
}
