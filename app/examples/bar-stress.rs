//! Does the bar "... is viewing this screen" come and go as it must? `bar-stress [rounds] [seed]`
//! runs the app's own `src/screen.rs` with real windows, and with phones that watch for
//! 0 ms to 2 s, one after the other, at once, and both. The windows are on a Windows desktop of
//! their own that is never switched to: nothing of it is seen, and nothing of the installed
//! Tether is touched. Ends with 1 when a rule was broken:
//!
//! * no picture goes out without the bar, and there is never more than one bar;
//! * two seconds after the last viewing there is none, also not one that was there before and
//!   that nobody knows of: every tenth round begins with such a one.

#[cfg(not(windows))]
fn main() {
    println!("Only for Windows.");
}

#[cfg(windows)]
#[path = "../src/screen.rs"]
#[allow(dead_code)]
mod screen;

/// What `screen.rs` uses of the app, without the rest of it.
#[cfg(windows)]
mod phones {
    pub fn changed(_: &tauri::AppHandle) {}
    pub fn device(_: &tauri::AppHandle, _: tether_link::Fingerprint) -> String {
        "a device".into()
    }
}

#[cfg(windows)]
mod shape {
    use tauri::AppHandle;
    use tether_control::shape::Lease;
    use tether_link::screen::{ScreenAsk, ShapeNow};

    pub fn take(_: &AppHandle, _: &ScreenAsk) -> (Option<ShapeNow>, Option<Lease>) {
        (None, None)
    }
    pub fn leftover(_: &AppHandle) -> Option<String> {
        None
    }
    pub fn set_on(_: &AppHandle) -> Option<String> {
        None
    }
    pub fn waits(_: &AppHandle) -> bool {
        false
    }
    pub fn look_again(_: &AppHandle) {}
    pub fn is_owned(_: &AppHandle) -> bool {
        false
    }
}

#[cfg(windows)]
mod theme {
    use tauri::webview::PageLoadPayload;
    use tauri::window::Color;
    use tauri::{AppHandle, WebviewWindow};

    pub fn page_start(_: &AppHandle) -> &'static str {
        ""
    }
    pub fn page_loaded(window: WebviewWindow, _: PageLoadPayload<'_>) {
        let _ = window.eval("window.setBlack(false)");
    }
    pub fn paint(window: &WebviewWindow) {
        let _ = window.theme();
        let _ = window.set_background_color(Some(Color(255, 255, 255, 255)));
    }
}

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |at: usize, or: u32| args.get(at).and_then(|a| a.parse().ok()).unwrap_or(or);
    match args.first().map(String::as_str) {
        Some(screen::FLAG) => stress::pretend_capture(),
        Some(stress::HERE) => stress::run(number(1, 200), number(2, 1)),
        _ => std::process::exit(stress::elsewhere(number(0, 200), number(1, 1))),
    }
}

#[cfg(windows)]
mod stress {
    use std::io::Read;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
    use std::time::{Duration, Instant};

    use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
    use tether_link::screen::{Packet, ScreenAsk, ScreenInfo};
    use tether_link::Fingerprint;
    use windows::core::{w, BOOL, PWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, DESKTOP_CONTROL_FLAGS};
    use windows::Win32::System::Threading::{
        CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, TerminateProcess, WaitForSingleObject,
        PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, InternalGetWindowText, IsWindowVisible, PostMessageW, WM_CLOSE,
    };

    use crate::screen;

    pub const HERE: &str = "--here";
    /// The rule: no bar this long after the last viewing.
    const GONE_BY: Duration = Duration::from_secs(2);

    /// Pictures that went out while no bar was visible, and those among them that came more
    /// than a second after the viewing had begun.
    static BARE: AtomicU32 = AtomicU32::new(0);
    static BARE_LATE: AtomicU32 = AtomicU32::new(0);
    static PICTURES: AtomicU32 = AtomicU32::new(0);
    static MOST: AtomicU32 = AtomicU32::new(0);
    /// A second bar is there because this program has made it.
    static STRAY: AtomicBool = AtomicBool::new(false);

