//! One screen as pictures on the graphics card, scaled and turned into NV12 by the
//! card's video processor. There are three ways to see it: Desktop Duplication
//! first; where that hands out nothing (seen on a laptop with its lid closed),
//! Windows.Graphics.Capture, which stays on the card and is quiet while nothing
//! changes, but which Windows draws a yellow border around; and last a plain copy
//! of the desktop (GDI).

use std::time::{Duration, Instant};

use windows::core::{Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{
    Common::DXGI_MODE_ROTATION_IDENTITY, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO,
};

use super::gdi::Gdi;
use super::graphics::Graphics;
use super::outputs::Output;

/// Pictures the encoder may still be reading while the next one is made.
const RING: usize = 4;
/// The duplication's time to hand out its first picture. It does so at once where it works.
const FIRST: Duration = Duration::from_millis(250);

/// The way the screen is looked at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Method {
    Duplication,
    Graphics,
    Gdi,
}

impl Method {
    pub const ALL: [Method; 3] = [Method::Duplication, Method::Graphics, Method::Gdi];

    pub fn name(self) -> &'static str {
        match self {
            Method::Duplication => "desktop duplication",
            Method::Gdi => "GDI copy",
            Method::Graphics => "Windows.Graphics.Capture",
        }
    }

    /// The one to try when this one shows nothing.
    pub fn next(self) -> Option<Method> {
        Self::ALL.get(self as usize + 1).copied()
    }
}

enum Source {
    Duplication(IDXGIOutputDuplication),
    Gdi(Gdi),
    Graphics(Graphics),
}

