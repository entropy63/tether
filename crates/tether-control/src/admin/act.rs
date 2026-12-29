//! The messages to the helper: one kind of thing each, of a fixed form and within limits.
//! Whatever is not exactly that is no message at all.

use tether_link::types::{Key, Modifier, MouseButton, TouchPhase, MAX_FINGERS, MAX_INPUT_TEXT, MAX_SCROLL};
use tether_link::CommandError;

use crate::machine::Contact;

/// One thing the mouse, the keyboard or the touch screen does.
#[derive(Clone, PartialEq, Eq)]
pub enum Act {
    Button {
        button: MouseButton,
        down: bool,
    },
    Click(MouseButton),
    Move {
        dx: i32,
        dy: i32,
    },
    /// 120 is one notch, positive is up.
    Wheel(i32),
    /// Pressed and let go.
    Key(Key),
    Modifier {
        modifier: Modifier,
        down: bool,
    },
    /// A key that means nothing, pressed and let go.
    MaskTap,
    Text(String),
    /// Every finger that is down or has just been lifted.
    Touch(Vec<Contact>),
}

/// Never print what was typed, nor which keys.
impl std::fmt::Debug for Act {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Act::Button { .. } => "Button",
            Act::Click(_) => "Click",
            Act::Move { .. } => "Move",
            Act::Wheel(_) => "Wheel",
            Act::Key(_) => "Key",
            Act::Modifier { .. } => "Modifier",
            Act::MaskTap => "MaskTap",
            Act::Text(_) => "Text",
            Act::Touch(_) => "Touch",
        })
    }
}

/// No desktop is wider or higher: a longer move ends at its edge all the same.
const FAR: i32 = 100_000;
/// Longest message: the kind, and as many characters as fit in a phone's message.
pub const MAX_MESSAGE: usize = 1 + MAX_INPUT_TEXT * 4;

const BUTTON: u8 = 1;
const CLICK: u8 = 2;
const MOVE: u8 = 3;
const WHEEL: u8 = 4;
const KEY: u8 = 5;
const MODIFIER: u8 = 6;
const MASK: u8 = 7;
const TEXT: u8 = 8;
const TOUCH: u8 = 9;

const BUTTONS: [MouseButton; 3] = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
const MODIFIERS: [Modifier; 4] = [Modifier::Ctrl, Modifier::Alt, Modifier::Shift, Modifier::Win];
const PHASES: [TouchPhase; 3] = [TouchPhase::Down, TouchPhase::Move, TouchPhase::Up];
#[rustfmt::skip]
const KEYS: [Key; 53] = {
    use Key::*;
    [
        Escape, Tab, Enter, Delete, Backspace,
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        Space, Minus, Equals, LeftBracket, RightBracket, Backslash, Semicolon, Quote, Comma, Period, Slash, Backtick,
    ]
};

fn place<T: PartialEq>(all: &[T], one: &T) -> Option<u8> {
    all.iter().position(|a| a == one).map(|i| i as u8)
}

fn flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn number(bytes: &[u8]) -> Option<i32> {
    bytes.try_into().ok().map(i32::from_le_bytes)
}

/// A number that may be from `-most` to `most`.
fn within(bytes: &[u8], most: i32) -> Option<i32> {
    number(bytes).filter(|n| n.unsigned_abs() <= most as u32)
}

fn may_type(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= MAX_INPUT_TEXT && !text.chars().any(char::is_control)
}

fn may_touch(contacts: &[Contact]) -> bool {
    let near = |c: &Contact| c.x.unsigned_abs() <= FAR as u32 && c.y.unsigned_abs() <= FAR as u32;
    let once = |i: usize| contacts[..i].iter().all(|c| c.slot != contacts[i].slot);
    (1..=usize::from(MAX_FINGERS)).contains(&contacts.len())
        && contacts.iter().enumerate().all(|(i, c)| c.slot < MAX_FINGERS && near(c) && once(i))
}

impl Act {
    /// As it goes to the helper. `None`: the helper would not take it.
    pub fn message(&self) -> Option<Vec<u8>> {
        Some(match self {
            Act::Button { button, down } => vec![BUTTON, place(&BUTTONS, button)?, u8::from(*down)],
            Act::Click(button) => vec![CLICK, place(&BUTTONS, button)?],
            Act::Move { dx, dy } => {
                let far = |n: i32| n.clamp(-FAR, FAR).to_le_bytes();
                [&[MOVE][..], &far(*dx), &far(*dy)].concat()
            }
            Act::Wheel(dy) => [&[WHEEL][..], &(*dy).clamp(-MAX_SCROLL, MAX_SCROLL).to_le_bytes()].concat(),
            Act::Key(key) => vec![KEY, place(&KEYS, key)?],
            Act::Modifier { modifier, down } => vec![MODIFIER, place(&MODIFIERS, modifier)?, u8::from(*down)],
            Act::MaskTap => vec![MASK],
            Act::Text(text) => {
                may_type(text).then_some(())?;
                [&[TEXT], text.as_bytes()].concat()
            }
            Act::Touch(contacts) => {
                may_touch(contacts).then_some(())?;
                let mut message = vec![TOUCH, contacts.len() as u8];
                for c in contacts {
                    message.extend([c.slot, place(&PHASES, &c.phase)?]);
                    message.extend(c.x.to_le_bytes());
                    message.extend(c.y.to_le_bytes());
                }
                message
            }
        })
    }

