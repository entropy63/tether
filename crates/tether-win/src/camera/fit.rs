//! Where the phone's picture goes in the app's, and the same without a graphics card. Only
//! arithmetic.

/// The largest place for a picture of `from` in one of `to`, turned `turn` quarters, without
/// stretching it: left, top, width and height, all even.
pub fn fit(from: (u32, u32), turn: u8, to: (u32, u32)) -> (u32, u32, u32, u32) {
    let (w, h) = if turn % 2 == 1 { (from.1, from.0) } else { from };
    let (w, h) = (u64::from(w.max(1)), u64::from(h.max(1)));
    let (wide, high) = (u64::from(to.0), u64::from(to.1));
    let even = |n: u64| (n / 2 * 2) as u32;
    let (width, height) = if wide * h <= high * w { (wide, wide * h / w) } else { (high * w / h, high) };
    let (width, height) = (even(width), even(height));
    (even(u64::from(to.0 - width) / 2), even(u64::from(to.1 - height) / 2), width, height)
}

/// A picture in NV12 whose rows are `pitch` bytes apart, and whose colour begins after `rows` rows.
#[derive(Clone, Copy)]
pub struct Plain<'a> {
    pub data: &'a [u8],
    pub pitch: usize,
    pub rows: usize,
    pub size: (u32, u32),
}

/// As the video processor of a graphics card does it: into the middle of a black picture of `to`,
/// turned. `false`: there is less than that of it.
pub fn place(from: Plain, turn: u8, to: (u32, u32), out: &mut [u8]) -> bool {
    let (w, h) = (from.size.0 as usize, from.size.1 as usize);
    let (wide, high) = (to.0 as usize, to.1 as usize);
    let light = from.pitch * from.rows;
    if w < 2 || h < 2 || from.pitch < w || from.rows < h || from.data.len() < light + from.pitch * (h / 2) {
        return false;
    }
    if out.len() != wide * high * 3 / 2 {
        return false;
    }
    let (out_light, out_colour) = out.split_at_mut(wide * high);
    let (data, colour) = from.data.split_at(light);
    if turn.is_multiple_of(4) && from.size == to {
        copy(data, from.pitch, out_light, wide);
        copy(colour, from.pitch, out_colour, wide);
        return true;
    }
    out_light.fill(16);
    out_colour.fill(128);
    let (left, top, width, height) = fit(from.size, turn, to);
    let (left, top, width, height) = (left as usize, top as usize, width as usize, height as usize);
    let all = Scaled { data, pitch: from.pitch, step: 1, size: (w, h) };
    all.draw(turn, out_light, wide, (left, top, width, height));
    for channel in 0..2 {
        let part = Scaled { data: &colour[channel..], pitch: from.pitch, step: 2, size: (w / 2, h / 2) };
        let to = &mut out_colour[channel..];
        part.draw(turn, to, wide, (left / 2, top / 2, width / 2, height / 2));
    }
    true
}

fn copy(from: &[u8], pitch: usize, to: &mut [u8], row: usize) {
    for (to, from) in to.chunks_exact_mut(row).zip(from.chunks(pitch)) {
        to.copy_from_slice(&from[..row]);
    }
}

/// One of the three planes. `step`: bytes from one value to the next.
struct Scaled<'a> {
    data: &'a [u8],
    pitch: usize,
    step: usize,
    size: (usize, usize),
}

impl Scaled<'_> {
    fn draw(&self, turn: u8, to: &mut [u8], row: usize, (left, top, width, height): (usize, usize, usize, usize)) {
        let (w, h) = self.size;
        // For each column and row of the output: the two values to mix, and how much of the second.
        let along = |many: usize, of: usize, back: bool| -> Vec<(usize, usize, u32)> {
            let one = |i: usize| {
                let i = if back { many - 1 - i } else { i };
                // Middle of one onto the middle of the other, in 256ths.
                let at = ((2 * i + 1) * of * 128 / many).saturating_sub(128).min((of - 1) * 256);
                (at / 256, (at / 256 + 1).min(of - 1), (at % 256) as u32)
            };
            (0..many).map(one).collect()
        };
        let (xs, ys) = match turn % 4 {
            0 => (along(width, w, false), along(height, h, false)),
            1 => (along(width, h, true), along(height, w, false)),
            2 => (along(width, w, true), along(height, h, true)),
            _ => (along(width, h, false), along(height, w, true)),
        };
        let value = |x: usize, y: usize| u32::from(self.data[y * self.pitch + x * self.step]);
        for (y, rows) in ys.iter().enumerate() {
            let line = &mut to[(top + y) * row + left * self.step..];
            for (x, columns) in xs.iter().enumerate() {
                let (sx, sy) = if turn % 2 == 1 { (rows, columns) } else { (columns, rows) };
                let up = value(sx.0, sy.0) * (256 - sx.2) + value(sx.1, sy.0) * sx.2;
                let down = value(sx.0, sy.1) * (256 - sx.2) + value(sx.1, sy.1) * sx.2;
                line[x * self.step] = ((up * (256 - sy.2) + down * sy.2 + 32768) >> 16) as u8;
            }
        }
    }
}

