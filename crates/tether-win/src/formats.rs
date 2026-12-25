//! The bytes of the clipboard formats: pictures (DIB, PNG), copied files and text.
//! Free of Windows calls, so that it is tested on any OS. Everything here reads data
//! written by other programs, so nothing may panic on odd input.

use std::io::Cursor;

/// Text longer than this (as UTF-8) is not kept.
pub const MAX_TEXT: usize = 4 << 20;
/// HTML or rich text bigger than this is dropped; the plain text is still kept.
pub const MAX_RICH: usize = 16 << 20;
/// Pictures with more pixels than this are not kept.
pub const MAX_PIXELS: u64 = 100_000_000;
/// Pictures whose PNG is bigger than this are not kept.
pub const MAX_PNG: usize = 64 << 20;
/// Longer side of the small picture for the list.
pub const THUMB_SIDE: u32 = 88;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[derive(Debug, PartialEq, Eq)]
pub enum Reject {
    TooLarge,
    Bad,
}

/// A picture as plain pixels, rows from the top, four bytes per pixel (red first).
#[derive(Debug, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

fn check_size(width: u32, height: u32) -> Result<usize, Reject> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 {
        Err(Reject::Bad)
    } else if pixels > MAX_PIXELS {
        Err(Reject::TooLarge)
    } else {
        Ok(pixels as usize)
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

// ---------------------------------------------------------------- DIB

/// One colour channel of a 16 or 32 bit pixel.
#[derive(Clone, Copy)]
struct Channel {
    mask: u32,
    shift: u32,
    max: u64,
}

impl Channel {
    fn new(mask: u32) -> Self {
        let shift = if mask == 0 { 0 } else { mask.trailing_zeros() };
        Self { mask, shift, max: u64::from(mask >> shift) }
    }

    fn get(self, pixel: u32) -> u8 {
        if self.max == 0 {
            return 0;
        }
        let v = u64::from((pixel & self.mask) >> self.shift);
        (v * 255 / self.max).min(255) as u8
    }
}

/// Reads a packed DIB, which is what `CF_DIB` and `CF_DIBV5` hold.
pub fn dib_to_rgba(dib: &[u8]) -> Result<Rgba, Reject> {
    let header = u32_at(dib, 0).ok_or(Reject::Bad)? as usize;
    if !matches!(header, 12 | 40 | 52 | 56 | 108 | 124) || dib.len() < header {
        return Err(Reject::Bad);
    }
    let core = header == 12;
    let int = |at| u32_at(dib, at).ok_or(Reject::Bad);
    let short = |at| u16_at(dib, at).ok_or(Reject::Bad);
    let (width, signed_height, bpp, compression, used) = if core {
        (i64::from(short(4)?), i64::from(short(6)?), short(10)?, 0, 0)
    } else {
        (i64::from(int(4)? as i32), i64::from(int(8)? as i32), short(14)?, int(16)?, int(32)? as usize)
    };
    if width <= 0 || signed_height == 0 {
        return Err(Reject::Bad);
    }
    let bottom_up = signed_height > 0;
    let width = u32::try_from(width).map_err(|_| Reject::Bad)?;
    let height = u32::try_from(signed_height.unsigned_abs()).map_err(|_| Reject::Bad)?;
    let pixels = check_size(width, height)?;
    if !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) {
        return Err(Reject::Bad);
    }
    // 0 is uncompressed, 3 and 6 say which bits hold which colour. Nothing else is read.
    let bitfields = matches!(compression, 3 | 6);
    if !(compression == 0 || bitfields && matches!(bpp, 16 | 32)) {
        return Err(Reject::Bad);
    }

    let stride = (width as usize * usize::from(bpp)).div_ceil(32) * 4;
    let row_bytes = (width as usize * usize::from(bpp)).div_ceil(8);
    let mut start = header;
    let mut masks = match bpp {
        16 => [0x7c00, 0x03e0, 0x001f, 0],
        _ => [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0],
    };
    if bitfields {
        masks = [int(40)?, int(44)?, int(48)?, 0];
        if header >= 56 {
            masks[3] = int(52)?;
        } else if header == 40 {
            // The masks follow the short header.
            start = 52;
            if compression == 6 {
                masks[3] = int(52)?;
                start = 56;
            }
        }
        // Windows itself sometimes repeats the three masks after a long header.
        if header >= 108
            && dib.get(header..header + 12) == dib.get(40..52)
            && dib.len() >= header + 12 + stride * height as usize
        {
            start += 12;
        }
    } else if header >= 56 && bpp == 32 {
        masks[3] = int(52)?;
    }

    let mut palette: &[u8] = &[];
    let entry = if core { 3 } else { 4 };
    if bpp <= 8 {
        let most = 1usize << bpp;
        let count = if used == 0 { most } else { used.min(most) };
        palette = dib.get(start..start + count * entry).ok_or(Reject::Bad)?;
        start += count * entry;
    } else if !bitfields {
        start += used.min(256) * 4;
    }

    let last = (height as usize - 1) * stride + row_bytes;
    let body = dib.get(start..).ok_or(Reject::Bad)?;
    if body.len() < last {
        return Err(Reject::Bad);
    }

    let channels = masks.map(Channel::new);
    let mut data = vec![0u8; pixels * 4];
    let mut any_alpha = false;
    for (y, out) in data.chunks_exact_mut(width as usize * 4).enumerate() {
        let source = if bottom_up { height as usize - 1 - y } else { y };
        let row = &body[source * stride..source * stride + row_bytes];
        for (x, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            match bpp {
                1 | 4 | 8 => {
                    let bits = usize::from(bpp);
                    let per = 8 / bits;
                    let shift = 8 - bits * (x % per + 1);
                    let index = usize::from(row[x / per] >> shift) & ((1 << bits) - 1);
                    let c = palette.get(index * entry..index * entry + 3).unwrap_or(&[0, 0, 0]);
                    px.copy_from_slice(&[c[2], c[1], c[0], 255]);
                }
                24 => px.copy_from_slice(&[row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255]),
                _ => {
                    let v = if bpp == 16 {
                        u32::from(u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]))
                    } else {
                        u32::from_le_bytes([row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]])
                    };
                    let [r, g, b, a] = channels.map(|c| c.get(v));
                    any_alpha |= a != 0;
                    px.copy_from_slice(&[r, g, b, if masks[3] == 0 { 255 } else { a }]);
                }
            }
        }
    }
    // Many programs leave the fourth byte at zero: that means "no transparency", not "invisible".
    if masks[3] != 0 && bpp >= 16 && !any_alpha {
        data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    }
    Ok(Rgba { width, height, data })
}