    /// In place of the capture: the size, then a picture every 15 ms.
    pub fn pretend_capture() {
        std::thread::spawn(|| {
            let mut out = std::io::stdout().lock();
            let info = ScreenInfo {
                screens: Vec::new(),
                screen: 0,
                width: 1280,
                height: 720,
                fps: 60,
                shape: None,
                trial_left: None,
            };
            let _ = Packet::Info(info).write(&mut out);
            while (Packet::Video { key: true, data: vec![0; 64] }).write(&mut out).is_ok() {
                std::thread::sleep(Duration::from_millis(15));
            }
        });
        while matches!(std::io::stdin().read(&mut [0; 64]), Ok(1..)) {}
    }

    /// The same again on a desktop of its own. Its exit code, or 2 when it hung.
    pub fn elsewhere(rounds: u32, seed: u32) -> i32 {
        let exe = std::env::current_exe().expect("the program's own path");
        let line = format!("\"{}\" {HERE} {rounds} {seed}", exe.display());
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let mut desktop: Vec<u16> = "tether-bar-stress\0".encode_utf16().collect();
        let start = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            ..Default::default()
        };
        let mut made = PROCESS_INFORMATION::default();
        let mut code = 2;
        // SAFETY: every pointer is to something that outlives the calls. The desktop is held
        // until this process ends, which is after the other one.
        unsafe {
            const GENERIC_ALL: u32 = 0x1000_0000;
            CreateDesktopW(w!("tether-bar-stress"), None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL, None)
                .expect("a desktop");
            let (line, none) = (Some(PWSTR(line.as_mut_ptr())), PROCESS_CREATION_FLAGS(0));
            CreateProcessW(None, line, None, None, true, none, None, None, &start, &mut made).expect("a process");
            let limit = 60_000 + rounds * 8_000;
            if WaitForSingleObject(made.hProcess, limit) == WAIT_OBJECT_0 {
                let _ = GetExitCodeProcess(made.hProcess, &mut code);
            } else {
                println!("it hangs");
                let _ = TerminateProcess(made.hProcess, 2);
            }
        }
        code as i32
    }

    extern "system" fn note_bar(window: HWND, bars: LPARAM) -> BOOL {
        let (mut title, mut process) = ([0; 64], 0);
        // SAFETY: `bars` is the list in the function of that name.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut process));
            let length = InternalGetWindowText(window, &mut title) as usize;
            let bar = String::from_utf16_lossy(&title[..length]) == "Tether screen sharing";
            if bar && process == GetCurrentProcessId() && IsWindowVisible(window).as_bool() {
                (*(bars.0 as *mut Vec<HWND>)).push(window);
            }
        }
        true.into()
    }

    /// Bars that are visible now, whatever Tauri knows of them.
    fn bars() -> Vec<HWND> {
        let mut bars = Vec::new();
        // SAFETY: the list is there until the call is over.
        let _ = unsafe { EnumWindows(Some(note_bar), LPARAM(&raw mut bars as isize)) };
        bars
    }

    /// So that the next round begins without what this one has left over.
    fn clear() {
        while !bars().is_empty() {
            for window in bars() {
                // SAFETY: a message to a window of this process, there or not.
                let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// A bar as an earlier fault may have left it.
    fn stray(app: &AppHandle, round: u32) {
        WebviewWindowBuilder::new(app, format!("stray-{round}"), WebviewUrl::App("screenbar.html".into()))
            .title("Tether screen sharing")
            .decorations(false)
            .focused(false)
            .build()
            .expect("a window");
    }

    fn watch(app: &AppHandle, wait: u32, time: u32) {
        std::thread::sleep(Duration::from_millis(wait.into()));
        let ask = ScreenAsk { screen: None, height: 720, fps: 60, shape: None, size: None, over: None };
        let mut source = match screen::open(app, Fingerprint::of(b"a device"), &ask) {
            Ok(source) => source,
            Err(why) => return println!("not shown: {why:?}"),
        };
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_millis(time.into()) {
            if let Some(Packet::Video { .. }) = source.next(Duration::from_millis(8)) {
                let bars = bars().len() as u32;
                PICTURES.fetch_add(1, SeqCst);
                if !STRAY.load(SeqCst) {
                    MOST.fetch_max(bars, SeqCst);
                }
                if bars == 0 {
                    BARE.fetch_add(1, SeqCst);
                    if begun.elapsed() > Duration::from_secs(1) {
                        BARE_LATE.fetch_add(1, SeqCst);
                    }
                }
            }
        }
    }

    fn rounds(app: &AppHandle, rounds: u32, seed: u32) -> i32 {
        let mut state = seed;
        let mut upto = |most: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) % (most + 1)
        };
        let (mut left_over, mut slowest) = (0, Duration::ZERO);
        for round in 0..rounds {
            STRAY.store(round % 10 == 9, SeqCst);
            if STRAY.load(SeqCst) {
                stray(app, round);
            }
            // When each begins after the one before it, and how long it watches.
            let kind = upto(4);
            let views: Vec<(u32, u32)> = match kind {
                0 => vec![(0, 0)],
                1 => vec![(0, upto(2000))],
                // One phone that ends and begins again, as when it asks for another size.
                2 => (0..3).map(|_| (upto(60), upto(300))).collect(),
                // Two phones.
                3 => vec![(0, upto(600)), (upto(300), upto(600))],
                _ => (0..4).map(|_| (upto(400), upto(500))).collect(),
            };
            std::thread::scope(|scope| {
                if kind == 2 {
                    views.iter().for_each(|&(wait, time)| watch(app, wait, time));
                } else {
                    for (wait, time) in views.iter().copied() {
                        scope.spawn(move || watch(app, wait, time));
                    }
                }
            });
            let over = Instant::now();
            while !bars().is_empty() && over.elapsed() < GONE_BY {
                std::thread::sleep(Duration::from_millis(5));
            }
            let still = bars().len();
            if still > 0 {
                left_over += still;
                let known = app.get_webview_window(screen::BAR).is_some();
                println!("round {round}, {views:?}: {still} left over; Tauri knows of one: {known}");
                clear();
            } else {
                slowest = slowest.max(over.elapsed());
            }
        }
        let (bare, late, most) = (BARE.load(SeqCst), BARE_LATE.load(SeqCst), MOST.load(SeqCst));
        println!("{rounds} rounds, {} pictures", PICTURES.load(SeqCst));
        println!("bars left over: {left_over}; the slowest that went took {slowest:?}");
        println!("pictures without a bar: {bare}, of them {late} after the first second");
        println!("most bars at once: {most}");
        i32::from(left_over > 0 || bare > 0 || most > 1)
    }

    #[tauri::command(async)]
    fn screen_shape() -> std::collections::HashMap<&'static str, bool> {
        [("back", screen::shaped()), ("watched", screen::watched())].into()
    }

    pub fn run(count: u32, seed: u32) {
        let mut context = tauri::generate_context!();
        // Not the folders of the installed Tether.
        context.config_mut().identifier = "app.tether.bar-stress".into();
        screen::set_allowed(true);
        tauri::Builder::default()
            .invoke_handler(tauri::generate_handler![screen_shape])
            .setup(move |app| {
                let app = app.handle().clone();
                std::thread::spawn(move || {
                    let code = rounds(&app, count, seed);
                    app.exit(code);
                });
                Ok(())
            })
            .build(context)
            .expect("the app")
            .run(|_, event| {
                if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                    api.prevent_exit();
                }
            });
    }
}
