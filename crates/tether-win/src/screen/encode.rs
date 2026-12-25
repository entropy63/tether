//! H.264 through Media Foundation: the graphics card's encoder when there is one
//! that takes our device, Windows' own otherwise.

use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};

use windows::core::{Interface, Result, GUID, PWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;

/// One encoded picture.
pub(super) struct Unit {
    pub key: bool,
    pub data: Vec<u8>,
}

pub(super) struct Encoder {
    transform: IMFTransform,
    /// Hardware encoders say when they want a picture and when they have one.
    events: Option<IMFMediaEventGenerator>,
    codec: Option<ICodecAPI>,
    /// Takes textures directly.
    on_card: bool,
    _manager: Option<IMFDXGIDeviceManager>,
    staging: Option<ID3D11Texture2D>,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    width: u32,
    height: u32,
    /// Pictures asked for and not yet given.
    wanted: u32,
    /// The stream's settings (SPS and PPS), for encoders that give them apart.
    header: Vec<u8>,
    pub name: String,
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// A setting the encoder may not know: then its own default stays.
fn set(codec: &Option<ICodecAPI>, what: &GUID, value: VARIANT) {
    if let Some(codec) = codec {
        // SAFETY: a valid GUID and value.
        let _ = unsafe { codec.SetValue(what, &value) };
    }
}

fn types(transform: &IMFTransform, width: u32, height: u32, fps: u32, bitrate: u32) -> Result<()> {
    // SAFETY: media types made here and given to the transform that asked for none.
    unsafe {
        let video = |subtype: &GUID| -> Result<IMFMediaType> {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            Ok(t)
        };
        // Output first: an encoder says what it takes only after that.
        let out = video(&MFVideoFormat_H264)?;
        out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate / 5 * 4)?;
        out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
        transform.SetOutputType(0, &out, 0)?;
        transform.SetInputType(0, &video(&MFVideoFormat_NV12)?, 0)?;
    }
    Ok(())
}

/// The encoders Windows lists for NV12 to H.264, hardware or not.
fn listed(hardware: bool) -> Vec<IMFActivate> {
    let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
    let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
    let flags = if hardware { MFT_ENUM_FLAG_HARDWARE } else { MFT_ENUM_FLAG_SYNCMFT };
    let mut found: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: Windows gives an array of `count` entries, taken out and then freed.
    unsafe {
        let listed = MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&input),
            Some(&output),
            &mut found,
            &mut count,
        );
        if listed.is_err() || found.is_null() {
            return Vec::new();
        }
        let all = (0..count as usize).filter_map(|i| std::ptr::read(found.add(i))).collect();
        CoTaskMemFree(Some(found as *const _));
        all
    }
}

fn friendly_name(activate: &IMFActivate) -> String {
    let (mut text, mut length) = (PWSTR::null(), 0);
    // SAFETY: Windows allocates the string; it is freed after copying.
    unsafe {
        if activate.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut text, &mut length).is_err() {
            return "encoder".into();
        }
        let name = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const _));
        name
    }
}

