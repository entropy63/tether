//! H.264 to pictures with Windows' own decoder: on the graphics card where there is one that
//! can, else on the processor.

use std::mem::ManuallyDrop;

use windows::core::{Interface, Result};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// 3840x2160, in whole blocks of a decoder.
const MOST: (u32, u32) = (3840, 2176);
/// A second in Windows' unit.
const SECOND: i64 = 10_000_000;

/// A graphics card that decodes video.
pub struct Card {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
}

impl Card {
    pub fn new() -> Result<Self> {
        // SAFETY: every out-pointer is looked at before use.
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device: ID3D11Device = device.ok_or(E_FAIL)?;
            // The decoder uses it from threads of its own.
            let _ = device.cast::<ID3D10Multithread>()?.SetMultithreadProtected(true);
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager: IMFDXGIDeviceManager = manager.ok_or(E_FAIL)?;
            manager.ResetDevice(&device, token)?;
            Ok(Self { device, context: context.ok_or(E_FAIL)?, manager })
        }
    }

    /// It decodes 3840x2160: see [`tether_frames::Size::most`].
    pub fn decodes_all(&self) -> Result<bool> {
        let desc = D3D11_VIDEO_DECODER_DESC {
            Guid: D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
            SampleWidth: MOST.0,
            SampleHeight: MOST.1,
            OutputFormat: DXGI_FORMAT_NV12,
        };
        // SAFETY: plain questions with a complete description.
        unsafe {
            let video: ID3D11VideoDevice = self.device.cast()?;
            let knows = video.CheckVideoDecoderFormat(&desc.Guid, desc.OutputFormat)?.as_bool();
            Ok(knows && video.GetVideoDecoderConfigCount(&desc)? > 0)
        }
    }
}

/// One decoded picture. It may be a texture of the card.
pub struct Frame {
    sample: IMFSample,
    pub layout: Layout,
}

/// Where the picture is in what the decoder gives: that is a little larger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Of the memory.
    pub rows: u32,
    pub pitch: u32,
    /// What is to be seen of it.
    pub seen: RECT,
}

impl Layout {
    pub fn size(&self) -> (u32, u32) {
        ((self.seen.right - self.seen.left) as u32, (self.seen.bottom - self.seen.top) as u32)
    }

    fn of(kind: &IMFMediaType) -> Result<Self> {
        // SAFETY: questions to a media type; the area is filled only if its size is right.
        unsafe {
            let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, rows) = ((size >> 32) as u32, size as u32);
            let pitch = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok().filter(|p| *p >= width && *p < 1 << 16);
            let mut area = MFVideoArea::default();
            let bytes = std::slice::from_raw_parts_mut((&raw mut area).cast::<u8>(), size_of::<MFVideoArea>());
            let known = kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None).is_ok();
            let whole = RECT { left: 0, top: 0, right: width as i32, bottom: rows as i32 };
            let (left, top) = (i32::from(area.OffsetX.value), i32::from(area.OffsetY.value));
            let part = RECT { left, top, right: left + area.Area.cx, bottom: top + area.Area.cy };
            let within = left >= 0 && top >= 0 && area.Area.cx > 1 && area.Area.cy > 1;
            let seen =
                if known && within && part.right <= whole.right && part.bottom <= whole.bottom { part } else { whole };
            if width < 2 || rows < 2 || width > MOST.0 || rows > MOST.1 {
                return Err(E_INVALIDARG.into());
            }
            Ok(Self { rows, pitch: pitch.unwrap_or(width), seen })
        }
    }
}

impl Frame {
    /// The card's texture and which of its slices.
    pub fn texture(&self) -> Result<(ID3D11Texture2D, u32)> {
        // SAFETY: the texture is asked for by its own interface, and lives as long as it is held.
        unsafe {
            let buffer: IMFDXGIBuffer = self.sample.GetBufferByIndex(0)?.cast()?;
            let mut texture: Option<ID3D11Texture2D> = None;
            buffer.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
            Ok((texture.ok_or(E_FAIL)?, buffer.GetSubresourceIndex()?))
        }
    }

    /// Its bytes in ordinary memory.
    pub fn read<T>(&self, with: impl FnOnce(&[u8]) -> T) -> Result<T> {
        // SAFETY: read only while it is locked.
        unsafe {
            let buffer = self.sample.ConvertToContiguousBuffer()?;
            let (mut from, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut from, None, Some(&mut length))?;
            let done = with(std::slice::from_raw_parts(from, length as usize));
            buffer.Unlock()?;
            Ok(done)
        }
    }
}

enum Out {
    Sample(IMFSample),
    More,
    Changed,
}

pub struct Decoder {
    transform: IMFTransform,
    layout: Layout,
    number: i64,
    /// From one picture to the next. Only a hint: each is decoded as soon as it comes.
    period: i64,
}

impl Decoder {
    /// `card`: to decode on. `None`: on the processor. `fps`: of the app.
    pub fn new(card: Option<&Card>, fps: u16) -> Result<Self> {
        // SAFETY: COM calls in the order Media Foundation asks.
        unsafe {
            let transform: IMFTransform = CoCreateInstance(&CMSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            transform.GetAttributes()?.SetUINT32(&CODECAPI_AVLowLatencyMode, 1)?;
            if let Some(card) = card {
                transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, card.manager.as_raw() as usize)?;
            }
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            // Only what it begins with: the video says itself how large it is.
            kind.SetUINT64(&MF_MT_FRAME_SIZE, (1280 << 32) | 720)?;
            kind.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps) << 32) | 1)?;
            kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            transform.SetInputType(0, &kind, 0)?;
            let layout = choose(&transform)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self { transform, layout, number: 0, period: SECOND / i64::from(fps) })
        }
    }

    /// One picture of the video in; the newest that is done, if there is one.
    pub fn feed(&mut self, data: &[u8]) -> Result<Option<Frame>> {
        // SAFETY: a buffer of this length, filled while it is locked.
        unsafe {
            let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(self.number * self.period)?;
            sample.SetSampleDuration(self.period)?;
            self.number += 1;
            self.transform.ProcessInput(0, &sample, 0)?;
        }
        let mut newest = None;
        loop {
            match self.output()? {
                Out::More => return Ok(newest),
                Out::Changed => self.layout = choose(&self.transform)?,
                Out::Sample(sample) => newest = Some(Frame { sample, layout: self.layout }),
            }
        }
    }

    fn output(&self) -> Result<Out> {
        // SAFETY: the sample and the events of the structure are taken out of it here.
        unsafe {
            let info = self.transform.GetOutputStreamInfo(0)?;
            let own = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
            let empty = if own {
                None
            } else {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize)?)?;
                Some(sample)
            };
            let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(empty), ..Default::default() }];
            let done = self.transform.ProcessOutput(0, &mut out, &mut 0);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            drop(ManuallyDrop::take(&mut out[0].pEvents));
            match done {
                Ok(()) => Ok(Out::Sample(sample.ok_or(E_FAIL)?)),
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(Out::More),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(Out::Changed),
                Err(e) => Err(e),
            }
        }
    }
}

fn choose(transform: &IMFTransform) -> Result<Layout> {
    for i in 0.. {
        // SAFETY: a type the decoder itself offers.
        unsafe {
            let offered = transform.GetOutputAvailableType(0, i)?;
            if offered.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                transform.SetOutputType(0, &offered, 0)?;
                return Layout::of(&offered);
            }
        }
    }
    Err(E_FAIL.into())
}
