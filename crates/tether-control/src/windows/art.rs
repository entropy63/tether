//! The picture of a song, made small enough for a phone by Windows' own imaging.
//!
//! It comes from whatever program plays, or through it from the internet, so nothing about
//! it is taken for granted: only the four usual kinds, and never more bytes or pixels than
//! a picture of a song has. One that breaks any of that is no picture.

use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

use tether_link::song::{Picture, MAX_PICTURE, PICTURE_SIDE};
use windows::core::{Error, Interface, Result, RuntimeType, GUID, HRESULT};
use windows::Foundation::{
    IAsyncAction, IAsyncInfo, IAsyncOperation, IAsyncOperationWithProgress, PropertyType, PropertyValue,
};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapPropertySet,
    BitmapTransform, BitmapTypedValue, ColorManagementMode, ExifOrientationMode,
};
use windows::Storage::Streams::{
    Buffer, DataReader, DataWriter, IRandomAccessStream, InMemoryRandomAccessStream, InputStreamOptions,
};

/// Largest file, in bytes, and longest side, in pixels. Checked before it is read, and
/// before it is decoded.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 6_000;
/// The longest any one step may take: another program may be behind it.
const STEP: Duration = Duration::from_secs(2);

/// Something Windows does meanwhile.
pub trait Work: Interface {
    type Out;
    fn tell_when_done(&self, done: Sender<()>) -> Result<()>;
    fn out(&self) -> Result<Self::Out>;
}

macro_rules! work {
    ([$($of:tt)*] $kind:ty => $out:ty) => {
        impl<$($of)*> Work for $kind {
            type Out = $out;
            fn tell_when_done(&self, done: Sender<()>) -> Result<()> {
                self.when(move |_| {
                    let _ = done.send(());
                })
            }
            fn out(&self) -> Result<$out> {
                self.join()
            }
        }
    };
}
work!([] IAsyncAction => ());
work!([T: RuntimeType + 'static] IAsyncOperation<T> => T);
work!([T: RuntimeType + 'static, P: RuntimeType + 'static] IAsyncOperationWithProgress<T, P> => T);

/// Wait for `work`, but not for ever.
pub fn within<W: Work>(work: Result<W>) -> Result<W::Out> {
    let work = work?;
    let (done, is_done) = channel();
    work.tell_when_done(done)?;
    if is_done.recv_timeout(STEP).is_ok() {
        return work.out();
    }
    if let Ok(info) = work.cast::<IAsyncInfo>() {
        let _ = info.Cancel();
    }
    // ERROR_TIMEOUT
    Err(Error::from_hresult(HRESULT(0x8007_05b4_u32 as i32)))
}

fn no<T>() -> Result<T> {
    Err(Error::empty())
}

/// All of a stream, unless it is too much.
fn read(stream: &IRandomAccessStream) -> Result<Vec<u8>> {
    let size = stream.Size()?;
    if size == 0 || size > MAX_BYTES {
        return no();
    }
    let input = stream.GetInputStreamAt(0)?;
    let mut bytes = Vec::with_capacity(size as usize);
    while bytes.len() < size as usize {
        let left = size as u32 - bytes.len() as u32;
        let got = within(input.ReadAsync(&Buffer::Create(left)?, left, InputStreamOptions::Partial))?;
        let from = bytes.len();
        let length = got.Length()?.min(left) as usize;
        if length == 0 {
            return no();
        }
        bytes.resize(from + length, 0);
        DataReader::FromBuffer(&got)?.ReadBytes(&mut bytes[from..])?;
    }
    Ok(bytes)
}

/// Which of Windows' decoders is for it: the others are never asked.
fn decoder(bytes: &[u8]) -> Option<Result<GUID>> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some(BitmapDecoder::JpegDecoderId()),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some(BitmapDecoder::PngDecoderId()),
        [b'G', b'I', b'F', b'8', ..] => Some(BitmapDecoder::GifDecoderId()),
        [b'B', b'M', ..] => Some(BitmapDecoder::BmpDecoderId()),
        _ => None,
    }
}

fn in_memory(bytes: &[u8]) -> Result<InMemoryRandomAccessStream> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    within(stream.GetOutputStreamAt(0)?.WriteAsync(&writer.DetachBuffer()?))?;
    Ok(stream)
}

/// The size it gets: never larger than it is.
fn fitted(width: u32, height: u32, side: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= side {
        return (width, height);
    }
    let scale = |n: u32| ((u64::from(n) * u64::from(side) + u64::from(longest) / 2) / u64::from(longest)).max(1) as u32;
    (scale(width), scale(height))
}

