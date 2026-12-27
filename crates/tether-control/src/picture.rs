//! From the pixels Windows draws an icon with to the PNG a phone gets.

/// Pixels as Windows gives them: blue, green, red, alpha, from the top left.
#[derive(Clone, Default)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
    /// The colours are whole. Otherwise they are taken to be weakened by the alpha, as in
    /// what Windows draws, unless they show that they are not.
    pub straight: bool,
}

/// The side of an icon on the phone.
pub const SIDE: usize = 96;

/// A PNG of [`SIDE`] x [`SIDE`]; `None` when there is nothing in the picture.
pub fn png(picture: &Bitmap) -> Option<Vec<u8>> {
    let Bitmap { width, height, bgra, straight: whole } = picture;
    if *width == 0 || *height == 0 || bgra.len() != width * height * 4 {
        return None;
    }
    let mut pixels = premultiplied(bgra, *whole);
    if pixels.iter().all(|p| p[3] == 0.0) {
        return None;
    }
    if (*width, *height) != (SIDE, SIDE) {
        pixels = fitted(&pixels, *width, *height);
    }
    let rgba: Vec<u8> = pixels.into_iter().flat_map(straight).collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, SIDE as u32, SIDE as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().ok()?.write_image_data(&rgba).ok()?;
    Some(out)
}

/// An icon smaller than the size asked for comes from Windows in the middle of an empty
/// box with a thin line around it. Only the icon is wanted: the middle half, which is
/// 48 x 48, or more if it is larger.
pub fn unframed(picture: Bitmap) -> Bitmap {
    let side = picture.width;
    if side < 32 || side != picture.height || picture.bgra.len() != side * side * 4 {
        return picture;
    }
    let seen = |x: usize, y: usize| picture.bgra[(y * side + x) * 4 + 3] != 0;
    // Whether anything is on the line around the picture that is `inset` from its edge.
    let ring = |inset: usize| {
        let last = side - 1 - inset;
        (inset..=last).any(|n| seen(n, inset) || seen(n, last) || seen(inset, n) || seen(last, n))
    };
    let Some(inner) = (3..side / 4).find(|inset| ring(*inset)).or(Some(side / 4)) else { return picture };
    // The line is there, and well apart from what it is around.
    if !(0..3).any(ring) || inner < side / 12 {
        return picture;
    }
    let row = |y: usize| (y * side + inner) * 4..(y * side + side - inner) * 4;
    let bgra = (inner..side - inner).flat_map(|y| picture.bgra[row(y)].iter().copied()).collect();
    Bitmap { width: side - 2 * inner, height: side - 2 * inner, bgra, ..picture }
}

/// Red, green, blue and alpha, 0 to 255, the colours already weakened by the alpha: so
/// that pixels can be mixed.
type Pixel = [f32; 4];

fn premultiplied(bgra: &[u8], whole: bool) -> Vec<Pixel> {
    let pixels = bgra.as_chunks::<4>().0;
    let no_alpha = pixels.iter().all(|p| p[3] == 0);
    // A colour stronger than its alpha cannot have been weakened by it.
    let whole = whole || pixels.iter().any(|p| p[..3].iter().any(|c| *c > p[3]));
    pixels
        .iter()
        .map(|&[b, g, r, a]| {
            let color = [r, g, b].map(f32::from);
            if no_alpha {
                // An old kind of icon, drawn on black without a word on the alpha: what is
                // black is taken to be nothing, rather than a black box around it.
                let seen = if color == [0.0; 3] { 0.0 } else { 255.0 };
                [color[0], color[1], color[2], seen]
            } else {
                let a = f32::from(a);
                let by = if whole { a / 255.0 } else { 1.0 };
                [color[0] * by, color[1] * by, color[2] * by, a]
            }
        })
        .collect()
}

fn straight([r, g, b, a]: Pixel) -> [u8; 4] {
    if a < 0.5 {
        return [0; 4];
    }
    let color = |c: f32| (c * 255.0 / a).round().clamp(0.0, 255.0) as u8;
    [color(r), color(g), color(b), a.round() as u8]
}