/// What the looking has done, for the watchdog and for the probe.
#[derive(Default)]
pub(super) struct Seen {
    pub tries: u32,
    pub nothing_new: u32,
    pub frames: u32,
    pub new_images: u32,
    pub pointer_only: u32,
    pub scaled: u32,
    /// Pictures that were all black, held back while nothing else had been seen.
    pub black: u32,
    /// The first picture came this long after the start.
    pub first: Option<Duration>,
    /// The first failure of each call.
    pub errors: Vec<(&'static str, windows::core::Error)>,
}

impl Seen {
    pub(super) fn note<T>(&mut self, call: &'static str, result: Result<T>) -> Result<T> {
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
    source: Source,
    pub method: Method,
    /// The size of the pictures given.
    pub width: u32,
    pub height: u32,
    started: Instant,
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

pub(super) fn missing() -> windows::core::Error {
    E_FAIL.into()
}

pub(super) fn texture(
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

/// The pictures keep the screen's shape and are never larger than it.
fn size((width, height): (u32, u32), wanted: u16) -> (u32, u32) {
    // For a screen on its side, the number asked for is its shorter side.
    let short = width.min(height).max(1);
    let to = u32::from(wanted).min(short);
    let scale = |side: u32| (u64::from(side) * u64::from(to) / u64::from(short)) as u32 & !1;
    (scale(width).max(2), scale(height).max(2))
}

/// The two sides as the person sees them, or back from that.
fn turned((width, height): (u32, u32), rotation: DXGI_MODE_ROTATION) -> (u32, u32) {
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 | DXGI_MODE_ROTATION_ROTATE270 => (height, width),
        _ => (width, height),
    }
}

fn size_of_texture(texture: &ID3D11Texture2D) -> (u32, u32) {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: fills a description.
    unsafe { texture.GetDesc(&mut desc) };
    (desc.Width, desc.Height)
}

/// A copy of the screen that can be drawn from.
fn copy_of_screen(device: &ID3D11Device, (width, height): (u32, u32)) -> Result<ID3D11Texture2D> {
    let bind = (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32;
    texture(device, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, bind)
}

/// The duplication's first picture, for its size: what Windows calls the mode can be the
/// monitor's signal, of which the desktop may be only a part.
///
/// # Safety
/// The duplication and the context belong to the device.
unsafe fn first_picture(
    duplication: &IDXGIOutputDuplication,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
) -> Option<ID3D11Texture2D> {
    unsafe {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        duplication.AcquireNextFrame(FIRST.as_millis() as u32, &mut info, &mut resource).ok()?;
        let copy = resource.and_then(|r| r.cast::<ID3D11Texture2D>().ok()).and_then(|picture| {
            let copy = copy_of_screen(device, size_of_texture(&picture)).ok()?;
            context.CopyResource(&copy, &picture);
            Some(copy)
        });
        let _ = duplication.ReleaseFrame();
        copy
    }
}

impl Capture {
    /// `height`: of the pictures wanted, at most.
    pub fn new(method: Method, screen: &Output, height: u16, fps: u32) -> Result<Self> {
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
            let started = Instant::now();
            // Unturned, as the duplication gives it; the other two see it as the
            // person does.
            let mut first = None;
            let desktop = (screen.width, screen.height);
            let (source, seen_size, rotation) = match method {
                Method::Duplication => {
                    let duplication = screen.output.DuplicateOutput(&device)?;
                    first = first_picture(&duplication, &device, &context);
                    let size = first.as_ref().map_or(turned(desktop, screen.rotation), size_of_texture);
                    (Source::Duplication(duplication), size, screen.rotation)
                }
                Method::Gdi => {
                    let gdi = Gdi::new(screen)?;
                    (Source::Gdi(gdi), desktop, DXGI_MODE_ROTATION_IDENTITY)
                }
                Method::Graphics => {
                    let graphics = Graphics::new(&device, screen)?;
                    let size = graphics.size();
                    (Source::Graphics(graphics), size, DXGI_MODE_ROTATION_IDENTITY)
                }
            };
            let mut seen = Seen::default();
            let empty = first.is_none();
            if !empty {
                (seen.tries, seen.frames, seen.new_images) = (1, 1, 1);
                seen.first = Some(started.elapsed());
            }
            let last = first.map_or_else(|| copy_of_screen(&device, seen_size), Ok)?;
            let (sw, sh) = seen_size;
            let (width, height) = size(turned(seen_size, rotation), height);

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
            let turn = match rotation {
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
                source,
                method,
                width,
                height,
                started,
                last,
                video,
                processor,
                input: input.ok_or_else(missing)?,
                out,
                next: 0,
                empty,
                seen,
            })
        }
    }

    /// Take in what changed on the screen, without waiting. True when it did. An
    /// error means the screen is gone for now: the lock screen, an administrator
    /// question, another size.
    pub fn grab(&mut self) -> Result<bool> {
        self.seen.tries += 1;
        let changed = match &mut self.source {
            // SAFETY: a frame that was acquired is released before returning.
            Source::Duplication(duplication) => unsafe {
                duplicated(duplication, &self.context, &self.last, self.empty, &mut self.seen)?
            },
            Source::Gdi(gdi) => gdi.grab(&self.context, &self.last, &mut self.seen)?,
            Source::Graphics(graphics) => graphics.grab(&self.context, &self.last, &mut self.seen)?,
        };
        match changed {
            Some(changed) => {
                // A screen that is off can come out black by these two ways, which
                // is no picture to start with.
                if changed && self.empty && self.method != Method::Duplication && self.black()? {
                    self.seen.black += 1;
                    return Ok(false);
                }
                if changed {
                    self.seen.first.get_or_insert_with(|| self.started.elapsed());
                    self.empty = false;
                }
                Ok(changed)
            }
            None => {
                self.seen.nothing_new += 1;
                Ok(false)
            }
        }
    }

    fn black(&mut self) -> Result<bool> {
        let picture = self.picture()?;
        Ok(self.brightness(&picture)?.1 <= 17)
    }

    /// The average and the highest brightness of a picture from
    /// [`Capture::picture`], of every fourth pixel: 16 is black.
    pub fn brightness(&mut self, picture: &ID3D11Texture2D) -> Result<(u8, u8)> {
        // SAFETY: the staging copy has the picture's size and format; the first
        // `height` rows of an NV12 picture are its brightness.
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            picture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            let mut staging = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging: ID3D11Texture2D = staging.ok_or_else(missing)?;
            self.context.CopyResource(&staging, picture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let (mut sum, mut counted, mut highest) = (0u64, 0u64, 0u8);
            for row in (0..desc.Height as usize).step_by(4) {
                let start = (mapped.pData as *const u8).add(row * mapped.RowPitch as usize);
                let line = std::slice::from_raw_parts(start, desc.Width as usize);
                for &y in line.iter().step_by(4) {
                    sum += u64::from(y);
                    highest = highest.max(y);
                    counted += 1;
                }
            }
            self.context.Unmap(&staging, 0);
            Ok(((sum / counted.max(1)) as u8, highest))
        }
    }

    pub fn seen_anything(&self) -> bool {
        !self.empty
    }

    /// For the probe: from now on the pictures leave out `by` lines at the top of the screen.
    pub fn scrolled(&self, by: u32) {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: fills a description; the rectangle lies inside the picture.
        unsafe {
            self.last.GetDesc(&mut desc);
            let part = RECT { left: 0, top: by as i32, right: desc.Width as i32, bottom: desc.Height as i32 };
            self.video.VideoProcessorSetStreamSourceRect(&self.processor, 0, by > 0, Some(&part));
        }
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

/// `None`: nothing came. Otherwise whether the picture changed.
///
/// # Safety
/// The duplication and the textures belong to the context's device.
unsafe fn duplicated(
    duplication: &IDXGIOutputDuplication,
    context: &ID3D11DeviceContext,
    last: &ID3D11Texture2D,
    empty: bool,
    seen: &mut Seen,
) -> Result<Option<bool>> {
    unsafe {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        match duplication.AcquireNextFrame(0, &mut info, &mut resource) {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(e) => return seen.note("AcquireNextFrame", Err(e)),
        }
        seen.frames += 1;
        seen.new_images += u32::from(info.LastPresentTime != 0);
        seen.pointer_only += u32::from(info.LastPresentTime == 0);
        // Zero: only the pointer moved.
        let changed = info.LastPresentTime != 0 || empty;
        let copied = match resource {
            Some(r) if changed => r.cast::<ID3D11Texture2D>().and_then(|t| {
                // Another size: the screen changed, start over.
                if size_of_texture(&t) != size_of_texture(last) {
                    return Err(missing());
                }
                context.CopyResource(last, &t);
                Ok(())
            }),
            _ => Ok(()),
        };
        let released = duplication.ReleaseFrame();
        seen.note("ReleaseFrame", released)?;
        seen.note("frame as texture", copied)?;
        Ok(Some(changed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_decides_the_size() {
        assert_eq!(size((2560, 1440), 1080), (1920, 1080));
        // A monitor that has a phone's shape.
        assert_eq!(size((2560, 1194), 1080), (2314, 1080));
        assert_eq!(size((2560, 1194), 1440), (2560, 1194), "never larger than the screen");
        // On its side, the number is the shorter side.
        assert_eq!(size((1440, 2560), 720), (720, 1280));
        assert_eq!(size((0, 0), 720), (2, 2));
    }

    #[test]
    fn a_turned_screen_is_seen_as_the_person_sees_it() {
        let seen = (2560, 1440);
        assert_eq!(turned(seen, DXGI_MODE_ROTATION_IDENTITY), seen);
        assert_eq!(turned(seen, DXGI_MODE_ROTATION_ROTATE90), (1440, 2560));
        assert_eq!(turned(turned(seen, DXGI_MODE_ROTATION_ROTATE270), DXGI_MODE_ROTATION_ROTATE270), seen);
    }
}