impl Encoder {
    pub fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> Result<Self> {
        let mut last = windows::core::Error::from(E_FAIL);
        for activate in listed(true) {
            // SAFETY: activating a listed encoder.
            let made = unsafe { activate.ActivateObject::<IMFTransform>() };
            let name = friendly_name(&activate);
            match made.and_then(|t| Self::set_up(t, name.clone(), true, device, context, width, height, fps, bitrate)) {
                Ok(e) => return Ok(e),
                // Another card's encoder, on a PC with two.
                Err(e) => {
                    log::warn!("screen: {name} not used: {e}");
                    last = e;
                }
            }
        }
        // SAFETY: Windows' own H.264 encoder.
        let own = unsafe { CoCreateInstance::<_, IMFTransform>(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER) };
        match own.and_then(|t| {
            Self::set_up(t, "Windows H.264".into(), false, device, context, width, height, fps, bitrate)
        }) {
            Ok(e) => Ok(e),
            Err(e) => {
                log::warn!("screen: no encoder: {e}");
                Err(last)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn set_up(
        transform: IMFTransform,
        name: String,
        hardware: bool,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> Result<Self> {
        // SAFETY: COM calls on a new transform, in the order Media Foundation asks.
        unsafe {
            let (mut events, mut manager) = (None, None);
            if hardware {
                let attributes = transform.GetAttributes()?;
                attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                if attributes.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) != 0 {
                    let mut token = 0;
                    let mut made: Option<IMFDXGIDeviceManager> = None;
                    MFCreateDXGIDeviceManager(&mut token, &mut made)?;
                    let made = made.ok_or(windows::core::Error::from(E_FAIL))?;
                    made.ResetDevice(device, token)?;
                    transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, made.as_raw() as usize)?;
                    manager = Some(made);
                }
                events = Some(transform.cast::<IMFMediaEventGenerator>()?);
            }
            let codec = transform.cast::<ICodecAPI>().ok();
            set(&codec, &CODECAPI_AVLowLatencyMode, VARIANT::from(true));
            set(
                &codec,
                &CODECAPI_AVEncCommonRateControlMode,
                VARIANT::from(eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32),
            );
            set(&codec, &CODECAPI_AVEncCommonMeanBitRate, VARIANT::from(bitrate / 5 * 4));
            set(&codec, &CODECAPI_AVEncCommonMaxBitRate, VARIANT::from(bitrate));
            set(&codec, &CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32));
            set(&codec, &CODECAPI_AVEncMPVGOPSize, VARIANT::from(fps * 10));
            types(&transform, width, height, fps, bitrate)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self {
                transform,
                events,
                codec,
                on_card: manager.is_some(),
                _manager: manager,
                staging: None,
                device: device.clone(),
                context: context.clone(),
                width,
                height,
                wanted: 0,
                header: Vec::new(),
                name,
            })
        }
    }

    pub fn on_card(&self) -> bool {
        self.on_card
    }

    /// The picture in ordinary memory, for an encoder that does not take textures.
    fn read_back(&mut self, picture: &ID3D11Texture2D) -> Result<IMFMediaBuffer> {
        let (w, h) = (self.width as usize, self.height as usize);
        // SAFETY: the staging copy has the picture's size and format, so a mapped
        // row is at least `w` bytes and the colour plane starts after `h` rows.
        unsafe {
            if self.staging.is_none() {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                picture.GetDesc(&mut desc);
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                desc.MiscFlags = 0;
                self.device.CreateTexture2D(&desc, None, Some(&mut self.staging))?;
            }
            let staging = self.staging.as_ref().ok_or(windows::core::Error::from(E_FAIL))?;
            self.context.CopyResource(staging, picture);
            let size = w * h * 3 / 2;
            let buffer = MFCreateMemoryBuffer(size as u32)?;
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let mut to = std::ptr::null_mut();
            let locked = buffer.Lock(&mut to, None, None);
            if locked.is_ok() {
                let from = mapped.pData as *const u8;
                for row in 0..h * 3 / 2 {
                    std::ptr::copy_nonoverlapping(from.add(row * mapped.RowPitch as usize), to.add(row * w), w);
                }
            }
            self.context.Unmap(staging, 0);
            locked?;
            buffer.Unlock()?;
            buffer.SetCurrentLength(size as u32)?;
            Ok(buffer)
        }
    }

