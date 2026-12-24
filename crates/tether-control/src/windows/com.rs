use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT};

/// COM for the current thread, for as long as this lives. Declare it before any
/// COM object, so the objects are released first.
pub struct Com {
    ours: bool,
}

impl Com {
    pub fn new(model: COINIT) -> Self {
        // SAFETY: paired with CoUninitialize below when it succeeded. A thread set
        // up the other way round keeps its own setting and is left alone.
        let ours = unsafe { CoInitializeEx(None, model) }.is_ok();
        Self { ours }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.ours {
            // SAFETY: balances the successful call in `new`.
            unsafe { CoUninitialize() };
        }
    }
}
