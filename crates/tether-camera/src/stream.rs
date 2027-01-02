//! The one stream of the camera. While an app uses it, two threads work: one takes
//! pictures in from Tether (`line`), one answers the app's requests (`give`).

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tether_frames::{own_words, put, Format, Kind, Offer, Pace, FPS};
use windows::core::{implement, Error, IUnknown, Interface, Ref, Result, Weak, BOOL, GUID, HRESULT};
use windows::Win32::Foundation::{E_UNEXPECTED, S_OK};
use windows::Win32::Media::KernelStreaming::PINNAME_VIDEO_CAPTURE;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

use crate::activate::attributes;
use crate::line::{self, Event};
use crate::source::{events, Settings};
use crate::used::{spawn, Counted};
use crate::{guard, lock, Safe};

const MAX_WAITING: usize = 8;
/// Nothing from Tether for this long: words of our own.
pub(crate) const QUIET: Duration = Duration::from_secs(3);

/// Everything the threads touch.
pub(crate) struct Core {
    inner: Mutex<Safe<Inner>>,
    changed: Condvar,
    /// `None`: the settings did not arrive or are not ours.
    settings: Option<Settings>,
    offer: Offer,
}

struct Inner {
    /// `None` after `Shutdown`.
    queue: Option<IMFMediaEventQueue>,
    /// Not held: a source that nobody holds any more ends itself.
    source: Option<Weak<IMFMediaSource>>,
    descriptor: IMFStreamDescriptor,
    attributes: IMFAttributes,
    /// Tokens of the requests not answered yet, oldest first (`None`: a request without one).
    waiting: VecDeque<Option<IUnknown>>,
    /// The last picture of Tether and when anything last came from it.
    picture: Option<Arc<Vec<u8>>>,
    heard: Option<Instant>,
    /// Until then the first picture of this use is waited for. Otherwise every start
    /// would begin with a flash of "Tether is not answering".
    first_by: Option<Instant>,
    pace: Pace,
    /// The use that is on now; its threads leave when it is another.
    run: Option<Arc<Run>>,
    paused: bool,
    /// Stopped by `SetStreamState`, so the same call can start it again.
    halted: bool,
}

/// One use of the camera, from start to stop.
pub(crate) struct Run {
    pub ended: Event,
    pub format: Format,
}

impl Inner {
    fn is_on(&self, run: &Run) -> bool {
        self.run.as_ref().is_some_and(|r| std::ptr::eq(&**r, run))
    }

    fn queue(&self) -> Result<IMFMediaEventQueue> {
        self.queue.clone().ok_or_else(|| MF_E_SHUTDOWN.into())
    }

    /// End the use that is on. The requests nobody answers any more are given back, to
    /// be let go without our lock.
    fn leave(&mut self) -> VecDeque<Option<IUnknown>> {
        if let Some(run) = self.run.take() {
            run.ended.set();
        }
        self.picture = None;
        self.heard = None;
        self.first_by = None;
        self.paused = false;
        self.halted = false;
        std::mem::take(&mut self.waiting)
    }
}

impl Core {
    pub fn new(settings: Option<Settings>, offer: Offer) -> Result<(Arc<Self>, IMFMediaStream2, IMFStreamDescriptor)> {
        let descriptor = descriptor(offer)?;
        let store = attributes(4)?;
        describe(&store)?;
        let inner = Inner {
            // SAFETY: a plain call that makes an object of Media Foundation.
            queue: Some(unsafe { MFCreateEventQueue()? }),
            source: None,
            descriptor: descriptor.clone(),
            attributes: store,
            waiting: VecDeque::new(),
            picture: None,
            heard: None,
            first_by: None,
            pace: Pace::new(FPS),
            run: None,
            paused: false,
            halted: false,
        };
        let core = Arc::new(Self { inner: Mutex::new(Safe(inner)), changed: Condvar::new(), settings, offer });
        let stream: IMFMediaStream2 = Stream { core: core.clone(), _counted: Counted::new() }.into();
        Ok((core, stream, descriptor))
    }

    pub fn set_source(&self, source: &IMFMediaSource) -> Result<()> {
        lock(&self.inner).0.source = Some(source.downgrade()?);
        Ok(())
    }

    pub fn attributes(&self) -> IMFAttributes {
        lock(&self.inner).0.attributes.clone()
    }

    /// The format an app chose. `None`: it left the stream out.
    pub fn chosen(&self, given: &IMFPresentationDescriptor) -> Result<Option<Format>> {
        let (mut selected, mut stream) = (BOOL(0), None);
        // SAFETY: fills the two places.
        unsafe { given.GetStreamDescriptorByIndex(0, &mut selected, &mut stream)? };
        let stream: IMFStreamDescriptor = stream.ok_or_else(|| Error::from(E_UNEXPECTED))?;
        selected.as_bool().then(|| self.current(&stream)).transpose()
    }