/// The pixels of a picture at this size, as they lie in the file, and turned as it says if that is wanted.
fn pixels(decoder: &BitmapDecoder, (w, h): (u32, u32), turn: ExifOrientationMode) -> Result<Vec<u8>> {
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(w)?;
    transform.SetScaledHeight(h)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    // Premultiplied: what is see-through becomes black, not whatever lies under it.
    let pixels = within(decoder.GetPixelDataTransformedAsync(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Premultiplied,
        &transform,
        turn,
        ColorManagementMode::ColorManageToSRgb,
    ))?
    .DetachPixelData()?;
    if pixels.len() == w as usize * h as usize * 4 {
        Ok(pixels.to_vec())
    } else {
        no()
    }
}

fn jpeg(pixels: &[u8], (w, h): (u32, u32), quality: f32) -> Result<InMemoryRandomAccessStream> {
    let options = BitmapPropertySet::new()?;
    let value = BitmapTypedValue::Create(&PropertyValue::CreateSingle(quality)?, PropertyType::Single)?;
    options.Insert(&"ImageQuality".into(), &value)?;
    let out = InMemoryRandomAccessStream::new()?;
    let encoder =
        within(BitmapEncoder::CreateWithEncodingOptionsAsync(BitmapEncoder::JpegEncoderId()?, &out, &options))?;
    encoder.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, w, h, 96.0, 96.0, pixels)?;
    within(encoder.FlushAsync())?;
    Ok(out)
}

/// A photo of a phone as a small one, upright, 160 on its longer side.
pub fn small_photo(photo: &[u8]) -> Option<Vec<u8>> {
    /// More than any phone's sensor is wide.
    const MOST: u32 = 20_000;
    let small = || {
        let [0xff, 0xd8, 0xff, ..] = photo else { return no() };
        let decoder = within(BitmapDecoder::CreateWithIdAsync(BitmapDecoder::JpegDecoderId()?, &in_memory(photo)?))?;
        let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        if width == 0 || height == 0 || width.max(height) > MOST {
            return no();
        }
        let size = fitted(width, height, 160);
        let pixels = pixels(&decoder, size, ExifOrientationMode::RespectExifOrientation)?;
        // It was made small before it was turned.
        let lies = decoder.OrientedPixelWidth()? != width;
        let size = if lies { (size.1, size.0) } else { size };
        read(&jpeg(&pixels, size, 0.8)?.cast()?)
    };
    small().ok()
}

fn shrink(bytes: &[u8]) -> Result<Picture> {
    let Some(kind) = decoder(bytes) else { return no() };
    let stream = in_memory(bytes)?;
    let decoder = within(BitmapDecoder::CreateWithIdAsync(kind?, &stream))?;
    let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    if width == 0 || height == 0 || width.max(height) > MAX_SIDE {
        return no();
    }
    // Nearly always the first one does.
    for (side, quality) in [(PICTURE_SIDE, 0.82f32), (PICTURE_SIDE, 0.6), (480, 0.55), (320, 0.5)] {
        let size = fitted(width, height, side);
        let pixels = pixels(&decoder, size, ExifOrientationMode::IgnoreExifOrientation)?;
        let out = jpeg(&pixels, size, quality)?;
        if out.Size()? <= MAX_PICTURE as u64 {
            return Picture::new(&read(&out.cast()?)?).map_or_else(no, Ok);
        }
    }
    no()
}

