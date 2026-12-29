//! The helper's part: it does what Tether says, one act after the other, and lets go of
//! whatever is still down when that is over.

use tether_link::types::{Modifier, MouseButton, TouchPhase};
use tether_link::CommandError;

use super::act::{told, Act, MAX_MESSAGE};
use crate::machine::Contact;

/// The helper's way to Tether.
pub trait Line {
    /// Wait for the next message and put it in `room`: its length. `None`: there is no more,
    /// or it does not fit.
    fn next(&mut self, room: &mut [u8]) -> Option<usize>;
    /// `false`: nobody hears it any more.
    fn answer(&mut self, byte: u8) -> bool;
}

/// Why the helper ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Tether closed its end, or is gone.
    Closed,
    /// Something came that no Tether says.
    BadMessage,
}

/// What is down.
#[derive(Default)]
struct Held {
    buttons: Vec<MouseButton>,
    modifiers: Vec<Modifier>,
    fingers: Vec<Contact>,
}

fn hold<T: PartialEq + Copy>(all: &mut Vec<T>, one: T, down: bool) {
    all.retain(|h| *h != one);
    if down {
        all.push(one);
    }
}

impl Held {
    fn note(&mut self, act: &Act, done: Result<(), CommandError>) {
        match act {
            // One that Windows did not take is as it was.
            Act::Button { button, down } if done.is_ok() => hold(&mut self.buttons, *button, *down),
            Act::Modifier { modifier, down } if done.is_ok() => hold(&mut self.modifiers, *modifier, *down),
            // The frame says every finger, and one that is refused takes them all with it.
            Act::Touch(contacts) => {
                self.fingers.clear();
                if done.is_ok() {
                    self.fingers.extend(contacts.iter().filter(|c| c.phase != TouchPhase::Up));
                }
            }
            _ => {}
        }
    }

    /// Keys last, so that a drag ends as it was, and none of them opens a menu.
    fn let_go(self, act: &mut impl FnMut(&Act) -> Result<(), CommandError>) {
        if !self.fingers.is_empty() {
            let up = |c: &Contact| Contact { phase: TouchPhase::Up, ..*c };
            let _ = act(&Act::Touch(self.fingers.iter().map(up).collect()));
        }
        for button in self.buttons {
            let _ = act(&Act::Button { button, down: false });
        }
        for modifier in self.modifiers {
            if matches!(modifier, Modifier::Alt | Modifier::Win) {
                let _ = act(&Act::MaskTap);
            }
            let _ = act(&Act::Modifier { modifier, down: false });
        }
    }
}