    /// Only what was offered: Media Foundation itself lets a caller set anything. Of the rate it is
    /// only looked whether it is the fast one, and a size that has none of it gets the other.
    fn current(&self, stream: &IMFStreamDescriptor) -> Result<Format> {
        // SAFETY: plain calls on the descriptor's own objects.
        let (subtype, size, rate) = unsafe {
            let current = stream.GetMediaTypeHandler()?.GetCurrentMediaType()?;
            let rate = current.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            (current.GetGUID(&MF_MT_SUBTYPE)?, current.GetUINT64(&MF_MT_FRAME_SIZE)?, rate)
        };
        let fast = (rate >> 32) > u64::from(FPS) * (rate & 0xFFFF_FFFF);
        let same = |f: &Format| guid(f.kind) == subtype && pair(f.size.width(), f.size.height()) == size;
        let offered: Vec<_> = self.offer.formats().into_iter().filter(same).collect();
        let found = offered.iter().find(|f| (f.fps > FPS) == fast).or(offered.last());
        found.copied().ok_or_else(|| MF_E_INVALIDMEDIATYPE.into())
    }

    pub fn start(self: &Arc<Self>, format: Format, now: &PROPVARIANT) -> Result<()> {
        let run = Arc::new(Run { ended: Event::new()?, format });
        let mut inner = lock(&self.inner);
        let queue = inner.0.queue()?;
        let left = inner.0.leave();
        inner.0.pace = Pace::new(format.fps);
        inner.0.first_by = self.settings.as_ref().map(|_| Instant::now() + QUIET);
        inner.0.run = Some(run.clone());
        // Under the lock, so that no picture can come before it.
        // SAFETY: a plain call on Media Foundation's own object.
        let said = unsafe { queue.QueueEventParamVar(MEStreamStarted.0 as u32, &GUID::zeroed(), S_OK, now) };
        drop(inner);
        drop(left);
        // Threads of an older use may sleep on this.
        self.changed.notify_all();

        let (core, on) = (self.clone(), run.clone());
        let mut started = said.and_then(|()| spawn("tether-camera-give", move || give(&core, &on)));
        if let (Ok(()), Some(settings)) = (&started, self.settings.clone()) {
            let core = self.clone();
            started = spawn("tether-camera-line", move || line::read(&core, &run, &settings));
        }
        if started.is_err() {
            let left = lock(&self.inner).0.leave();
            drop(left);
            self.changed.notify_all();
        }
        started
    }

    /// Does not wait for the threads: they leave by themselves.
    pub fn stop(&self) -> Result<()> {
        let mut inner = lock(&self.inner);
        let left = inner.0.leave();
        let said = inner.0.queue().and_then(|queue| stopped(&queue));
        drop(inner);
        drop(left);
        self.changed.notify_all();
        said
    }

    /// As [`stop`](Self::stop), but says so only if something was on, and can go on again.
    pub fn halt(&self) -> Result<()> {
        let was = lock(&self.inner).0.run.is_some();
        if was {
            self.stop()?;
            lock(&self.inner).0.halted = true;
        }
        Ok(())
    }

    /// For good.
    pub fn end(&self) {
        let mut inner = lock(&self.inner);
        let left = inner.0.leave();
        let (queue, source) = (inner.0.queue.take(), inner.0.source.take());
        drop(inner);
        self.changed.notify_all();
        if let Some(queue) = queue {
            // SAFETY: a plain call on Media Foundation's own object.
            let _ = unsafe { queue.Shutdown() };
        }
        drop((left, source));
    }

    /// Tether is there, but there is no new picture.
    pub fn heard(&self, run: &Run) {
        let mut inner = lock(&self.inner);
        if inner.0.is_on(run) {
            inner.0.heard = Some(Instant::now());
        }
    }

    /// Gives back the memory of an older picture, for the next one.
    pub fn picture(&self, run: &Run, picture: Vec<u8>) -> Option<Vec<u8>> {
        let mut inner = lock(&self.inner);
        if !inner.0.is_on(run) {
            return None;
        }
        let old = inner.0.picture.replace(Arc::new(picture));
        inner.0.heard = Some(Instant::now());
        inner.0.first_by = None;
        inner.0.pace.fresh();
        drop(inner);
        self.changed.notify_all();
        old.and_then(|old| Arc::try_unwrap(old).ok())
    }

