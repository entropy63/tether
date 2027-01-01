//! What of this file is in use: the answer to Windows' question whether it may take the
//! file out of the program again. Several programs load it (the camera service, its
//! monitor, whoever makes the camera), and as long as one has it, it cannot be deleted.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    FreeLibraryAndExitThread, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
};
use windows::Win32::System::Threading::{CreateThread, GetCurrentThread, SetThreadDescription, THREAD_CREATION_FLAGS};

static IN_USE: AtomicUsize = AtomicUsize::new(0);

/// One thing in use. Every object that Windows can hold has one as its last field, and
/// every thread.
pub(crate) struct Counted(());

impl Counted {
    pub fn new() -> Self {
        add();
        Self(())
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        take();
    }
}

pub(crate) fn add() {
    IN_USE.fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn take() {
    IN_USE.fetch_sub(1, Ordering::SeqCst);
}

pub(crate) fn nothing() -> bool {
    IN_USE.load(Ordering::SeqCst) == 0
}

struct Work {
    what: Box<dyn FnOnce() + Send>,
    name: &'static str,
    library: HMODULE,
    counted: Counted,
}

/// A thread that holds this file itself. The count alone would not do: a program that
/// ends its use of COM takes the file out without asking, under a thread that still leaves.
/// The threads of `std` cannot do this, since their last steps are code of this file.
pub(crate) fn spawn(name: &'static str, what: impl FnOnce() + Send + 'static) -> Result<()> {
    // SAFETY: `begin` is in this file, so this is its own handle, with a use added. The
    // work belongs to the thread as soon as there is one, and to us if there is none.
    unsafe {
        let mut library = HMODULE::default();
        let here = PCWSTR(begin as *const () as *const u16);
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, here, &mut library)?;
        let work = Box::into_raw(Box::new(Work { what: Box::new(what), name, library, counted: Counted::new() }));
        match CreateThread(None, 0, Some(begin), Some(work.cast()), THREAD_CREATION_FLAGS(0), None) {
            Ok(thread) => {
                let _ = CloseHandle(thread);
                Ok(())
            }
            Err(e) => {
                drop(Box::from_raw(work));
                let _ = FreeLibrary(library);
                Err(e)
            }
        }
    }
}

unsafe extern "system" fn begin(work: *mut c_void) -> u32 {
    let Work { what, name, library, counted } = *Box::from_raw(work.cast::<Work>());
    let _ = SetThreadDescription(GetCurrentThread(), &HSTRING::from(name));
    let _ = catch_unwind(AssertUnwindSafe(what));
    drop(counted);
    // Nothing of ours may be left here: this lets go of the file and does not come back.
    FreeLibraryAndExitThread(library, 0)
}
