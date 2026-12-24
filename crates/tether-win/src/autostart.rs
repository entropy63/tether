//! "Start with Windows", for the current user only. Tether installs per user, so it
//! must never write a machine-wide entry, even when it happens to run as admin.

use windows_registry::CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager remembers that a startup entry was switched off.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "Tether";

/// Writes or removes the entry that starts `exe` at sign-in with `flag`.
///
/// `asked` is true when the person just flipped the switch: only then is an earlier
/// "disabled" from Task Manager overruled.
pub fn set_autostart(exe: &std::path::Path, flag: &str, on: bool, asked: bool) -> Result<(), String> {
    let run = CURRENT_USER.create(RUN).map_err(text)?;
    if on {
        run.set_string(NAME, format!("\"{}\" {flag}", exe.display())).map_err(text)?;
        if asked {
            if let Ok(key) = CURRENT_USER.options().read().write().open(APPROVED) {
                let _ = key.remove_value(NAME);
            }
        }
    } else if run.get_string(NAME).is_ok() {
        run.remove_value(NAME).map_err(text)?;
    }
    Ok(())
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}
