//! The lines the person copies to connect Claude. Tether changes no settings of Claude.

use serde_json::json;

use crate::FLAG;

/// The name Claude shows for it.
const NAME: &str = "tether";

/// One line for a terminal, for Claude Code in every folder.
///
/// The two dashes are in quotes on purpose. Where `claude` is a PowerShell script (as npm
/// installs it), PowerShell keeps bare ones for itself, and `--mcp` would be read as an
/// option of `claude`. In quotes they arrive from both PowerShells, cmd and Git Bash.
pub fn claude_code(exe: &str) -> String {
    // In double quotes PowerShell would read a variable out of these.
    let exe = if exe.contains(['$', '`']) { format!("'{}'", exe.replace('\'', "''")) } else { format!("\"{exe}\"") };
    format!("claude mcp add --scope user {NAME} \"--\" {exe} {FLAG}")
}

/// The settings file of Claude's desktop app, if there is nothing else in it.
pub fn desktop_app(exe: &str) -> String {
    let file = json!({ "mcpServers": { NAME: { "command": exe, "args": [FLAG] } } });
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\My Name\AppData\Local\Tether\tether.exe";

    #[test]
    fn a_path_with_a_space_stays_one_word() {
        assert_eq!(
            claude_code(EXE),
            r#"claude mcp add --scope user tether "--" "C:\Users\My Name\AppData\Local\Tether\tether.exe" --mcp"#
        );
    }

    #[test]
    fn a_dollar_is_not_read_as_a_variable() {
        let line = claude_code(r"C:\Users\it's $me\tether.exe");
        assert!(line.contains(r"'C:\Users\it''s $me\tether.exe' --mcp"), "{line}");
    }

    #[test]
    fn the_desktop_apps_file_is_json_that_names_the_same_program() {
        let text = desktop_app(EXE);
        assert!(text.contains(r"C:\\Users\\My Name\\"), "{text}");
        let read: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(read["mcpServers"]["tether"], serde_json::json!({ "command": EXE, "args": ["--mcp"] }));
    }
}
