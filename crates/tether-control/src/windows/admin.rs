//! The helper for administrator windows. How it is started, and the pipe to it, is in
//! `pipe.rs`; what goes over the pipe is in [`crate::admin`].
//!
//! The helper has no window, reads and writes no files, starts nothing and logs nothing.
//! While nobody does anything it sleeps in one read. It ends with the pipe.

use tether_link::CommandError;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

use super::input;
use super::pipe::{self, Kind};
use crate::admin::{attend, Act, End, Starter, FLAG, MAX_MESSAGE};

const KIND: Kind = Kind { flag: FLAG, name: "tether-admin-", hello: [b'T', 1], longest: MAX_MESSAGE };

/// Starts the real one.
pub fn helper() -> impl Starter {
    pipe::Helper(&KIND)
}

fn serve_with(name: Option<&str>, act: impl FnMut(&Act) -> Result<(), CommandError>) -> i32 {
    let Some(mut pipe) = name.and_then(|n| pipe::connect(&KIND, n)) else { return 1 };
    match attend(&mut pipe, act) {
        End::Closed => 0,
        End::BadMessage => 2,
    }
}

/// All that the helper is: `tether.exe --admin-input <the pipe's name>`. Gives its exit code.
pub fn serve(name: Option<&str>) -> i32 {
    // Before anything is touched: Tether's places are in real pixels.
    // SAFETY: called once, before any window or screen is asked for.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    serve_with(name, input::act)
}
/// The pipe and both checks for real, between ordinary processes: each test starts this test
/// program again as the helper. It gets no administrator rights and presses nothing; it
/// writes down what it was told to do.
#[cfg(test)]
mod tests {
    use super::super::pipe::{own, raw, Talk};
    use super::*;
    use crate::admin::{Link, StartNo};
    use std::os::windows::io::OwnedHandle;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tether_link::types::{Key, Modifier, MouseButton};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_SHARE_NONE, OPEN_EXISTING};
    use windows::Win32::System::Threading::WaitForSingleObject;

    fn new_name() -> String {
        pipe::new_name(&KIND)
    }
    fn pipe_of(name: &str) -> Option<HSTRING> {
        pipe::pipe_of(&KIND, name)
    }
    fn listen(name: &str) -> windows::core::Result<OwnedHandle> {
        pipe::listen(&KIND, name)
    }
    fn start_with(
        launch: impl FnOnce(&str) -> Result<OwnedHandle, StartNo>,
    ) -> Result<(Talk, Arc<OwnedHandle>), StartNo> {
        pipe::start_with(&KIND, launch)
    }

    const ROLE: &str = "TETHER_TEST_ROLE";
    const PIPE: &str = "TETHER_TEST_PIPE";
    const NOTES: &str = "TETHER_TEST_NOTES";
    const DOWN: Act = Act::Button { button: MouseButton::Left, down: true };
    const UP: Act = Act::Button { button: MouseButton::Left, down: false };
    const CTRL: Act = Act::Modifier { modifier: Modifier::Ctrl, down: true };
    const NO_CTRL: Act = Act::Modifier { modifier: Modifier::Ctrl, down: false };

    fn again(program: &Path, role: &str, name: &str, notes: &Path) -> Child {
        const NO_WINDOW: u32 = 0x0800_0000;
        Command::new(program)
            .args(["--exact", "windows::admin::tests::another_process", "--nocapture"])
            .envs([(ROLE, role), (PIPE, name)])
            .env(NOTES, notes)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .unwrap()
    }

    fn me() -> PathBuf {
        std::env::current_exe().unwrap()
    }

    /// Not a test by itself: what the processes that the others start do.
    #[test]
    fn another_process() {
        let Ok(role) = std::env::var(ROLE) else { return };
        let (name, notes) = (std::env::var(PIPE).unwrap(), PathBuf::from(std::env::var_os(NOTES).unwrap()));
        let note = |act: &Act| {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&notes).unwrap();
            writeln!(file, "{:?}", act.message().unwrap()).unwrap();
        };
        let code = match role.as_str() {
            "helper" => serve_with(Some(&name), |act| {
                note(act);
                if *act == Act::Key(Key::Escape) {
                    std::thread::sleep(Duration::from_secs(1));
                }
                if *act == Act::MaskTap {
                    Err(CommandError::Failed)
                } else {
                    Ok(())
                }
            }),
            // Only the way there and back is measured.
            "fast" => serve_with(Some(&name), |_| Ok(())),
            "sleeper" => {
                std::thread::sleep(Duration::from_secs(20));
                9
            }
            "gone" => 7,
            // A helper whose parent is not the one with the pipe.
            "go-between" => again(&me(), "helper", &name, &notes).wait().unwrap().code().unwrap(),
            // Tether itself, which dies while a button and a key are held.
            "tether" => {
                let (mut link, _) = start_with(|name| Ok(again(&me(), "helper", name, &notes).into())).unwrap();
                for act in [DOWN, CTRL] {
                    assert_eq!(link.ask(&act.message().unwrap()), Some(1));
                }
                std::process::abort();
            }
            _ => 8,
        };
        std::process::exit(code);
    }

    struct Notes(tempfile::TempDir);

    impl Notes {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn path(&self) -> PathBuf {
            self.0.path().join("notes")
        }
        fn are(&self, acts: &[Act]) -> bool {
            let lines: String = acts.iter().map(|a| format!("{:?}\n", a.message().unwrap())).collect();
            std::fs::read_to_string(self.path()).unwrap_or_default() == lines
        }
        fn until(&self, acts: &[Act]) {
            let start = Instant::now();
            while !self.are(acts) {
                assert!(start.elapsed() < Duration::from_secs(10), "{:?}", std::fs::read_to_string(self.path()));
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        /// A helper as Tether starts it, but with ordinary rights.
        fn helper(&self) -> (Talk, Arc<OwnedHandle>) {
            start_with(|name| Ok(again(&me(), "helper", name, &self.path()).into())).unwrap()
        }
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

    fn say(link: &mut Talk, act: &Act) -> Option<u8> {
        link.ask(&act.message().unwrap())
    }

    #[test]
    fn what_tether_says_is_done_in_order_and_let_go_when_it_closes_the_pipe() {
        let notes = Notes::new();
        let (mut link, helper) = notes.helper();
        let text = Act::Text("Ä 🙂".repeat(100));
        for act in [&CTRL, &Act::Key(Key::C), &text, &DOWN] {
            assert_eq!(say(&mut link, act), Some(1), "{act:?}");
        }
        assert_eq!(say(&mut link, &Act::MaskTap), Some(3), "what Windows refused is told");
        assert!(notes.are(&[CTRL, Act::Key(Key::C), text.clone(), DOWN, Act::MaskTap]));
        drop(link);
        assert_eq!(code(&helper), 0);
        assert!(notes.are(&[CTRL, Act::Key(Key::C), text, DOWN, Act::MaskTap, UP, NO_CTRL]));
    }

    #[test]
    fn when_tether_dies_the_helper_lets_go_and_ends() {
        let notes = Notes::new();
        let mut tether = again(&me(), "tether", "-", &notes.path());
        assert!(!tether.wait().unwrap().success());
        notes.until(&[DOWN, CTRL, UP, NO_CTRL]);
    }

    #[test]
    fn a_message_that_tether_never_says_ends_it() {
        for bad in [&[99u8, 1][..], &[1, 0], &[0; 16], &[b'x'; MAX_MESSAGE + 40]] {
            let notes = Notes::new();
            let (mut link, helper) = notes.helper();
            assert_eq!(say(&mut link, &DOWN), Some(1));
            assert_eq!(link.ask(bad), None);
            assert!([0, 2].contains(&code(&helper)));
            assert!(notes.are(&[DOWN, UP]));
            assert_eq!(say(&mut link, &DOWN), None, "nobody is there any more");
        }
    }

    #[test]
    fn a_stranger_at_the_pipe_is_turned_away() {
        let notes = Notes::new();
        let mut stranger = None;
        let started = Instant::now();
        let no = start_with(|name| {
            // This process, quicker than the helper.
            let name = pipe_of(name).unwrap();
            let open = |name| unsafe {
                CreateFileW(
                    name,
                    GENERIC_READ.0 | GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    Default::default(),
                    None,
                )
            };
            let pipe = unsafe { own(open(&name).unwrap()) };
            // It even says the right word.
            unsafe { WriteFile(raw(&pipe), Some(&KIND.hello), None, None) }.unwrap();
            // And there is room for one only.
            assert!(open(&name).is_err());
            stranger = Some(pipe);
            Ok(again(&me(), "sleeper", "-", &notes.path()).into())
        });
        assert!(no.is_err());
        assert!(started.elapsed() < Duration::from_secs(5), "nobody was waited for");
        let mut room = [0u8; 8];
        let stranger = stranger.unwrap();
        assert!(unsafe { ReadFile(raw(&stranger), Some(&mut room), None, None) }.is_err(), "it heard something");
    }

    #[test]
    fn the_helper_does_nothing_for_a_tether_that_did_not_start_it() {
        let (name, notes) = (new_name(), Notes::new());
        let _pipe = listen(&name).unwrap();
        // This process has the pipe, and the go-between starts the helper.
        let mut between = again(&me(), "go-between", &name, &notes.path());
        assert_eq!(between.wait().unwrap().code(), Some(1));
        assert!(notes.are(&[]));
    }

    #[test]
    fn the_helper_does_nothing_for_another_program() {
        let notes = Notes::new();
        let copy = notes.0.path().join("other.exe");
        std::fs::copy(me(), &copy).unwrap();
        let mut ended = None;
        let no = start_with(|name| {
            let helper: OwnedHandle = again(&copy, "helper", name, &notes.path()).into();
            ended = helper.try_clone().ok();
            Ok(helper)
        });
        assert!(no.is_err());
        assert_eq!(code(&ended.unwrap()), 1);
        assert!(notes.are(&[]));
    }

    #[test]
    fn a_helper_that_does_not_come_is_not_waited_for() {
        let notes = Notes::new();
        let started = Instant::now();
        assert!(start_with(|_| Ok(again(&me(), "gone", "-", &notes.path()).into())).is_err());
        assert!(matches!(start_with(|_| Err(StartNo::Refused)), Err(StartNo::Refused)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_end_of_the_helper_is_noticed() {
        let notes = Notes::new();
        let (mut link, helper) = notes.helper();
        assert_eq!(say(&mut link, &DOWN), Some(1));
        // As from the Task Manager.
        unsafe { windows::Win32::System::Threading::TerminateProcess(raw(&helper), 5) }.unwrap();
        assert_eq!(code(&helper), 5);
        assert_eq!(say(&mut link, &UP), None);
    }

    #[test]
    fn one_that_hangs_is_given_up() {
        let notes = Notes::new();
        let (mut link, helper) = notes.helper();
        link.patience = Duration::from_millis(100);
        let started = Instant::now();
        assert_eq!(say(&mut link, &Act::Key(Key::Escape)), None);
        assert!(started.elapsed() < Duration::from_millis(900));
        drop(link);
        assert_eq!(code(&helper), 0);
    }

    #[test]
    fn a_pipe_that_is_there_already_is_not_used() {
        let name = new_name();
        let _first = listen(&name).unwrap();
        assert!(listen(&name).is_err());
        assert_ne!(new_name(), new_name());
    }

    #[test]
    fn only_a_name_that_tether_makes_up_is_opened() {
        assert!(pipe_of(&new_name()).is_some());
        let long = format!("{}{}", KIND.name, "0".repeat(33));
        for name in ["", "x", KIND.name, &long, r"C:\file", r"\\pc\pipe\tether-admin-00000000000000000000000000000000"]
        {
            assert!(pipe_of(name).is_none() && serve_with(Some(name), |_| panic!()) == 1, "{name}");
        }
        assert!(pipe_of(&format!("{}{}", KIND.name, "../".repeat(11))[..KIND.name.len() + 32]).is_none());
        assert_eq!(serve_with(None, |_| panic!()), 1);
    }

    /// `cargo test --release -p tether-control --lib -- --ignored --nocapture the_way_there`
    #[test]
    #[ignore = "measures"]
    fn the_way_there_and_back_is_short() {
        let notes = Notes::new();
        let (mut link, _helper) = start_with(|name| Ok(again(&me(), "fast", name, &notes.path()).into())).unwrap();
        let message = Act::Move { dx: 1, dy: 1 }.message().unwrap();
        for (what, pause) in [("one after the other", 0), ("125 a second", 8)] {
            let mut took: Vec<Duration> = (0..if pause == 0 { 20_000 } else { 1_000 })
                .map(|_| {
                    std::thread::sleep(Duration::from_millis(pause));
                    let start = Instant::now();
                    assert_eq!(link.ask(&message), Some(1));
                    start.elapsed()
                })
                .collect();
            took.sort();
            let at = |part: f64| took[(took.len() as f64 * part) as usize];
            println!("{what}: half within {:?}, 99 of 100 within {:?}", at(0.5), at(0.99));
        }
    }
}