    /// Tether was not there, or is gone: do not wait for a first picture any longer.
    pub fn alone(&self, run: &Run) {
        let mut inner = lock(&self.inner);
        if inner.0.is_on(run) && inner.0.first_by.take().is_some() {
            drop(inner);
            self.changed.notify_all();
        }
    }
}

fn stopped(queue: &IMFMediaEventQueue) -> Result<()> {
    // SAFETY: a plain call on Media Foundation's own object.
    unsafe { queue.QueueEventParamVar(MEStreamStopped.0 as u32, &GUID::zeroed(), S_OK, &PROPVARIANT::default()) }
}

/// Answers the requests, one at a time. The only place that gives pictures out.
fn give(core: &Core, run: &Run) {
    let mut words = None;
    let mut inner = lock(&core.inner);
    while inner.0.is_on(run) {
        if inner.0.waiting.is_empty() || inner.0.paused {
            // Nobody asks: sleep until somebody does.
            inner = core.changed.wait(inner).unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        let now = Instant::now();
        let due = inner.0.first_by.filter(|by| *by > now).unwrap_or_else(|| inner.0.pace.due(now));
        if due > now {
            inner = core.changed.wait_timeout(inner, due - now).unwrap_or_else(PoisonError::into_inner).0;
            continue;
        }
        let quiet = inner.0.heard.is_none_or(|at| now.duration_since(at) > QUIET);
        let picture = inner.0.picture.clone().filter(|_| !quiet);
        let token = inner.0.waiting.pop_front().flatten();
        inner.0.pace.given(now);
        drop(inner);
        // Copied without the lock: up to 12 MB take a moment, and Stop must not wait for it.
        let bytes = match &picture {
            Some(picture) => &picture[..],
            None => &words.get_or_insert_with(|| own_words(run.format.size))[..],
        };
        let made = sample(run.format, bytes, token.as_ref());
        // Before the lock, so that its memory can be used again.
        drop(picture);
        inner = lock(&core.inner);
        if !inner.0.is_on(run) {
            return;
        }
        match (made, &inner.0.queue) {
            // SAFETY: a plain call on Media Foundation's own object. It only puts the
            // event in line, so it may be made under the lock; that way no picture
            // comes after "stopped".
            (Ok(sample), Some(queue)) => {
                let _ = unsafe { queue.QueueEventParamUnk(MEMediaSample.0 as u32, &GUID::zeroed(), S_OK, &sample) };
            }
            // No memory at the moment: an app that never gets its answer would hang.
            _ => inner.0.waiting.push_front(token),
        }
    }
}

fn sample(format: Format, picture: &[u8], token: Option<&IUnknown>) -> Result<IMFSample> {
    let Format { kind, size, fps } = format;
    // SAFETY: the buffer is ours alone until it is given out; what is made into a slice
    // is exactly the memory that `Lock2DSize` names, and only until `Unlock2D`.
    unsafe {
        let buffer = MFCreate2DMediaBuffer(size.width() as u32, size.height() as u32, guid(kind).data1, false)?;
        let flat: IMF2DBuffer2 = buffer.cast()?;
        let (mut first, mut pitch) = (std::ptr::null_mut(), 0);
        let (mut start, mut length) = (std::ptr::null_mut(), 0);
        flat.Lock2DSize(MF2DBuffer_LockFlags_Write, &mut first, &mut pitch, &mut start, &mut length)?;
        // Ours is top-down, so the rows start at `start`; `put` checks that all fits.
        let fits = pitch > 0
            && !start.is_null()
            && first == start
            && put(kind, size, picture, std::slice::from_raw_parts_mut(start, length as usize), pitch as usize);
        flat.Unlock2D()?;
        if !fits {
            return Err(E_UNEXPECTED.into());
        }
        buffer.SetCurrentLength(flat.GetContiguousLength()?)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(MFGetSystemTime())?;
        sample.SetSampleDuration(10_000_000 / i64::from(fps))?;
        if let Some(token) = token {
            sample.SetUnknown(&MFSampleExtension_Token, token)?;
        }
        Ok(sample)
    }
}

fn guid(kind: Kind) -> GUID {
    match kind {
        Kind::Nv12 => MFVideoFormat_NV12,
        Kind::Yuy2 => MFVideoFormat_YUY2,
    }
}

/// Two numbers as Media Foundation keeps them in one.
fn pair(a: usize, b: usize) -> u64 {
    (a as u64) << 32 | b as u64
}

fn media_type(format: Format) -> Result<IMFMediaType> {
    let Format { kind, size, fps } = format;
    let bits = if kind == Kind::Nv12 { 12 } else { 16 };
    let rate = size.width() as u32 * size.height() as u32 * bits * u32::from(fps);
    // SAFETY: plain calls on an object made here.
    unsafe {
        let made = MFCreateMediaType()?;
        made.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        made.SetGUID(&MF_MT_SUBTYPE, &guid(kind))?;
        made.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        made.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        made.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.width(), size.height()))?;
        made.SetUINT64(&MF_MT_FRAME_RATE, pair(fps.into(), 1))?;
        made.SetUINT32(&MF_MT_AVG_BITRATE, rate)?;
        made.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        made.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        made.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        made.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        Ok(made)
    }
}

