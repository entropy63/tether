//! The words in place of the video, as drawn in "Webcam PC words": an icon, and one or two lines
//! below it in the middle of a dark picture.

use tether_frames::{Say, Size, Words};
use windows::core::{w, Owned, Result};
use windows::Win32::Foundation::{COLORREF, E_FAIL, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DrawTextW, GdiFlush, SelectObject, SetBkMode,
    SetTextColor, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_CENTER, DT_NOCLIP, DT_NOPREFIX, FW_SEMIBOLD, HDC, HFONT,
    OUT_DEFAULT_PRECIS, TRANSPARENT,
};

use super::icons::{self, Icon};

// Of the drawing, which is 349 high.
const HIGH: f32 = 349.0;
const ICON: f32 = 54.0;
const GAP: f32 = 18.0;
const LETTERS: f32 = 27.0;
const BACK: [u8; 3] = [0x0E, 0x14, 0x28];
const TEXT: [u8; 3] = [0xEE, 0xF1, 0xFF];
const MUTED: [u8; 3] = [0xA9, 0xB3, 0xDE];

fn icon(words: Words) -> Icon {
    match words {
        Words::Starting => icons::PHONE,
        Words::NotReachable => icons::WIFI_OFF,
        Words::Tap => icons::BELL,
        Words::Off | Words::Black => icons::CAMERA_OFF,
        Words::InUse | Words::TooHot | Words::Failed => icons::CAMERA,
        Words::Reconnecting => icons::AGAIN,
        Words::NotSetUp => icons::GEAR,
        Words::OffHere | Words::Broken => icons::MONITOR,
    }
}

/// In NV12. Without letters there is still the icon.
pub fn draw(say: Say, size: Size) -> Vec<u8> {
    let (width, height) = (size.width(), size.height());
    let scale = height as f32 / HIGH;
    let mut picture = Picture::new(width, height);
    let letters = letters(&say.text(), LETTERS * scale, width).unwrap_or_else(|e| {
        log::warn!("camera: no letters: {e}");
        Mask { width: 0, height: 0, cover: Vec::new() }
    });
    let side = (ICON * scale) as usize;
    let all = side + (GAP * scale) as usize + letters.height;
    let top = height.saturating_sub(all) / 2;
    picture.put(&strokes(icon(say.words), side), (width - side) / 2, top, MUTED);
    picture.put(&letters, (width - letters.width) / 2, top + all - letters.height, TEXT);
    picture.nv12()
}

/// How much of each point is covered, 0 to 255.
struct Mask {
    width: usize,
    height: usize,
    cover: Vec<u8>,
}

struct Picture {
    width: usize,
    height: usize,
    points: Vec<[u8; 3]>,
}

/// Y, Cb and Cr of BT.709, 16 to 235.
fn video([r, g, b]: [u8; 3]) -> [u8; 3] {
    let (r, g, b) = (f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let of = |n: f32| n.round() as u8;
    [of(16.0 + 219.0 * y), of(128.0 + 224.0 * (b - y) / 1.8556), of(128.0 + 224.0 * (r - y) / 1.5748)]
}

impl Picture {
    fn new(width: usize, height: usize) -> Self {
        Self { width, height, points: vec![video(BACK); width * height] }
    }

    fn put(&mut self, mask: &Mask, left: usize, top: usize, colour: [u8; 3]) {
        let colour = video(colour);
        for (y, row) in mask.cover.chunks_exact(mask.width.max(1)).enumerate() {
            let Some(to) = self.points.get_mut((top + y) * self.width + left..) else { return };
            for (to, cover) in to.iter_mut().zip(row).filter(|(_, cover)| **cover > 0) {
                let cover = i32::from(*cover);
                for (to, colour) in to.iter_mut().zip(colour) {
                    *to = (i32::from(*to) + (i32::from(colour) - i32::from(*to)) * cover / 255) as u8;
                }
            }
        }
    }

    fn nv12(&self) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::with_capacity(self.width * self.height * 3 / 2);
        out.extend(self.points.iter().map(|[y, _, _]| *y));
        for rows in self.points.chunks_exact(self.width * 2) {
            let (above, below) = rows.split_at(self.width);
            for (a, b) in above.as_chunks::<2>().0.iter().zip(below.as_chunks::<2>().0) {
                for channel in 1..3 {
                    let sum: u16 = a.iter().chain(b).map(|point| u16::from(point[channel])).sum();
                    out.push((sum / 4) as u8);
                }
            }
        }
        out
    }
}

