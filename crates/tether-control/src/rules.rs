//! The text of the elevated firewall commands, kept apart so it is checked on every
//! system.

use std::path::Path;

pub const RULE: &str = "Tether phone link";

/// Arguments for `cmd.exe` that run `netsh` several times in one go, so Windows asks
/// only once: clear old rules (ours by name, and any of this program), then allow
/// TCP and UDP. `None` for a path `cmd` could read as something else.
pub fn add_arguments(netsh: &Path, exe: &Path) -> Option<String> {
    let netsh = netsh.to_str().filter(|p| safe(p))?;
    let exe = exe.to_str().filter(|p| safe(p))?;
    let tool = format!("\"{netsh}\" advfirewall firewall");
    let add = |protocol: &str| {
        format!(
            "{tool} add rule name=\"{RULE}\" dir=in action=allow program=\"{exe}\" profile=private \
             remoteip=localsubnet protocol={protocol}"
        )
    };
    // A rule of ours for an older install place would hide the new one from the check.
    let clear = format!("{tool} delete rule name=\"{RULE}\" & {tool} delete rule name=all program=\"{exe}\"");
    // With /s, cmd removes the outer quotes and runs the rest as written.
    Some(format!("/d /s /c \"{clear} & {} && {}\"", add("TCP"), add("UDP")))
}

pub fn remove_arguments() -> String {
    format!("advfirewall firewall delete rule name=\"{RULE}\"")
}

/// Inside quotes, `cmd` still reads `%` (variables) and a quote ends them.
fn safe(path: &str) -> bool {
    !path.is_empty() && !path.chars().any(|c| c == '"' || c == '%' || c == '!' || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_is_narrow() {
        let exe = Path::new(r"C:\Users\A & B\AppData\Local\Tether\tether.exe");
        let text = add_arguments(Path::new(r"C:\Windows\System32\netsh.exe"), exe).unwrap();
        assert!(text.starts_with("/d /s /c \"\"C:\\Windows\\System32\\netsh.exe\" advfirewall firewall delete"));
        assert!(text.ends_with("protocol=UDP\""));
        assert_eq!(text.matches(" delete rule ").count(), 2);
        assert_eq!(text.matches(" add rule ").count(), 2);
        for part in ["dir=in", "action=allow", "profile=private", "remoteip=localsubnet"] {
            assert_eq!(text.matches(part).count(), 2, "{part}");
        }
        assert_eq!(text.matches("program=\"C:\\Users\\A & B\\AppData\\Local\\Tether\\tether.exe\"").count(), 3);
    }

    #[test]
    fn odd_paths_are_refused() {
        let netsh = Path::new("netsh.exe");
        for bad in ["", "a\"b.exe", "%TEMP%\\x.exe", "a!b.exe", "a\nb"] {
            assert!(add_arguments(netsh, Path::new(bad)).is_none(), "{bad:?}");
        }
    }
}