/// A `CF_DIBV5` block: 32 bit with transparency, rows from the bottom.
pub fn rgba_to_dibv5(img: &Rgba) -> Vec<u8> {
    const HEADER: usize = 124;
    let row = img.width as usize * 4;
    let size = row * img.height as usize;
    let mut out = vec![0u8; HEADER];
    out.reserve_exact(size);
    let mut put = |at: usize, v: u32| out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(0, HEADER as u32);
    put(4, img.width);
    put(8, img.height);
    put(12, 1 | (32 << 16)); // one plane, 32 bits
    put(20, size as u32);
    put(40, 0x00ff_0000);
    put(44, 0x0000_ff00);
    put(48, 0x0000_00ff);
    put(52, 0xff00_0000);
    put(56, 0x7352_4742); // "sRGB"
    put(108, 4); // picture intent
    for line in img.data.chunks_exact(row.max(1)).rev() {
        for p in line.as_chunks::<4>().0 {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    out
}

// ---------------------------------------------------------------- PNG

/// Checks that `data` starts with a whole PNG and cuts off anything after it (the
/// clipboard rounds sizes up). Returns the PNG, its width and its height.
pub fn png_trim(data: &[u8]) -> Option<(&[u8], u32, u32)> {
    if !data.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let mut at = PNG_SIGNATURE.len();
    let mut size = None;
    loop {
        let head = data.get(at..at.checked_add(8)?)?;
        let len = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        let kind = &head[4..];
        let end = at.checked_add(len)?.checked_add(12)?;
        if end > data.len() {
            return None;
        }
        if size.is_none() {
            if kind != b"IHDR" || len != 13 {
                return None;
            }
            let width = u32::from_be_bytes(data[at + 8..at + 12].try_into().ok()?);
            let height = u32::from_be_bytes(data[at + 12..at + 16].try_into().ok()?);
            size = Some((width, height));
        }
        at = end;
        if kind == b"IEND" {
            let (width, height) = size?;
            return Some((&data[..at], width, height));
        }
    }
}

pub fn decode_png(data: &[u8]) -> Result<Rgba, Reject> {
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(data), png::Limits { bytes: 512 << 20 });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| Reject::Bad)?;
    let pixels = check_size(reader.info().width, reader.info().height)?;
    let mut buf = vec![0u8; reader.output_buffer_size().ok_or(Reject::TooLarge)?];
    let frame = reader.next_frame(&mut buf).map_err(|_| Reject::Bad)?;
    buf.truncate(frame.buffer_size());
    let data = match frame.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => {
            buf.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
        }
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err(Reject::Bad),
    };
    if data.len() != pixels * 4 {
        // An animation whose first picture is smaller than the canvas.
        return Err(Reject::Bad);
    }
    Ok(Rgba { width: frame.width, height: frame.height, data })
}

