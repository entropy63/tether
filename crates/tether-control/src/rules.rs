//! The text of the elevated firewall commands, kept apart so it is checked on every
//! system.

use std::path::Path;

pub const RULE: &str = "Tether phone link";
/// Its own rule, so that it can be told whether an install already has it.
pub const AWAY_RULE: &str = "Tether phone link (Tailscale)";
/// Tailscale's addresses.
pub const TAILSCALE: &str = "100.64.0.0/10";

/// Arguments for `cmd.exe` that run `netsh` several times in one go, so Windows asks
/// only once: clear old rules (ours by name, and any of this program), then allow
/// TCP and UDP from the home network, and Tether's TCP port from Tailscale to this
/// PC's Tailscale address. `None` for a path `cmd` could read as something else.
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
    // Windows sets Tailscale's network to private, but not always: the two address
    // limits are what keeps this narrow, on any profile.
    let away = format!(
        "{tool} add rule name=\"{AWAY_RULE}\" dir=in action=allow program=\"{exe}\" profile=any \
         localip={TAILSCALE} remoteip={TAILSCALE} protocol=TCP localport={}",
        tether_link::DEFAULT_PORT
    );
    // With /s, cmd removes the outer quotes and runs the rest as written.
    Some(format!("/d /s /c \"{clear} & {} && {} && {away}\"", add("TCP"), add("UDP")))
}

/// Arguments for `cmd.exe` that remove both rules. The one every install has goes
/// last, so that its result is the answer.
pub fn remove_arguments(netsh: &Path) -> Option<String> {
    let netsh = netsh.to_str().filter(|p| safe(p))?;
    let delete = |name: &str| format!("\"{netsh}\" advfirewall firewall delete rule name=\"{name}\"");
    Some(format!("/d /s /c \"{} & {}\"", delete(AWAY_RULE), delete(RULE)))
}

/// Inside quotes, `cmd` still reads `%` (variables) and a quote ends them.
pub(crate) fn safe(path: &str) -> bool {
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
        assert!(text.ends_with("protocol=TCP localport=47820\""));
        assert_eq!(text.matches(" delete rule ").count(), 2);
        assert_eq!(text.matches(" add rule ").count(), 3);
        for part in ["dir=in", "action=allow"] {
            assert_eq!(text.matches(part).count(), 3, "{part}");
        }
        for part in ["profile=private", "remoteip=localsubnet"] {
            assert_eq!(text.matches(part).count(), 2, "{part}");
        }
        for part in ["localip=100.64.0.0/10", "remoteip=100.64.0.0/10", "localport=47820", "profile=any"] {
            assert_eq!(text.matches(part).count(), 1, "{part}");
        }
        assert_eq!(text.matches("program=\"C:\\Users\\A & B\\AppData\\Local\\Tether\\tether.exe\"").count(), 4);
    }

    #[test]
    fn odd_paths_are_refused() {
        let netsh = Path::new("netsh.exe");
        for bad in ["", "a\"b.exe", "%TEMP%\\x.exe", "a!b.exe", "a\nb"] {
            assert!(add_arguments(netsh, Path::new(bad)).is_none(), "{bad:?}");
        }
    }
}
