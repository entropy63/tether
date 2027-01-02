//! Windows' own "Open" box, for "Send a file" and for a folder.

use std::ffi::c_void;
use std::path::PathBuf;

use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

/// Ask the person for one file. Blocks until the box is closed; `None` if nothing
/// was chosen. `owner` is the window it belongs to.
pub fn pick_file(owner: isize) -> Option<PathBuf> {
    ask(owner, "Send a file to your phone", "Send", false)
}

/// The same for a folder. `title`: what it is for.
pub fn pick_folder(owner: isize, title: &'static str) -> Option<PathBuf> {
    ask(owner, title, "Choose", true)
}

fn ask(owner: isize, title: &'static str, button: &'static str, folder: bool) -> Option<PathBuf> {
    // The box needs a thread of its own kind.
    let asks = move || show(owner, title, button, folder);
    std::thread::Builder::new().name("open-file".into()).spawn(asks).ok()?.join().ok()?
}

fn show(owner: isize, title: &str, button: &str, folder: bool) -> Option<PathBuf> {
    // SAFETY: COM is set up and taken down on this thread; the dialog and its result
    // are released before that, and the returned string is freed.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok().ok()?;
        let chosen = (|| -> windows::core::Result<PathBuf> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let kind = if folder { FOS_PICKFOLDERS } else { Default::default() };
            dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | kind)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            dialog.SetOkButtonLabel(&HSTRING::from(button))?;
            dialog.Show(Some(HWND(owner as *mut c_void)))?;
            let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let chosen = path.to_string();
            CoTaskMemFree(Some(path.0 as *const c_void));
            Ok(PathBuf::from(chosen?))
        })();
        CoUninitialize();
        chosen.ok()
    }
}