pub fn encode_png(img: &Rgba) -> Result<Vec<u8>, Reject> {
    let opaque = img.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let rgb: Vec<u8>;
    let (color, pixels) = if opaque {
        rgb = img.data.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        (png::ColorType::Rgb, &rgb[..])
    } else {
        (png::ColorType::Rgba, &img.data[..])
    };
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, img.width, img.height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|_| Reject::Bad)?;
    writer.write_image_data(pixels).map_err(|_| Reject::Bad)?;
    writer.finish().map_err(|_| Reject::Bad)?;
    if out.len() > MAX_PNG {
        return Err(Reject::TooLarge);
    }
    Ok(out)
}

/// A copy of the picture at most `THUMB_SIDE` pixels on its longer side.
pub fn thumbnail(img: &Rgba) -> Rgba {
    let (w, h) = (u64::from(img.width), u64::from(img.height));
    let long = w.max(h);
    let side = u64::from(THUMB_SIDE);
    if long <= side {
        return Rgba { width: img.width, height: img.height, data: img.data.clone() };
    }
    let tw = ((w * side + long / 2) / long).max(1);
    let th = ((h * side + long / 2) / long).max(1);
    let mut data = Vec::with_capacity((tw * th * 4) as usize);
    for y in 0..th {
        let (y0, y1) = (y * h / th, ((y + 1) * h / th).max(y * h / th + 1));
        for x in 0..tw {
            let (x0, x1) = (x * w / tw, ((x + 1) * w / tw).max(x * w / tw + 1));
            // Average the block, weighting colour by how solid each pixel is.
            let mut sum = [0u64; 4];
            for row in y0..y1 {
                let from = ((row * w + x0) * 4) as usize;
                let to = ((row * w + x1) * 4) as usize;
                for p in img.data[from..to].as_chunks::<4>().0 {
                    let a = u64::from(p[3]);
                    sum[0] += u64::from(p[0]) * a;
                    sum[1] += u64::from(p[1]) * a;
                    sum[2] += u64::from(p[2]) * a;
                    sum[3] += a;
                }
            }
            let count = (y1 - y0) * (x1 - x0);
            let colour = |c: u64| (c.checked_div(sum[3]).unwrap_or(0)) as u8;
            data.extend_from_slice(&[colour(sum[0]), colour(sum[1]), colour(sum[2]), (sum[3] / count) as u8]);
        }
    }
    Rgba { width: tw as u32, height: th as u32, data }
}

// ---------------------------------------------------------------- copied files

