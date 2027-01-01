//! The reader for the processor's temperature, and the driver PawnIO that it reads through.
//! What it is for, and what goes over the pipe, is in [`crate::heat`]; how it is started, and
//! the pipe itself, in `pipe.rs`.
//!
//! The reader has no window, reads and writes no files but the driver's own library, starts
//! nothing and logs nothing. Between two questions it sleeps in one read. It ends with the
//! pipe. The driver is first touched with the first question, after both ends of the pipe have
//! made sure of each other.
//!
//! Of the driver it uses one function of one signed module, with one fixed address. That
//! function reads. It never asks for the driver to be opened to anybody but administrators.

use std::ffi::{c_char, c_void, CStr};
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::{s, w, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{
    FreeLibrary, ERROR_SERVICE_DOES_NOT_EXIST, HANDLE, HMODULE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STOPPED,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, ReleaseMutex, WaitForSingleObject, MUTEX_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

use super::pipe::{self, raw, Kind};
use crate::heat::{
    attend, Cpu, Driver, DriverIs, DriverNo, End, Place, Starter, Thermometer, ADDRESS, FLAG, MODULE, READ,
};

const KIND: Kind = Kind { flag: FLAG, name: "tether-heat-", hello: [b'H', 1], longest: READ.len() };

/// The module's function that reads one register of AMD's internal bus.
const FUNCTION: &CStr = c"ioctl_read_smn";
/// The lock that every program takes which reads through the same two registers of the PCI bus:
/// two at once would get each other's answers.
const BUS: PCWSTR = w!(r"Global\Access_PCI");
/// Others hold it for well under a millisecond.
const BUS_WAIT: Duration = Duration::from_millis(100);

/// Starts the real one.
pub fn helper() -> impl Starter {
    pipe::Helper(&KIND)
}

/// All that the reader is: `tether.exe --cpu-temperature <the pipe's name>`. Gives its exit
/// code.
pub fn serve(name: Option<&str>) -> i32 {
    // Whatever is loaded from here on comes from Windows' own folder, or by its full path.
    // SAFETY: only a number.
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_err() {
        return 3;
    }
    let mut heat = Thermometer::new(Cpu::this(), || Pawn::open(Library::load()?.calls()?, BUS));
    serve_with(name, || heat.read())
}

fn serve_with(name: Option<&str>, read: impl FnMut() -> Option<u8>) -> i32 {
    let Some(mut pipe) = name.and_then(|n| pipe::connect(&KIND, n)) else { return 1 };
    match attend(&mut pipe, read) {
        End::Closed => 0,
        End::BadMessage => 2,
    }
}

// The driver.

/// The driver's own library: in the real Program Files, which only administrators can change.
/// Its place comes from Windows, not from the environment.
fn library() -> Option<PathBuf> {
    // SAFETY: Windows gives a terminated string, which is freed here.
    let folder = unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let folder = path.to_string();
        CoTaskMemFree(Some(path.0.cast::<c_void>()));
        folder.ok()?
    };
    Some(Path::new(&folder).join("PawnIO").join("PawnIOLib.dll"))
}

/// As Windows gives any function of a library.
type AnyFn = unsafe extern "system" fn() -> isize;
/// From `PawnIOLib.h`. Each gives an `HRESULT`.
type OpenFn = unsafe extern "system" fn(*mut HANDLE) -> i32;
type LoadFn = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
type ExecuteFn =
    unsafe extern "system" fn(HANDLE, *const c_char, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
type CloseFn = unsafe extern "system" fn(HANDLE) -> i32;

struct Library(HMODULE);

impl Library {
    fn load() -> Option<Library> {
        let path = HSTRING::from(library()?.as_os_str());
        // SAFETY: a terminated full path. What the library needs itself is looked for in
        // Windows' own folder only.
        unsafe { LoadLibraryExW(&path, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok().map(Library)
    }

    fn calls(self) -> Option<Calls> {
        // SAFETY: the types are those of the library's own header, and it stays loaded as long
        // as they can be called.
        unsafe {
            let find = |name: PCSTR| GetProcAddress(self.0, name);
            Some(Calls {
                open: std::mem::transmute::<AnyFn, OpenFn>(find(s!("pawnio_open"))?),
                load: std::mem::transmute::<AnyFn, LoadFn>(find(s!("pawnio_load"))?),
                execute: std::mem::transmute::<AnyFn, ExecuteFn>(find(s!("pawnio_execute"))?),
                close: std::mem::transmute::<AnyFn, CloseFn>(find(s!("pawnio_close"))?),
                _library: Some(self),
            })
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: loaded once in `load`.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

struct Calls {
    open: OpenFn,
    load: LoadFn,
    execute: ExecuteFn,
    close: CloseFn,
    /// `None` in tests.
    _library: Option<Library>,
}

/// The driver with the module in it.
struct Pawn {
    calls: Calls,
    driver: HANDLE,
    bus: OwnedHandle,
}

impl Pawn {
    fn open(calls: Calls, bus: PCWSTR) -> Option<Pawn> {
        let bus = lock(bus)?;
        let mut driver = HANDLE::default();
        // SAFETY: as the header says; the module is as long as said. What was opened is closed
        // when `Pawn` is dropped, also if the module is refused.
        unsafe {
            if (calls.open)(&mut driver) != 0 || driver.is_invalid() {
                return None;
            }
            let pawn = Pawn { calls, driver, bus };
            ((pawn.calls.load)(driver, MODULE.as_ptr(), MODULE.len()) == 0).then_some(pawn)
        }
    }
}

impl Drop for Pawn {
    fn drop(&mut self) {
        // SAFETY: opened once in `open`.
        unsafe { (self.calls.close)(self.driver) };
    }
}

impl Driver for Pawn {
    fn read(&mut self) -> Result<u64, DriverNo> {
        let (question, mut answer, mut count) = ([ADDRESS], [0u64; 1], 0usize);
        // SAFETY: the lock is given back at the end. The driver reads one number and writes one,
        // and says how many it wrote.
        let done = unsafe {
            let bus = raw(&self.bus);
            // Left behind by a program that died, it is as good.
            if !matches!(WaitForSingleObject(bus, BUS_WAIT.as_millis() as u32), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return Err(DriverNo::Busy);
            }
            let done = (self.calls.execute)(
                self.driver,
                FUNCTION.as_ptr(),
                question.as_ptr(),
                1,
                answer.as_mut_ptr(),
                1,
                &mut count,
            );
            let _ = ReleaseMutex(bus);
            done
        };
        if done == 0 && count == 1 {
            Ok(answer[0])
        } else {
            Err(DriverNo::Broken)
        }
    }
}

/// The lock of that name, made if it is not there yet. Whoever wants to read as well may wait
/// for it and give it back, as with the one other programs make.
fn lock(name: PCWSTR) -> Option<OwnedHandle> {
    let rights = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x100001;;;WD)";
    // SAFETY: a constant name, and handles that are ours.
    unsafe {
        let made = pipe::with_rights(rights, |r| CreateMutexW(Some(r), false, name)).ok()?;
        // One that is there may give all rights to nobody.
        let lock = made.or_else(|_| OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE, false, name));
        lock.ok().map(|h| pipe::own(h))
    }
}

// What Tether itself sees of it, without any rights.

/// This PC.
pub struct ThisPc;

impl Place for ThisPc {
    fn processor(&self) -> bool {
        static ZEN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ZEN.get_or_init(|| Cpu::this().is_some_and(|c| c.is_zen()))
    }
    fn driver(&self) -> DriverIs {
        driver_is(service(w!("PawnIO")), library().is_some_and(|l| l.is_file()))
    }
}

/// How a driver is, as Windows' list of services has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    /// Or Windows does not tell. Then it counts as in use.
    Runs,
    Stopped,
    Missing,
}

fn driver_is(service: Service, library: bool) -> DriverIs {
    match (service, library) {
        (Service::Runs, true) => DriverIs::Ready,
        (Service::Runs, false) => DriverIs::Partial,
        (Service::Stopped, _) => DriverIs::Stopped,
        (Service::Missing, _) => DriverIs::Missing,
    }
}

struct Closed(SC_HANDLE);

impl Drop for Closed {
    fn drop(&mut self) {
        // SAFETY: opened once in `service`.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

/// Only asks how it is, which everybody at the PC may.
fn service(name: PCWSTR) -> Service {
    // SAFETY: constant names, and handles that are closed at the end.
    unsafe {
        let Ok(list) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else { return Service::Runs };
        let list = Closed(list);
        let one = match OpenServiceW(list.0, name, SERVICE_QUERY_STATUS) {
            Ok(one) => Closed(one),
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => return Service::Missing,
            Err(_) => return Service::Runs,
        };
        let mut status = SERVICE_STATUS::default();
        match QueryServiceStatus(one.0, &mut status) {
            Ok(()) if status.dwCurrentState == SERVICE_STOPPED => Service::Stopped,
            _ => Service::Runs,
        }
    }
}

/// With a pretend driver: the real one is neither loaded nor opened, but by the one test that
/// says so and that never runs by itself. The pipe is
/// real, between ordinary processes, as in `admin.rs`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::heat::{Link, StartNo, NONE};
    use std::cell::RefCell;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    const WARM: u64 = (70 * 8) << 21;

    #[derive(Default)]
    struct World {
        did: Vec<String>,
        /// What opening, loading and executing give, and how many numbers come back.
        gives: (i32, i32, i32, usize),
    }

    thread_local! {
        static WORLD: RefCell<World> = RefCell::new(World { gives: (0, 0, 0, 1), ..World::default() });
    }

    fn with<T>(f: impl FnOnce(&mut World) -> T) -> T {
        WORLD.with(|w| f(&mut w.borrow_mut()))
    }

    unsafe extern "system" fn open(handle: *mut HANDLE) -> i32 {
        unsafe { *handle = HANDLE(7 as *mut c_void) };
        with(|w| {
            w.did.push("open".into());
            w.gives.0
        })
    }
    unsafe extern "system" fn load(handle: HANDLE, module: *const u8, length: usize) -> i32 {
        assert_eq!(handle.0 as usize, 7);
        assert!(unsafe { std::slice::from_raw_parts(module, length) } == MODULE);
        with(|w| {
            w.did.push("load".into());
            w.gives.1
        })
    }
    unsafe extern "system" fn execute(
        handle: HANDLE,
        name: *const c_char,
        question: *const u64,
        asked: usize,
        answer: *mut u64,
        room: usize,
        count: *mut usize,
    ) -> i32 {
        assert_eq!((handle.0 as usize, room), (7, 1));
        let (name, question) =
            unsafe { (CStr::from_ptr(name).to_str().unwrap(), std::slice::from_raw_parts(question, asked)) };
        with(|w| {
            w.did.push(format!("{name} {question:x?}"));
            unsafe {
                *answer = WARM;
                *count = w.gives.3;
            }
            w.gives.2
        })
    }
    unsafe extern "system" fn close(handle: HANDLE) -> i32 {
        assert_eq!(handle.0 as usize, 7);
        with(|w| w.did.push("close".into()));
        0
    }

    fn pretend() -> Calls {
        Calls { open, load, execute, close, _library: None }
    }

    #[test]
    fn one_function_and_one_address_is_all_that_is_ever_asked_of_the_driver() {
        let mut pawn = Pawn::open(pretend(), w!(r"Local\tether-test-bus-1")).unwrap();
        assert_eq!((pawn.read(), pawn.read()), (Ok(WARM), Ok(WARM)));
        drop(pawn);
        let read = "ioctl_read_smn [59800]";
        assert_eq!(with(|w| std::mem::take(&mut w.did)), ["open", "load", read, read, "close"]);
    }

    #[test]
    fn what_the_driver_refuses_is_no_value_and_it_is_closed() {
        let opened = || Pawn::open(pretend(), w!(r"Local\tether-test-bus-2"));
        with(|w| w.gives.0 = -1);
        assert!(opened().is_none());
        assert_eq!(with(|w| std::mem::take(&mut w.did)), ["open"], "nothing was opened");
        with(|w| w.gives = (0, -1, 0, 1));
        assert!(opened().is_none());
        assert_eq!(with(|w| std::mem::take(&mut w.did)), ["open", "load", "close"]);
        for (code, count) in [(-1, 1), (0, 0), (0, 2), (1, 1)] {
            with(|w| w.gives = (0, 0, code, count));
            assert_eq!(opened().unwrap().read(), Err(DriverNo::Broken));
        }
    }

    #[test]
    fn while_another_program_reads_there_is_none_and_nobody_waits_long() {
        const NAME: PCWSTR = w!(r"Local\tether-test-bus-3");
        let mut pawn = Pawn::open(pretend(), NAME).unwrap();
        let (held, holds) = std::sync::mpsc::channel();
        let (free, freed) = std::sync::mpsc::channel::<()>();
        let other = std::thread::spawn(move || {
            let bus = lock(NAME).unwrap();
            assert_eq!(unsafe { WaitForSingleObject(raw(&bus), 1000) }, WAIT_OBJECT_0);
            held.send(()).unwrap();
            let _ = freed.recv();
            // It dies with the lock.
            std::mem::forget(bus);
        });
        holds.recv().unwrap();
        let start = Instant::now();
        assert_eq!(pawn.read(), Err(DriverNo::Busy));
        assert!(start.elapsed() < Duration::from_millis(500));
        assert!(with(|w| w.did.iter().all(|d| !d.contains("ioctl"))), "the driver was not asked");
        drop(free);
        other.join().unwrap();
        assert_eq!(pawn.read(), Ok(WARM));
        // And given back: another one gets it at once.
        let next = std::thread::spawn(|| unsafe { WaitForSingleObject(raw(&lock(NAME).unwrap()), 0) });
        assert_eq!(next.join().unwrap(), WAIT_OBJECT_0);
    }

    #[test]
    fn nothing_in_the_source_opens_the_driver_further_or_writes_with_it() {
        let source = include_str!("heat.rs").split("#[cfg(test)]").next().unwrap();
        for never in ["unrestricted", "ioctl_write", "read_msr", "pawnio_execute_async"] {
            assert!(!source.contains(never), "{never}");
        }
    }

    #[test]
    fn the_library_is_looked_for_in_program_files_whatever_the_environment_says() {
        let path = library().unwrap();
        assert!(path.is_absolute() && path.ends_with(r"PawnIO\PawnIOLib.dll"));
        // SAFETY: no other test reads it.
        let real = std::env::var_os("ProgramFiles");
        unsafe { std::env::set_var("ProgramFiles", r"C:\Users\Public") };
        let again = library().unwrap();
        if let Some(real) = real {
            unsafe { std::env::set_var("ProgramFiles", real) };
        }
        assert_eq!(again, path);
    }

    #[test]
    fn the_driver_is_there_only_when_it_runs_with_its_library() {
        use Service::*;
        for (is, library, says) in [
            (Runs, true, DriverIs::Ready),
            (Runs, false, DriverIs::Partial),
            (Stopped, true, DriverIs::Stopped),
            (Stopped, false, DriverIs::Stopped),
            (Missing, true, DriverIs::Missing),
            (Missing, false, DriverIs::Missing),
        ] {
            assert_eq!(driver_is(is, library), says);
        }
        // Two that every PC has or has not.
        assert_eq!(service(w!("Tcpip")), Runs);
        assert_eq!(service(w!("tether-no-such-driver")), Missing);
    }

    // Between two real processes.

    const ROLE: &str = "TETHER_TEST_HEAT_ROLE";
    const PIPE: &str = "TETHER_TEST_HEAT_PIPE";

    fn again(role: &str, name: &str) -> Child {
        const NO_WINDOW: u32 = 0x0800_0000;
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "windows::heat::tests::another_process", "--nocapture"])
            .envs([(ROLE, role), (PIPE, name)])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .unwrap()
    }

    /// Not a test by itself: what the processes that the others start do.
    #[test]
    fn another_process() {
        let Ok(role) = std::env::var(ROLE) else { return };
        let name = std::env::var(PIPE).unwrap();
        let mut next = 40;
        let code = match role.as_str() {
            "reader" => serve_with(Some(&name), || {
                next += 1;
                (next != 42).then_some(next)
            }),
            "go-between" => again("reader", &name).wait().unwrap().code().unwrap(),
            _ => 8,
        };
        std::process::exit(code);
    }

    fn code(process: &OwnedHandle) -> u32 {
        use windows::Win32::System::Threading::GetExitCodeProcess;
        let mut code = 0;
        unsafe {
            assert_eq!(WaitForSingleObject(raw(process), 10_000), WAIT_OBJECT_0, "it did not end");
            GetExitCodeProcess(raw(process), &mut code).unwrap();
        }
        code
    }

    #[test]
    fn a_temperature_or_none_comes_over_the_pipe_and_the_reader_ends_with_it() {
        let (mut link, reader) = pipe::start_with(&KIND, |name| Ok(again("reader", name).into())).unwrap();
        assert_eq!([(); 3].map(|()| link.ask(READ)), [Some(41), Some(NONE), Some(43)]);
        drop(link);
        assert_eq!(code(&reader), 0);
    }

    #[test]
    fn any_other_message_ends_the_reader() {
        for bad in [&b"rea"[..], b"READ", b"read 0x59804", &[0; 300]] {
            let (mut link, reader) = pipe::start_with(&KIND, |name| Ok(again("reader", name).into())).unwrap();
            assert_eq!(link.ask(bad), None, "{bad:?}");
            assert!([0, 2].contains(&code(&reader)));
        }
    }

    #[test]
    fn the_reader_reads_nothing_for_a_tether_that_did_not_start_it_or_at_another_pipe() {
        let name = pipe::new_name(&KIND);
        let _pipe = pipe::listen(&KIND, &name).unwrap();
        assert_eq!(again("go-between", &name).wait().unwrap().code(), Some(1));
        let admin = "tether-admin-00000000000000000000000000000000";
        for name in [None, Some(""), Some("tether-heat-"), Some(admin), Some(r"..\x")] {
            assert_eq!(serve_with(name, || panic!("read")), 1);
        }
        assert!(matches!(pipe::start_with(&KIND, |_| Err(StartNo::Refused)), Err(StartNo::Refused)));
    }

    /// The one that loads and opens the real driver, for a try with administrator rights that the
    /// owner has agreed to: no pipe, no Tether, five readings. Without these rights it fails.
    #[test]
    #[ignore = "opens the real driver, and needs administrator rights; the owner says when"]
    fn the_real_driver_gives_a_temperature() {
        let mut heat = Thermometer::new(Cpu::this(), || Pawn::open(Library::load()?.calls()?, BUS));
        for _ in 0..5 {
            let start = Instant::now();
            let degrees = heat.read();
            println!("{degrees:?} degrees in {:?}", start.elapsed());
            assert!(degrees.is_some());
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    /// `cargo test --release -p tether-control --lib -- --ignored --nocapture what_a_reading_costs`
    #[test]
    #[ignore = "measures"]
    fn what_a_reading_costs() {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows::Win32::System::Threading::GetProcessTimes;
        let start = Instant::now();
        let (mut link, reader) = pipe::start_with(&KIND, |name| Ok(again("reader", name).into())).unwrap();
        println!("started in {:?}", start.elapsed());
        let used = || {
            let mut t = [FILETIME::default(); 4];
            let [a, b, kernel, user] = &mut t;
            unsafe { GetProcessTimes(raw(&reader), a, b, kernel, user) }.unwrap();
            Duration::from_nanos(100 * [t[2], t[3]].iter().map(|t| u64::from(t.dwLowDateTime)).sum::<u64>())
        };
        let mut took: Vec<Duration> = (0..20_000)
            .map(|_| {
                let start = Instant::now();
                link.ask(READ).unwrap();
                start.elapsed()
            })
            .collect();
        let after = used();
        took.sort();
        println!("there and back: half within {:?}, 99 of 100 within {:?}", took[10_000], took[19_800]);
        println!("the reader used {after:?} for 20000 readings");
        std::thread::sleep(Duration::from_secs(5));
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        unsafe { GetProcessMemoryInfo(raw(&reader), &mut memory, size_of_val(&memory) as u32) }.unwrap();
        println!("and {:?} in 5 s without one; {} KB private", used() - after, memory.PagefileUsage / 1024);
    }
}