fn descriptor(offer: Offer) -> Result<IMFStreamDescriptor> {
    let types = offer.formats().into_iter().map(|format| media_type(format).map(Some));
    let types = types.collect::<Result<Vec<_>>>()?;
    // SAFETY: plain calls on objects made here.
    unsafe {
        let made = MFCreateStreamDescriptor(0, &types)?;
        made.GetMediaTypeHandler()?.SetCurrentMediaType(types[0].as_ref())?;
        describe(&made)?;
        Ok(made)
    }
}

/// What the camera service wants to know of a stream; it looks in both places.
fn describe(store: &IMFAttributes) -> Result<()> {
    // SAFETY: plain calls on Media Foundation's own object.
    unsafe {
        store.SetGUID(&MF_DEVICESTREAM_STREAM_CATEGORY, &PINNAME_VIDEO_CAPTURE)?;
        store.SetUINT32(&MF_DEVICESTREAM_STREAM_ID, 0)?;
        store.SetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED, 1)?;
        store.SetUINT32(&MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES, MFFrameSourceTypes_Color.0 as u32)
    }
}

/// The stream as Windows sees it. It only hands over.
#[implement(IMFMediaStream2)]
struct Stream {
    core: Arc<Core>,
    _counted: Counted,
}

impl Stream_Impl {
    fn queue(&self) -> Result<IMFMediaEventQueue> {
        lock(&self.core.inner).0.queue()
    }
}

events!(Stream_Impl);

impl IMFMediaStream_Impl for Stream_Impl {
    fn GetMediaSource(&self) -> Result<IMFMediaSource> {
        guard(|| {
            let source = lock(&self.core.inner).0.source.clone();
            source.and_then(|source| source.upgrade()).ok_or_else(|| MF_E_SHUTDOWN.into())
        })
    }

    fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
        guard(|| {
            let inner = lock(&self.core.inner);
            inner.0.queue()?;
            Ok(inner.0.descriptor.clone())
        })
    }

    fn RequestSample(&self, token: Ref<IUnknown>) -> Result<()> {
        guard(|| {
            let mut inner = lock(&self.core.inner);
            inner.0.queue()?;
            if inner.0.run.is_none() {
                return Err(MF_E_INVALIDREQUEST.into());
            }
            if inner.0.waiting.len() >= MAX_WAITING {
                return Err(MF_E_NOTACCEPTING.into());
            }
            inner.0.waiting.push_back(token.cloned());
            drop(inner);
            self.core.changed.notify_all();
            Ok(())
        })
    }
}

impl IMFMediaStream2_Impl for Stream_Impl {
    fn SetStreamState(&self, state: MF_STREAM_STATE) -> Result<()> {
        guard(|| {
            let mut inner = lock(&self.core.inner);
            inner.0.queue()?;
            match state {
                MF_STREAM_STATE_RUNNING if inner.0.halted => {
                    // The format may have been changed in between.
                    let descriptor = inner.0.descriptor.clone();
                    drop(inner);
                    let format = self.core.current(&descriptor)?;
                    // SAFETY: a plain call.
                    return self.core.start(format, &PROPVARIANT::from(unsafe { MFGetSystemTime() }));
                }
                MF_STREAM_STATE_RUNNING => inner.0.paused = false,
                MF_STREAM_STATE_PAUSED if inner.0.run.is_some() => inner.0.paused = true,
                // So the pipe closes, and Tether knows.
                MF_STREAM_STATE_STOPPED => {
                    drop(inner);
                    return self.core.halt();
                }
                _ => return Err(MF_E_INVALID_STATE_TRANSITION.into()),
            }
            drop(inner);
            self.core.changed.notify_all();
            Ok(())
        })
    }

    fn GetStreamState(&self) -> Result<MF_STREAM_STATE> {
        guard(|| {
            let inner = lock(&self.core.inner);
            inner.0.queue()?;
            Ok(match (&inner.0.run, inner.0.paused) {
                (None, _) => MF_STREAM_STATE_STOPPED,
                (Some(_), true) => MF_STREAM_STATE_PAUSED,
                (Some(_), false) => MF_STREAM_STATE_RUNNING,
            })
        })
    }
}