/// The paths in a `CF_HDROP` block (a `DROPFILES` header and a list of names).
pub fn parse_dropfiles(data: &[u8]) -> Vec<String> {
    let (Some(start), Some(wide)) = (u32_at(data, 0), u32_at(data, 16)) else { return Vec::new() };
    let Some(list) = data.get(start as usize..).filter(|_| start >= 20) else { return Vec::new() };
    let mut out = Vec::new();
    if wide != 0 {
        let units: Vec<u16> = list.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        for name in units.split(|&u| u == 0).take_while(|n| !n.is_empty()) {
            out.push(String::from_utf16_lossy(name));
        }
    } else {
        // Very old programs only. Explorer always writes the wide form.
        for name in list.split(|&b| b == 0).take_while(|n| !n.is_empty()) {
            out.push(name.iter().map(|&b| char::from(b)).collect());
        }
    }
    out
}

pub fn build_dropfiles(paths: &[String]) -> Vec<u8> {
    let mut out = vec![0u8; 20];
    out[0] = 20; // where the names start
    out[16] = 1; // wide characters
    for path in paths {
        out.extend(utf16z(path));
    }
    out.extend_from_slice(&[0, 0]);
    out
}

// ---------------------------------------------------------------- text and marks

/// The text of a `CF_UNICODETEXT` block, up to its end mark. `None` if it is empty.
pub fn unicode_text(data: &[u8]) -> Result<Option<String>, Reject> {
    let units: Vec<u16> =
        data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    // Each unit is at least one byte of UTF-8.
    if units.len() > MAX_TEXT {
        return Err(Reject::TooLarge);
    }
    let text = String::from_utf16_lossy(&units);
    if text.len() > MAX_TEXT {
        return Err(Reject::TooLarge);
    }
    Ok(Some(text).filter(|t| !t.is_empty()))
}

/// Text as Windows wants it: UTF-16 with an end mark.
pub fn utf16z(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect()
}

/// Drops the zero bytes the clipboard leaves at the end of HTML and rich text.
pub fn trim_nuls(mut data: Vec<u8>) -> Vec<u8> {
    let end = data.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    data.truncate(end);
    data
}

