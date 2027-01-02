//! What Windows makes first. It carries the settings that Tether gave to the camera, and
//! makes the source when it is asked for.

use std::ffi::c_void;
use std::sync::Mutex;

use tether_frames::{Offer, Size, FAST};
use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, E_UNEXPECTED};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFActivate_Impl, IMFAttributes, IMFAttributes_Impl, IMFMediaSource, MFCreateAttributes,
    MF_ATTRIBUTES_MATCH_TYPE, MF_ATTRIBUTE_TYPE,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

use crate::source::{Settings, Source};
use crate::used::Counted;
use crate::{guard, lock, Safe, ATTR_MOST, ATTR_OWNER, ATTR_PIPE, ATTR_RATE};

/// An empty attribute store of Media Foundation.
pub(crate) fn attributes(room: u32) -> Result<IMFAttributes> {
    let mut store = None;
    // SAFETY: a plain call that fills `store`.
    unsafe { MFCreateAttributes(&mut store, room)? };
    store.ok_or_else(|| E_UNEXPECTED.into())
}

#[implement(IMFActivate)]
pub(crate) struct Activate {
    store: Safe<IMFAttributes>,
    made: Mutex<Option<Safe<IMFMediaSource>>>,
    _counted: Counted,
}

impl Activate {
    pub fn make() -> Result<IUnknown> {
        let activate: IMFActivate =
            Self { store: Safe(attributes(8)?), made: Mutex::new(None), _counted: Counted::new() }.into();
        activate.cast()
    }

    /// A missing or odd one is no error: the source is made all the same and says in its
    /// picture that Tether does not answer.
    fn settings(&self) -> Option<Settings> {
        let text = |key| {
            let (mut text, mut length) = (PWSTR::null(), 0);
            // SAFETY: Media Foundation gives a text of its own, freed here.
            unsafe {
                self.store.0.GetAllocatedString(key, &mut text, &mut length).ok()?;
                let copy = text.to_string().ok();
                CoTaskMemFree(Some(text.0 as *const c_void));
                copy
            }
        };
        Settings::new(text(&ATTR_PIPE)?, text(&ATTR_OWNER)?)
    }

    /// What was not given, or is no number of ours, counts as the least there is.
    fn offer(&self) -> Offer {
        // SAFETY: a plain read.
        let number = |key| unsafe { self.store.0.GetUINT32(key) }.unwrap_or(0);
        let lines = number(&ATTR_MOST) as usize;
        let most = Size::ALL.into_iter().find(|size| size.height() == lines);
        Offer { most: most.unwrap_or(Size::P720), fast: number(&ATTR_RATE) == FAST.into() }
    }
}

impl IMFActivate_Impl for Activate_Impl {
    fn ActivateObject(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        guard(|| {
            if out.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: checked just now; Windows gives a place for one pointer.
            unsafe { *out = std::ptr::null_mut() };
            let mut made = lock(&self.made);
            // SAFETY: a call to our own source, which refuses it once it was shut down.
            let source = match &*made {
                Some(Safe(source)) if unsafe { source.GetCharacteristics() }.is_ok() => source.clone(),
                _ => Source::make(self.settings(), self.offer(), Some(&self.store.0))?,
            };
            *made = Some(Safe(source.clone()));
            // SAFETY: `query` adds a reference to what it writes to `out`.
            unsafe { source.query(iid, out).ok() }
        })
    }

