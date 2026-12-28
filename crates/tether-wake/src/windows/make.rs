//! Writes the file for this PC beside the program. Needs no rights but those to the
//! folder, and asks for none.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};
use windows::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};

use super::adapters;
use crate::make::{self, Missing};
use crate::pc::Pc;
use crate::trailer;

/// The new file.
#[derive(Debug, PartialEq, Eq)]
pub struct Made {
    pub path: PathBuf,
    /// The PC has no other way to its home network.
    pub only_wifi: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NotMade {
    Missing(Vec<Missing>),
    /// The folder did not take the file.
    Folder,
}

/// Make the file for this PC, in the folder of `program`, whose bytes are given.
pub fn for_this_pc(program: &Path, bytes: &[u8]) -> Result<Made, NotMade> {
    let (pc, only_wifi) = make::this_pc(&computer_name(), &adapters::in_full()).map_err(NotMade::Missing)?;
    let folder = program.parent().ok_or(NotMade::Folder)?;
    let path = write(folder, bytes, &pc).map_err(|_| NotMade::Folder)?;
    Ok(Made { path, only_wifi })
}

/// The name Tether shows too.
fn computer_name() -> String {
    let mut buffer = [0u16; 256];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is as long as said.
    let got = unsafe { GetComputerNameExW(ComputerNameDnsHostname, Some(PWSTR(buffer.as_mut_ptr())), &mut length) };
    got.map(|()| String::from_utf16_lossy(&buffer[..length as usize])).unwrap_or_default()
}

/// Under a name of its own first, so that a file with the right name is a whole one.
fn write(folder: &Path, program: &[u8], pc: &Pc) -> io::Result<PathBuf> {
    let made = trailer::made_for(program, pc).map_err(|_| io::ErrorKind::InvalidData)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let waiting = folder.join(format!("Tether Wake {}-{now}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).share_mode(0).open(&waiting)?;
    let written = file.write_all(&made).and_then(|()| file.sync_all());
    drop(file);
    let named = written.and_then(|()| name(&waiting, folder, pc));
    if named.is_err() {
        let _ = fs::remove_file(&waiting);
    }
    named
}

/// The first name that is free. What is there already stays as it is.
fn name(waiting: &Path, folder: &Path, pc: &Pc) -> io::Result<PathBuf> {
    let from = HSTRING::from(waiting.as_os_str());
    let (mut time, mut tries) = (1, 0);
    while time < 1000 {
        let path = folder.join(make::file_name(&pc.name, time));
        let to = HSTRING::from(path.as_os_str());
        // Without leave to replace, so nothing can come in between.
        // SAFETY: the texts outlive the call.
        match unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) } {
            Ok(()) => return Ok(path),
            Err(e) if [ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS].iter().any(|c| e.code() == c.to_hresult()) => time += 1,
            // A virus scanner may still look at the new file.
            Err(_) if tries < 10 => {
                tries += 1;
                thread::sleep(Duration::from_millis(200));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::pretend;
    use crate::trailer::pretend_program;
    use crate::windows::install::testing::Place;

    fn files(folder: &Path) -> Vec<String> {
        let mut all: Vec<String> =
            fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    #[test]
    fn nothing_is_ever_overwritten() {
        let place = Place::new("make");
        let program = pretend_program();
        let first = write(&place.0, &program, &pretend()).unwrap();
        assert_eq!(first, place.0.join("Tether Wake for My-PC.exe"));
        assert_eq!(trailer::read(&fs::read(&first).unwrap()), Ok(Some(pretend())));
        // The same name again, and one that is a folder.
        fs::write(&first, b"somebody's").unwrap();
        fs::create_dir(place.0.join("Tether Wake for My-PC (2).exe")).unwrap();
        let next = write(&place.0, &program, &pretend()).unwrap();
        assert_eq!(next, place.0.join("Tether Wake for My-PC (3).exe"));
        assert_eq!(fs::read(&first).unwrap(), b"somebody's");
        assert_eq!(files(&place.0).len(), 3, "nothing half-made is left");
    }

    #[test]
    fn a_failure_leaves_nothing() {
        let place = Place::new("make-fails");
        assert!(write(&place.0, b"no program", &pretend()).is_err());
        assert!(write(&place.0.join("missing"), &pretend_program(), &pretend()).is_err());
        assert!(files(&place.0).is_empty());
    }

    /// The real thing, with a real program and this computer's own cards. They are its
    /// own business: nothing of them is shown, and the file is gone at the end.
    #[test]
    fn a_file_for_this_very_computer() {
        let place = Place::new("make-real");
        let program = fs::read(std::env::current_exe().unwrap()).unwrap();
        assert!(trailer::read(&program) == Ok(None), "a new program is one for everybody");
        match for_this_pc(&place.0.join("tether-wake.exe"), &program) {
            Ok(made) => {
                let bytes = fs::read(&made.path).unwrap();
                assert!(bytes.starts_with(&program) && bytes.len() > program.len());
                let Ok(Some(pc)) = trailer::read(&bytes) else { panic!("it does not know its PC") };
                assert!(crate::windows::install::is_the_pc(pc.mac));
                assert!(pc.name == computer_name());
                assert_eq!(files(&place.0).len(), 1);
            }
            Err(NotMade::Missing(what)) => {
                assert!(!what.is_empty() && files(&place.0).is_empty());
            }
            Err(NotMade::Folder) => panic!("the folder is there"),
        }
    }
}