    fn give(&mut self, picture: &ID3D11Texture2D, time: i64, length: i64) -> Result<()> {
        // SAFETY: the sample holds its own reference to the buffer.
        unsafe {
            let buffer = if self.on_card {
                MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, picture, 0, false)?
            } else {
                self.read_back(picture)?
            };
            if self.on_card {
                let flat: IMF2DBuffer = buffer.cast()?;
                buffer.SetCurrentLength(flat.GetContiguousLength()?)?;
            }
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(length)?;
            self.transform.ProcessInput(0, &sample, 0)
        }
    }

    /// One encoded picture, if the encoder has one ready.
    fn take(&mut self) -> Result<Option<Unit>> {
        // SAFETY: the output structure's sample and events are released here.
        unsafe {
            let stream = self.transform.GetOutputStreamInfo(0)?;
            let ours = stream.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) == 0;
            let sample = if ours {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(stream.cbSize.max(self.width * self.height))?)?;
                Some(sample)
            } else {
                None
            };
            let mut out = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            let done = self.transform.ProcessOutput(0, &mut out, &mut status);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            drop(ManuallyDrop::take(&mut out[0].pEvents));
            match done {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let new = self.transform.GetOutputAvailableType(0, 0)?;
                    self.transform.SetOutputType(0, &new, 0)?;
                    return Ok(None);
                }
                Err(e) => return Err(e),
            }
            let Some(sample) = sample else { return Ok(None) };
            let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut bytes, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut bytes, None, Some(&mut length))?;
            let mut data = std::slice::from_raw_parts(bytes, length as usize).to_vec();
            buffer.Unlock()?;
            if key && !has_header(&data) {
                if self.header.is_empty() {
                    self.header = self.sequence_header();
                }
                let mut whole = self.header.clone();
                whole.append(&mut data);
                data = whole;
            }
            Ok(Some(Unit { key, data }))
        }
    }

    fn sequence_header(&self) -> Vec<u8> {
        // SAFETY: the blob is copied into a buffer of the size Windows gave.
        unsafe {
            let Ok(current) = self.transform.GetOutputCurrentType(0) else { return Vec::new() };
            let Ok(size) = current.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else { return Vec::new() };
            let mut blob = vec![0; size as usize];
            if current.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut blob, None).is_err() {
                return Vec::new();
            }
            blob
        }
    }

    /// Take in the hardware encoder's news, and what it has ready.
    fn listen(&mut self, out: &mut Vec<Unit>) -> Result<()> {
        let Some(events) = self.events.clone() else { return Ok(()) };
        // SAFETY: asks without waiting.
        while let Ok(event) = unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
            // SAFETY: reading the kind of a received event.
            let kind = unsafe { event.GetType()? };
            if kind == METransformNeedInput.0 as u32 {
                self.wanted += 1;
            } else if kind == METransformHaveOutput.0 as u32 {
                out.extend(self.take()?);
            }
        }
        Ok(())
    }

    /// What became ready since the last call.
    pub fn ready(&mut self) -> Result<Vec<Unit>> {
        let mut out = Vec::new();
        self.listen(&mut out)?;
        Ok(out)
    }

    /// Encode one picture. `time` and `length` are in units of 100 ns.
    pub fn encode(&mut self, picture: &ID3D11Texture2D, time: i64, length: i64, key: bool) -> Result<Vec<Unit>> {
        if key {
            set(&self.codec, &CODECAPI_AVEncVideoForceKeyFrame, VARIANT::from(1u32));
        }
        let mut out = Vec::new();
        if self.events.is_some() {
            let until = Instant::now() + Duration::from_millis(500);
            while self.wanted == 0 {
                self.listen(&mut out)?;
                if Instant::now() > until {
                    return Err(E_FAIL.into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            self.wanted -= 1;
            self.give(picture, time, length)?;
            // In low-latency mode the picture comes out at once.
            let until = Instant::now() + Duration::from_millis(100);
            let had = out.len();
            while out.len() == had && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
                self.listen(&mut out)?;
            }
        } else {
            self.give(picture, time, length)?;
            while let Some(unit) = self.take()? {
                out.push(unit);
            }
        }
        Ok(out)
    }
}

/// Whether an Annex B picture starts with the stream's settings (SPS, type 7).
fn has_header(data: &[u8]) -> bool {
    data.windows(4).take(64).any(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 7)
}
