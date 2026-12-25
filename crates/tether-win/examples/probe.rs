//! A small program that does the things a broken Windows build trips over, to run on
//! a real PC before an installer is built the same way: thread-local values with
//! clean-up on several threads, locks, and a few Windows
//! calls. Prints what it did and ends with "PROBE OK".

#[cfg(windows)]
fn main() {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;

    static CLEANED: AtomicU32 = AtomicU32::new(0);
    struct Mine(u32);
    impl Drop for Mine {
        fn drop(&mut self) {
            CLEANED.fetch_add(1, Ordering::SeqCst);
        }
    }
    thread_local! {
        static NAME: RefCell<String> = const { RefCell::new(String::new()) };
        static VALUE: RefCell<Option<Mine>> = const { RefCell::new(None) };
    }

    // Where Windows put the program: not 0x140000000 when it was moved.
    // SAFETY: asks about this program.
    let base = unsafe { GetModuleHandleW(None) }.map_or(0, |m| m.0 as usize);
    println!("loaded at {base:#x}");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let threads: Vec<_> = (0..16u32)
        .map(|i| {
            let seen = seen.clone();
            std::thread::Builder::new().name(format!("probe-{i}")).spawn(move || {
                NAME.with_borrow_mut(|n| *n = format!("thread {i}"));
                VALUE.with_borrow_mut(|v| *v = Some(Mine(i)));
                // SAFETY: paired on this thread.
                unsafe {
                    CoInitializeEx(None, COINIT_MULTITHREADED).ok().expect("COM");
                    CoUninitialize();
                }
                let value = VALUE.with_borrow(|v| v.as_ref().map(|m| m.0));
                let name = NAME.with_borrow(Clone::clone);
                assert_eq!(value, Some(i));
                assert_eq!(name, format!("thread {i}"));
                assert_eq!(std::thread::current().name(), Some(format!("probe-{i}").as_str()));
                // SAFETY: no arguments.
                seen.lock().unwrap().push(unsafe { GetCurrentThreadId() });
            })
        })
        .map(|t| t.expect("thread"))
        .collect();
    for thread in threads {
        thread.join().expect("a thread failed");
    }
    let threads = seen.lock().unwrap().len();
    let cleaned = CLEANED.load(Ordering::SeqCst);
    println!("{threads} threads ran, {cleaned} thread-local values cleaned up");
    let folder = std::env::temp_dir().join(format!("tether-probe-{}", std::process::id()));
    std::fs::write(&folder, "probe").expect("write");
    assert_eq!(std::fs::read_to_string(&folder).expect("read"), "probe");
    std::fs::remove_file(&folder).expect("remove");
    assert_eq!((threads, cleaned), (16, 16));
    println!("PROBE OK");
}

#[cfg(not(windows))]
fn main() {}
