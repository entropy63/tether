//! The pipe of Gopeed Custom, and where that program is.
//!
//! Any program of this person could take the name of the pipe first. So for every connection,
//! and before the first byte, Windows is asked which program is behind it, and that must be the
//! one the person confirmed. It can learn from the pipe who this is, but not act as it.

use std::os::windows::io::OwnedHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use tether_link::downloads::Why;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED, GENERIC_READ,
    GENERIC_WRITE, STILL_ACTIVE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe};
use windows::Win32::System::Threading::{
    CreateEventW, GetExitCodeProcess, GetProcessIoCounters, OpenProcess, QueryFullProcessImageNameW,
    WaitForSingleObject, CREATE_NO_WINDOW, IO_COUNTERS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::pipe::{account, own, raw};
use super::run_as_administrator;
use crate::gopeed::{is_same, Gopeed, OpenNo, Program, Stream};

/// What the program is called. It comes as a folder to put anywhere: there is no installer.
const EXE: &str = "gopeed.exe";
/// The name under which it starts with Windows.
const AT_START: &str = "Gopeed Custom";
/// These lie beside it. An ordinary Gopeed has no such note.
const BESIDE: [&str; 2] = ["libgopeed.dll", "FORK.md"];

pub(super) struct OnThisPc {
    pipe: HSTRING,
    /// Another program was there the last time: the log says so once and not every second.
    another: AtomicBool,
}

impl OnThisPc {
    /// `None`: Windows does not say who this is.
    pub fn new() -> Option<Self> {
        account().ok().map(|account| Self::at(&format!("gopeed_custom_tether_{account}")))
    }

    fn at(name: &str) -> Self {
        Self { pipe: HSTRING::from(format!(r"\\.\pipe\{name}")), another: AtomicBool::new(false) }
    }

    /// An open pipe, and the program behind it. Nothing has been sent.
    fn connect(&self) -> Result<(OwnedHandle, Behind, PathBuf), OpenNo> {
        // SAFETY: the name lives until the call returns, and the handles are ours.
        unsafe {
            let opened = CreateFileW(
                &self.pipe,
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            );
            let pipe = own(opened.map_err(|e| match e.code() {
                code if code == ERROR_FILE_NOT_FOUND.to_hresult() => OpenNo::NotThere,
                code if code == ERROR_PIPE_BUSY.to_hresult() => OpenNo::Busy,
                _ => OpenNo::Failed,
            })?);
            let mut server = 0;
            GetNamedPipeServerProcessId(raw(&pipe), &mut server).map_err(|_| OpenNo::Failed)?;
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, server).map_err(|_| OpenNo::Failed)?;
            let process = own(process);
            let program = program_of(&process).ok_or(OpenNo::Failed)?;
            Ok((pipe, Behind(process), program))
        }
    }
}

/// Which file a process was started from.
fn program_of(process: &OwnedHandle) -> Option<PathBuf> {
    let mut path = vec![0u16; 32 * 1024];
    let mut length = path.len() as u32;
    // SAFETY: the room is as long as said, and the process is open.
    unsafe {
        QueryFullProcessImageNameW(raw(process), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).ok()?;
    }
    Some(PathBuf::from(String::from_utf16(path.get(..length as usize)?).ok()?))
}

struct Behind(OwnedHandle);

impl Program for Behind {
    fn wrote(&self) -> Option<u64> {
        let (mut code, mut counts) = (0, IO_COUNTERS::default());
        // SAFETY: both live until the calls return, and the process is open.
        unsafe {
            GetExitCodeProcess(raw(&self.0), &mut code).ok()?;
            GetProcessIoCounters(raw(&self.0), &mut counts).ok()?;
        }
        (code == STILL_ACTIVE.0 as u32).then_some(counts.WriteTransferCount)
    }
}

/// Our end of the pipe. Dropped, it is closed.
struct Open {
    pipe: OwnedHandle,
    ready: OwnedHandle,
    program: Arc<Behind>,
}

