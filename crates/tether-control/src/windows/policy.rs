//! Choosing the default sound output.
//!
//! Windows has no documented call for this. Like the common sound switchers, this
//! uses the COM object behind the Sound control panel, `IPolicyConfig`, which has
//! been the same since Windows 7. It is **undocumented**: a future Windows may
//! change it, in which case choosing an output fails (or the class is not found)
//! and nothing else is affected.
//!
//! The order of the methods was checked against two published declarations:
//! `PolicyConfig.h` (EreTIk, as in AudioEndPointLibrary) and EarTrumpet's
//! `IPolicyConfigWin7`. After the three of `IUnknown` come `GetMixFormat`,
//! `GetDeviceFormat`, `ResetDeviceFormat`, `SetDeviceFormat`,
//! `GetProcessingPeriod`, `SetProcessingPeriod`, `GetShareMode`, `SetShareMode`,
//! `GetPropertyValue`, `SetPropertyValue`, and then `SetDefaultEndpoint`.

use std::ffi::c_void;

use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Media::Audio::{eConsole, eMultimedia, ERole};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, COINIT_MULTITHREADED};

use super::com::Com;

/// `CPolicyConfigClient`
const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
/// `IPolicyConfig`
const INTERFACE: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

#[repr(C)]
struct PolicyConfigVtbl {
    unknown: IUnknown_Vtbl,
    /// The ten methods before the one used here (listed above), never called.
    unused: [usize; 10],
    set_default_endpoint: unsafe extern "system" fn(this: *mut c_void, id: PCWSTR, role: ERole) -> HRESULT,
}

// The method must sit in the fourteenth slot.
const _: () = assert!(std::mem::offset_of!(PolicyConfigVtbl, set_default_endpoint) == 13 * size_of::<usize>());

/// What "Set as default device" does in Windows: the ordinary and media roles. The
/// device for calls is left as it was.
pub fn set_default(id: &str) -> windows::core::Result<()> {
    let _com = Com::new(COINIT_MULTITHREADED);
    let id = HSTRING::from(id);
    // SAFETY: the pointer comes from QueryInterface for exactly this interface, so
    // it starts with a pointer to the table laid out above. `config` owns that one
    // reference and releases it on drop.
    unsafe {
        let class: IUnknown = CoCreateInstance(&CLASS, None, CLSCTX_ALL)?;
        let mut raw: *mut c_void = std::ptr::null_mut();
        class.query(&INTERFACE, &mut raw).ok()?;
        let _config = IUnknown::from_raw(raw);
        let table = *raw.cast::<*const PolicyConfigVtbl>();
        for role in [eConsole, eMultimedia] {
            ((*table).set_default_endpoint)(raw, PCWSTR(id.as_ptr()), role).ok()?;
        }
    }
    Ok(())
}
