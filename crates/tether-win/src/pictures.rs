//! Reading the text in pictures, so that search finds them. Windows does the reading, in a
//! second Tether process that ends when there is nothing left to read: what the reader
//! loads is large and would otherwise stay in memory, and a picture from elsewhere that
//! upsets it cannot take the app down.
//!
//! The two processes talk over pipes, so no picture or text is written anywhere:
//!
//! * to the reader, one picture: length (4 bytes), the PNG;
//! * back: what happened (1 byte), length (4 bytes), the text.

use std::io::{self, ErrorKind, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use crate::formats::{decode_png, Rgba, MAX_PNG};

/// The longer side of what the reader is given. Windows takes more; this keeps memory low.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const MAX_SIDE: u32 = 4000;
/// Longer answers are not ours.
const MAX_ANSWER: usize = 64 * 1024;
/// A reader that takes longer than this over one picture is stuck.
const PATIENCE: Duration = Duration::from_secs(60);

/// What came back for one picture.
#[derive(Debug, PartialEq, Eq)]
pub enum Reading {
    /// Empty when there is no text in it.
    Text(String),
    /// This picture cannot be read.
    Unreadable,
    /// This PC has no text reader for any of the person's languages.
    NoReader,
}

fn send_picture(to: &mut impl Write, png: &[u8]) -> io::Result<()> {
    let len = u32::try_from(png.len()).map_err(|_| io::Error::from(ErrorKind::InvalidInput))?;
    to.write_all(&len.to_le_bytes())?;
    to.write_all(png)?;
    to.flush()
}

/// The next picture, or None when there are no more.
fn receive_picture(from: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0; 4];
    match from.read_exact(&mut len) {
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_PNG {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut png = vec![0; len];
    from.read_exact(&mut png)?;
    Ok(Some(png))
}

fn send_reading(to: &mut impl Write, reading: &Reading) -> io::Result<()> {
    let (tag, text) = match reading {
        Reading::Text(text) => (0u8, text.as_str()),
        Reading::Unreadable => (1, ""),
        Reading::NoReader => (2, ""),
    };
    let mut end = text.len().min(MAX_ANSWER);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    to.write_all(&[tag])?;
    to.write_all(&(end as u32).to_le_bytes())?;
    to.write_all(&text.as_bytes()[..end])?;
    to.flush()
}

fn receive_reading(from: &mut impl Read) -> io::Result<Reading> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > MAX_ANSWER {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut text = vec![0; len];
    from.read_exact(&mut text)?;
    Ok(match head[0] {
        0 => Reading::Text(String::from_utf8(text).map_err(|_| io::Error::from(ErrorKind::InvalidData))?),
        1 => Reading::Unreadable,
        2 => Reading::NoReader,
        _ => return Err(ErrorKind::InvalidData.into()),
    })
}

/// The reader's side: answer each picture until the other end closes.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn serve(
    mut from: impl Read,
    mut to: impl Write,
    mut read: impl FnMut(Vec<u8>) -> Reading,
) -> io::Result<()> {
    while let Some(png) = receive_picture(&mut from)? {
        send_reading(&mut to, &read(png))?;
    }
    Ok(())
}

/// The app's side: a running reader. Dropping it ends it.
pub struct Reader {
    child: Child,
    ask: Option<Sender<Vec<u8>>>,
    answers: Receiver<io::Result<Reading>>,
}

impl Reader {
    /// `command` starts this program again as the reader (see `serve_pictures`).
    pub fn start(mut command: Command) -> io::Result<Self> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let (Some(mut input), Some(mut output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(ErrorKind::BrokenPipe.into());
        };
        // The pipes are used on their own thread, so that a stuck reader can be given up on.
        let (ask, asked) = mpsc::channel::<Vec<u8>>();
        let (answer, answers) = mpsc::channel();
        std::thread::spawn(move || {
            for png in asked {
                let done = send_picture(&mut input, &png).and_then(|()| receive_reading(&mut output));
                if answer.send(done).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, ask: Some(ask), answers })
    }

    /// An error means this reader is of no more use.
    pub fn read(&mut self, png: Vec<u8>) -> io::Result<Reading> {
        self.read_within(png, PATIENCE)
    }

    fn read_within(&mut self, png: Vec<u8>, patience: Duration) -> io::Result<Reading> {
        let ask = self.ask.as_ref().ok_or(ErrorKind::BrokenPipe)?;
        ask.send(png).map_err(|_| io::Error::from(ErrorKind::BrokenPipe))?;
        let answer = self.answers.recv_timeout(patience).map_err(|_| io::Error::from(ErrorKind::TimedOut));
        if !matches!(answer, Ok(Ok(_))) {
            let _ = self.child.kill();
            self.ask = None;
        }
        answer?
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Closing the pipe ends a healthy reader; a stuck one is ended here.
        self.ask = None;
        for _ in 0..50 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Windows gives the words of a line from left to right as they stand in the picture.
/// Put a line of right-to-left writing back in the order it is read, so that several
/// words typed into search are found.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn reading_order(line: String) -> String {
    let right_to_left =
        |c: char| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}');
    if !line.chars().any(right_to_left) {
        return line;
    }
    line.split_whitespace().rev().collect::<Vec<_>>().join(" ")
}

/// A picture ready to be read: opaque, BGRA, no larger than the reader needs.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn prepare(png: &[u8], max_side: u32) -> Option<Bitmap> {
    let image = decode_png(png).ok()?;
    if image.width == 0 || image.height == 0 || max_side == 0 {
        return None;
    }
    Some(shrink(&image, backdrop(&image), max_side))
}

/// What to put behind see-through parts: dark under light writing, else white.
fn backdrop(image: &Rgba) -> u32 {
    let (mut sum, mut seen) = (0u64, 0u64);
    for p in image.data.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128) {
        sum += (u64::from(p[0]) * 3 + u64::from(p[1]) * 6 + u64::from(p[2])) / 10;
        seen += 1;
    }
    if seen > 0 && sum / seen > 150 {
        0
    } else {
        255
    }
}