/// Do what comes, in order, until no more comes. Then nothing is left down.
pub fn attend(line: &mut impl Line, mut act: impl FnMut(&Act) -> Result<(), CommandError>) -> End {
    let mut held = Held::default();
    let mut room = [0u8; MAX_MESSAGE];
    let end = loop {
        let Some(length) = line.next(&mut room) else { break End::Closed };
        let Some(next) = room.get(..length).and_then(Act::read) else { break End::BadMessage };
        let done = act(&next);
        held.note(&next, done);
        if !line.answer(told(done)) {
            break End::Closed;
        }
    };
    held.let_go(&mut act);
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use tether_link::types::Key;

    /// Says these, then nothing more; and is deaf after so many answers.
    struct Says(Vec<Vec<u8>>, usize);

    impl Line for Says {
        fn next(&mut self, room: &mut [u8]) -> Option<usize> {
            let message = (!self.0.is_empty()).then(|| self.0.remove(0))?;
            room.get_mut(..message.len())?.copy_from_slice(&message);
            Some(message.len())
        }
        fn answer(&mut self, _: u8) -> bool {
            self.1 = self.1.saturating_sub(1);
            self.1 > 0
        }
    }

    fn down(button: MouseButton) -> Act {
        Act::Button { button, down: true }
    }

    fn hold(modifier: Modifier, down: bool) -> Act {
        Act::Modifier { modifier, down }
    }

    fn finger(slot: u8, phase: TouchPhase, x: i32) -> Contact {
        Contact { slot, phase, x, y: 1 }
    }

    /// What was done, and how it ended.
    fn told(acts: &[Act], more: &[&[u8]], fails: &[usize]) -> (Vec<Act>, End) {
        let mut says: Vec<Vec<u8>> = acts.iter().map(|a| a.message().unwrap()).collect();
        says.extend(more.iter().map(|m| m.to_vec()));
        let mut done = Vec::new();
        let end = attend(&mut Says(says, usize::MAX), |act| {
            done.push(act.clone());
            if fails.contains(&(done.len() - 1)) {
                Err(CommandError::Failed)
            } else {
                Ok(())
            }
        });
        (done, end)
    }

    #[test]
    fn everything_still_down_is_let_go_at_the_end() {
        use TouchPhase::{Down, Move, Up};
        let acts = [
            hold(Modifier::Ctrl, true),
            hold(Modifier::Win, true),
            hold(Modifier::Shift, true),
            hold(Modifier::Shift, false),
            down(MouseButton::Left),
            Act::Touch(vec![finger(0, Down, 5)]),
            Act::Touch(vec![finger(0, Move, 6), finger(1, Down, 7)]),
            Act::Touch(vec![finger(1, Move, 8), finger(0, Up, 6)]),
            Act::Key(Key::C),
        ];
        let (done, end) = told(&acts, &[], &[]);
        assert_eq!(end, End::Closed);
        assert!(done[..acts.len()] == acts);
        let after = [
            Act::Touch(vec![finger(1, Up, 8)]),
            Act::Button { button: MouseButton::Left, down: false },
            hold(Modifier::Ctrl, false),
            Act::MaskTap,
            hold(Modifier::Win, false),
        ];
        assert!(done[acts.len()..] == after, "{done:?}");
    }

    #[test]
    fn with_nothing_down_nothing_is_pressed_at_the_end() {
        let acts = [Act::Click(MouseButton::Left), Act::Text("x".into()), down(MouseButton::Right)];
        let up = Act::Button { button: MouseButton::Right, down: false };
        let all = [&acts[..], &[up]].concat();
        assert!(told(&all, &[], &[]).0 == all);
        assert!(told(&[], &[], &[]).0.is_empty());
    }

    #[test]
    fn a_bad_message_ends_it_and_what_comes_after_is_not_done() {
        let click = Act::Click(MouseButton::Left).message().unwrap();
        for bad in [&[][..], &[0], &[99, 1], &[1, 0], &[8, b'\r']] {
            let (done, end) = told(&[down(MouseButton::Left)], &[bad, &click], &[]);
            assert_eq!(end, End::BadMessage, "{bad:?}");
            // Pressed, and let go of.
            assert!(done == [down(MouseButton::Left), Act::Button { button: MouseButton::Left, down: false }]);
        }
    }

    #[test]
    fn one_that_is_too_long_ends_it() {
        let long = vec![b'x'; MAX_MESSAGE + 1];
        assert_eq!(told(&[], &[&long], &[]), (vec![], End::Closed));
    }

    #[test]
    fn when_nobody_hears_the_answer_it_lets_go_as_well() {
        let says = [down(MouseButton::Left), Act::Click(MouseButton::Left)].map(|a| a.message().unwrap());
        let mut done = Vec::new();
        attend(&mut Says(says.to_vec(), 1), |act| {
            done.push(act.clone());
            Ok(())
        });
        assert!(done == [down(MouseButton::Left), Act::Button { button: MouseButton::Left, down: false }]);
    }

    #[test]
    fn what_windows_refused_counts_as_not_done() {
        // A button that did not go down, and one that did not come up.
        let up = Act::Button { button: MouseButton::Right, down: false };
        let acts = [down(MouseButton::Left), down(MouseButton::Right), up.clone()];
        let (done, _) = told(&acts, &[], &[0, 2]);
        assert!(done[3..] == [up], "{done:?}");
        // Refused, a frame takes its fingers with it.
        let acts = [
            Act::Touch(vec![finger(0, TouchPhase::Down, 5)]),
            Act::Touch(vec![finger(0, TouchPhase::Move, 5), finger(1, TouchPhase::Down, 5)]),
        ];
        assert_eq!(told(&acts, &[], &[1]).0.len(), 2);
    }
}
