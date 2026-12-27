//! The screen through Windows.Graphics.Capture, the last way tried: Windows draws a
//! yellow border around what is captured, which a program outside the Store cannot
//! turn off.

use windows::core::{factory, Interface, Result};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_TEXTURE2D_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

use super::capture::Seen;
use super::outputs::Output;

pub(super) struct Graphics {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: (u32, u32),
}

impl Graphics {
    pub fn new(device: &ID3D11Device, of: &Output) -> Result<Self> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: the monitor handle is the one DXGI gave for this screen; the
        // device is a live one.
        let (item, on) = unsafe {
            let item: GraphicsCaptureItem = interop.CreateForMonitor(of.monitor)?;
            let on = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?;
            (item, on.cast::<IDirect3DDevice>()?)
        };
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &on,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        // The phone draws the pointer itself. Older Windows has neither switch.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Self { pool, session, size: (size.Width as u32, size.Height as u32) })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn grab(
        &mut self,
        context: &ID3D11DeviceContext,
        into: &ID3D11Texture2D,
        seen: &mut Seen,
    ) -> Result<Option<bool>> {
        let mut newest = None;
        loop {
            match self.pool.TryGetNextFrame() {
                Ok(frame) => newest = Some(frame),
                // None waiting is told as an error with nothing wrong.
                Err(e) if e.code().is_ok() => break,
                Err(e) => return seen.note("TryGetNextFrame", Err(e)),
            }
        }
        let Some(frame) = newest else { return Ok(None) };
        let taken = frame
            .Surface()
            .and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>())
            // SAFETY: the surface of a capture frame is a D3D11 texture.
            .and_then(|a| unsafe { a.GetInterface::<ID3D11Texture2D>() });
        let texture = seen.note("frame as texture", taken)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: fills a description.
        unsafe { texture.GetDesc(&mut desc) };
        // Another size: the screen changed, start over.
        if (desc.Width, desc.Height) != self.size {
            return seen.note("frame size", Err(super::capture::missing()));
        }
        // SAFETY: both textures have the same size and format.
        unsafe { context.CopyResource(into, &texture) };
        let _ = frame.Close();
        seen.frames += 1;
        seen.new_images += 1;
        Ok(Some(true))
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
