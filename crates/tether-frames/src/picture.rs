//! Finished pictures in memory: always NV12, top row first, no gaps between rows.

use crate::Size;

/// The two layouts an app can choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Nv12,
    Yuy2,
}

const BLACK: u8 = 16;
const WHITE: u8 = 235;
/// No colour.
const GREY: u8 = 128;

/// A picture that shows at a glance whether a camera works: a grey ramp, a white square
/// that moves with `number`, and a band at the bottom that changes its colour.
pub fn test_picture(size: Size, number: u32) -> Vec<u8> {
    let (width, height) = (size.width(), size.height());
    let mut picture = vec![GREY; size.nv12()];
    let (light, colour) = picture.split_at_mut(width * height);

    let ramp: Vec<u8> = (0..width).map(|x| BLACK + (x * usize::from(WHITE - BLACK) / (width - 1)) as u8).collect();
    for row in light.chunks_exact_mut(width) {
        row.copy_from_slice(&ramp);
    }
    let side = height / 6;
    let left = (u64::from(number) * 8 % width as u64) as usize;
    let top = (height - side) / 2;
    for row in light.chunks_exact_mut(width).skip(top).take(side) {
        for x in left..left + side {
            row[x % width] = WHITE;
        }
    }
    let shade = (number % 128) as u8;
    for pair in colour[width * (height / 2 - side / 2)..].as_chunks_mut().0 {
        *pair = [GREY - 64 + shade, GREY + 64 - shade];
    }
    picture
}

const OWN_WORDS: &str = "Tether is not answering";
/// Columns and rows of a letter; one free column follows.
const LETTER: (usize, usize) = (5, 7);

/// What the camera part shows when Tether says nothing. Drawn from dots, because in
/// Windows' camera service there is no desktop and nothing to draw with.
pub fn own_words(size: Size) -> Vec<u8> {
    let (width, height) = (size.width(), size.height());
    let mut picture = vec![GREY; size.nv12()];
    let light = &mut picture[..width * height];
    light.fill(24);

    let dot = height / 120;
    let left = (width - (OWN_WORDS.len() * (LETTER.0 + 1) - 1) * dot) / 2;
    let top = (height - LETTER.1 * dot) / 2;
    for (place, letter) in OWN_WORDS.chars().enumerate() {
        for (row, dots) in dots(letter).into_iter().enumerate() {
            for column in (0..LETTER.0).filter(|c| dots & (0b10000 >> c) != 0) {
                let x = left + (place * (LETTER.0 + 1) + column) * dot;
                for y in top + row * dot..top + (row + 1) * dot {
                    light[y * width + x..][..dot].fill(WHITE);
                }
            }
        }
    }
    picture
}

/// The few letters `OWN_WORDS` needs, five dots to a row, the leftmost first.
fn dots(letter: char) -> [u8; 7] {
    match letter {
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'a' => [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
        'e' => [0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
        'g' => [0b00000, 0b00000, 0b01111, 0b10001, 0b01111, 0b00001, 0b01110],
        'h' => [0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001],
        'i' => [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
        'n' => [0b00000, 0b00000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001],
        'o' => [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
        'r' => [0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000],
        's' => [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
        't' => [0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110],
        'w' => [0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010],
        _ => [0; 7],
    }
}

/// Copy a finished picture into a place whose rows are `pitch` bytes apart. All lengths
/// are checked first; `false` means that nothing was written.
pub fn put(kind: Kind, size: Size, nv12: &[u8], to: &mut [u8], pitch: usize) -> bool {
    let (width, height) = (size.width(), size.height());
    let (row, rows) = match kind {
        Kind::Nv12 => (width, height * 3 / 2),
        Kind::Yuy2 => (width * 2, height),
    };
    // The last row needs no room behind it.
    let needed = pitch.checked_mul(rows - 1).and_then(|n| n.checked_add(row));
    if nv12.len() != size.nv12() || pitch < row || needed.is_none_or(|needed| to.len() < needed) {
        return false;
    }
    match kind {
        Kind::Nv12 => {
            for (from, to) in nv12.chunks_exact(width).zip(to.chunks_mut(pitch)) {
                to[..width].copy_from_slice(from);
            }
        }
        Kind::Yuy2 => {
            let (light, colour) = nv12.split_at(width * height);
            for (y, (light, to)) in light.chunks_exact(width).zip(to.chunks_mut(pitch)).enumerate() {
                let colour = &colour[y / 2 * width..][..width];
                for ((to, light), colour) in
                    to[..row].as_chunks_mut().0.iter_mut().zip(light.as_chunks::<2>().0).zip(colour.as_chunks::<2>().0)
                {
                    *to = [light[0], colour[0], light[1], colour[1]];
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_picture_moves_and_is_legal_video() {
        let (a, b) = (test_picture(Size::P720, 0), test_picture(Size::P720, 1));
        assert_eq!(a.len(), Size::P720.nv12());
        assert_ne!(a, b);
        assert!(a[..1280 * 720].iter().all(|y| (16..=235).contains(y)));
    }

    #[test]
    fn rows_go_out_with_the_apps_own_row_length() {
        let from = test_picture(Size::P720, 3);
        // NV12 into rows of 1344 bytes.
        let mut to = vec![0xAA; 1344 * 720 * 3 / 2];
        assert!(put(Kind::Nv12, Size::P720, &from, &mut to, 1344));
        assert_eq!(to[1344..1344 + 1280], from[1280..2560]);
        assert_eq!(to[1280], 0xAA); // nothing past the picture
                                    // YUY2: Y0 U Y1 V; two rows share a colour row.
        let mut to = vec![0; 2560 * 720];
        assert!(put(Kind::Yuy2, Size::P720, &from, &mut to, 2560));
        let colour = 1280 * 720;
        assert_eq!(to[..4], [from[0], from[colour], from[1], from[colour + 1]]);
        assert_eq!(to[2560..2564], [from[1280], from[colour], from[1281], from[colour + 1]]);
        // Too small a place, too short a row, a wrong source: nothing is written.
        assert!(!put(Kind::Yuy2, Size::P720, &from, &mut vec![0; 2560 * 719], 2560));
        assert!(!put(Kind::Nv12, Size::P720, &from, &mut vec![0; 1344 * 1080], 1279));
        assert!(!put(Kind::Nv12, Size::P720, &from[1..], &mut vec![0; 1344 * 1080], 1344));
    }

    #[test]
    fn the_dlls_own_words_are_there_in_both_sizes() {
        for size in [Size::P720, Size::P1080] {
            let picture = own_words(size);
            assert_eq!(picture.len(), size.nv12());
            let light = picture[..size.width() * size.height()].iter().filter(|y| **y > 200).count();
            assert!(light > 1_000 && light < size.width() * size.height() / 10, "{light}");
        }
    }
}