    /// What a message says. `None` for anything that [`Act::message`] cannot have made.
    pub fn read(message: &[u8]) -> Option<Act> {
        let (kind, rest) = message.split_first()?;
        match (*kind, rest) {
            (BUTTON, [button, down]) => {
                Some(Act::Button { button: *BUTTONS.get(usize::from(*button))?, down: flag(*down)? })
            }
            (CLICK, [button]) => BUTTONS.get(usize::from(*button)).copied().map(Act::Click),
            (MOVE, _) if rest.len() == 8 => {
                Some(Act::Move { dx: within(&rest[..4], FAR)?, dy: within(&rest[4..], FAR)? })
            }
            (WHEEL, _) => within(rest, MAX_SCROLL).map(Act::Wheel),
            (KEY, [key]) => KEYS.get(usize::from(*key)).copied().map(Act::Key),
            (MODIFIER, [modifier, down]) => {
                Some(Act::Modifier { modifier: *MODIFIERS.get(usize::from(*modifier))?, down: flag(*down)? })
            }
            (MASK, []) => Some(Act::MaskTap),
            (TEXT, text) => std::str::from_utf8(text).ok().filter(|t| may_type(t)).map(|t| Act::Text(t.into())),
            (TOUCH, [count, each @ ..]) if each.len() == usize::from(*count) * 10 => {
                let contact = |c: &[u8; 10]| {
                    let phase = *PHASES.get(usize::from(c[1]))?;
                    Some(Contact { slot: c[0], phase, x: number(&c[2..6])?, y: number(&c[6..])? })
                };
                let contacts = each.as_chunks().0.iter().map(contact).collect::<Option<Vec<_>>>()?;
                may_touch(&contacts).then_some(Act::Touch(contacts))
            }
            _ => None,
        }
    }
}

/// The helper's word for what became of an act.
pub(super) fn told(done: Result<(), CommandError>) -> u8 {
    match done {
        Ok(()) => 1,
        Err(CommandError::Unavailable) => 2,
        Err(_) => 3,
    }
}

