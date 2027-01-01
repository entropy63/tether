//! The card's decoded picture turned upright and put into one of the app's size, and from there
//! into ordinary memory.

use std::mem::ManuallyDrop;

use windows::core::{Interface, Result};
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::decode::{Card, Frame, Layout};
use super::fit::fit;

/// BT.709 with 16 to 235, in and out: so the colours stay the numbers they are.
const COLOURS: u32 = 1 << 2 | 1 << 4;

pub struct Turn {
    layout: Layout,
    turn: u8,
    size: (u32, u32),
    device: ID3D11VideoDevice,
    video: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    picture: ID3D11Texture2D,
    view: ID3D11VideoProcessorOutputView,
    staging: ID3D11Texture2D,
}

impl Turn {
    /// `size`: of the app.
    pub fn new(card: &Card, layout: Layout, turn: u8, size: (u32, u32)) -> Result<Self> {
        let rate = DXGI_RATIONAL { Numerator: 30, Denominator: 1 };
        let seen = layout.size();
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: seen.0,
            InputHeight: seen.1,
            OutputFrameRate: rate,
            OutputWidth: size.0,
            OutputHeight: size.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let out = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        // SAFETY: COM calls with complete descriptions; every out-pointer is checked.
        unsafe {
            let (device, video): (ID3D11VideoDevice, ID3D11VideoContext) = (card.device.cast()?, card.context.cast()?);
            let enumerator = device.CreateVideoProcessorEnumerator(&content)?;
            let mut can = D3D11_VIDEO_PROCESSOR_CAPS::default();
            enumerator.GetVideoProcessorCaps(&mut can)?;
            if turn != 0 && can.FeatureCaps & D3D11_VIDEO_PROCESSOR_FEATURE_CAPS_ROTATION.0 as u32 == 0 {
                return Err(E_NOTIMPL.into());
            }
            let processor = device.CreateVideoProcessor(&enumerator, 0)?;
            video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            let colours = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: COLOURS };
            video.VideoProcessorSetStreamColorSpace(&processor, 0, &colours);
            video.VideoProcessorSetOutputColorSpace(&processor, &colours);
            // As red, green and blue: a driver was seen that takes Y, Cb and Cr for these too.
            let black = D3D11_VIDEO_COLOR {
                Anonymous: D3D11_VIDEO_COLOR_0 { RGBA: D3D11_VIDEO_COLOR_RGBA { R: 0.0, G: 0.0, B: 0.0, A: 1.0 } },
            };
            video.VideoProcessorSetOutputBackgroundColor(&processor, false, &black);
            video.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&layout.seen));
            let (left, top, width, height) = fit(seen, turn, size);
            let place = RECT {
                left: left as i32,
                top: top as i32,
                right: (left + width) as i32,
                bottom: (top + height) as i32,
            };
            video.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&place));
            if turn != 0 {
                video.VideoProcessorSetStreamRotation(&processor, 0, true, D3D11_VIDEO_PROCESSOR_ROTATION(turn.into()));
            }
            let (mut picture, mut view, mut staging) = (None, None, None);
            card.device.CreateTexture2D(&desc, None, Some(&mut picture))?;
            let picture: ID3D11Texture2D = picture.ok_or(E_FAIL)?;
            device.CreateVideoProcessorOutputView(&picture, &enumerator, &out, Some(&mut view))?;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            card.device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let (view, staging) = (view.ok_or(E_FAIL)?, staging.ok_or(E_FAIL)?);
            Ok(Self { layout, turn, size, device, video, enumerator, processor, picture, view, staging })
        }
    }

    /// It is still for such pictures.
    pub fn fits(&self, layout: Layout, turn: u8) -> bool {
        (self.layout, self.turn) == (layout, turn)
    }

    pub fn run(&self, card: &Card, from: &Frame, to: &mut [u8]) -> Result<()> {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let (texture, slice) = from.texture()?;
        // SAFETY: the texture is held until the processor is done with it; rows are copied within
        // the mapped picture, whose colour starts after `h` rows.
        unsafe {
            let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice },
                },
            };
            let mut input = None;
            self.device.CreateVideoProcessorInputView(&texture, &self.enumerator, &desc, Some(&mut input))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input),
                ..Default::default()
            };
            let done = self.video.VideoProcessorBlt(&self.processor, &self.view, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done?;
            card.context.CopyResource(&self.staging, &self.picture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            card.context.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let pixels = mapped.pData as *const u8;
            for (row, to) in to.chunks_exact_mut(w).enumerate().take(h * 3 / 2) {
                std::ptr::copy_nonoverlapping(pixels.add(row * mapped.RowPitch as usize), to.as_mut_ptr(), w);
            }
            card.context.Unmap(&self.staging, 0);
        }
        Ok(())
    }
}
