//! The words in the boxes on the laptop.

use std::net::Ipv4Addr;

use crate::setup::{Failure, Traces, PORT};

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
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
            Some(&(button @ (Button::Install | Button::Update), word)) => (button, word),
            _ => return (format!("{}\n\n{}", self.head, self.body), Button::Close),
        };
        (format!("{}\n\n{}\n\nOK: {word}", self.head, self.body), what)
    }
}

/// The first box, by what is here of an earlier install. `same`: this very version.
pub fn first(pc: &str, traces: Traces, same: bool, ip: Option<Ipv4Addr>, answers: bool) -> Text {
    if !traces.any() {
        offer(pc)
    } else if !traces.whole() {
        leftover()
    } else if same {
        there(false, ip, answers)
    } else {
        offer_update(pc)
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

pub fn offer_update(pc: &str) -> Text {
    Text {
        head: "Update Tether Wake?".into(),
        body: format!(
            "Another version is installed here. It lets your phone wake {pc} from sleep, over Tailscale only.\n\n\
             Windows will ask for administrator rights."
        ),
        buttons: vec![(Button::Update, "Update"), (Button::Remove, "Remove"), (Button::Close, "Cancel")],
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
            format!("Open this on your phone:\n{}{doubt}", address(ip))
        }
        None => "Tailscale is not connected on this laptop. Connect it, then open this program again to see the \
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
        body: "Your phone can no longer wake the PC through this laptop.".into(),
        buttons: vec![(Button::Close, "Close")],
    }
}

pub fn failed(failure: Failure) -> Text {
    let body = match failure {
        Failure::Refused => "Nothing was changed, because Windows was not given the permission.",
        Failure::NotStarted => {
            "Windows could not start the program as administrator. Copy it to this laptop's own disk and try again."
        }
        Failure::ThisIsThePc => "This is the PC that is to be woken. Start the program on the laptop instead.",
        Failure::Folder => "The folder in Program Files could not be made safely.",
        Failure::Copy => "The program could not be copied to Program Files.",
        Failure::Stop => "The version that is installed did not stop. Restart the laptop and try again.",
        Failure::Firewall => "Windows Firewall did not take the rule that lets your phone in.",
        Failure::Service => "Windows did not take the service.",
        Failure::Leaving => "Windows is still removing the old one. Restart the laptop, then try again.",
        Failure::Start => "The program did not start, so everything is as it was before.",
        Failure::Left => {
            "Something of it is left that could not be changed now. Restart the laptop, then start this program again."
        }
        Failure::Unsafe => "Windows did not let the program start safely, so it did nothing.",
        Failure::Unknown => "Something went wrong and Windows does not say what.",
    };
    Text { head: "That did not work".into(), body: body.into(), buttons: vec![(Button::Close, "Close")] }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(buttons(&offer_update("My-PC")), [Button::Update, Button::Remove, Button::Close]);
    }

    #[test]
    fn the_box_with_the_address() {
        let ip = Some(Ipv4Addr::new(100, 101, 102, 104));
        let new = there(true, ip, true);
        assert!(new.body.ends_with("\nhttp://100.101.102.104:47830"));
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
        assert_eq!(first("My-PC", none, false, ip, false), offer("My-PC"));
        let whole = Traces { service: true, rule: true, folder: true, program: true };
        assert_eq!(first("My-PC", whole, true, ip, true), there(false, ip, true));
        assert_eq!(first("My-PC", whole, false, ip, true), offer_update("My-PC"));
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
            for same in [true, false] {
                let text = first("My-PC", traces, same, ip, false);
                assert_eq!(buttons(&text), [Button::Install, Button::Remove, Button::Close], "{traces:?}");
            }
        }
    }

    #[test]
    fn enter_never_removes() {
        let ip = Some(Ipv4Addr::new(100, 101, 102, 104));
        let at = |text: Text| text.buttons[text.default_button()].0;
        assert_eq!(at(there(false, None, false)), Button::Close);
        assert_eq!(at(there(false, ip, true)), Button::Copy);
        assert_eq!(at(leftover()), Button::Install);
        assert_eq!(at(offer_update("My-PC")), Button::Update);
        assert_eq!(at(removed()), Button::Close);
    }

    #[test]
    fn a_plain_box_says_what_ok_does() {
        let (words, button) = offer("My-PC").plain();
        assert!(words.starts_with("Install Tether Wake?\n\nLets your phone") && words.ends_with("OK: Install"));
        assert_eq!(button, Button::Install);
        assert_eq!(offer_update("My-PC").plain().1, Button::Update);
        let (words, button) = there(false, Some(Ipv4Addr::new(100, 101, 102, 104)), true).plain();
        assert!(words.ends_with("http://100.101.102.104:47830"));
        assert_eq!(button, Button::Close);
    }

    #[test]
    fn plain_words() {
        let mut all: Vec<Text> = Failure::ALL.into_iter().map(failed).collect();
        all.extend([offer("My-PC"), offer_update("My-PC"), leftover(), removed(), there(true, None, false)]);
        assert!(failed(Failure::Leaving).body.ends_with("Restart the laptop, then try again."));
        for text in all {
            let whole = format!("{} {}", text.head, text.body);
            assert!(text.body.ends_with('.'), "{whole}");
            assert!(!whole.contains(['\u{b7}', '\u{2014}', '\u{2013}', '!']), "{whole}");
            assert_eq!(text.buttons.last().map(|b| b.0), Some(Button::Close));
        }
    }
}
