//! This program's own version, and that of another copy of it. `build.rs` writes it
//! into the file's properties, and there it is found again.

use std::fmt;

use crate::trailer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u16, pub u16, pub u16);

/// As in `Cargo.toml`.
pub const OWN: &str = env!("CARGO_PKG_VERSION");

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The version of a program file. `None`: one from before 1.1.0, which did not say it.
pub fn of(file: &[u8]) -> Option<Version> {
    // How Windows' record of a version begins (VS_FIXEDFILEINFO). The last one counts:
    // the code, with this very search in it, comes before the properties.
    let begin = [0xFEEF_04BDu32.to_le_bytes(), 0x0001_0000u32.to_le_bytes()].concat();
    let at = file.windows(begin.len()).rposition(|bytes| bytes == begin)? + begin.len();
    let two = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?));
    Some(Version(two(at + 2)?, two(at)?, two(at + 6)?))
}

/// What is installed, seen from the file that was started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    /// The very same file.
    Same,
    Older,
    /// This version too, made for another PC or before something of the PC changed.
    OtherPc,
    Newer(Version),
}

pub fn compare(installed: &[u8], started: &[u8]) -> Installed {
    if installed == started {
        return Installed::Same;
    }
    match (of(installed), of(started)) {
        (Some(there), here) if Some(there) > here => Installed::Newer(there),
        (there, here) if there < here => Installed::Older,
        _ => Installed::OtherPc,
    }
}

/// What the file for everybody can do with what is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Over {
    /// It is older and says which PC it wakes, here by name.
    Update(String),
    /// It is the first of all, of 27 December 2026, which does not say it.
    AskThePc,
    /// It is not older, or there is none, or it cannot be read.
    Nothing,
}

pub fn over(installed: &[u8], started: &[u8]) -> Over {
    match trailer::read(installed) {
        Ok(Some(pc)) if of(installed) < of(started) => Over::Update(pc.name),
        Ok(None) => Over::AskThePc,
        _ => Over::Nothing,
    }
}

/// A pretend program of this version.
#[cfg(test)]
pub fn pretend_program(Version(a, b, c): Version) -> Vec<u8> {
    let mut file = crate::trailer::pretend_program();
    let mut record = [0xFEEF_04BDu32.to_le_bytes(), 0x0001_0000u32.to_le_bytes()].concat();
    record.extend([b, a, 0, c].iter().flat_map(|part| part.to_le_bytes()));
    file[0x110..0x110 + record.len()].copy_from_slice(&record);
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::{pretend, Pc};
    use crate::trailer::made_for;

    #[test]
    fn in_a_file() {
        assert_eq!(of(&pretend_program(Version(1, 20, 300))), Some(Version(1, 20, 300)));
        // The first ones, and one that ends in the middle of it.
        assert_eq!(of(&trailer::pretend_program()), None);
        assert_eq!(of(&pretend_program(Version(1, 1, 0))[..0x11C]), None);
        assert_eq!(of(&[]), None);
        assert!(Version(1, 10, 0) > Version(1, 9, 9) && Version(1, 1, 0) > Version(1, 0, 65535));
    }

    /// The tests are built with the same properties as the program itself.
    #[cfg(all(windows, target_env = "msvc"))]
    #[test]
    fn in_a_real_program() {
        let program = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        assert_eq!(of(&program).unwrap().to_string(), OWN);
    }

    #[test]
    fn older_and_newer() {
        let other = Pc { name: "Other".into(), ..pretend() };
        let file = |version, pc: &Pc| made_for(&pretend_program(version), pc).unwrap();
        let started = file(Version(1, 1, 0), &pretend());
        assert_eq!(compare(&started, &started), Installed::Same);
        assert_eq!(compare(&file(Version(1, 1, 0), &other), &started), Installed::OtherPc);
        assert_eq!(compare(&file(Version(1, 0, 9), &pretend()), &started), Installed::Older);
        assert_eq!(compare(&file(Version(1, 2, 0), &pretend()), &started), Installed::Newer(Version(1, 2, 0)));
        // The one of 27 December, which knew its PC from the build, and the one of 28 December.
        assert_eq!(compare(&trailer::pretend_program(), &started), Installed::Older);
        assert_eq!(compare(&made_for(&trailer::pretend_program(), &pretend()).unwrap(), &started), Installed::Older);
    }

    #[test]
    fn the_file_for_everybody_over_another() {
        let everybody = pretend_program(Version(1, 1, 0));
        let of_28_december = made_for(&trailer::pretend_program(), &pretend()).unwrap();
        assert_eq!(over(&of_28_december, &everybody), Over::Update("My-PC".into()));
        assert_eq!(over(&trailer::pretend_program(), &everybody), Over::AskThePc);
        for version in [Version(1, 1, 0), Version(2, 0, 0)] {
            assert_eq!(over(&made_for(&pretend_program(version), &pretend()).unwrap(), &everybody), Over::Nothing);
        }
        for broken in [&[][..], &of_28_december[..of_28_december.len() - 1]] {
            assert_eq!(over(broken, &everybody), Over::Nothing);
        }
    }
}