/// As good as black, and not only dark: a dark room has noise. `row`: the width.
pub fn is_black(nv12: &[u8], (width, height): (usize, usize)) -> bool {
    let light = nv12.get(..width * height).unwrap_or_default();
    let looked = light.chunks_exact(width.max(1)).step_by(16).flat_map(|row| row.iter().step_by(16));
    let (least, most) = looked.fold((u8::MAX, 0), |(least, most), y| (least.min(*y), most.max(*y)));
    least <= most && most - least <= 4 && most <= 26
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fits_without_stretching() {
        assert_eq!(fit((1920, 1080), 0, (1280, 720)), (0, 0, 1280, 720));
        assert_eq!(fit((1280, 720), 2, (1920, 1080)), (0, 0, 1920, 1080));
        assert_eq!(fit((640, 360), 0, (3840, 2160)), (0, 0, 3840, 2160));
        // Upright: black at the sides.
        assert_eq!(fit((1280, 720), 1, (1280, 720)), (438, 0, 404, 720));
        assert_eq!(fit((1920, 1080), 3, (1280, 720)), (438, 0, 404, 720));
        assert_eq!(fit((3840, 2160), 1, (3840, 2160)), (1312, 0, 1214, 2160));
        assert_eq!(fit((640, 480), 0, (1280, 720)), (160, 0, 960, 720));
    }

    #[test]
    fn black_is_black_and_dark_is_not() {
        let size = (1280, 720);
        let mut picture = vec![16; 1280 * 720 * 3 / 2];
        assert!(is_black(&picture, size) && !is_black(&[], size));
        // A dark room has noise.
        for (i, y) in picture.iter_mut().enumerate() {
            *y = 16 + (i % 7) as u8;
        }
        picture[16] = 30;
        assert!(!is_black(&picture, size));
        picture.fill(60);
        assert!(!is_black(&picture, size), "a grey wall");
    }

    /// 1: bright above left, 2: above right, 3: below right, 4: below left.
    fn corners(out: &[u8], (w, h): (usize, usize), left: usize) -> [u8; 4] {
        let at = |x: usize, y: usize| out[y * w + x];
        [at(left + 4, 4), at(w - left - 5, 4), at(w - left - 5, h - 5), at(left + 4, h - 5)]
    }

    #[test]
    fn each_turn_is_to_the_right() {
        // Rows longer than the picture, and more of them, as a decoder gives.
        let (w, h, pitch, rows) = (320usize, 180usize, 384usize, 192usize);
        let mut data = vec![0xEE; pitch * rows * 3 / 2];
        for y in 0..h {
            for x in 0..w {
                data[y * pitch + x] = [[200, 150], [50, 100]][y / 90][x / 160];
            }
        }
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                data[(rows + y) * pitch + x * 2] = if y < 45 { 90 } else { 160 };
                data[(rows + y) * pitch + x * 2 + 1] = 77;
            }
        }
        let from = Plain { data: &data, pitch, rows, size: (w as u32, h as u32) };
        let to = (640, 360);
        let mut out = vec![0; 640 * 360 * 3 / 2];
        for (turn, wanted) in
            [(0, [200, 150, 100, 50]), (1, [50, 200, 150, 100]), (2, [100, 50, 200, 150]), (3, [150, 100, 50, 200])]
        {
            assert!(place(from, turn, to, &mut out));
            let left = fit(from.size, turn, to).0 as usize;
            assert_eq!(corners(&out, (640, 360), left), wanted, "{turn}");
            assert!(left == 0 || (out[0], out[640 * 360], out[639]) == (16, 128, 16));
            let colour = &out[640 * 360..];
            let (top, bottom) = (colour[320], colour[179 * 640 + 320]);
            match turn {
                0 => assert_eq!((top, bottom), (90, 160)),
                2 => assert_eq!((top, bottom), (160, 90)),
                _ => assert!(colour[90 * 640 + 321] == 77),
            }
        }
        // The same size: byte by byte.
        let mut same = vec![0; w * h * 3 / 2];
        assert!(place(from, 0, from.size, &mut same));
        assert!(same[..w] == data[..w] && same[w * h..][..w] == data[rows * pitch..][..w]);
        // Less than was said.
        assert!(!place(Plain { data: &data[..1000], ..from }, 0, to, &mut out));
        assert!(!place(from, 0, (1280, 720), &mut out));
    }
}
