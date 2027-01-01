//! A small JPEG of a finished picture, for the popup.

use windows::core::Result;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR, IWICImagingFactory,
    WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PROPBAG2};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_SET};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;

pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 360;
/// Far above what a picture of this size ever has.
pub const MOST: usize = 1 << 20;
const QUALITY: f32 = 0.75;

/// Of a picture in NV12, 16:9 and at least as large. Needs COM on this thread.
pub fn jpeg(nv12: &[u8], size: (usize, usize)) -> Result<Vec<u8>> {
    let points = small(nv12, size).ok_or(E_FAIL)?;
    // SAFETY: plain COM calls; every buffer is as long as the call is told.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(None).ok_or(E_FAIL)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let (frame, options): (_, IPropertyBag2) = (frame.ok_or(E_FAIL)?, options.ok_or(E_FAIL)?);
        let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
        let option = PROPBAG2 { pstrName: windows::core::PWSTR(name.as_mut_ptr()), ..Default::default() };
        options.Write(1, &option, &VARIANT::from(QUALITY))?;
        frame.Initialize(&options)?;
        frame.SetSize(WIDTH as u32, HEIGHT as u32)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        if format != GUID_WICPixelFormat24bppBGR {
            return Err(E_FAIL.into());
        }
        frame.WritePixels(HEIGHT as u32, WIDTH as u32 * 3, &points)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut length = 0;
        stream.Seek(0, windows::Win32::System::Com::STREAM_SEEK_END, Some(&mut length))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0; usize::try_from(length).map_or(0, |l| l.min(MOST))];
        let mut read = 0;
        stream.Read(out.as_mut_ptr().cast(), out.len() as u32, Some(&mut read)).ok()?;
        out.truncate(read as usize);
        Ok(out)
    }
}

/// Blue, green, red. Each point is the middle of four: that is all of a picture twice as large,
/// and enough for larger ones at this size.
fn small(nv12: &[u8], (width, height): (usize, usize)) -> Option<Vec<u8>> {
    if width < WIDTH || height < HEIGHT || nv12.len() < width * height * 3 / 2 {
        return None;
    }
    let (light, colour) = nv12.split_at(width * height);
    let columns: Vec<_> = (0..WIDTH)
        .map(|x| ((2 * x) * width / (2 * WIDTH), (2 * x + 1) * width / (2 * WIDTH), x * width / WIDTH / 2 * 2))
        .collect();
    let mut out = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for y in 0..HEIGHT {
        let row = |at: usize| light[at * height / (2 * HEIGHT) * width..].split_at(width).0;
        let (above, below) = (row(2 * y), row(2 * y + 1));
        let colour = colour[y * height / HEIGHT / 2 * width..].split_at(width).0;
        for &(left, right, pair) in &columns {
            let light = [above[left], above[right], below[left], below[right]].map(i32::from).iter().sum::<i32>();
            // BT.709, 16 to 235, in 1/256; the light is four times itself.
            let light = (light - 64) * 298 / 4 + 128;
            let (cb, cr) = (i32::from(colour[pair]) - 128, i32::from(colour[pair + 1]) - 128);
            let points = [light + 541 * cb, light - 55 * cb - 136 * cr, light + 459 * cr];
            out.extend(points.map(|p| (p >> 8).clamp(0, 255) as u8));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    use super::*;

    fn plain(size: (usize, usize), [y, cb, cr]: [u8; 3]) -> Vec<u8> {
        let mut picture = vec![y; size.0 * size.1];
        picture.extend([cb, cr].repeat(size.0 * size.1 / 4));
        picture
    }

    #[test]
    fn colours_stay_what_they_are() {
        for size in [(640, 360), (960, 540), (1280, 720), (3840, 2160)] {
            for (yuv, bgr) in [
                ([16, 128, 128], [0, 0, 0]),
                ([235, 128, 128], [255, 255, 255]),
                // Red, green and blue of BT.709.
                ([63, 102, 240], [0, 0, 255]),
                ([173, 42, 26], [0, 255, 0]),
                ([32, 240, 118], [255, 0, 0]),
            ] {
                let small = small(&plain(size, yuv), size).unwrap();
                assert_eq!(small.len(), WIDTH * HEIGHT * 3);
                let near = |p: &[u8]| p.iter().zip(bgr).all(|(a, b)| a.abs_diff(b) <= 3);
                assert!(small.chunks(3).all(near), "{yuv:?} {size:?} {:?}", &small[..3]);
            }
        }
    }

    #[test]
    fn what_is_left_stays_left_and_what_is_above_above() {
        let size = (1920, 1080);
        let mut picture = plain(size, [16, 128, 128]);
        picture[..size.0 * 540].chunks_mut(size.0).for_each(|row| row[..960].fill(235));
        let small = small(&picture, size).unwrap();
        let at = |x: usize, y: usize| small[(y * WIDTH + x) * 3];
        assert_eq!([at(0, 0), at(319, 179), at(320, 0), at(0, 180), at(639, 359)], [255, 255, 0, 0, 0]);
    }

    #[test]
    #[ignore = "measures: only when the PC is free, and built as for a release"]
    fn what_it_costs() {
        // SAFETY: once on this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for size in [tether_frames::Size::P720, tether_frames::Size::P1080, tether_frames::Size::P2160] {
            let picture = tether_frames::test_picture(size, 7);
            let size = (size.width(), size.height());
            let (mut all, mut shrink) = (Vec::new(), Vec::new());
            let mut length = 0;
            for _ in 0..40 {
                let begun = std::time::Instant::now();
                small(&picture, size).unwrap();
                shrink.push(begun.elapsed());
                let begun = std::time::Instant::now();
                length = jpeg(&picture, size).unwrap().len();
                all.push(begun.elapsed());
            }
            all.sort();
            shrink.sort();
            println!("{size:?}: {:?}, of it {:?} to make it small; {length} bytes", all[20], shrink[20]);
        }
    }

    #[test]
    fn it_is_a_small_jpeg() {
        // SAFETY: once on this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let size = (1280, 720);
        let jpeg = jpeg(&plain(size, [120, 90, 160]), size).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]) && jpeg.ends_with(&[0xFF, 0xD9]) && jpeg.len() < MOST);
        // Its own size is in it: after the mark of a frame, height and width.
        let frame = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        assert_eq!(jpeg[frame + 5..frame + 9], [(360 >> 8) as u8, (360 & 255) as u8, 2, 128]);
        assert!(small(&[0; 10], size).is_none());
    }
}
