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

/// What an encoder has done, for the watchdog and for the probe.
#[derive(Default)]
pub(super) struct Tally {
    pub need_input: u32,
    pub have_output: u32,
    pub given: u32,
    pub received: u32,
    pub stream_changes: u32,
    pub need_more: u32,
    pub other_events: u32,
    /// The first failure of each call.
    pub errors: Vec<(&'static str, windows::core::Error)>,
}

impl Tally {
    fn note<T>(&mut self, call: &'static str, result: Result<T>) -> Result<T> {
        if let Err(e) = &result {
            if !self.errors.iter().any(|(c, _)| *c == call) {
                self.errors.push((call, e.clone()));
            }
        }
        result
    }
}

/// Which encoders to try.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Which {
    /// The graphics card's, then Windows' own.
    Any,
    Card,
    Windows,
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
    pub hardware: bool,
    pub tally: Tally,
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

/// The graphics cards' H.264 encoders Windows lists, with their maker.
pub(super) fn card_encoders() -> Vec<String> {
    listed(true)
        .iter()
        .map(|activate| {
            let (mut text, mut length) = (PWSTR::null(), 0);
            // SAFETY: Windows allocates the string; it is freed after copying.
            let vendor = unsafe {
                match activate.GetAllocatedString(&MFT_ENUM_HARDWARE_VENDOR_ID_Attribute, &mut text, &mut length) {
                    Ok(()) => {
                        let vendor = text.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(text.0 as *const _));
                        vendor
                    }
                    Err(_) => "unknown maker".into(),
                }
            };
            format!("{} ({vendor})", friendly_name(activate))
        })
        .collect()
}

