//! The bytes on the pipe between Tether and the camera part.

use crate::Kind;

/// The camera's sizes, all 16:9. Nothing else is ever offered or taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Size {
    P360,
    P540,
    P720,
    P1080,
    P1440,
    P2160,
}

impl Size {
    /// The smallest first.
    pub const ALL: [Size; 6] = [Size::P360, Size::P540, Size::P720, Size::P1080, Size::P1440, Size::P2160];

    /// The largest size that apps are offered: the one rule for it. `quality`: lines that the
    /// person chose, since an app that always takes the largest would only get a smaller
    /// picture blown up. `card`: a graphics card decodes the video; without one 4K takes the
    /// processor longer than there is time for a picture. 1280x720 is always there.
    pub fn most(quality: u16, card: bool) -> Size {
        let most = if card { Size::P2160 } else { Size::P1440 };
        let chosen = Size::ALL.into_iter().rev().find(|s| s.height() <= quality.into());
        chosen.map_or(Size::P720, |chosen| chosen.clamp(Size::P720, most))
    }

    /// What apps are offered, in this order, when `self` is the largest. 1280x720 comes first,
    /// because some apps take the first there is. YUY2 is for older apps; above 1080 lines it
    /// would cost the camera part three times as much as NV12.
    pub fn formats(self) -> Vec<(Kind, Size)> {
        let up_to = |kind, most| {
            let others = Size::ALL.into_iter().filter(move |s| *s != Size::P720 && *s <= most);
            [Size::P720].into_iter().chain(others).map(move |size| (kind, size))
        };
        up_to(Kind::Nv12, self).chain(up_to(Kind::Yuy2, self.min(Size::P1080))).collect()
    }

    pub fn width(self) -> usize {
        self.height() * 16 / 9
    }

    pub fn height(self) -> usize {
        match self {
            Size::P360 => 360,
            Size::P540 => 540,
            Size::P720 => 720,
            Size::P1080 => 1080,
            Size::P1440 => 1440,
            Size::P2160 => 2160,
        }
    }

    /// Bytes of one picture in NV12.
    pub fn nv12(self) -> usize {
        self.width() * self.height() * 3 / 2
    }

    pub fn of(width: u32, height: u32) -> Option<Size> {
        Size::ALL.into_iter().find(|s| (s.width() as u32, s.height() as u32) == (width, height))
    }
}

pub const FPS: u16 = 30;
pub const HELLO: usize = 12;
pub const HEAD: usize = 16;
pub const PIPE_PREFIX: &str = r"\\.\pipe\tether-camera-";

const HELLO_MAGIC: &[u8; 4] = b"TCAM";
const HEAD_MAGIC: &[u8; 4] = b"TPIC";
const VERSION: u16 = 1;

/// What the camera part asks of Tether: sent once, as soon as the pipe is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    pub size: Size,
    pub fps: u16,
}

impl Ask {
    /// "TCAM", version, width, height, pictures a second; all numbers little-endian.
    pub fn to_bytes(self) -> [u8; HELLO] {
        let mut bytes = [0; HELLO];
        bytes[..4].copy_from_slice(HELLO_MAGIC);
        let numbers = [VERSION, self.size.width() as u16, self.size.height() as u16, self.fps];
        for (place, number) in bytes[4..].as_chunks_mut::<2>().0.iter_mut().zip(numbers) {
            place.copy_from_slice(&number.to_le_bytes());
        }
        bytes
    }

    /// `None` unless every field is one we would send ourselves.
    pub fn from_bytes(bytes: &[u8; HELLO]) -> Option<Ask> {
        let size = Size::of(u16_at(bytes, 6).into(), u16_at(bytes, 8).into())?;
        let ask = Ask { size, fps: FPS };
        (ask.to_bytes() == *bytes).then_some(ask)
    }
}

/// In front of every picture. `length` 0: no picture, only "still here".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub length: u32,
    pub number: u32,
}

/// A header together with the size it was made for: only this can be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sealed {
    size: Size,
    head: Head,
}

impl Head {
    pub fn picture(size: Size, number: u32) -> Sealed {
        Sealed { size, head: Head { length: size.nv12() as u32, number } }
    }

    pub fn beat(size: Size) -> Sealed {
        Sealed { size, head: Head { length: 0, number: 0 } }
    }

    /// `None` unless it is for `size` and its length is 0 or exactly one picture.
    pub fn from_bytes(bytes: &[u8; HEAD], size: Size) -> Option<Head> {
        let head = Head { length: u32_at(bytes, 8), number: u32_at(bytes, 12) };
        let fits = bytes[..4] == *HEAD_MAGIC
            && Size::of(u16_at(bytes, 4).into(), u16_at(bytes, 6).into()) == Some(size)
            && (head.length == 0 || head.length as usize == size.nv12());
        fits.then_some(head)
    }
}

