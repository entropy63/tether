//! The media source: Windows' camera service talks to it, never an app itself.
//!
//! It follows Microsoft's page "Frame Server custom media source": waiting for an event
//! never holds our lock, `Pause` is refused, and nothing is opened before `Start`.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use tether_frames::{is_pipe_suffix, Offer};
use windows::core::{implement, w, Error, IUnknown, Ref, Result, GUID, HRESULT};
use windows::Win32::Foundation::{ERROR_SET_NOT_FOUND, E_INVALIDARG, S_OK};
use windows::Win32::Media::KernelStreaming::{IKsControl, IKsControl_Impl, KSCAMERAPROFILE_Legacy, KSIDENTIFIER};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

use crate::activate::attributes;
use crate::stream::Core;
use crate::used::Counted;
use crate::{guard, lock, Safe, ATTR_MOST, ATTR_OWNER, ATTR_PIPE, ATTR_RATE};

/// Where the pictures are.
#[derive(Clone)]
pub(crate) struct Settings {
    pub pipe: String,
    pub owner: String,
}

impl Settings {
    /// `None` for a name that cannot be one of ours.
    pub fn new(pipe: String, owner: String) -> Option<Self> {
        is_pipe_suffix(&pipe).then_some(Self { pipe, owner })
    }
}

/// The four calls about events, the same for the source and for its stream.
macro_rules! events {
    ($of:ident) => {
        impl IMFMediaEventGenerator_Impl for $of {
            // The queue is taken out first: waiting inside must not hold our lock.
            fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
                guard(|| {
                    let queue = self.queue()?;
                    // SAFETY: Media Foundation's own queue, as in the calls below.
                    unsafe { queue.GetEvent(flags.0 as u32) }
                })
            }
            fn BeginGetEvent(&self, back: Ref<IMFAsyncCallback>, state: Ref<IUnknown>) -> Result<()> {
                guard(|| {
                    let queue = self.queue()?;
                    unsafe { queue.BeginGetEvent(back.as_ref(), state.as_ref()) }
                })
            }
            fn EndGetEvent(&self, result: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
                guard(|| {
                    let queue = self.queue()?;
                    unsafe { queue.EndGetEvent(result.as_ref()) }
                })
            }
            fn QueueEvent(
                &self,
                met: u32,
                kind: *const GUID,
                status: HRESULT,
                value: *const PROPVARIANT,
            ) -> Result<()> {
                guard(|| {
                    let queue = self.queue()?;
                    unsafe { queue.QueueEventParamVar(met, kind, status, value) }
                })
            }
        }
    };
}
pub(crate) use events;

#[implement(IMFMediaSourceEx, IKsControl, IMFGetService)]
pub(crate) struct Source {
    state: Mutex<Safe<State>>,
    attributes: Safe<IMFAttributes>,
    _counted: Counted,
}

struct State {
    /// `None` after `Shutdown`.
    queue: Option<IMFMediaEventQueue>,
    descriptor: IMFPresentationDescriptor,
    /// The stream's working part, and the same stream as Windows sees it.
    core: Arc<Core>,
    stream: IMFMediaStream2,
    /// `MENewStream` has been said.
    known: bool,
}

impl Source {
    /// Quick, since Windows makes one just to list the cameras.
    ///
    /// `given` is what Windows and Tether set on the object that makes it. Microsoft's page:
    /// all of it must be found at the source too.
    pub fn make(settings: Option<Settings>, offer: Offer, given: Option<&IMFAttributes>) -> Result<IMFMediaSource> {
        let (core, stream, descriptor) = Core::new(settings, offer)?;
        // SAFETY: plain calls that make objects of Media Foundation.
        let state = unsafe {
            let descriptor = MFCreatePresentationDescriptor(Some(&[Some(descriptor)]))?;
            descriptor.SelectStream(0)?;
            State { queue: Some(MFCreateEventQueue()?), descriptor, core: core.clone(), stream, known: false }
        };
        let source: IMFMediaSourceEx = Self {
            state: Mutex::new(Safe(state)),
            attributes: Safe(describe(given, offer)?),
            _counted: Counted::new(),
        }
        .into();
        let source = IMFMediaSource::from(source);
        core.set_source(&source)?;
        Ok(source)
    }
}

/// Whoever forgets `Shutdown` leaves no thread and no open pipe behind.
impl Drop for Source {
    fn drop(&mut self) {
        let _ = guard(|| {
            let mut state = lock(&self.state);
            state.0.core.end();
            if let Some(queue) = state.0.queue.take() {
                // SAFETY: a plain call on Media Foundation's own object.
                unsafe { queue.Shutdown()? };
            }
            Ok(())
        });
    }
}

/// The source's own store.
fn describe(given: Option<&IMFAttributes>, offer: Offer) -> Result<IMFAttributes> {
    let store = attributes(8)?;
    // SAFETY: plain calls on objects of Media Foundation, or on the store in `Activate`.
    unsafe {
        if let Some(given) = given {
            given.CopyAllItems(&store)?;
            // Every app can read these here, and none needs them.
            store.DeleteItem(&ATTR_PIPE)?;
            store.DeleteItem(&ATTR_OWNER)?;
            store.DeleteItem(&ATTR_MOST)?;
            store.DeleteItem(&ATTR_RATE)?;
        }
        // Microsoft's own samples have it; the page only recommends it.
        if let Ok(profiles) = profiles(offer) {
            store.SetUnknown(&MF_DEVICEMFT_SENSORPROFILE_COLLECTION, &profiles)?;
        }
    }
    Ok(store)
}