/// Flatten onto `back` and, if a side is over `max_side`, average blocks of pixels.
fn shrink(image: &Rgba, back: u32, max_side: u32) -> Bitmap {
    let (w, h) = (image.width as usize, image.height as usize);
    let by = (image.width.max(image.height)).div_ceil(max_side).max(1) as usize;
    let (width, height) = (w.div_ceil(by), h.div_ceil(by));
    let mut bgra = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let (mut sum, mut n) = ([0u32; 3], 0u32);
            for row in y * by..((y + 1) * by).min(h) {
                for col in x * by..((x + 1) * by).min(w) {
                    let p = &image.data[(row * w + col) * 4..][..4];
                    let a = u32::from(p[3]);
                    for c in 0..3 {
                        sum[c] += (u32::from(p[c]) * a + back * (255 - a)) / 255;
                    }
                    n += 1;
                }
            }
            bgra.extend_from_slice(&[(sum[2] / n) as u8, (sum[1] / n) as u8, (sum[0] / n) as u8, 255]);
        }
    }
    Bitmap { width: width as u32, height: height as u32, bgra }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::encode_png;

    fn png(width: u32, height: u32, data: Vec<u8>) -> Vec<u8> {
        encode_png(&Rgba { width, height, data }).unwrap()
    }

    #[test]
    fn pictures_and_answers_cross_the_pipe() {
        let mut to_reader = Vec::new();
        send_picture(&mut to_reader, b"one").unwrap();
        send_picture(&mut to_reader, b"two!").unwrap();
        send_picture(&mut to_reader, b"").unwrap();
        let mut back = Vec::new();
        serve(&to_reader[..], &mut back, |png| match png.len() {
            3 => Reading::Text("déjà".into()),
            4 => Reading::Unreadable,
            _ => Reading::NoReader,
        })
        .unwrap();
        let mut back = &back[..];
        assert_eq!(receive_reading(&mut back).unwrap(), Reading::Text("déjà".into()));
        assert_eq!(receive_reading(&mut back).unwrap(), Reading::Unreadable);
        assert_eq!(receive_reading(&mut back).unwrap(), Reading::NoReader);
        assert!(receive_reading(&mut back).is_err());
    }

    #[test]
    fn wrong_lengths_are_refused() {
        let huge = u32::MAX.to_le_bytes();
        assert!(receive_picture(&mut &huge[..]).is_err());
        let cut = [9, 0, 0, 0, 1, 2];
        assert!(receive_picture(&mut &cut[..]).is_err());
        let mut answer = vec![0];
        answer.extend(huge);
        assert!(receive_reading(&mut &answer[..]).is_err());
    }

    #[test]
    fn a_long_answer_is_cut_between_letters() {
        let mut out = Vec::new();
        send_reading(&mut out, &Reading::Text(format!("a{}", "é".repeat(MAX_ANSWER)))).unwrap();
        let Reading::Text(text) = receive_reading(&mut &out[..]).unwrap() else { panic!() };
        assert_eq!(text.len(), MAX_ANSWER - 1);
    }

    #[test]
    fn right_to_left_lines_are_turned_into_reading_order() {
        // "marhaba bil'alam" (hello world) as Windows hands it over: the second word first.
        let (first, second) = ("\u{645}\u{631}\u{62d}\u{628}\u{627}", "\u{628}\u{627}\u{644}\u{639}");
        assert_eq!(reading_order(format!("{second} {first}")), format!("{first} {second}"));
        assert_eq!(reading_order("Invoice 4821 total".into()), "Invoice 4821 total");
    }

    #[test]
    fn see_through_parts_contrast_with_the_writing() {
        let clear = [0, 0, 0, 0];
        // Black writing on nothing goes on white, white writing on black.
        for (ink, behind) in [([0, 0, 0, 255], 255), ([255, 255, 255, 255], 0)] {
            let b = prepare(&png(2, 1, [ink, clear].concat()), 100).unwrap();
            assert_eq!(b.bgra[4..], [behind, behind, behind, 255]);
        }
    }

    #[test]
    fn colours_are_reordered_and_big_pictures_made_smaller() {
        let b = prepare(&png(1, 1, vec![10, 20, 30, 255]), 100).unwrap();
        assert_eq!(b.bgra, [30, 20, 10, 255]);
        let b = prepare(&png(9, 3, vec![255; 9 * 3 * 4]), 4).unwrap();
        assert_eq!((b.width, b.height, b.bgra.len()), (3, 1, 12));
        assert!(prepare(b"not a picture", 100).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_stuck_or_dead_reader_is_given_up_on() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let mut reader = Reader::start(command).unwrap();
        let waited = std::time::Instant::now();
        assert_eq!(reader.read_within(vec![1], Duration::from_millis(100)).unwrap_err().kind(), ErrorKind::TimedOut);
        assert_eq!(reader.read(vec![1]).unwrap_err().kind(), ErrorKind::BrokenPipe);
        drop(reader);
        assert!(waited.elapsed() < Duration::from_secs(10));
        assert!(Reader::start(Command::new("true")).unwrap().read(vec![1]).is_err());
    }
}
