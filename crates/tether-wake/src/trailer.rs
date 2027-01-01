//! Which PC to wake, behind the end of the program's own file. The file for
//! everybody has nothing there. One that was made for a PC has exactly this:
//! `MARK`, the length of the text (four bytes, the lowest first), the text of `Pc`.

use crate::pc::Pc;

/// Ends with the version of this form.
const MARK: &[u8; 33] = b"\nTether Wake, made for one PC. 1\n";
/// The most bytes of text. The longest name and all else fit well.
const MOST: usize = 512;

/// The file is cut off, changed, or has something else at its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;

/// The PC in this file, `None` when it is the file for everybody.
pub fn read(file: &[u8]) -> Result<Option<Pc>, Broken> {
    let rest = &file[program_length(file).ok_or(Broken)?..];
    if rest.is_empty() {
        return Ok(None);
    }
    pc_behind(rest).map(Some).ok_or(Broken)
}

/// This program, made for `pc` instead of for everybody or for another PC.
pub fn made_for(file: &[u8], pc: &Pc) -> Result<Vec<u8>, Broken> {
    read(file)?;
    let program = &file[..program_length(file).ok_or(Broken)?];
    let text = pc.text();
    let length = u32::try_from(text.len()).ok().filter(|_| text.len() <= MOST).ok_or(Broken)?;
    Ok([program, MARK, &length.to_le_bytes(), text.as_bytes()].concat())
}

/// `rest` is all there is behind the program.
fn pc_behind(rest: &[u8]) -> Option<Pc> {
    let (length, text) = rest.strip_prefix(MARK)?.split_first_chunk()?;
    if text.len() > MOST || u32::from_le_bytes(*length) as usize != text.len() {
        return None;
    }
    Pc::from_text(std::str::from_utf8(text).ok()?)
}

/// Where the program itself ends, by its own headers: behind the last section. So a
/// file that was cut off never looks like the one for everybody.
// A signature would come after the trailer, where `read` takes nothing yet.
fn program_length(file: &[u8]) -> Option<usize> {
    let part = |at: usize, length: usize| file.get(at..at.checked_add(length)?);
    let two = |at| Some(usize::from(u16::from_le_bytes(part(at, 2)?.try_into().ok()?)));
    let four = |at| usize::try_from(u32::from_le_bytes(part(at, 4)?.try_into().ok()?)).ok();
    let pe = four(0x3c)?;
    if part(0, 2)? != b"MZ" || part(pe, 4)? != b"PE\0\0" {
        return None;
    }
    // What was read with `part` is inside the file, so small sums from there fit.
    let sections = pe + 24 + two(pe + 20)?;
    let mut end = 0;
    for section in 0..two(pe + 6)? {
        let header = part(sections + section * 40, 40)?;
        let number = |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
        // Size, then start. They may be anything.
        end = end.max(usize::try_from(u64::from(number(16)) + u64::from(number(20))).ok()?);
    }
    (end != 0 && end <= file.len()).then_some(end)
}

/// Something with the parts of a program that count here: two sections, the second
/// one first in the file.
#[cfg(test)]
pub fn pretend_program() -> Vec<u8> {
    let mut file = vec![0; 0x60];
    file[..2].copy_from_slice(b"MZ");
    file[0x3c] = 0x60;
    file.extend(b"PE\0\0\x64\x86\x02\0");
    file.resize(0x60 + 20, 0);
    // Four bytes of optional header.
    file.extend([4, 0, 0, 0, 1, 2, 3, 4]);
    for (size, start) in [(0x80u32, 0x180u32), (0x80, 0x100)] {
        file.extend([0; 16]);
        file.extend(size.to_le_bytes());
        file.extend(start.to_le_bytes());
        file.extend([0; 16]);
    }
    file.resize(0x100, 0);
    file.resize(0x200, 0xAB);
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::pretend;

    #[test]
    fn the_file_for_everybody_knows_no_pc() {
        assert_eq!(read(&pretend_program()), Ok(None));
    }

    #[test]
    fn there_and_back() {
        let program = pretend_program();
        let made = made_for(&program, &pretend()).unwrap();
        assert!(made.starts_with(&program));
        assert_eq!(read(&made), Ok(Some(pretend())));
        // The longest that is allowed.
        let pc = Pc { name: "\u{1F600}".repeat(63), ..pretend() };
        assert_eq!(read(&made_for(&program, &pc).unwrap()), Ok(Some(pc)));
    }

    #[test]
    fn a_second_pc_takes_the_place_of_the_first() {
        let program = pretend_program();
        let other = Pc { name: "Other".into(), port: 1, ..pretend() };
        let first = made_for(&program, &pretend()).unwrap();
        let second = made_for(&first, &other).unwrap();
        assert_eq!(second, made_for(&program, &other).unwrap());
        assert_eq!(read(&second), Ok(Some(other)));
    }

    #[test]
    fn a_file_that_is_cut_off_is_never_the_one_for_everybody() {
        let program = pretend_program();
        let made = made_for(&program, &pretend()).unwrap();
        for length in 0..made.len() {
            let expected = if length == program.len() { Ok(None) } else { Err(Broken) };
            assert_eq!(read(&made[..length]), expected, "{length}");
        }
    }

    /// The program with this text behind it, and this number as its length.
    fn with(length: u32, text: &[u8]) -> Vec<u8> {
        [&pretend_program(), &MARK[..], &length.to_le_bytes(), text].concat()
    }

    #[test]
    fn anything_else_at_the_end_is_refused() {
        let text = pretend().text();
        let (text, length) = (text.as_bytes(), text.len() as u32);
        assert_eq!(read(&with(length, text)), Ok(Some(pretend())));
        for (length, text) in [
            (length - 1, text.to_vec()),
            (length + 1, text.to_vec()),
            (0, text.to_vec()),
            (u32::MAX, text.to_vec()),
            // One more byte, or a second one behind the first.
            (length, [text, b"\n"].concat()),
            (length, [text, &with(length, text)[pretend_program().len()..]].concat()),
            (0, Vec::new()),
            (4, vec![0xFF; 4]),
            // Too long, though its length is right.
            (513, vec![b'a'; 513]),
            (1 << 20, vec![b'a'; 1 << 20]),
        ] {
            let file = with(length, &text);
            assert_eq!(read(&file), Err(Broken), "{length}");
            assert_eq!(made_for(&file, &pretend()), Err(Broken), "{length}");
        }
        let wrong = with(length, &pretend().text().replace("192.168.1.10", "8.8.8.8").into_bytes()[..]);
        assert_eq!(read(&wrong), Err(Broken));
        // Another version, and things that others put there.
        let mut newer = with(length, text);
        newer[pretend_program().len() + MARK.len() - 2] = b'2';
        assert_eq!(read(&newer), Err(Broken));
        assert_eq!(read(&[pretend_program(), vec![0]].concat()), Err(Broken));
    }

    #[test]
    fn what_is_no_program_is_refused() {
        let program = pretend_program();
        assert_eq!(read(&[]), Err(Broken));
        assert_eq!(read(&[0xFF; 4096]), Err(Broken));
        // Any one byte of the headers at its worst: refused or read, never a panic.
        for at in 0..0x100 {
            let mut file = program.clone();
            file[at] = 0xFF;
            let _ = read(&file);
            file[at..(at + 4).min(0x100)].fill(0xFF);
            let _ = read(&file);
        }
        // No sections at all.
        let mut file = program;
        file[0x66] = 0;
        assert_eq!(read(&file), Err(Broken));
    }
}