/// Did the copying program ask for this copy to be left out of histories? We keep it
/// anyway and only remember that it is private.
///
/// `excluded` and `ignored` say whether those two mark formats are there; `history`
/// and `cloud` are the contents of the two "may I?" formats, where zero means no.
pub fn is_private(excluded: bool, ignored: bool, history: Option<&[u8]>, cloud: Option<&[u8]>) -> bool {
    let no = |d: Option<&[u8]>| d.and_then(|d| u32_at(d, 0)) == Some(0);
    excluded || ignored || no(history) || no(cloud)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Rgba {
        let data = (0..width * height).flat_map(|i| [i as u8, (i * 7) as u8, (i * 13) as u8, 255]).collect();
        Rgba { width, height, data }
    }

    fn header40(width: i32, height: i32, bpp: u16, compression: u32) -> Vec<u8> {
        let mut h = vec![0u8; 40];
        h[0] = 40;
        h[4..8].copy_from_slice(&width.to_le_bytes());
        h[8..12].copy_from_slice(&height.to_le_bytes());
        h[12] = 1;
        h[14..16].copy_from_slice(&bpp.to_le_bytes());
        h[16..20].copy_from_slice(&compression.to_le_bytes());
        h
    }

    #[test]
    fn dibv5_round_trips_with_transparency() {
        let mut img = picture(5, 3);
        img.data[3] = 0;
        img.data[7] = 128;
        assert_eq!(dib_to_rgba(&rgba_to_dibv5(&img)).unwrap(), img);
    }

    #[test]
    fn dib_24_bit_bottom_up_with_row_padding() {
        let mut d = header40(1, 2, 24, 0);
        d.extend([3, 2, 1, 0, 6, 5, 4, 0]); // blue green red, padded to 4
        let img = dib_to_rgba(&d).unwrap();
        assert_eq!(img.data, vec![4, 5, 6, 255, 1, 2, 3, 255]);
    }

    #[test]
    fn dib_32_bit_without_alpha_is_opaque_and_top_down_works() {
        let mut d = header40(1, -2, 32, 0);
        d.extend([3, 2, 1, 0, 6, 5, 4, 0]);
        assert_eq!(dib_to_rgba(&d).unwrap().data, vec![1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn dib_bitfields_after_a_short_header() {
        let mut d = header40(1, 1, 32, 3);
        for mask in [0x0000_00ffu32, 0x0000_ff00, 0x00ff_0000] {
            d.extend(mask.to_le_bytes());
        }
        d.extend([10, 20, 30, 0]);
        assert_eq!(dib_to_rgba(&d).unwrap().data, vec![10, 20, 30, 255]);
    }

    #[test]
    fn dib_long_header_with_repeated_masks() {
        let img = picture(2, 2);
        let mut d = rgba_to_dibv5(&img);
        d[16] = 3;
        let masks: Vec<u8> = d[40..52].to_vec();
        d.splice(124..124, masks);
        assert_eq!(dib_to_rgba(&d).unwrap(), img);
    }

    #[test]
    fn dib_palette_and_16_bit() {
        let mut d = header40(3, 1, 8, 0);
        d[32] = 2;
        d.extend([0, 0, 255, 0, 0, 255, 0, 0]); // red, green
        d.extend([1, 0, 1, 0]);
        assert_eq!(dib_to_rgba(&d).unwrap().data, vec![0, 255, 0, 255, 255, 0, 0, 255, 0, 255, 0, 255]);

        let mut d = header40(9, 1, 1, 0);
        d.extend([0, 0, 0, 0, 255, 255, 255, 0]);
        d.extend([0b1000_0000, 0b1000_0000, 0, 0]);
        let img = dib_to_rgba(&d).unwrap();
        assert_eq!((img.data[0], img.data[4], img.data[32]), (255, 0, 255));

        let mut d = header40(1, 1, 16, 0);
        d.extend(0x7c00u16.to_le_bytes());
        d.extend([0, 0]);
        assert_eq!(dib_to_rgba(&d).unwrap().data, vec![255, 0, 0, 255]);
    }

    #[test]
    fn dib_bad_input_is_refused_without_panic() {
        let good = rgba_to_dibv5(&picture(4, 4));
        for cut in 0..good.len() {
            assert!(dib_to_rgba(&good[..cut]).is_err(), "cut at {cut}");
        }
        assert_eq!(dib_to_rgba(&header40(20_000, 20_000, 32, 0)), Err(Reject::TooLarge));
        assert_eq!(dib_to_rgba(&header40(i32::MAX, i32::MIN, 32, 0)), Err(Reject::TooLarge));
        assert_eq!(dib_to_rgba(&header40(-1, 1, 32, 0)), Err(Reject::Bad));
        assert_eq!(dib_to_rgba(&header40(1, 1, 8, 1)), Err(Reject::Bad));
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0xff;
            let _ = dib_to_rgba(&bad);
        }
    }

    #[test]
    fn png_round_trip_and_trim() {
        for alpha in [255, 9] {
            let mut img = picture(7, 5);
            img.data[3] = alpha;
            let png = encode_png(&img).unwrap();
            assert_eq!(decode_png(&png).unwrap(), img);
            let mut padded = png.clone();
            padded.extend([0; 11]);
            assert_eq!(png_trim(&padded), Some((&png[..], 7, 5)));
            assert_eq!(png_trim(&png[..png.len() - 1]), None);
        }
        assert_eq!(png_trim(b"not a picture"), None);
        assert_eq!(decode_png(b"not a picture"), Err(Reject::Bad));
    }

    #[test]
    fn png_with_a_palette_or_16_bits_is_read() {
        let write = |color, depth, palette: Option<Vec<u8>>, data: &[u8]| {
            let mut out = Vec::new();
            let mut e = png::Encoder::new(&mut out, 2, 1);
            e.set_color(color);
            e.set_depth(depth);
            if let Some(p) = palette {
                e.set_palette(p);
            }
            e.write_header().unwrap().write_image_data(data).unwrap();
            out
        };
        let indexed = write(png::ColorType::Indexed, png::BitDepth::Eight, Some(vec![1, 2, 3, 4, 5, 6]), &[1, 0]);
        assert_eq!(decode_png(&indexed).unwrap().data, vec![4, 5, 6, 255, 1, 2, 3, 255]);
        let deep = write(png::ColorType::Grayscale, png::BitDepth::Sixteen, None, &[10, 99, 20, 99]);
        assert_eq!(decode_png(&deep).unwrap().data, vec![10, 10, 10, 255, 20, 20, 20, 255]);
    }

    #[test]
    fn thumbnails_keep_the_shape() {
        let t = thumbnail(&picture(400, 100));
        assert_eq!((t.width, t.height, t.data.len()), (88, 22, 88 * 22 * 4));
        let t = thumbnail(&picture(3000, 2));
        assert_eq!((t.width, t.height), (88, 1));
        assert_eq!(thumbnail(&picture(40, 30)), picture(40, 30));
        // Invisible pixels do not darken their neighbours.
        let mut img = Rgba { width: 176, height: 176, data: vec![0; 176 * 176 * 4] };
        for y in 0..176 {
            for x in (0..176).step_by(2) {
                let at = (y * 176 + x) * 4;
                img.data[at..at + 4].copy_from_slice(&[200, 100, 50, 255]);
            }
        }
        assert_eq!(thumbnail(&img).data[..4], [200, 100, 50, 127]);
    }

    #[test]
    fn dropfiles_round_trip() {
        let paths = vec![r"C:\a b\one.txt".to_string(), "D:\\ünï\\двa.png".to_string()];
        let mut block = build_dropfiles(&paths);
        assert_eq!(parse_dropfiles(&block), paths);
        block.extend([7, 7, 7]);
        assert_eq!(parse_dropfiles(&block), paths);
        let mut ansi = vec![0u8; 20];
        ansi[0] = 20;
        ansi.extend(b"C:\\x\0C:\\y\0\0");
        assert_eq!(parse_dropfiles(&ansi), vec![r"C:\x", r"C:\y"]);
        for cut in 0..block.len() {
            let _ = parse_dropfiles(&block[..cut]);
        }
        assert!(parse_dropfiles(&[255; 24]).is_empty());
    }

    #[test]
    fn unicode_text_stops_at_the_end_mark() {
        let mut block = utf16z("héllo 🙂");
        block.extend(utf16z("left over"));
        assert_eq!(unicode_text(&block), Ok(Some("héllo 🙂".into())));
        assert_eq!(unicode_text(&utf16z("")), Ok(None));
        assert_eq!(unicode_text(&[]), Ok(None));
        assert_eq!(unicode_text(&utf16z(&"a".repeat(MAX_TEXT))).map(|t| t.map(|t| t.len())), Ok(Some(MAX_TEXT)));
        assert_eq!(unicode_text(&utf16z(&"a".repeat(MAX_TEXT + 1))), Err(Reject::TooLarge));
        assert_eq!(unicode_text(&utf16z(&"é".repeat(MAX_TEXT / 2 + 1))), Err(Reject::TooLarge));
    }

    #[test]
    fn private_rules() {
        let (yes, no) = ([1, 0, 0, 0], [0, 0, 0, 0]);
        assert!(!is_private(false, false, None, None));
        assert!(!is_private(false, false, Some(&yes), Some(&yes)));
        assert!(!is_private(false, false, Some(&[0]), None), "too short to say anything");
        assert!(is_private(true, false, None, None));
        assert!(is_private(false, true, None, None));
        assert!(is_private(false, false, Some(&no), Some(&yes)));
        assert!(is_private(false, false, None, Some(&no)));
    }

    #[test]
    fn trailing_zeros_are_cut() {
        assert_eq!(trim_nuls(b"ab\0c\0\0".to_vec()), b"ab\0c");
        assert!(trim_nuls(vec![0; 4]).is_empty());
    }
}
