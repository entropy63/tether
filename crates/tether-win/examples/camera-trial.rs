//! Trial: does a camera of ours work in the PC's apps? It shows a moving test picture
//! as "Tether phone camera". Tether itself is not touched and need not run.
//!
//! ```text
//! camera-trial check <dll>          loads the DLL into this program only, takes pictures
//! camera-trial install <dll>        puts it in place, after a typed "yes"
//! camera-trial run [--seconds N]    the camera is there until Enter, or N seconds
//! camera-trial remove               takes the DLL away, after a typed "yes"
//! ```
//!
//! `check` changes nothing on the PC. `install` makes one folder with one file and one
//! registry key, and `remove` deletes exactly these. Both need administrator
//! rights, and many PCs are set so that Windows does not ask: so the question is ours.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    trial::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Only for Windows.");
}

#[cfg(windows)]
mod trial {
    use std::ffi::c_void;
    use std::fs::{self, File};
    use std::io::{self, Write};
    use std::os::windows::io::OwnedHandle;
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;
    use std::sync::mpsc::channel;
    use std::sync::{Arc, LazyLock};
    use std::thread;
    use std::time::{Duration, Instant};

    use tether_control::camera_files::{FOLDER, KEY, VERSION};
    use tether_control::camera_setup::{self, Error, Removed};
    use tether_frames::{own_words, test_picture, Ask, Head, Offer, Size};
    use tether_win::camera::{
        Address, Device, Listener, Used, Who, ATTR_MOST, ATTR_OWNER, ATTR_PIPE, ATTR_RATE, CLSID, NAME,
    };
    use windows::core::{s, IUnknown, Interface, Result, BOOL, GUID, HRESULT, HSTRING};
    use windows::Win32::Foundation::{FreeLibrary, E_FAIL};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoInitializeEx, IClassFactory, COINIT_MULTITHREADED};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

    /// `DllGetClassObject`, as every COM DLL has it.
    pub type GetClass = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;

    #[derive(Debug, PartialEq)]
    pub enum Job {
        Check(PathBuf),
        Install(PathBuf),
        Run(Option<Duration>),
        Remove,
    }

    pub fn job(words: &[String]) -> Option<Job> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        Some(match words[..] {
            ["check", dll] => Job::Check(dll.into()),
            ["install", dll] => Job::Install(dll.into()),
            ["run"] => Job::Run(None),
            ["run", "--seconds", seconds] => Job::Run(Some(Duration::from_secs(seconds.parse().ok()?))),
            ["remove"] => Job::Remove,
            _ => return None,
        })
    }

    static BEGIN: LazyLock<Instant> = LazyLock::new(Instant::now);

    fn say(line: &str) {
        // Not `println!`: a closed window must not end the trial with a panic.
        let _ = writeln!(io::stdout(), "{:.3} {line}", BEGIN.elapsed().as_secs_f32());
    }

    /// What Tether would write to its log.
    struct Log;

    impl log::Log for Log {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, record: &log::Record) {
            say(&format!("log: {}", record.args()));
        }
        fn flush(&self) {}
    }

    pub fn main() -> ExitCode {
        LazyLock::force(&BEGIN);
        let _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
        let words: Vec<String> = std::env::args().skip(1).collect();
        let done = match job(&words) {
            Some(Job::Check(dll)) => check(&dll),
            Some(Job::Install(dll)) => install(&dll),
            Some(Job::Run(time)) => run(time),
            Some(Job::Remove) => remove(),
            None => Err("camera-trial check <dll> | install <dll> | run [--seconds N] | remove".into()),
        };
        match done {
            Ok(line) => {
                say(&line);
                ExitCode::SUCCESS
            }
            Err(line) => {
                say(&line);
                ExitCode::FAILURE
            }
        }
    }

    type Answer = std::result::Result<String, String>;

    fn check(dll: &Path) -> Answer {
        let path = std::path::absolute(dll).map_err(|e| e.to_string())?;
        // SAFETY: the DLL given is ours. The function has the type that COM gives it, and is
        // not used after the DLL was let go.
        let seen = unsafe {
            let library =
                LoadLibraryW(&HSTRING::from(path.as_os_str())).map_err(|e| format!("it does not load: {e}"))?;
            let found = GetProcAddress(library, s!("DllGetClassObject")).ok_or("it is no COM DLL")?;
            let get = std::mem::transmute::<unsafe extern "system" fn() -> isize, GetClass>(found);
            // A DLL from before there were 60 says the same to both.
            let seen = look(get, 30).and_then(|usual| Ok(format!("{usual}; with 60: {}", look(get, 60)?)));
            let seen = seen.map_err(|e| format!("failed: {e}"))?;
            FreeLibrary(library).map_err(|e| e.to_string())?;
            seen
        };
        // Its threads hold it until they have left.
        let until = Instant::now() + Duration::from_secs(5);
        // SAFETY: only asks.
        while unsafe { GetModuleHandleW(&HSTRING::from(path.as_os_str())) }.is_ok() {
            if Instant::now() > until {
                return Err("failed: it does not let go of its file".into());
            }
            thread::sleep(Duration::from_millis(1));
        }
        let possible = if Device::possible() { "yes" } else { "no" };
        Ok(format!("{seen}, let go; virtual cameras on this Windows: {possible}; installed: {}", installed()))
    }

    fn installed() -> &'static str {
        match camera_setup::installed() {
            Some(VERSION) => "yes",
            Some(_) => "an older one",
            None => "no",
        }
    }

    fn install(dll: &Path) -> Answer {
        say(&check(dll)?);
        let bytes = fs::read(dll).map_err(|e| e.to_string())?;
        let work = tempfile::tempdir().map_err(|e| e.to_string())?;
        ask(&will_install(&place()?))?;
        camera_setup::add(&bytes, work.path()).map_err(|e| no("installed", &e))?;
        Ok(format!("installed; installed: {}", installed()))
    }

    fn remove() -> Answer {
        let file = place()?;
        ask(&will_remove(&file))?;
        Ok(match camera_setup::remove().map_err(|e| no("removed", &e))? {
            Removed::All => format!("removed; installed: {}", installed()),
            Removed::FileStays => stays(&file),
        })
    }

    fn place() -> std::result::Result<PathBuf, String> {
        camera_setup::file().map_err(|_| "Windows does not say where programs go".into())
    }

    pub fn will_install(file: &Path) -> String {
        format!(
            "This will be done with administrator rights:\n\
             - make the folder \"{FOLDER}\" in Program Files, if it is not there\n\
             - copy the DLL to {}\n\
             - add the registry key {KEY}\n\
             \"camera-trial remove\" takes all of it away again.",
            file.display()
        )
    }

    pub fn will_remove(file: &Path) -> String {
        format!(
            "This will be done with administrator rights:\n\
             - delete the registry key {KEY}\n\
             - delete {}\n\
             - if a program still has that file: stop Windows' camera services FrameServerMonitor and FrameServer. \
             Every camera in use stops; Windows starts the services again when one is needed\n\
             - delete the folder \"{FOLDER}\", if it is empty",
            file.display()
        )
    }

    pub fn stays(file: &Path) -> String {
        format!(
            "removed; one unused file stays until the apps that held it are closed: {}\n\
             Quit the apps that showed the camera, also beside the clock, and run \"camera-trial remove\" again. \
             Or restart the PC and then run it.",
            file.display()
        )
    }

    /// Only the whole word goes on: Windows may not ask anything after this.
    fn ask(what: &str) -> std::result::Result<(), String> {
        println!("{what}\n\nOn many PCs Windows does not ask again. Type yes and press Enter to go on:");
        let mut answer = String::new();
        let _ = io::stdin().read_line(&mut answer);
        if agreed(&answer) {
            Ok(())
        } else {
            Err("nothing was changed".into())
        }
    }

    pub fn agreed(answer: &str) -> bool {
        answer.trim().eq_ignore_ascii_case("yes")
    }

    fn no(what: &str, error: &Error) -> String {
        match error {
            Error::Refused => format!("not {what}: Windows' question was answered with no"),
            Error::Failed => format!("not {what}, see the log line above; installed: {}", installed()),
        }
    }

    fn run(time: Option<Duration>) -> Answer {
        let Some(version) = camera_setup::installed() else {
            return Err("the camera part is not installed: camera-trial install <dll>".into());
        };
        let (_listener, address) = listen(Who::CameraService, say).map_err(|e| format!("no pipe: {e}"))?;
        let log = Box::new(|word: &str| say(&format!("windows: {word}")));
        let device = Device::make(&address, Offer { most: Size::P2160, fast: version == VERSION }, Some(log))
            .map_err(|e| format!("no camera: {e}"))?;
        say(&format!("camera made: \"{NAME}\". Press Enter to end"));

        let (tell, told) = channel();
        thread::spawn(move || {
            // Without a keyboard there is no Enter to wait for.
            if io::stdin().read_line(&mut String::new()).is_ok_and(|length| length > 0) {
                let _ = tell.send(());
            } else {
                loop {
                    thread::park();
                }
            }
        });
        match time {
            Some(time) => drop(told.recv_timeout(time)),
            None => drop(told.recv()),
        }
        drop(device);
        Ok("camera taken away".into())
    }

    /// A moving test picture for everyone who may ask.
    pub fn listen(who: Who, say: impl Fn(&str) + Send + Sync + 'static) -> Result<(Listener, Address)> {
        let say = Arc::new(say);
        Listener::start(
            who,
            Box::new(move |Used { pipe, ask }| {
                say(&format!("pipe: asked {}x{} {}", ask.size.width(), ask.size.height(), ask.fps));
                let say = say.clone();
                thread::spawn(move || say(&format!("pipe: closed after {} pictures", show(pipe, ask))));
            }),
        )
    }

    /// Until the other end closes. How many pictures went out.
    fn show(pipe: OwnedHandle, ask: Ask) -> u32 {
        // One write at a time, so a plain file will do.
        let mut pipe = File::from(pipe);
        let period = Duration::from_secs(1) / u32::from(ask.fps);
        let mut next = Instant::now();
        for number in 0.. {
            let head = Head::picture(ask.size, number).to_bytes();
            let sent = pipe.write_all(&head).and_then(|()| pipe.write_all(&test_picture(ask.size, number)));
            if sent.is_err() {
                return number;
            }
            // Late: go on from now, do not hurry after.
            next = (next + period).max(Instant::now());
            thread::sleep(next - Instant::now());
        }
        u32::MAX
    }

    /// Use the DLL as Windows' camera service would, inside this program, with our own
    /// pipe at the other end: count the formats, take three pictures. `rate`: the most that is
    /// offered.
    pub fn look(get: GetClass, rate: u32) -> Result<String> {
        if !KEY.ends_with(&format!(r"\{{{CLSID:?}}}")) {
            return Err(windows::core::Error::new(E_FAIL, "the registry key is not that of the class"));
        }
        let (_listener, address) = listen(Who::Me, |_| ())?;
        // SAFETY: plain calls of COM and Media Foundation, in the order Microsoft gives.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let mut out = std::ptr::null_mut();
            get(&CLSID, &IClassFactory::IID, &mut out).ok()?;
            let factory = IClassFactory::from_raw(out);
            let activate: IMFActivate = factory.CreateInstance(None)?;
            activate.SetString(&ATTR_PIPE, &HSTRING::from(&address.suffix))?;
            activate.SetString(&ATTR_OWNER, &HSTRING::from(&address.owner))?;
            activate.SetUINT32(&ATTR_MOST, Size::P2160.height() as u32)?;
            activate.SetUINT32(&ATTR_RATE, rate)?;
            let source: IMFMediaSource = activate.ActivateObject()?;
            let seen = pictures(&source);
            let shut = source.Shutdown();
            let (formats, count) = seen?;
            shut?;
            Ok(format!("class ok, {formats} formats, {count} pictures"))
        }
    }

    /// # Safety
    /// `source` must be a source that was not started yet.
    unsafe fn pictures(source: &IMFMediaSource) -> Result<(u32, u32)> {
        let descriptor = source.CreatePresentationDescriptor()?;
        let (mut selected, mut stream) = (BOOL(0), None);
        descriptor.GetStreamDescriptorByIndex(0, &mut selected, &mut stream)?;
        let stream = stream.ok_or(E_FAIL)?;
        let formats = stream.GetMediaTypeHandler()?.GetMediaTypeCount()?;

        source.Start(&descriptor, &GUID::zeroed(), &PROPVARIANT::default())?;
        let object = |event: IMFMediaEvent| IUnknown::try_from(&event.GetValue()?);
        let mut stream = None;
        while stream.is_none() {
            let event = source.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))?;
            if event.GetType()? == MENewStream.0 as u32 {
                stream = Some(object(event)?.cast::<IMFMediaStream>()?);
            }
        }
        let stream = stream.ok_or(E_FAIL)?;
        let mut last = own_words(Size::P720);
        for _ in 0..3 {
            stream.RequestSample(None)?;
            let sample = loop {
                let event = stream.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))?;
                if event.GetType()? == MEMediaSample.0 as u32 {
                    break object(event)?.cast::<IMFSample>()?;
                }
            };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut start, None, Some(&mut length))?;
            let picture = std::slice::from_raw_parts(start, length as usize).to_vec();
            buffer.Unlock()?;
            // One of ours, and another than the one before: it moves.
            if picture == last || !(0..90).any(|number| picture == test_picture(Size::P720, number)) {
                return Err(windows::core::Error::new(E_FAIL, "a picture is not the test picture, or does not move"));
            }
            last = picture;
        }
        Ok((formats, 3))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::trial::{agreed, job, look, stays, will_install, will_remove, Job};

    fn of(line: &str) -> Option<Job> {
        job(&line.split(' ').map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn four_words_and_no_other() {
        assert_eq!(of("check a.dll"), Some(Job::Check(PathBuf::from("a.dll"))));
        assert_eq!(of("install a.dll"), Some(Job::Install(PathBuf::from("a.dll"))));
        assert_eq!(of("run"), Some(Job::Run(None)));
        assert_eq!(of("run --seconds 60"), Some(Job::Run(Some(Duration::from_secs(60)))));
        assert_eq!(of("remove"), Some(Job::Remove));
        for odd in ["", "check", "install", "run 5", "run --seconds x", "remove all", "Remove"] {
            assert_eq!(of(odd), None, "{odd}");
        }
    }

    /// Windows may ask nothing, so all of it is said before, and only a clear yes goes on.
    #[test]
    fn it_says_all_and_waits_for_a_yes() {
        let file = PathBuf::from(r"C:\Program Files\Tether Camera\tether-camera-2.dll");
        let key = r"HKLM\Software\Classes\CLSID\{A6443FA2-0E27-40CA-82F3-B7F3EFAA21A5}";
        for text in [will_install(&file), will_remove(&file)] {
            for part in ["administrator rights", "Tether Camera", key, file.to_str().unwrap()] {
                assert!(text.contains(part), "{part}");
            }
        }
        assert!(will_remove(&file).contains("FrameServerMonitor and FrameServer"));
        assert!(stays(&file).contains("stays until the apps that held it are closed"));
        assert!(["yes", "Yes\r\n", " yes\n"].iter().all(|answer| agreed(answer)));
        assert!(!["", "\r\n", "y", "no", "yes please", "yesyes"].iter().any(|answer| agreed(answer)));
    }

    /// The camera part's code and Tether's own pipe, together for the first time: the
    /// moving picture arrives. Nothing is registered.
    #[test]
    fn the_picture_goes_the_whole_way_inside_this_program() {
        let look = |rate| look(tether_camera::DllGetClassObject, rate).unwrap();
        assert_eq!(
            (look(30), look(60)),
            ("class ok, 10 formats, 3 pictures".into(), "class ok, 18 formats, 3 pictures".into())
        );
    }
}