/// The profile for apps that ask for none, with all our formats in it.
fn profiles(offer: Offer) -> Result<IMFSensorProfileCollection> {
    // SAFETY: plain calls on objects made here.
    unsafe {
        let profiles = MFCreateSensorProfileCollection()?;
        let profile = MFCreateSensorProfile(&KSCAMERAPROFILE_Legacy, 0, None)?;
        let all = if offer.fast { w!("((RES==;FRT<=60,1;SUT==))") } else { w!("((RES==;FRT<=30,1;SUT==))") };
        profile.AddProfileFilter(0, all)?;
        profiles.AddProfile(&profile)?;
        Ok(profiles)
    }
}

impl Source_Impl {
    fn queue(&self) -> Result<IMFMediaEventQueue> {
        lock(&self.state).0.queue.clone().ok_or_else(|| MF_E_SHUTDOWN.into())
    }
}

events!(Source_Impl);

impl IMFMediaSource_Impl for Source_Impl {
    fn GetCharacteristics(&self) -> Result<u32> {
        guard(|| {
            self.queue()?;
            Ok(MFMEDIASOURCE_IS_LIVE.0 as u32)
        })
    }

    fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
        guard(|| {
            self.queue()?;
            // SAFETY: a plain call on Media Foundation's own object.
            unsafe { lock(&self.state).0.descriptor.Clone() }
        })
    }

    fn Start(&self, given: Ref<IMFPresentationDescriptor>, format: *const GUID, at: *const PROPVARIANT) -> Result<()> {
        guard(|| {
            let mut state = lock(&self.state);
            let state = &mut state.0;
            let queue = state.queue.clone().ok_or_else(|| Error::from(MF_E_SHUTDOWN))?;
            let given = given.as_ref().ok_or_else(|| Error::from(E_INVALIDARG))?;
            if at.is_null() {
                return Err(E_INVALIDARG.into());
            }
            // SAFETY: not null, so it is a GUID by the contract of this call.
            if !format.is_null() && unsafe { *format } != GUID::zeroed() {
                return Err(MF_E_UNSUPPORTED_TIME_FORMAT.into());
            }
            // What the app chose; anything but our own formats is refused here.
            let chosen = state.core.chosen(given)?;
            // SAFETY: plain calls on Media Foundation's own objects.
            unsafe {
                let now = PROPVARIANT::from(MFGetSystemTime());
                queue.QueueEventParamVar(MESourceStarted.0 as u32, &GUID::zeroed(), S_OK, &now)?;
                // The stream was left out: nobody is to be called for it.
                let Some(format) = chosen else { return state.core.halt() };
                let what = if state.known { MEUpdatedStream } else { MENewStream };
                queue.QueueEventParamUnk(what.0 as u32, &GUID::zeroed(), S_OK, &state.stream)?;
                state.known = true;
                state.core.start(format, &now)
            }
        })
    }

    fn Stop(&self) -> Result<()> {
        guard(|| {
            let state = lock(&self.state);
            let queue = state.0.queue.clone().ok_or_else(|| Error::from(MF_E_SHUTDOWN))?;
            state.0.core.stop()?;
            // SAFETY: a plain call on Media Foundation's own object.
            unsafe {
                queue.QueueEventParamVar(MESourceStopped.0 as u32, &GUID::zeroed(), S_OK, &PROPVARIANT::default())
            }
        })
    }

    fn Pause(&self) -> Result<()> {
        guard(|| {
            self.queue()?;
            Err(MF_E_INVALID_STATE_TRANSITION.into())
        })
    }

    fn Shutdown(&self) -> Result<()> {
        guard(|| {
            let mut state = lock(&self.state);
            let queue = state.0.queue.take().ok_or_else(|| Error::from(MF_E_SHUTDOWN))?;
            state.0.core.end();
            // SAFETY: a plain call on Media Foundation's own object.
            unsafe { queue.Shutdown() }
        })
    }
}

impl IMFMediaSourceEx_Impl for Source_Impl {
    /// The store itself, not a copy: Windows keeps what it writes there.
    fn GetSourceAttributes(&self) -> Result<IMFAttributes> {
        guard(|| {
            self.queue()?;
            Ok(self.attributes.0.clone())
        })
    }

    fn GetStreamAttributes(&self, stream: u32) -> Result<IMFAttributes> {
        guard(|| {
            self.queue()?;
            if stream != 0 {
                return Err(MF_E_INVALIDSTREAMNUMBER.into());
            }
            Ok(lock(&self.state).0.core.attributes())
        })
    }

    /// Not used: the pictures are in ordinary memory.
    fn SetD3DManager(&self, _manager: Ref<IUnknown>) -> Result<()> {
        guard(|| self.queue().map(drop))
    }
}

/// There is nothing to turn on this camera: no zoom, no exposure.
fn no_such_set() -> Result<()> {
    Err(ERROR_SET_NOT_FOUND.to_hresult().into())
}

impl IKsControl_Impl for Source_Impl {
    fn KsProperty(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
        no_such_set()
    }
    fn KsMethod(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
        no_such_set()
    }
    fn KsEvent(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
        no_such_set()
    }
}

impl IMFGetService_Impl for Source_Impl {
    fn GetService(&self, _service: *const GUID, _iid: *const GUID, _out: *mut *mut c_void) -> Result<()> {
        Err(MF_E_UNSUPPORTED_SERVICE.into())
    }
}