impl Open {
    /// Begin something and wait until it is done: how many bytes that were. `Some(0)`: the pipe
    /// was closed. `None`: not in time.
    fn wait(&self, until: Instant, begin: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>) -> Option<usize> {
        let pipe = raw(&self.pipe);
        let mut state = OVERLAPPED { hEvent: raw(&self.ready), ..Default::default() };
        let mut count = 0;
        match begin(&mut state) {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
                // SAFETY: both are open. Windows writes to `state` and to the caller's buffer
                // until the end of this, which is waited for.
                unsafe {
                    if WaitForSingleObject(raw(&self.ready), left) != WAIT_OBJECT_0 {
                        let _ = CancelIoEx(pipe, Some(&state));
                        // What was done in the very last moment does not count either.
                        let _ = GetOverlappedResult(pipe, &state, &mut count, true);
                        return None;
                    }
                }
            }
            Err(_) => return Some(0),
        }
        // SAFETY: it is done.
        match unsafe { GetOverlappedResult(pipe, &state, &mut count, true) } {
            Ok(()) => Some(count as usize),
            Err(e) if e.code() == ERROR_BROKEN_PIPE.to_hresult() => Some(0),
            Err(e) if e.code() == ERROR_PIPE_NOT_CONNECTED.to_hresult() => Some(0),
            Err(_) => Some(0),
        }
    }
}

impl Stream for Open {
    fn send(&mut self, bytes: &[u8], until: Instant) -> bool {
        let mut left = bytes;
        while !left.is_empty() {
            // SAFETY: the bytes are there until `wait` returns, and by then Windows is done.
            let sent = self.wait(until, |state| unsafe { WriteFile(raw(&self.pipe), Some(left), None, Some(state)) });
            match sent {
                Some(count) if count > 0 => left = left.get(count..).unwrap_or_default(),
                _ => return false,
            }
        }
        true
    }

    fn take(&mut self, room: &mut [u8], until: Instant) -> Option<usize> {
        // SAFETY: as above.
        self.wait(until, |state| unsafe { ReadFile(raw(&self.pipe), Some(room), None, Some(state)) })
    }

    fn quiet(&mut self) -> bool {
        let mut waiting = 0;
        // SAFETY: only the number is written.
        let open = unsafe { PeekNamedPipe(raw(&self.pipe), None, 0, None, Some(&mut waiting), None) };
        open.is_ok() && waiting == 0
    }

    fn program(&self) -> Arc<dyn Program> {
        self.program.clone()
    }
}

/// As Windows names it when it runs: without links on the way there.
fn real(path: &Path) -> Option<PathBuf> {
    let path = std::fs::canonicalize(path).ok()?;
    let text = path.to_str()?;
    let plain = text.strip_prefix(r"\\?\").filter(|t| !t.starts_with("UNC\\")).unwrap_or(text);
    Some(PathBuf::from(plain))
}

/// The program of a command line as it stands in the registry.
fn first_of(command: &str) -> Option<&str> {
    let command = command.trim();
    match command.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        // Without marks, as it writes the one for the start with Windows.
        None => {
            let end = command.to_ascii_lowercase().find(".exe")? + ".exe".len();
            command.get(..end)
        }
    }
}

/// Whether this is Gopeed Custom, and not an ordinary Gopeed.
fn is_custom(exe: &Path) -> bool {
    let named = exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case(EXE));
    named && exe.is_file() && BESIDE.iter().all(|file| exe.with_file_name(file).is_file())
}

/// Every process with this program's name: its number.
fn processes() -> Vec<u32> {
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = Vec::new();
    // SAFETY: the list is closed at the end, and the entry says how long it is.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let list = own(list);
        let mut there = Process32FirstW(raw(&list), &mut entry);
        while there.is_ok() {
            let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..length]).eq_ignore_ascii_case(EXE) {
                found.push(entry.th32ProcessID);
            }
            there = Process32NextW(raw(&list), &mut entry);
        }
    }
    found
}

/// The programs of that name that run now.
fn running() -> impl Iterator<Item = PathBuf> {
    processes().into_iter().filter_map(|id| {
        // SAFETY: a process that is gone is an error.
        let process = unsafe { own(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?) };
        program_of(&process)
    })
}

impl Gopeed for OnThisPc {
    fn open(&self, exe: &Path) -> Result<Box<dyn Stream>, OpenNo> {
        let (pipe, process, program) = self.connect()?;
        let another = !is_same(&program, exe);
        if another && !self.another.load(Ordering::Relaxed) {
            log::warn!("downloads: another program is at the pipe of Gopeed Custom");
        }
        self.another.store(another, Ordering::Relaxed);
        if another {
            return Err(OpenNo::Another);
        }
        // SAFETY: a new event, and ours.
        let ready = unsafe { CreateEventW(None, true, false, None).map(|e| own(e)) }.map_err(|_| OpenNo::Failed)?;
        Ok(Box::new(Open { pipe, ready, program: Arc::new(process) }))
    }

    fn behind(&self) -> Option<PathBuf> {
        self.connect().ok().map(|(_, _, program)| program).filter(|program| is_custom(program))
    }