/// The picture in `stream`, ready to send.
pub fn picture(stream: &IRandomAccessStream) -> Option<Picture> {
    read(stream).and_then(|bytes| shrink(&bytes)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    /// `pixel` gives red, green, blue and alpha.
    fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_compression(png::Compression::Fast);
        let data: Vec<u8> =
            (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| pixel(x, y)).collect();
        encoder.write_header().unwrap().write_image_data(&data).unwrap();
        out
    }

    fn made(bytes: &[u8]) -> Option<Picture> {
        // SAFETY: only sets up this thread.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        picture(&in_memory(bytes).unwrap().cast().unwrap())
    }

    /// What Windows reads back: the size, and the first pixel as blue, green, red.
    fn look(picture: &Picture) -> (u32, u32, [u8; 3]) {
        let stream = in_memory(picture.jpeg()).unwrap();
        let decoder =
            within(BitmapDecoder::CreateWithIdAsync(BitmapDecoder::JpegDecoderId().unwrap(), &stream)).unwrap();
        let pixels = within(decoder.GetPixelDataAsync()).unwrap().DetachPixelData().unwrap();
        (decoder.PixelWidth().unwrap(), decoder.PixelHeight().unwrap(), pixels[..3].try_into().unwrap())
    }

    fn near(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 6)
    }

    #[test]
    fn a_picture_is_made_small_and_keeps_its_shape_and_colour() {
        let picture = made(&png(1600, 800, |_, _| [200, 100, 30, 255])).unwrap();
        let (width, height, pixel) = look(&picture);
        assert_eq!((width, height), (640, 320));
        assert!(near(pixel, [30, 100, 200]), "{pixel:?}");
        // A small one stays as it is.
        let (width, height, _) = look(&made(&png(150, 150, |_, _| [1, 2, 3, 255])).unwrap());
        assert_eq!((width, height), (150, 150));
        // What one has made is good for the next.
        assert!(made(picture.jpeg()).is_some());
    }

    #[test]
    fn even_the_noisiest_one_is_small_enough() {
        let noise = |x: u32, y: u32| {
            let n = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)).wrapping_mul(1_274_126_177);
            let [a, b, c, _] = (n ^ (n >> 13)).wrapping_mul(1_103_515_245).to_le_bytes();
            [a, b, c, 255]
        };
        let picture = made(&png(900, 900, noise)).unwrap();
        assert!(picture.jpeg().len() <= MAX_PICTURE);
        assert!(look(&picture).0 >= 320);
    }

    #[test]
    fn what_is_see_through_is_black() {
        let (_, _, pixel) = look(&made(&png(64, 64, |_, _| [255, 255, 255, 0])).unwrap());
        assert!(near(pixel, [0, 0, 0]), "{pixel:?}");
    }

    #[test]
    fn a_broken_or_strange_picture_is_none() {
        let whole = png(200, 200, |x, y| [x as u8, y as u8, 0, 255]);
        assert!(made(&whole).is_some());
        assert_eq!(made(b"not a picture at all"), None);
        assert_eq!(made(&whole[..40]), None);
        assert_eq!(made(&[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0]), None);
        // Another kind that Windows could read, and one with a wrong name.
        assert_eq!(made(b"RIFF\x10\0\0\0WEBPVP8 "), None);
        assert_eq!(made(b"II*\0\x08\0\0\0"), None);
        // More pixels than any cover: told by its head alone, nothing is decoded.
        assert_eq!(made(&png(6_001, 1, |_, _| [0, 0, 0, 255])), None);
        // And more bytes: not even read.
        let mut large = whole.clone();
        large.resize(MAX_BYTES as usize + 1, 0);
        assert_eq!(made(&large), None);
    }

    #[test]
    fn the_size_fits_and_nothing_vanishes() {
        assert_eq!(fitted(640, 640, 640), (640, 640));
        assert_eq!(fitted(3000, 2000, 640), (640, 427));
        assert_eq!(fitted(1, 6000, 640), (1, 640));
    }

    /// As a phone writes it: the picture as the sensor has it, and how it is to be turned.
    #[test]
    fn a_photo_is_small_and_upright() {
        let (w, h) = (400, 300);
        // Red on the left half.
        let pixels: Vec<u8> = (0..w * h).flat_map(|n| if n % w < w / 2 { [0, 0, 255, 255] } else { [0; 4] }).collect();
        let lies = read(&jpeg(&pixels, (w, h), 0.9).unwrap().cast().unwrap()).unwrap();
        // Exif: one tag, orientation 6, which is a quarter turn to the right.
        let mut exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0".to_vec();
        exif.extend([0; 4]);
        let turned = [&lies[..2], &exif, &lies[2..]].concat();
        for (photo, size) in [(&lies, (160, 120)), (&turned, (120, 160))] {
            let small = small_photo(photo).unwrap();
            let stream = in_memory(&small).unwrap();
            let decoder =
                within(BitmapDecoder::CreateWithIdAsync(BitmapDecoder::JpegDecoderId().unwrap(), &stream)).unwrap();
            assert_eq!((decoder.PixelWidth().unwrap(), decoder.PixelHeight().unwrap()), size);
            let seen = super::pixels(&decoder, size, ExifOrientationMode::IgnoreExifOrientation).unwrap();
            let red = |x: u32, y: u32| seen[((y * size.0 + x) * 4 + 2) as usize] > 128;
            // Left stays left, or is above once it is upright.
            let across = [red(10, 60), red(110, 60)];
            assert_eq!(across, if size.0 > size.1 { [true, false] } else { [true, true] });
            assert_eq!([red(10, 10), red(10, size.1 - 10)], if size.0 > size.1 { [true, true] } else { [true, false] });
        }
        assert_eq!(small_photo(b"\xff\xd8\xffnothing"), None);
        assert_eq!(small_photo(&png(20, 20, |_, _| [1, 2, 3, 255])), None, "only a photo");
    }
}