/// Scaled to fill a square of [`SIDE`], in the middle when it is not square.
fn fitted(from: &[Pixel], width: usize, height: usize) -> Vec<Pixel> {
    let scale = width.max(height) as f32 / SIDE as f32;
    let at = |x: isize, y: isize| {
        let inside = x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height;
        if inside {
            from[y as usize * width + x as usize]
        } else {
            [0.0; 4]
        }
    };
    // Several looks for each new pixel, so that a large picture is averaged, not thinned out.
    let looks = (scale.ceil() as usize).max(1);
    let share = 1.0 / (looks * looks) as f32;
    let middle = SIDE as f32 / 2.0;
    let mut out = vec![[0.0; 4]; SIDE * SIDE];
    for (n, pixel) in out.iter_mut().enumerate() {
        for look in 0..looks * looks {
            let place = |n: usize, look: usize, side: usize| {
                (n as f32 + (look as f32 + 0.5) / looks as f32 - middle) * scale + side as f32 / 2.0 - 0.5
            };
            let (x, y) = (place(n % SIDE, look % looks, width), place(n / SIDE, look / looks, height));
            let (left, top) = (x.floor(), y.floor());
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let near = |d: isize, part: f32| if d == 0 { 1.0 - part } else { part };
                let weight = near(dx, x - left) * near(dy, y - top) * share;
                for (sum, c) in pixel.iter_mut().zip(at(left as isize + dx, top as isize + dy)) {
                    *sum += c * weight;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(side: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Bitmap {
        let bgra = (0..side * side).flat_map(|n| pixel(n % side, n / side)).collect();
        Bitmap { width: side, height: side, bgra, straight: false }
    }

    fn read(png: &[u8]) -> Vec<[u8; 4]> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (96, 96, png::ColorType::Rgba));
        data.as_chunks::<4>().0.to_vec()
    }

    #[test]
    fn the_alpha_comes_through_and_the_colours_are_whole_again() {
        // Orange at half strength on the left, nothing on the right.
        let half = square(96, |x, _| if x < 48 { [0, 64, 128, 128] } else { [0; 4] });
        let got = read(&png(&half).unwrap());
        assert_eq!((got[0], got[95]), ([255, 128, 0, 128], [0, 0, 0, 0]));
        // The same, given with its colours whole.
        let whole = square(96, |x, _| if x < 48 { [0, 128, 255, 128] } else { [0; 4] });
        assert_eq!(read(&png(&whole).unwrap())[0], [255, 128, 0, 128]);
        // A dark one does not show which it is: it has to be said.
        let dark = square(96, |_, _| [0, 30, 60, 128]);
        assert_eq!(read(&png(&dark).unwrap())[0], [120, 60, 0, 128]);
        assert_eq!(read(&png(&Bitmap { straight: true, ..dark }).unwrap())[0], [60, 30, 0, 128]);
    }

    #[test]
    fn an_icon_without_alpha_is_not_a_black_box() {
        let old = square(96, |x, _| if x < 48 { [10, 20, 200, 0] } else { [0; 4] });
        let got = read(&png(&old).unwrap());
        assert_eq!((got[0], got[95]), ([200, 20, 10, 255], [0, 0, 0, 0]));
    }

    #[test]
    fn nothing_drawn_is_no_picture() {
        assert!(png(&square(96, |_, _| [0; 4])).is_none());
        assert!(png(&Bitmap::default()).is_none());
        assert!(png(&Bitmap { width: 96, height: 96, bgra: vec![1; 12], straight: false }).is_none());
    }

    #[test]
    fn another_size_is_made_to_fit() {
        for side in [16, 48, 256] {
            let got = read(&png(&square(side, |_, _| [0, 0, 200, 255])).unwrap());
            assert_eq!(got[96 * 48 + 48], [200, 0, 0, 255], "from {side}");
        }
        // A wide one sits in the middle, with nothing above and below it.
        let wide = Bitmap { width: 64, height: 32, bgra: [0, 0, 200, 255].repeat(64 * 32), straight: false };
        let got = read(&png(&wide).unwrap());
        assert_eq!((got[48], got[96 * 48 + 48]), ([0; 4], [200, 0, 0, 255]));
    }

    #[test]
    fn a_small_icon_is_taken_out_of_its_box() {
        let boxed = |half: usize| {
            square(96, move |x, y| match (x.min(95 - x).min(y).min(95 - y), x, y) {
                (0, _, _) => [90, 90, 90, 90],
                (_, x, y) if x.abs_diff(48) < half && y.abs_diff(48) < half => [0, 0, 200, 255],
                _ => [0; 4],
            })
        };
        assert_eq!(unframed(boxed(10)).width, 48);
        assert_eq!(unframed(boxed(24)).width, 48);
        // One that is larger than the middle half is taken whole.
        assert_eq!(unframed(boxed(32)).width, 64);
        // Icons that reach their edge, or have none, stay as they are.
        let full = square(96, |_, _| [0, 0, 200, 255]);
        assert_eq!(unframed(full).width, 96);
        let bare = square(96, |x, y| if x.abs_diff(48) + y.abs_diff(48) < 40 { [0, 0, 200, 255] } else { [0; 4] });
        assert_eq!(unframed(bare).width, 96);
        // A window drawn with a thin edge has something in it near that edge.
        let window = square(96, |x, y| if x == 0 || y < 12 { [90, 90, 90, 255] } else { [0; 4] });
        assert_eq!(unframed(window).width, 96);
        assert_eq!(unframed(Bitmap::default()).width, 0);
    }

    #[test]
    fn the_worst_picture_is_under_the_limit() {
        // Noise, which no PNG makes smaller. 96 x 96 pixels are 36 KB as they are.
        let mut n = 1u32;
        let bgra = std::iter::repeat_with(|| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (n >> 24) as u8
        });
        let noise = Bitmap { width: 96, height: 96, bgra: bgra.take(96 * 96 * 4).collect(), straight: true };
        let size = png(&noise).unwrap().len();
        assert!(size > 20_000 && size <= tether_link::types::MAX_ICON_PNG, "{size}");
    }
}
