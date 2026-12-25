//! The screen as a plain copy of the desktop, for where Desktop Duplication hands
//! out nothing. No border and no rights; more work for the processor, as every
//! look copies the whole screen and compares it with the last one.

use std::ffi::c_void;

use windows::core::Result;
use windows::Win32::Graphics::Direct3D11::{ID3D11DeviceContext, ID3D11Texture2D};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GdiFlush, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

use super::capture::{missing, Seen};
use super::outputs::Output;

pub(super) struct Gdi {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    /// The bitmap's own memory: `width * height` pixels, top row first.
    bits: *const u32,
    last: Vec<u32>,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

impl Gdi {
    pub fn new(of: &Output) -> Result<Self> {
        let (width, height) = (of.width as i32, of.height as i32);
        // SAFETY: each handle is checked and freed in `drop`; the bitmap's memory
        // lives as long as the bitmap.
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return Err(missing());
            }
            let memory = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                _ => {
                    let _ = DeleteDC(memory);
                    ReleaseDC(None, screen);
                    return Err(missing());
                }
            };
            let old = SelectObject(memory, bitmap.into());
            Ok(Self {
                screen,
                memory,
                bitmap,
                old,
                bits: bits.cast(),
                last: Vec::new(),
                left: of.left,
                top: of.top,
                width,
                height,
            })
        }
    }

    pub fn grab(
        &mut self,
        context: &ID3D11DeviceContext,
        into: &ID3D11Texture2D,
        seen: &mut Seen,
    ) -> Result<Option<bool>> {
        let length = self.width as usize * self.height as usize;
        // SAFETY: the copy is as large as the bitmap; after the flush its memory
        // holds `length` pixels.
        let now = unsafe {
            let copied = BitBlt(
                self.memory,
                0,
                0,
                self.width,
                self.height,
                Some(self.screen),
                self.left,
                self.top,
                SRCCOPY | CAPTUREBLT,
            );
            seen.note("BitBlt", copied)?;
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, length)
        };
        seen.frames += 1;
        // The fourth byte of a copied pixel says nothing.
        let same = self.last.len() == length && self.last.iter().zip(now).all(|(a, b)| *a == *b | 0xff00_0000);
        if same {
            return Ok(Some(false));
        }
        // A desktop that is off can come out black. That is no picture to start with.
        if self.last.is_empty() && now.iter().all(|p| p & 0x00ff_ffff == 0) {
            seen.black += 1;
            return Ok(Some(false));
        }
        seen.new_images += 1;
        self.last.clear();
        self.last.extend(now.iter().map(|p| p | 0xff00_0000));
        // SAFETY: the texture is `width` by `height` pixels of four bytes.
        unsafe { context.UpdateSubresource(into, 0, None, self.last.as_ptr().cast(), self.width as u32 * 4, 0) };
        Ok(Some(true))
    }
}

impl Drop for Gdi {
    fn drop(&mut self) {
        // SAFETY: handles made in `new`, freed once.
        unsafe {
            SelectObject(self.memory, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory);
            ReleaseDC(None, self.screen);
        }
    }
}