/// `None`: no helper says that.
pub(super) fn answer(byte: u8) -> Option<Result<(), CommandError>> {
    match byte {
        1 => Some(Ok(())),
        2 => Some(Err(CommandError::Unavailable)),
        3 => Some(Err(CommandError::Failed)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(slot: u8, x: i32) -> Contact {
        Contact { slot, phase: TouchPhase::Move, x, y: -x }
    }

    fn every() -> Vec<Act> {
        let mut all: Vec<Act> = KEYS.into_iter().map(Act::Key).collect();
        for down in [true, false] {
            all.extend(BUTTONS.map(|button| Act::Button { button, down }));
            all.extend(MODIFIERS.map(|modifier| Act::Modifier { modifier, down }));
        }
        all.extend(BUTTONS.map(Act::Click));
        all.extend([
            Act::MaskTap,
            Act::Move { dx: -5, dy: FAR },
            Act::Wheel(-MAX_SCROLL),
            Act::Text("Ä 🙂 x".into()),
            Act::Text("🙂".repeat(MAX_INPUT_TEXT)),
            Act::Touch(PHASES.iter().zip(0..).map(|(p, slot)| Contact { slot, phase: *p, x: -3, y: 9 }).collect()),
            Act::Touch((0..MAX_FINGERS).map(|slot| contact(slot, FAR)).collect()),
        ]);
        all
    }

    #[test]
    fn every_act_arrives_as_it_was_and_each_as_itself() {
        let mut seen = std::collections::HashSet::new();
        for act in every() {
            let message = act.message().unwrap();
            assert!(message.len() <= MAX_MESSAGE);
            assert!(Act::read(&message) == Some(act.clone()), "{act:?}");
            assert!(seen.insert(message), "{act:?}");
        }
        // The last key there is: a new one has to be added to the list above.
        assert_eq!(Key::Backtick as usize + 1, KEYS.len());
        assert!(KEYS.iter().enumerate().all(|(i, k)| *k as usize == i));
    }

    #[test]
    fn a_message_cut_short_or_with_something_after_it_is_none() {
        for act in every() {
            let mut message = act.message().unwrap();
            // Text may end anywhere between two characters.
            if !matches!(act, Act::Text(_)) {
                for end in 0..message.len() {
                    assert!(Act::read(&message[..end]).is_none(), "{act:?} cut at {end}");
                }
                message.push(0);
                assert!(Act::read(&message).is_none(), "{act:?} and more");
            }
        }
        let text = Act::Text("Ä".into()).message().unwrap();
        assert!(Act::read(&text[..2]).is_none(), "half a character");
    }

    #[test]
    fn what_is_outside_the_limits_is_no_message() {
        let far = (FAR + 1).to_le_bytes();
        let one = |slot: u8, phase: u8, x: i32| [&[slot, phase][..], &x.to_le_bytes(), &[0; 4]].concat();
        let bad: Vec<Vec<u8>> = vec![
            vec![],
            vec![0],
            vec![10],
            vec![255, 1, 1],
            vec![BUTTON, 3, 1],
            vec![BUTTON, 0, 2],
            vec![CLICK, 3],
            vec![KEY, KEYS.len() as u8],
            vec![KEY, 255],
            vec![MODIFIER, 4, 1],
            vec![MODIFIER, 0, 255],
            [&[MOVE][..], &far, &[0; 4]].concat(),
            [&[MOVE][..], &[0; 4], &i32::MIN.to_le_bytes()].concat(),
            [&[WHEEL][..], &(MAX_SCROLL + 1).to_le_bytes()].concat(),
            [&[WHEEL][..], &i32::MIN.to_le_bytes()].concat(),
            vec![TEXT],
            [&[TEXT][..], b"a\nb"].concat(),
            [&[TEXT][..], b"\x1b[A"].concat(),
            [&[TEXT][..], "x".repeat(MAX_INPUT_TEXT + 1).as_bytes()].concat(),
            vec![TEXT, 0xff, 0xfe],
            vec![TOUCH, 0],
            [&[TOUCH, 1][..], &one(MAX_FINGERS, 0, 1)].concat(),
            [&[TOUCH, 1][..], &one(0, 3, 1)].concat(),
            [&[TOUCH, 1][..], &one(0, 0, FAR + 1)].concat(),
            [&[TOUCH, 1][..], &one(0, 0, i32::MIN)].concat(),
            // The same finger twice, and one more than there can be.
            [&[TOUCH, 2][..], &one(1, 0, 1), &one(1, 1, 1)].concat(),
            [&[TOUCH, 11][..], &(0..11).flat_map(|i| one(i, 0, 1)).collect::<Vec<_>>()].concat(),
        ];
        for message in bad {
            assert!(Act::read(&message).is_none(), "{message:?}");
        }
    }

    #[test]
    fn whatever_bytes_come_only_what_could_be_said_is_read() {
        // Not random, so that a failure comes again.
        let mut n = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            n
        };
        let mut read = 0;
        for _ in 0..200_000 {
            let length = next() as usize % 24;
            let mut message: Vec<u8> = (0..length).map(|_| next() as u8).collect();
            if let Some(kind) = message.first_mut() {
                *kind %= 11;
            }
            if let Some(act) = Act::read(&message) {
                assert!(act.message().as_ref() == Some(&message), "{message:?}");
                read += 1;
            }
        }
        assert!(read > 100);
    }

    #[test]
    fn what_the_helper_would_refuse_is_not_sent_and_a_far_move_ends_at_the_edge() {
        let long = Act::Text("x".repeat(MAX_INPUT_TEXT + 1));
        for act in [long, Act::Text(String::new()), Act::Text("\t".into()), Act::Touch(vec![])] {
            assert!(act.message().is_none());
        }
        assert!(Act::Touch(vec![contact(0, FAR + 1)]).message().is_none());
        assert!(Act::Touch(vec![contact(0, 1), contact(0, 2)]).message().is_none());
        let far = Act::Move { dx: i32::MIN, dy: i32::MAX }.message().unwrap();
        assert!(Act::read(&far) == Some(Act::Move { dx: -FAR, dy: FAR }));
        let far = Act::Wheel(i32::MIN).message().unwrap();
        assert!(Act::read(&far) == Some(Act::Wheel(-MAX_SCROLL)));
    }

    #[test]
    fn nothing_that_is_typed_can_be_printed() {
        assert_eq!(format!("{:?} {:?}", Act::Text("secret".into()), Act::Key(Key::S)), "Text Key");
    }

    #[test]
    fn only_three_answers_are_known() {
        for done in [Ok(()), Err(CommandError::Unavailable), Err(CommandError::Failed)] {
            assert_eq!(answer(told(done)), Some(done));
        }
        assert_eq!((0..=255).filter(|b| answer(*b).is_some()).count(), 3);
    }
}