impl Encoder {
    /// `refused` is told why each encoder that was passed over could not be used.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        which: Which,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        refused: &mut Vec<String>,
    ) -> Result<Self> {
        let mut last = windows::core::Error::from(E_FAIL);
        let card = if which == Which::Windows { Vec::new() } else { listed(true) };
        for activate in card {
            // SAFETY: activating a listed encoder.
            let made = unsafe { activate.ActivateObject::<IMFTransform>() };
            let name = friendly_name(&activate);
            let set_up = made
                .map_err(|e| ("ActivateObject", e))
                .and_then(|t| Self::set_up(t, name.clone(), true, device, context, width, height, fps, bitrate));
            match set_up {
                Ok(e) => return Ok(e),
                // Another card's encoder, on a PC with two.
                Err((call, e)) => {
                    log::warn!("screen: {name} not used: {call}: {e}");
                    refused.push(format!("{name}: {call}: {e}"));
                    last = e;
                }
            }
        }
        if which == Which::Card {
            return Err(last);
        }
        // SAFETY: Windows' own H.264 encoder.
        let own = unsafe { CoCreateInstance::<_, IMFTransform>(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER) };
        let set_up = own
            .map_err(|e| ("CoCreateInstance", e))
            .and_then(|t| Self::set_up(t, "Windows H.264".into(), false, device, context, width, height, fps, bitrate));
        match set_up {
            Ok(e) => Ok(e),
            Err((call, e)) => {
                log::warn!("screen: no encoder: {call}: {e}");
                refused.push(format!("Windows H.264: {call}: {e}"));
                Err(e)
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
    ) -> std::result::Result<Self, (&'static str, windows::core::Error)> {
        fn at(call: &'static str) -> impl Fn(windows::core::Error) -> (&'static str, windows::core::Error) {
            move |e| (call, e)
        }
        // SAFETY: COM calls on a new transform, in the order Media Foundation asks.
        unsafe {
            let (mut events, mut manager) = (None, None);
            if hardware {
                let attributes = transform.GetAttributes().map_err(at("GetAttributes"))?;
                attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1).map_err(at("unlock"))?;
                if attributes.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) != 0 {
                    let mut token = 0;
                    let mut made: Option<IMFDXGIDeviceManager> = None;
                    MFCreateDXGIDeviceManager(&mut token, &mut made).map_err(at("MFCreateDXGIDeviceManager"))?;
                    let made = made.ok_or(("MFCreateDXGIDeviceManager", E_FAIL.into()))?;
                    made.ResetDevice(device, token).map_err(at("ResetDevice"))?;
                    transform
                        .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, made.as_raw() as usize)
                        .map_err(at("SET_D3D_MANAGER"))?;
                    manager = Some(made);
                }
                events = Some(transform.cast::<IMFMediaEventGenerator>().map_err(at("event generator"))?);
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
            types(&transform, width, height, fps, bitrate).map_err(at("set media types"))?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).map_err(at("BEGIN_STREAMING"))?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0).map_err(at("START_OF_STREAM"))?;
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
                hardware,
                tally: Tally::default(),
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
        let sample = self.sample(picture, time, length);
        let sample = self.tally.note("make the input sample", sample)?;
        // SAFETY: a complete sample for the only input.
        let taken = unsafe { self.transform.ProcessInput(0, &sample, 0) };
        self.tally.note("ProcessInput", taken)?;
        self.tally.given += 1;
        Ok(())
    }

    fn sample(&mut self, picture: &ID3D11Texture2D, time: i64, length: i64) -> Result<IMFSample> {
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
            Ok(sample)
        }
    }

    /// One encoded picture, if the encoder has one ready.
    fn take(&mut self) -> Result<Option<Unit>> {
        let unit = self.output();
        let unit = self.tally.note("ProcessOutput", unit)?;
        self.tally.received += u32::from(unit.is_some());
        Ok(unit)
    }

    fn output(&mut self) -> Result<Option<Unit>> {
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
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                    self.tally.need_more += 1;
                    return Ok(None);
                }
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.tally.stream_changes += 1;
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
        loop {
            // SAFETY: asks without waiting.
            let event = match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(e) => return self.tally.note("GetEvent", Err(e)),
            };
            // SAFETY: reading what a received event says.
            let (kind, status) = unsafe { (event.GetType()?, event.GetStatus()?) };
            // A hardware encoder's failures come as events.
            self.tally.note("encoder event", status.ok())?;
            if kind == METransformNeedInput.0 as u32 {
                self.tally.need_input += 1;
                self.wanted += 1;
            } else if kind == METransformHaveOutput.0 as u32 {
                self.tally.have_output += 1;
                out.extend(self.take()?);
            } else if kind == MEError.0 as u32 {
                return self.tally.note("MEError event", Err(E_FAIL.into()));
            } else {
                self.tally.other_events += 1;
            }
        }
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
                    return self.tally.note("wait for need-input", Err(E_FAIL.into()));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            self.wanted -= 1;
            self.give(picture, time, length)?;
            // In low-latency mode the picture comes out at once. One that holds
            // pictures back asks for the next instead: no use waiting then.
            let gave = Instant::now();
            let had = out.len();
            while out.len() == had && gave.elapsed() < Duration::from_millis(100) {
                std::thread::sleep(Duration::from_millis(1));
                self.listen(&mut out)?;
                if self.wanted > 0 && gave.elapsed() > Duration::from_millis(20) {
                    break;
                }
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

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};

    use super::*;

    /// The size an H.264 stream says its pictures have, from its settings (SPS).
    fn told_size(data: &[u8]) -> Option<(u32, u32)> {
        let at = data.windows(4).position(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 7)? + 4;
        let mut bytes: Vec<u8> = Vec::new();
        for &b in data[at..].iter().take(64) {
            // A 3 after two zeros is only there to tell them from a start.
            if !(b == 3 && bytes.ends_with(&[0, 0])) {
                bytes.push(b);
            }
        }
        let profile = bytes[0];
        let mut next = 24;
        let mut bit = || {
            next += 1;
            u32::from(bytes[(next - 1) / 8] >> (7 - (next - 1) % 8) & 1)
        };
        let mut number = |bits: Option<u32>| {
            let zeros = bits.unwrap_or_else(|| (0..).take_while(|_| bit() == 0).count() as u32);
            let rest = (0..zeros).fold(0, |n, _| n << 1 | bit());
            if bits.is_some() {
                rest
            } else {
                (1 << zeros) - 1 + rest
            }
        };
        assert!([66, 77].contains(&profile), "profile {profile}: this reads only the plain ones");
        number(None);
        number(None);
        match number(None) {
            0 => _ = number(None),
            1 => return None,
            _ => {}
        }
        number(None);
        number(Some(1));
        let (across, down, whole) = (number(None) + 1, number(None) + 1, number(Some(1)));
        if whole == 0 {
            number(Some(1));
        }
        number(Some(1));
        let cut = if number(Some(1)) == 1 { [0; 4].map(|_| number(None)) } else { [0; 4] };
        let down = down * 16 * (2 - whole);
        Some((across * 16 - 2 * (cut[0] + cut[1]), down - 2 * (2 - whole) * (cut[2] + cut[3])))
    }

    /// The shape of a wide phone, which no monitor has: no encoder may refuse it, or give
    /// it back in another size. Nothing of the screen is looked at.
    #[test]
    fn pictures_in_a_phones_shape_are_encoded_in_their_own_size() {
        const SIZE: (u32, u32) = (2314, 1080);
        // SAFETY: as in the app: complete descriptions, and results that are checked.
        unsafe {
            if MFStartup(MF_VERSION, MFSTARTUP_LITE).is_err() {
                println!("not tried: no Media Foundation here");
                return;
            }
            let mut tried = 0;
            for which in [Which::Card, Which::Windows] {
                let (mut device, mut context) = (None, None);
                // Without a graphics card, Windows can play one.
                let video = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
                for (driver, flags) in
                    [(D3D_DRIVER_TYPE_HARDWARE, video), (D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT)]
                {
                    let made = D3D11CreateDevice(
                        None,
                        driver,
                        Default::default(),
                        flags,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    );
                    if made.is_ok() {
                        break;
                    }
                }
                let (Some(device), Some(context)) = (device, context) else { continue };
                if let Ok(threads) = device.cast::<windows::Win32::Graphics::Direct3D10::ID3D10Multithread>() {
                    let _ = threads.SetMultithreadProtected(true);
                }
                let mut refused = Vec::new();
                let made = Encoder::new(which, &device, &context, SIZE.0, SIZE.1, 60, 20_000_000, &mut refused);
                let Ok(mut encoder) = made else {
                    println!("not tried: {refused:?}");
                    continue;
                };
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: SIZE.0,
                    Height: SIZE.1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                    ..Default::default()
                };
                let grey = vec![100u8; (SIZE.0 * SIZE.1 * 3 / 2) as usize];
                let data =
                    D3D11_SUBRESOURCE_DATA { pSysMem: grey.as_ptr().cast(), SysMemPitch: SIZE.0, SysMemSlicePitch: 0 };
                let mut picture = None;
                device.CreateTexture2D(&desc, Some(&data), Some(&mut picture)).unwrap();
                let picture = picture.unwrap();
                let mut first = None;
                for i in 0..60 {
                    let mut units = encoder.encode(&picture, i * 166_667, 166_667, i == 0).unwrap();
                    std::thread::sleep(Duration::from_millis(5));
                    units.extend(encoder.ready().unwrap());
                    if let Some(unit) = units.into_iter().next() {
                        first = Some(unit);
                        break;
                    }
                }
                let first = first.unwrap_or_else(|| panic!("{} gave nothing", encoder.name));
                assert!(first.key, "{}", encoder.name);
                assert_eq!(told_size(&first.data), Some(SIZE), "{}", encoder.name);
                println!("{}: {SIZE:?}", encoder.name);
                tried += 1;
            }
            println!("{tried} encoders tried");
        }
    }
}