impl Sealed {
    /// "TPIC", width, height, length, number; little-endian.
    pub fn to_bytes(self) -> [u8; HEAD] {
        let mut bytes = [0; HEAD];
        bytes[..4].copy_from_slice(HEAD_MAGIC);
        bytes[4..6].copy_from_slice(&(self.size.width() as u16).to_le_bytes());
        bytes[6..8].copy_from_slice(&(self.size.height() as u16).to_le_bytes());
        bytes[8..12].copy_from_slice(&self.head.length.to_le_bytes());
        bytes[12..].copy_from_slice(&self.head.number.to_le_bytes());
        bytes
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Whether this can only be the end of a name of ours: nothing that leads elsewhere.
pub fn is_pipe_suffix(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hello_goes_over_and_odd_ones_do_not() {
        let ask = Ask { size: Size::P720, fps: 30 };
        let bytes = ask.to_bytes();
        assert_eq!(bytes, [b'T', b'C', b'A', b'M', 1, 0, 0x00, 0x05, 0xD0, 0x02, 30, 0]);
        assert_eq!(Ask::from_bytes(&bytes), Some(ask));
        for (at, value) in [(0, b'X'), (4, 2), (6, 1), (8, 0), (10, 60)] {
            let mut odd = bytes;
            odd[at] = value;
            assert_eq!(Ask::from_bytes(&odd), None, "byte {at}");
        }
    }

    #[test]
    fn every_size_goes_over() {
        let sizes = Size::ALL.map(|s| (s.width(), s.height()));
        assert_eq!(sizes, [(640, 360), (960, 540), (1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)]);
        for size in Size::ALL {
            let ask = Ask { size, fps: FPS };
            assert_eq!(Ask::from_bytes(&ask.to_bytes()), Some(ask));
            let head = Head { length: size.nv12() as u32, number: 1 };
            assert_eq!(Head::from_bytes(&Head::picture(size, 1).to_bytes(), size), Some(head));
        }
        assert_eq!((Size::of(3840, 1080), Size::of(4096, 2160), Size::of(0, 0)), (None, None, None));
    }

    #[test]
    fn apps_are_offered_what_was_chosen_and_always_720() {
        for (quality, card, most) in [
            (0, true, Size::P720),
            (360, true, Size::P720),
            (720, false, Size::P720),
            (1080, false, Size::P1080),
            (1439, true, Size::P1080),
            (1440, false, Size::P1440),
            (2160, false, Size::P1440),
            (2160, true, Size::P2160),
            (u16::MAX, true, Size::P2160),
        ] {
            assert_eq!(Size::most(quality, card), most, "{quality} {card}");
        }
        let (nv12, yuy2) = (Kind::Nv12, Kind::Yuy2);
        let small = [Size::P720, Size::P360, Size::P540];
        let wanted = small.map(|s| (nv12, s)).into_iter().chain(small.map(|s| (yuy2, s)));
        assert_eq!(Size::P720.formats(), wanted.collect::<Vec<_>>());
        let all = Size::P2160.formats();
        assert_eq!(all.len(), 10);
        assert_eq!(
            (all[0], all[5], all[6], all[9]),
            ((nv12, Size::P720), (nv12, Size::P2160), (yuy2, Size::P720), (yuy2, Size::P1080))
        );
    }

    #[test]
    fn a_picture_header_fits_the_size_or_is_refused() {
        let good = Head::picture(Size::P720, 7).to_bytes();
        assert_eq!(good.len(), 16);
        assert_eq!(Head::from_bytes(&good, Size::P720), Some(Head { length: 1_382_400, number: 7 }));
        // The other size, a wrong length, a wrong magic.
        assert_eq!(Head::from_bytes(&good, Size::P1080), None);
        let mut long = good;
        long[8..12].copy_from_slice(&1_382_401u32.to_le_bytes());
        assert_eq!(Head::from_bytes(&long, Size::P720), None);
        let mut other = good;
        other[0] = b'X';
        assert_eq!(Head::from_bytes(&other, Size::P720), None);
        // "Still here": no picture follows.
        let beat = Head::beat(Size::P720).to_bytes();
        assert_eq!(Head::from_bytes(&beat, Size::P720), Some(Head { length: 0, number: 0 }));
    }

    #[test]
    fn only_our_pipe_names_are_taken() {
        assert!(is_pipe_suffix(&"a1".repeat(16)));
        for odd in ["", "a1", &"A1".repeat(16), &"g1".repeat(16), &format!("..\\{}", "a".repeat(29)), &"a1".repeat(17)]
        {
            assert!(!is_pipe_suffix(odd), "{odd}");
        }
    }
}