    // Not needed for a source of the camera service, says Microsoft's page.
    fn ShutdownObject(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn DetachObject(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

/// Hand a call over with its pointers as they came: the crate's own function wants
/// slices, which are not to be made from what someone else says.
macro_rules! raw {
    ($self:ident . $name:ident ( $($value:expr),* )) => {
        // SAFETY: the same call with the same values, only on the store inside.
        guard(|| unsafe { (Interface::vtable(&$self.store.0).$name)($self.store.0.as_raw(), $($value),*).ok() })
    };
}

// SAFETY, for all of them: the same call with the same values, only on the store inside.
impl IMFAttributes_Impl for Activate_Impl {
    fn GetItem(&self, key: *const GUID, value: *mut PROPVARIANT) -> Result<()> {
        raw!(self.GetItem(key, value.cast()))
    }
    fn GetItemType(&self, key: *const GUID) -> Result<MF_ATTRIBUTE_TYPE> {
        guard(|| unsafe { self.store.0.GetItemType(key) })
    }
    fn CompareItem(&self, key: *const GUID, value: *const PROPVARIANT) -> Result<BOOL> {
        guard(|| unsafe { self.store.0.CompareItem(key, value) })
    }
    fn Compare(&self, theirs: Ref<IMFAttributes>, how: MF_ATTRIBUTES_MATCH_TYPE) -> Result<BOOL> {
        guard(|| unsafe { self.store.0.Compare(theirs.as_ref(), how) })
    }
    fn GetUINT32(&self, key: *const GUID) -> Result<u32> {
        guard(|| unsafe { self.store.0.GetUINT32(key) })
    }
    fn GetUINT64(&self, key: *const GUID) -> Result<u64> {
        guard(|| unsafe { self.store.0.GetUINT64(key) })
    }
    fn GetDouble(&self, key: *const GUID) -> Result<f64> {
        guard(|| unsafe { self.store.0.GetDouble(key) })
    }
    fn GetGUID(&self, key: *const GUID) -> Result<GUID> {
        guard(|| unsafe { self.store.0.GetGUID(key) })
    }
    fn GetStringLength(&self, key: *const GUID) -> Result<u32> {
        guard(|| unsafe { self.store.0.GetStringLength(key) })
    }
    fn GetString(&self, key: *const GUID, value: PWSTR, room: u32, length: *mut u32) -> Result<()> {
        raw!(self.GetString(key, value, room, length))
    }
    fn GetAllocatedString(&self, key: *const GUID, value: *mut PWSTR, length: *mut u32) -> Result<()> {
        raw!(self.GetAllocatedString(key, value, length))
    }
    fn GetBlobSize(&self, key: *const GUID) -> Result<u32> {
        guard(|| unsafe { self.store.0.GetBlobSize(key) })
    }
    fn GetBlob(&self, key: *const GUID, value: *mut u8, room: u32, length: *mut u32) -> Result<()> {
        raw!(self.GetBlob(key, value, room, length))
    }
    fn GetAllocatedBlob(&self, key: *const GUID, value: *mut *mut u8, length: *mut u32) -> Result<()> {
        raw!(self.GetAllocatedBlob(key, value, length))
    }
    fn GetUnknown(&self, key: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        raw!(self.GetUnknown(key, iid, out))
    }
    fn SetItem(&self, key: *const GUID, value: *const PROPVARIANT) -> Result<()> {
        guard(|| unsafe { self.store.0.SetItem(key, value) })
    }
    fn DeleteItem(&self, key: *const GUID) -> Result<()> {
        guard(|| unsafe { self.store.0.DeleteItem(key) })
    }
    fn DeleteAllItems(&self) -> Result<()> {
        guard(|| unsafe { self.store.0.DeleteAllItems() })
    }
    fn SetUINT32(&self, key: *const GUID, value: u32) -> Result<()> {
        guard(|| unsafe { self.store.0.SetUINT32(key, value) })
    }
    fn SetUINT64(&self, key: *const GUID, value: u64) -> Result<()> {
        guard(|| unsafe { self.store.0.SetUINT64(key, value) })
    }
    fn SetDouble(&self, key: *const GUID, value: f64) -> Result<()> {
        guard(|| unsafe { self.store.0.SetDouble(key, value) })
    }
    fn SetGUID(&self, key: *const GUID, value: *const GUID) -> Result<()> {
        guard(|| unsafe { self.store.0.SetGUID(key, value) })
    }
    fn SetString(&self, key: *const GUID, value: &PCWSTR) -> Result<()> {
        guard(|| unsafe { self.store.0.SetString(key, *value) })
    }
    fn SetBlob(&self, key: *const GUID, value: *const u8, length: u32) -> Result<()> {
        raw!(self.SetBlob(key, value, length))
    }
    fn SetUnknown(&self, key: *const GUID, value: Ref<IUnknown>) -> Result<()> {
        guard(|| unsafe { self.store.0.SetUnknown(key, value.as_ref()) })
    }
    fn LockStore(&self) -> Result<()> {
        guard(|| unsafe { self.store.0.LockStore() })
    }
    fn UnlockStore(&self) -> Result<()> {
        guard(|| unsafe { self.store.0.UnlockStore() })
    }
    fn GetCount(&self) -> Result<u32> {
        guard(|| unsafe { self.store.0.GetCount() })
    }
    fn GetItemByIndex(&self, index: u32, key: *mut GUID, value: *mut PROPVARIANT) -> Result<()> {
        raw!(self.GetItemByIndex(index, key, value.cast()))
    }
    fn CopyAllItems(&self, to: Ref<IMFAttributes>) -> Result<()> {
        guard(|| unsafe { self.store.0.CopyAllItems(to.as_ref()) })
    }
}