/// The lines of an icon in a square.
fn strokes(icon: Icon, side: usize) -> Mask {
    let unit = side as f32 / 24.0;
    // The gear's lines are a little wider, and there are many of them.
    let half = if std::ptr::eq(icon, icons::GEAR) { 1.0 } else { 0.9 } * unit;
    let mut cover = vec![0u8; side * side];
    let place = |(x, y): (i16, i16)| (f32::from(x) / 100.0 * unit, f32::from(y) / 100.0 * unit);
    for line in icon {
        for ends in line.windows(2) {
            let ((ax, ay), (bx, by)) = (place(ends[0]), place(ends[1]));
            let (dx, dy) = (bx - ax, by - ay);
            let long = (dx * dx + dy * dy).max(f32::EPSILON);
            let range = |a: f32, b: f32| {
                let least = (a.min(b) - half - 1.0).max(0.0) as usize;
                least..((a.max(b) + half + 2.0) as usize).min(side)
            };
            for y in range(ay, by) {
                for x in range(ax, bx) {
                    let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                    let t = ((px * dx + py * dy) / long).clamp(0.0, 1.0);
                    let away = (px - t * dx).hypot(py - t * dy);
                    let here = ((half - away + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    let cover = &mut cover[y * side + x];
                    *cover = here.max(*cover);
                }
            }
        }
    }
    Mask { width: side, height: side, cover }
}

/// Memory to draw in, without any window.
struct Paper(HDC);

impl Drop for Paper {
    fn drop(&mut self) {
        // SAFETY: made by us, deleted once.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

fn font(height: f32) -> Result<Owned<HFONT>> {
    // SAFETY: a new font, owned from here on.
    unsafe {
        let font = CreateFontW(
            -(height.round() as i32),
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        if font.is_invalid() {
            return Err(E_FAIL.into());
        }
        Ok(Owned::new(font))
    }
}

/// `text` in letters so high, smaller if it would come near the edges of a picture so wide.
fn letters(text: &str, height: f32, room: usize) -> Result<Mask> {
    let mut text: Vec<u16> = text.encode_utf16().collect();
    let how: DRAW_TEXT_FORMAT = DT_CENTER | DT_NOPREFIX | DT_NOCLIP;
    // SAFETY: GDI calls on memory of our own; what is selected is put back before it is deleted.
    unsafe {
        let paper = Paper(CreateCompatibleDC(None));
        if paper.0.is_invalid() {
            return Err(E_FAIL.into());
        }
        let measure = |font: HFONT, text: &mut [u16]| {
            let before = SelectObject(paper.0, font.into());
            let mut area = RECT::default();
            DrawTextW(paper.0, text, &mut area, how | DT_CALCRECT);
            SelectObject(paper.0, before);
            area
        };
        let mut letters = font(height)?;
        let mut area = measure(*letters, &mut text);
        let most = room as f32 * 0.9;
        if area.right as f32 > most {
            letters = font((height * most / area.right as f32).floor())?;
            area = measure(*letters, &mut text);
        }
        let (width, height) = (area.right.max(1), area.bottom.max(1));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // The top row first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = Owned::new(CreateDIBSection(Some(paper.0), &info, DIB_RGB_COLORS, &mut bits, None, 0)?);
        if bits.is_null() {
            return Err(E_FAIL.into());
        }
        let (old_bitmap, old_font) =
            (SelectObject(paper.0, (*bitmap).into()), SelectObject(paper.0, (*letters).into()));
        SetBkMode(paper.0, TRANSPARENT);
        SetTextColor(paper.0, COLORREF(0x00FF_FFFF));
        DrawTextW(paper.0, &mut text, &mut area, how);
        let _ = GdiFlush();
        let (width, height) = (width as usize, height as usize);
        let pixels = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), width * height);
        let cover = pixels.iter().map(|p| p[1]).collect();
        SelectObject(paper.0, old_bitmap);
        SelectObject(paper.0, old_font);
        Ok(Mask { width, height, cover })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_has_its_picture() {
        for size in Size::ALL {
            let mut all: Vec<Vec<u8>> = Vec::new();
            for tablet in [false, true] {
                for words in Words::ALL {
                    let picture = draw(Say { words, tablet }, size);
                    assert_eq!(picture.len(), size.nv12());
                    let (w, h) = (size.width(), size.height());
                    let light = |x: usize, y: usize| picture[y * w + x] > 90;
                    let many = (0..h).map(|y| (0..w).filter(|x| light(*x, y)).count()).sum::<usize>();
                    let share = many as f32 / (w * h) as f32;
                    assert!((0.001..0.2).contains(&share), "{words:?} {size:?} {share}");
                    let (left, top) = (w / 20, h / 20);
                    let edge = (0..h).any(|y| (0..left).chain(w - left..w).any(|x| light(x, y)))
                        || (0..w).any(|x| (0..top).chain(h - top..h).any(|y| light(x, y)));
                    assert!(!edge, "{words:?} {size:?}");
                    // "This PC" says nothing of a phone, so it is the same for both.
                    let same = all.contains(&picture);
                    assert_eq!(same, tablet && matches!(words, Words::OffHere | Words::Broken | Words::Reconnecting));
                    all.push(picture);
                }
                if size == Size::P2160 {
                    break;
                }
            }
        }
    }

    /// Set to a folder, it saves them there as they are, to be looked at.
    #[test]
    fn saves_them_where_told() {
        let Some(folder) = std::env::var_os("TETHER_WORDS_TO") else { return };
        for words in Words::ALL {
            let size = Size::P720;
            let all = draw(Say { words, tablet: words == Words::Failed }, size);
            let mut out = format!("P5\n{} {}\n255\n", size.width(), size.height()).into_bytes();
            out.extend(&all[..size.width() * size.height()]);
            std::fs::write(std::path::Path::new(&folder).join(format!("{words:?}.pgm")), out).unwrap();
        }
    }
}