    fn installed(&self) -> Option<PathBuf> {
        let read = |key: &str, value: &str| {
            let command = windows_registry::CURRENT_USER.open(key).and_then(|k| k.get_string(value)).ok()?;
            first_of(&command).map(PathBuf::from)
        };
        let folder = |variable: &str, inside: &str| {
            std::env::var_os(variable).map(|f| Path::new(&f).join(inside).join(AT_START).join(EXE))
        };
        let places = [
            read(r"Software\Microsoft\Windows\CurrentVersion\Run", AT_START),
            read(r"Software\Classes\gopeed\shell\open\command", ""),
            folder("LOCALAPPDATA", "Programs"),
            folder("ProgramFiles", ""),
        ];
        // One that runs, but is too old for the pipe or has it closed, says itself where it is.
        places.into_iter().flatten().chain(running()).find(|exe| is_custom(exe)).and_then(|exe| real(&exe))
    }

    fn is_there(&self, exe: &Path) -> bool {
        exe.is_file()
    }

    fn runs(&self, exe: &Path) -> bool {
        running().any(|program| is_same(&program, exe))
    }

    fn start(&self, exe: &Path) -> Result<(), Why> {
        // It would get them too, and with it everything that it downloads and unpacks.
        if run_as_administrator() {
            return Err(Why::NotAllowed);
        }
        let mut command = Command::new(exe);
        command.arg("--hidden").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Some(folder) = exe.parent() {
            command.current_dir(folder);
        }
        // Not through the shell: a file that wants administrator rights is refused, and nobody
        // is asked at the PC.
        command.creation_flags(CREATE_NO_WINDOW.0).spawn().map(|_| ()).map_err(|e| {
            log::warn!("downloads: Gopeed Custom could not be started, code {:?}", e.raw_os_error());
            Why::Unknown
        })
    }
}

