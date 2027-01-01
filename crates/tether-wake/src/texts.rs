//! The words in the boxes.

use std::net::Ipv4Addr;
use std::path::Path;

use crate::make::Missing;
use crate::setup::{Failure, Traces, PORT};
use crate::version::{Installed, Over, OWN};

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Make the file for this PC.
    Make,
    Install,
    Update,
    Copy,
    Remove,
    Close,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Text {
    pub head: String,
    pub body: String,
    pub buttons: Vec<(Button, &'static str)>,
}

impl Text {
    /// The button for Enter: the first that takes nothing away.
    pub fn default_button(&self) -> usize {
        self.buttons.iter().position(|b| b.0 != Button::Remove).unwrap_or(0)
    }

    /// The same for a box of Windows that has no words of ours on its buttons, and
    /// what its OK does.
    pub fn plain(&self) -> (String, Button) {
        let (what, word) = match self.buttons.first() {
            Some(&(button @ (Button::Make | Button::Install | Button::Update), word)) => (button, word),
            _ => return (format!("{}\n\n{}", self.head, self.body), Button::Close),
        };
        (format!("{}\n\n{}\n\nOK: {word}", self.head, self.body), what)
    }
}

/// The first box of the file for everybody. It makes a file, or puts itself in the place
/// of an older program that says which PC it wakes.
pub fn for_everybody(traces: Traces, over: &Over) -> Text {
    match over {
        Over::Update(pc) => return update_in_place(pc),
        Over::AskThePc => return start_on_the_pc(),
        Over::Nothing => {}
    }
    let mut body = "Run this on the PC you want to wake. It makes a second file, for the computer that stays at home. \
                    That file lets your phone wake this PC."
        .to_owned();
    let mut buttons = vec![(Button::Make, "Make the file for this PC"), (Button::Close, "Cancel")];
    if traces.any() {
        let here =
            if traces.whole() { "Tether Wake is also installed" } else { "Something of Tether Wake is also left" };
        body.push_str(&format!(
            "\n\n{here} on this computer. Remove takes it away, and Windows will ask for administrator rights."
        ));
        buttons.insert(1, (Button::Remove, "Remove"));
    }
    Text { head: "Make a file for this PC?".into(), body, buttons }
}

fn update_in_place(pc: &str) -> Text {
    Text {
        head: "Update Tether Wake?".into(),
        body: format!(
            "An older version is installed on this computer. It wakes {pc}, and version {OWN} goes on doing so. The \
             address for your phone stays the same.\n\nWindows will ask for administrator rights."
        ),
        buttons: vec![(Button::Update, "Update"), (Button::Remove, "Remove"), (Button::Close, "Cancel")],
    }
}

/// Over the very first version, which does not say which PC it wakes.
fn start_on_the_pc() -> Text {
    Text {
        head: "First start this on the PC you want to wake".into(),
        body: "An older Tether Wake is installed on this computer, and it does not say which PC it wakes.\n\n\
               1. Start this program on the PC you want to wake and press \"Make the file for this PC\".\n\
               2. Copy the new file to this computer, start it and press \"Update\".\n\n\
               Until then the old one goes on working. Remove takes it away, and Windows will ask for administrator \
               rights."
            .into(),
        buttons: vec![(Button::Remove, "Remove"), (Button::Close, "Close")],
    }
}

pub fn made(file: &Path, only_wifi: bool) -> Text {
    let doubt = if only_wifi {
        "\n\nThis PC is on Wi-Fi. Waking over Wi-Fi often does not work. If you can, connect a network cable and make \
         the file again."
    } else {
        ""
    };
    Text {
        head: "The file is ready".into(),
        body: format!(
            "It is here:\n{}\n\nCopy it to the computer that stays at home and start it there. If an older Tether Wake \
             is installed there, it offers \"Update\".{doubt}\n\nIt contains this \
             PC's network addresses, so do not share or upload it.",
            file.display()
        ),
        buttons: vec![(Button::Close, "Close")],
    }
}

/// Nothing was made, because of all of these.
pub fn missing(what: &[Missing]) -> Text {
    let mut body: Vec<&str> = what
        .iter()
        .map(|missing| match missing {
            Missing::Name => "This PC has no usable name. Give it one in Windows' settings.",
            Missing::Card => {
                "No network card was found that is connected to your home network. Virtual cards and VPNs do not count."
            }
            Missing::Home => "The network card has no home network address. Connect this PC to your router.",
            Missing::Tailscale => "Tailscale is not connected on this PC. Install it or connect it.",
        })
        .collect();
    body.push("Then start this program again.");
    Text { head: "The file was not made".into(), body: body.join("\n\n"), buttons: vec![(Button::Close, "Close")] }
}

pub fn not_written() -> Text {
    Text {
        head: "The file was not made".into(),
        body: "It could not be written beside this program. Move this program to another folder, such as Downloads, \
               and start it there."
            .into(),
        buttons: vec![(Button::Close, "Close")],
    }
}

/// The first box, by what is here of an earlier install.
pub fn first(pc: &str, traces: Traces, installed: Installed, ip: Option<Ipv4Addr>, answers: bool) -> Text {
    if !traces.any() {
        offer(pc)
    } else if !traces.whole() {
        leftover()
    } else if installed == Installed::Same {
        there(false, ip, answers)
    } else {
        offer_update(pc, installed)
    }
}

pub fn address(ip: Ipv4Addr) -> String {
    format!("http://{ip}:{PORT}")
}

pub fn offer(pc: &str) -> Text {
    Text {
        head: "Install Tether Wake?".into(),
        body: format!(
            "Lets your phone wake {pc} from sleep, over Tailscale only. It starts with Windows.\n\n\
             Windows will ask for administrator rights."
        ),
        buttons: vec![(Button::Install, "Install"), (Button::Close, "Cancel")],
    }
}

/// Only parts of an install are here.
fn leftover() -> Text {
    Text {
        head: "Tether Wake is only partly here".into(),
        body: "Something is left of an earlier Install or Remove. Install puts it right, Remove takes the rest \
               away.\n\nWindows will ask for administrator rights."
            .into(),
        buttons: vec![(Button::Install, "Install"), (Button::Remove, "Remove"), (Button::Close, "Cancel")],
    }
}

pub fn offer_update(pc: &str, installed: Installed) -> Text {
    let (head, word, what) = match installed {
        Installed::Newer(there) => (
            "Go back to an older version?",
            "Go back",
            format!("Version {there} is installed here, and this file is only version {OWN}. It wakes {pc}."),
        ),
        Installed::OtherPc => (
            "Update Tether Wake?",
            "Update",
            format!(
                "This version is installed here already, but for another PC, or from before something of the PC \
                 changed. Update makes it wake {pc}."
            ),
        ),
        _ => (
            "Update Tether Wake?",
            "Update",
            format!("An older version is installed here. Version {OWN} takes its place and wakes {pc}."),
        ),
    };
    Text {
        head: head.into(),
        body: format!(
            "{what} The address for your phone stays the same.\n\nWindows will ask for administrator rights."
        ),
        buttons: vec![(Button::Update, word), (Button::Remove, "Remove"), (Button::Close, "Cancel")],
    }
}

/// The address, for the box after installing and the one when it is installed already.
pub fn there(just_now: bool, ip: Option<Ipv4Addr>, answers: bool) -> Text {
    let mut buttons = Vec::new();
    let body = match ip {
        Some(ip) => {
            buttons.push((Button::Copy, "Copy address"));
            let doubt =
                if answers { "" } else { "\n\nIt does not answer yet. Give it a minute, then try the address." };
            format!(
                "The address for your phone is:\n{}{doubt}\n\nIn Tether on your phone, open Settings, find \"Wake \
                 through another computer\" and enter it there. Then Tether's own Wake button also works away from \
                 home.\n\nOr open the address in your phone's browser and press \"Wake PC\".",
                address(ip)
            )
        }
        None => "Tailscale is not connected on this computer. Connect it, then open this program again to see the \
                 address for your phone."
            .into(),
    };
    if !just_now {
        buttons.push((Button::Remove, "Remove"));
    }
    buttons.push((Button::Close, "Close"));
    let head = if just_now { "Tether Wake is ready" } else { "Tether Wake is installed" };
    Text { head: head.into(), body, buttons }
}

pub fn copied(ip: Ipv4Addr) -> Text {
    Text {
        head: "The address is copied".into(),
        body: format!(
            "{}\n\nSend it to your phone, or type it there. In Tether the numbers alone are enough: {ip}.",
            address(ip)
        ),
        buttons: vec![(Button::Close, "Close")],
    }
}

/// The clipboard could not be had.
pub fn not_copied(ip: Ipv4Addr) -> Text {
    Text {
        head: "The address was not copied".into(),
        body: format!("Another program is using the clipboard. The address is:\n{}", address(ip)),
        buttons: vec![(Button::Copy, "Try again"), (Button::Close, "Close")],
    }
}

pub fn removed() -> Text {
    Text {
        head: "Tether Wake is removed".into(),
        body: "Your phone can no longer wake the PC through this computer.".into(),
        buttons: vec![(Button::Close, "Close")],
    }
}

pub fn failed(failure: Failure) -> Text {
    let body = match failure {
        Failure::Refused => "Nothing was changed, because Windows was not given the permission.",
        Failure::NotStarted => {
            "Windows could not start the program as administrator. Copy it to this computer's own disk and try again."
        }
        Failure::ThisIsThePc => "This is the PC that is to be woken. Start the program on the computer that stays at home instead.",
        Failure::Folder => "The folder in Program Files could not be made safely.",
        Failure::Copy => "The program could not be copied to Program Files.",
        Failure::Stop => "The version that is installed did not stop. Restart this computer and try again.",
        Failure::Firewall => "Windows Firewall did not take the rule that lets your phone in.",
        Failure::Service => "Windows did not take the service.",
        Failure::Leaving => "Windows is still removing the old one. Restart this computer, then try again.",
        Failure::Start => "The program did not start, so the change was taken back.",
        Failure::Left => {
            "Something of it is left that could not be changed now. Restart this computer, then start this program again."
        }
        Failure::Unsafe => "Windows did not let the program start safely, so it did nothing.",
        Failure::NoPc => "This file does not know which PC to wake. Start it on that PC first.",
        Failure::Broken => {
            "This file is damaged or cannot be read. Download Tether Wake again and make a new file on the PC you want \
             to wake."
        }
        Failure::Unknown => "Something went wrong and Windows does not say what.",
    };
    Text { head: "That did not work".into(), body: body.into(), buttons: vec![(Button::Close, "Close")] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::version::Version;

    fn buttons(text: &Text) -> Vec<Button> {
        text.buttons.iter().map(|b| b.0).collect()
    }

    #[test]
    fn the_first_box() {
        let text = offer("My-PC");
        assert!(text
            .body
            .starts_with("Lets your phone wake My-PC from sleep, over Tailscale only. It starts with Windows."));
        assert_eq!(text.buttons, [(Button::Install, "Install"), (Button::Close, "Cancel")]);
    }

    #[test]
    fn another_one_is_installed_already() {
        let older = offer_update("My-PC", Installed::Older);
        assert!(older.head == "Update Tether Wake?" && older.buttons[0] == (Button::Update, "Update"));
        assert!(older.body.contains(&format!("An older version is installed here. Version {OWN} takes its place")));
        let other = offer_update("My-PC", Installed::OtherPc);
        assert!(other.buttons == older.buttons && other.body.contains("for another PC"));
        let newer = offer_update("My-PC", Installed::Newer(Version(9, 8, 7)));
        assert!(newer.head == "Go back to an older version?" && newer.buttons[0] == (Button::Update, "Go back"));
        assert!(newer.body.contains("Version 9.8.7 is installed here"));
        for text in [older, other, newer] {
            assert_eq!(buttons(&text), [Button::Update, Button::Remove, Button::Close]);
            assert!(text.body.contains("My-PC") && text.body.contains("The address for your phone stays the same."));
        }
    }

    #[test]
    fn the_box_with_the_address() {
        let ip = Some(Ipv4Addr::new(100, 101, 102, 104));
        let new = there(true, ip, true);
        assert!(new.body.starts_with("The address for your phone is:\nhttp://100.101.102.104:47830\n\n"));
        // The words of the phone app's own page.
        let app = include_str!("../../../android/app/src/main/kotlin/app/tether/phone/ui/settings/WakeTile.kt");
        for (ours, theirs) in [
            ("In Tether on your phone, open Settings", "ui.settings"),
            ("\"Wake through another computer\"", "TileTitle(\"Wake through another computer\")"),
        ] {
            assert!(new.body.contains(ours) && app.contains(theirs), "{ours}");
        }
        assert!(copied(Ipv4Addr::new(100, 101, 102, 104)).body.starts_with("http://100.101.102.104:47830\n"));
        assert_eq!(buttons(&new), [Button::Copy, Button::Close]);
        assert_eq!(buttons(&there(false, ip, true)), [Button::Copy, Button::Remove, Button::Close]);
        assert!(there(true, ip, false).body.contains("does not answer yet"));
        let off = there(false, None, false);
        assert!(off.body.starts_with("Tailscale is not connected"));
        assert_eq!(buttons(&off), [Button::Remove, Button::Close]);
    }

    #[test]
    fn whatever_is_there_can_be_removed() {
        let ip = Some(Ipv4Addr::new(100, 101, 102, 104));
        let none = Traces::default();
        assert_eq!(first("My-PC", none, Installed::Older, ip, false), offer("My-PC"));
        let whole = Traces { service: true, rule: true, folder: true, program: true };
        assert_eq!(first("My-PC", whole, Installed::Same, ip, true), there(false, ip, true));
        for installed in [Installed::Older, Installed::OtherPc, Installed::Newer(Version(9, 0, 0))] {
            assert_eq!(first("My-PC", whole, installed, ip, true), offer_update("My-PC", installed));
        }
        for traces in [
            Traces { service: true, ..none },
            Traces { rule: true, ..none },
            Traces { folder: true, ..none },
            Traces { folder: true, program: true, ..none },
            Traces { service: false, ..whole },
            Traces { rule: false, ..whole },
            Traces { program: false, ..whole },
        ] {
            // Also when the file is the same: without its other parts it does nothing.
            for installed in [Installed::Same, Installed::Older] {
                let text = first("My-PC", traces, installed, ip, false);
                assert_eq!(buttons(&text), [Button::Install, Button::Remove, Button::Close], "{traces:?}");
            }
        }
    }

    #[test]
    fn the_file_for_everybody_makes_another() {
        let none = for_everybody(Traces::default(), &Over::Nothing);
        assert_eq!(none.buttons, [(Button::Make, "Make the file for this PC"), (Button::Close, "Cancel")]);
        assert!(none.body.starts_with("Run this on the PC you want to wake. It makes a second file"));
        assert!(!none.body.contains("administrator"));
        for (traces, here) in [
            (Traces { service: true, rule: true, folder: true, program: true }, "Tether Wake is also installed"),
            (Traces { rule: true, ..Traces::default() }, "Something of Tether Wake is also left"),
            (Traces { folder: true, ..Traces::default() }, "Something of Tether Wake is also left"),
        ] {
            let text = for_everybody(traces, &Over::Nothing);
            assert_eq!(buttons(&text), [Button::Make, Button::Remove, Button::Close]);
            assert!(text.body.contains(&format!("\n\n{here} on this computer. Remove takes it away")));
        }
    }

    #[test]
    fn the_file_for_everybody_beside_an_older_one() {
        let whole = Traces { service: true, rule: true, folder: true, program: true };
        let text = for_everybody(whole, &Over::Update("My-PC".into()));
        assert_eq!(text.buttons[0], (Button::Update, "Update"));
        assert_eq!(buttons(&text), [Button::Update, Button::Remove, Button::Close]);
        assert!(text.body.contains("It wakes My-PC, and version"));
        // The first one does not say which PC. Enter changes nothing.
        let text = for_everybody(whole, &Over::AskThePc);
        assert_eq!(buttons(&text), [Button::Remove, Button::Close]);
        assert_eq!((text.default_button(), text.plain().1), (1, Button::Close));
        // The buttons it speaks of are called so.
        assert!(text.body.contains("\"Make the file for this PC\"") && text.body.contains("\"Update\""));
    }

    #[test]
    fn the_new_file() {
        let file = Path::new("Downloads").join("Tether Wake for My-PC.exe");
        let text = made(&file, false);
        for part in [
            &*file.to_string_lossy(),
            "Copy it to the computer that stays at home and start it there. If an older Tether Wake is installed there",
            "contains this PC's network addresses, so do not share or upload it.",
        ] {
            assert!(text.body.contains(part), "{part}");
        }
        assert!(!text.body.contains("Wi-Fi"));
        assert!(made(&file, true).body.contains("Waking over Wi-Fi often does not work."));
        assert_eq!(buttons(&text), [Button::Close]);
    }

    #[test]
    fn what_is_missing_is_said() {
        let text = missing(&[Missing::Card, Missing::Tailscale]);
        assert_eq!(text.head, "The file was not made");
        assert!(text.body.starts_with("No network card") && text.body.contains("\n\nTailscale is not connected"));
        assert!(text.body.ends_with("\n\nThen start this program again."));
        assert!(!missing(&[Missing::Tailscale]).body.contains("card"));
    }

    #[test]
    fn enter_never_removes() {
        let ip = Some(Ipv4Addr::new(100, 101, 102, 104));
        let at = |text: Text| text.buttons[text.default_button()].0;
        assert_eq!(at(there(false, None, false)), Button::Close);
        assert_eq!(at(there(false, ip, true)), Button::Copy);
        assert_eq!(at(leftover()), Button::Install);
        assert_eq!(at(offer_update("My-PC", Installed::Older)), Button::Update);
        assert_eq!(at(removed()), Button::Close);
        assert_eq!(at(for_everybody(Traces { rule: true, ..Traces::default() }, &Over::Nothing)), Button::Make);
    }

    #[test]
    fn a_plain_box_says_what_ok_does() {
        let (words, button) = offer("My-PC").plain();
        assert!(words.starts_with("Install Tether Wake?\n\nLets your phone") && words.ends_with("OK: Install"));
        assert_eq!(button, Button::Install);
        assert_eq!(offer_update("My-PC", Installed::Older).plain().1, Button::Update);
        let (words, button) = for_everybody(Traces::default(), &Over::Nothing).plain();
        assert!(words.ends_with("\n\nOK: Make the file for this PC") && button == Button::Make);
        let (words, button) = there(false, Some(Ipv4Addr::new(100, 101, 102, 104)), true).plain();
        assert!(words.contains("\nhttp://100.101.102.104:47830\n"));
        assert_eq!(button, Button::Close);
    }

    #[test]
    fn plain_words() {
        let mut all: Vec<Text> = Failure::ALL.into_iter().map(failed).collect();
        all.extend([offer("My-PC"), leftover(), removed(), there(true, None, false), copied(Ipv4Addr::LOCALHOST)]);
        all.extend(
            [Installed::Older, Installed::OtherPc, Installed::Newer(Version(9, 0, 0))]
                .map(|i| offer_update("My-PC", i)),
        );
        all.extend(
            [Over::Nothing, Over::AskThePc, Over::Update("My-PC".into())]
                .map(|over| for_everybody(Traces { rule: true, ..Traces::default() }, &over)),
        );
        all.extend([made(Path::new("a.exe"), false), made(Path::new("a.exe"), true), not_written()]);
        for answers in [true, false] {
            all.extend([there(false, None, answers), there(true, Some(Ipv4Addr::LOCALHOST), answers)]);
        }
        all.push(missing(&[Missing::Name, Missing::Card, Missing::Home, Missing::Tailscale]));
        assert!(failed(Failure::Leaving).body.ends_with("Restart this computer, then try again."));
        for text in all {
            let whole = format!("{} {}", text.head, text.body);
            assert!(text.body.ends_with('.'), "{whole}");
            assert!(!whole.to_lowercase().contains("laptop"), "it can be any computer: {whole}");
            assert!(!whole.contains(['\u{b7}', '\u{2014}', '\u{2013}', '!']), "{whole}");
            assert_eq!(text.buttons.last().map(|b| b.0), Some(Button::Close));
        }
    }
}
