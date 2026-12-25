//! One screen as pictures on the graphics card: Desktop Duplication, then scaled
//! and turned into NV12 by the card's video processor.

use windows::core::{Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{
    IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

use super::outputs::Output;

/// Pictures the encoder may still be reading while the next one is made.
const RING: usize = 4;

/// What the duplication has done, for the watchdog and for the probe.
#[derive(Default)]
pub(super) struct Seen {
    pub tries: u32,
    pub nothing_new: u32,
    pub frames: u32,
    pub new_images: u32,
    pub pointer_only: u32,
    pub scaled: u32,
    /// The first failure of each call.
    pub errors: Vec<(&'static str, windows::core::Error)>,
}

impl Seen {
    fn note<T>(&mut self, call: &'static str, result: Result<T>) -> Result<T> {
        if let Err(e) = &result {
            if !self.errors.iter().any(|(c, _)| *c == call) {
                self.errors.push((call, e.clone()));
            }
        }
        result
    }
}

pub(super) struct Capture {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    /// The screen as last seen.
    last: ID3D11Texture2D,
    video: ID3D11VideoContext,
    processor: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
    out: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
    next: usize,
    /// Nothing has been seen yet.
    empty: bool,
    pub seen: Seen,
}

fn missing() -> windows::core::Error {
    E_FAIL.into()
}

fn texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    bind: u32,
) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut made = None;
    // SAFETY: a complete description and a place for the result.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut made))? };
    made.ok_or_else(missing)
}

impl Capture {
    /// `width` and `height`: the size of the pictures wanted.
    pub fn new(screen: &Output, width: u32, height: u32, fps: u32) -> Result<Self> {
        // SAFETY: COM calls with complete descriptions; every out-pointer is checked.
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                &screen.adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device: ID3D11Device = device.ok_or_else(missing)?;
            let context: ID3D11DeviceContext = context.ok_or_else(missing)?;
            // The encoder uses the device from its own threads.
            let _ = device.cast::<ID3D10Multithread>()?.SetMultithreadProtected(true);
            let duplication = screen.output.DuplicateOutput(&device)?;
            let desc = duplication.GetDesc();
            // Unturned, as the duplication gives it.
            let (sw, sh) = (desc.ModeDesc.Width, desc.ModeDesc.Height);
            let last = texture(
                &device,
                sw,
                sh,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            )?;

            let video_device: ID3D11VideoDevice = device.cast()?;
            let video: ID3D11VideoContext = context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: fps, Denominator: 1 };
            let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: sw,
                InputHeight: sh,
                OutputFrameRate: rate,
                OutputWidth: width,
                OutputHeight: height,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            };
            let enumerator = video_device.CreateVideoProcessorEnumerator(&content)?;
            let processor = video_device.CreateVideoProcessor(&enumerator, 0)?;
            // Turn it the way the person sees it.
            let turn = match screen.rotation {
                DXGI_MODE_ROTATION_ROTATE90 => Some(D3D11_VIDEO_PROCESSOR_ROTATION_90),
                DXGI_MODE_ROTATION_ROTATE180 => Some(D3D11_VIDEO_PROCESSOR_ROTATION_180),
                DXGI_MODE_ROTATION_ROTATE270 => Some(D3D11_VIDEO_PROCESSOR_ROTATION_270),
                _ => None,
            };
            if let Some(turn) = turn {
                video.cast::<ID3D11VideoContext1>()?.VideoProcessorSetStreamRotation(&processor, 0, true, turn);
            }
            // Full-range RGB in, BT.709 limited range out.
            let out_space = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: (1 << 2) | (1 << 4) };
            video.VideoProcessorSetOutputColorSpace(&processor, &out_space);
            // Not the card's "picture improvements".
            video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            let whole = RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 };
            video.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&whole));

            let mut input = None;
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 },
                },
            };
            video_device.CreateVideoProcessorInputView(&last, &enumerator, &in_desc, Some(&mut input))?;
            let mut out = Vec::with_capacity(RING);
            for _ in 0..RING {
                let picture =
                    texture(&device, width, height, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET.0 as u32)?;
                let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                    },
                };
                let mut view = None;
                video_device.CreateVideoProcessorOutputView(&picture, &enumerator, &out_desc, Some(&mut view))?;
                out.push((picture, view.ok_or_else(missing)?));
            }
            Ok(Self {
                device,
                context,
                duplication,
                last,
                video,
                processor,
                input: input.ok_or_else(missing)?,
                out,
                next: 0,
                empty: true,
                seen: Seen::default(),
            })
        }
    }

    /// Take in what changed on the screen, without waiting. True when it did. An
    /// error means the screen is gone for now: the lock screen, an administrator
    /// question, another size.
    pub fn grab(&mut self) -> Result<bool> {
        // SAFETY: a frame that was acquired is released before returning.
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            self.seen.tries += 1;
            match self.duplication.AcquireNextFrame(0, &mut info, &mut resource) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    self.seen.nothing_new += 1;
                    return Ok(false);
                }
                Err(e) => return self.seen.note("AcquireNextFrame", Err(e)),
            }
            self.seen.frames += 1;
            self.seen.new_images += u32::from(info.LastPresentTime != 0);
            self.seen.pointer_only += u32::from(info.LastPresentTime == 0);
            // Zero: only the pointer moved.
            let changed = info.LastPresentTime != 0 || self.empty;
            let copied = match resource {
                Some(r) if changed => r.cast::<ID3D11Texture2D>().map(|t| self.context.CopyResource(&self.last, &t)),
                _ => Ok(()),
            };
            let released = self.duplication.ReleaseFrame();
            self.seen.note("ReleaseFrame", released)?;
            self.seen.note("frame as texture", copied)?;
            self.empty &= !changed;
            Ok(changed)
        }
    }

    pub fn seen_anything(&self) -> bool {
        !self.empty
    }

    /// The screen as it is, scaled, as NV12.
    pub fn picture(&mut self) -> Result<ID3D11Texture2D> {
        let (picture, view) = &self.out[self.next];
        self.next = (self.next + 1) % RING;
        // SAFETY: the views belong to this processor; the stream borrows the input
        // view for the length of the call only.
        unsafe {
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(self.input.clone())),
                ..Default::default()
            };
            let done = self.video.VideoProcessorBlt(&self.processor, view, 0, std::slice::from_ref(&stream));
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            self.seen.note("VideoProcessorBlt", done)?;
            self.seen.scaled += 1;
        }
        Ok(picture.clone())
    }
}