/// The real calls against a pretend server in this process. Its pipe has a name of its own: the
/// one of the owner's program is never opened, and that program is never started or asked.
#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use tether_link::downloads::DownloadState;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    use super::super::pipe::random;
    use super::*;
    use crate::gopeed::{list, Line, No};

    const LONG: Duration = Duration::from_secs(5);

    fn soon(ms: u64) -> Instant {
        Instant::now() + Duration::from_millis(ms)
    }

    fn me() -> PathBuf {
        std::env::current_exe().unwrap()
    }

    /// A pipe with one place, and what to do with its first caller.
    fn serve(does: impl FnOnce(File) + Send + 'static) -> (OnThisPc, JoinHandle<()>) {
        let name = format!("tether-test-downloads-{}", random());
        let on_pc = OnThisPc::at(&name);
        // SAFETY: the name lives until the call returns, and the handle is ours.
        let pipe = unsafe {
            let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
            let pipe = CreateNamedPipeW(&on_pc.pipe, PIPE_ACCESS_DUPLEX, mode, 1, 4096, 4096, 0, None);
            assert!(!pipe.is_invalid());
            own(pipe)
        };
        let server = std::thread::spawn(move || {
            // SAFETY: open until the end. One that came already is an error here, and fine.
            unsafe {
                let _ = ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None);
                does(File::from_raw_handle(pipe.into_raw_handle()));
            }
        });
        (on_pc, server)
    }

    /// The first line that comes.
    fn line(pipe: &mut File) -> String {
        let (mut line, mut byte) = (Vec::new(), [0]);
        while pipe.read(&mut byte).is_ok_and(|n| n == 1) && byte[0] != b'\n' {
            line.push(byte[0]);
        }
        String::from_utf8(line).unwrap()
    }

    #[test]
    fn a_question_goes_through_a_real_pipe_and_back() {
        let (on_pc, server) = serve(|mut pipe| {
            let asked = line(&mut pipe);
            assert_eq!(asked, r#"{"do":"list","n":1}"#);
            let name = "رحلة ".repeat(4000);
            let answer = format!(
                r#"{{"v":1,"n":1,"ok":true,"run":"r","counter":3,"full":true,"more":false,"rows":[{{"id":"a","name":"{name}","state":"paused","added":1}}],"finished":2}}"#
            );
            // In two pieces, and larger than the pipe.
            let (one, two) = answer.as_bytes().split_at(9);
            pipe.write_all(one).unwrap();
            std::thread::sleep(Duration::from_millis(30));
            pipe.write_all(two).unwrap();
            pipe.write_all(b"\n").unwrap();
            line(&mut pipe);
        });
        let stream = on_pc.open(&me()).unwrap();
        assert!(stream.program().wrote().is_some());
        let mut open = Line::new(stream);
        let news = list(&mut open, None, LONG).unwrap_or_else(|no| panic!("{no:?}"));
        assert_eq!((news.place, news.finished, news.rows.len()), (("r".into(), 3), 2, 1));
        assert_eq!(news.rows[0].state, DownloadState::Paused);
        drop(open);
        server.join().unwrap();
    }

    #[test]
    fn another_program_at_the_pipe_is_told_nothing() {
        let (on_pc, server) = serve(|mut pipe| {
            let mut rest = Vec::new();
            let _ = pipe.read_to_end(&mut rest);
            assert!(rest.is_empty());
        });
        assert_eq!(on_pc.open(Path::new(r"C:\Windows\gopeed.exe")).err(), Some(OpenNo::Another));
        server.join().unwrap();
    }

    #[test]
    fn the_same_program_in_other_letters_is_the_same() {
        let (on_pc, server) = serve(drop);
        assert!(on_pc.open(Path::new(&me().to_str().unwrap().to_uppercase())).is_ok());
        server.join().unwrap();
        // It is gone, and so is its pipe.
        assert_eq!(on_pc.open(&me()).err(), Some(OpenNo::NotThere));
        assert_eq!(on_pc.behind(), None);
    }

    #[test]
    fn a_pipe_with_all_places_taken_says_so() {
        let (on_pc, server) = serve(|mut pipe| _ = line(&mut pipe));
        let first = on_pc.open(&me()).unwrap();
        assert_eq!(on_pc.open(&me()).err(), Some(OpenNo::Busy));
        drop(first);
        server.join().unwrap();
    }

    #[test]
    fn one_that_says_nothing_or_does_not_listen_is_left_in_time() {
        let (end, ends) = std::sync::mpsc::channel::<()>();
        let (on_pc, server) = serve(move |pipe| {
            let _ = ends.recv();
            drop(pipe);
        });
        let mut stream = on_pc.open(&me()).unwrap();
        let start = Instant::now();
        assert_eq!(stream.take(&mut [0; 8], soon(100)), None);
        // More than the pipe holds, and nobody reads it.
        assert!(!stream.send(&vec![b'a'; 1 << 20], soon(100)));
        let taken = start.elapsed();
        assert!(taken >= Duration::from_millis(200) && taken < Duration::from_secs(2), "{taken:?}");
        assert!(stream.quiet(), "still open");
        end.send(()).unwrap();
        server.join().unwrap();
        assert!(!stream.quiet() && !stream.send(b"a", soon(100)));
        assert_eq!(stream.take(&mut [0; 8], soon(100)), Some(0));
        assert_eq!(list(&mut Line::new(stream), None, LONG).err(), Some(No::NotSent));
    }

    #[test]
    fn whatever_else_has_the_pipe_is_not_shown_as_gopeed_custom() {
        let (on_pc, server) = serve(|mut pipe| _ = line(&mut pipe));
        assert_eq!(on_pc.behind(), None, "this test is none");
        server.join().unwrap();
    }

    #[test]
    fn what_comes_unasked_is_seen() {
        let (on_pc, server) = serve(|mut pipe| {
            pipe.write_all(b"hello\n").unwrap();
            line(&mut pipe);
        });
        let mut stream = on_pc.open(&me()).unwrap();
        let until = soon(2000);
        while stream.quiet() {
            assert!(Instant::now() < until);
        }
        drop(stream);
        server.join().unwrap();
    }

    #[test]
    fn the_program_is_taken_out_of_a_command_line() {
        let exe = r"D:\My Tools\gopeed.exe";
        for command in
            [r#""D:\My Tools\gopeed.exe" "%1""#, r"D:\My Tools\gopeed.exe --hidden", r"  D:\My Tools\gopeed.exe"]
        {
            assert_eq!(first_of(command), Some(exe), "{command}");
        }
        assert_eq!(first_of("nothing"), None);
        assert_eq!(first_of(""), None);
    }

    #[test]
    fn only_gopeed_custom_counts_as_installed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Gopeed.exe");
        std::fs::write(&exe, "").unwrap();
        std::fs::write(dir.path().join("libgopeed.dll"), "").unwrap();
        assert!(!is_custom(&exe), "an ordinary one");
        std::fs::write(dir.path().join("FORK.md"), "").unwrap();
        assert!(is_custom(&exe) && real(&exe).unwrap().is_absolute());
        assert!(!is_custom(&dir.path().join("other.exe")) && !is_custom(dir.path()));
        assert!(!real(&exe).unwrap().to_str().unwrap().starts_with(r"\\?\"));
    }
}
