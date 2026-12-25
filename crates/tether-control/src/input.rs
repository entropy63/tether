//! Mouse and keyboard from a phone.
//!
//! Only a mouse button can be held down, and every held button is let go again: by
//! the phone, when its connection ends, when it falls silent, when it is removed
//! or when Tether stops. Keys and text are pressed and let go in one call.
//!
//! This has its own lock, so input never waits for a reading of the state. Nothing
//! here logs what is typed or which keys are pressed.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_link::types::{Blocked, InputEvent, MouseButton};
use tether_link::{CommandError, Fingerprint};

use crate::machine::Machine;

struct Hold {
    phone: Fingerprint,
    /// The connection that pressed it.
    connection: u64,
    /// As the phone named it: `Left` is the primary button.
    button: MouseButton,
    /// What was pressed, so the same one is let go even if the person swaps the
    /// buttons meanwhile.
    physical: MouseButton,
}

#[derive(Default)]
struct State {
    held: Vec<Hold>,
    heard: HashMap<Fingerprint, Instant>,
    /// Buttons let go while Windows was not taking input: sent again once it does.
    unsent: Vec<MouseButton>,
    watching: bool,
    closed: bool,
}

impl State {
    fn idle(&self) -> bool {
        self.held.is_empty() && self.unsent.is_empty()
    }

    fn release<M: Machine>(&mut self, machine: &M, physical: MouseButton) {
        let sent = machine.mouse_button(physical, false).is_ok();
        // Windows drops input without saying so: go by what is in the way.
        if (!sent || machine.input_blocked(true).is_some()) && !self.unsent.contains(&physical) {
            self.unsent.push(physical);
        }
    }

    /// Forget the holds that match, and let go of the buttons nothing else holds.
    fn let_go<M: Machine>(&mut self, machine: &M, which: impl Fn(&Hold) -> bool) {
        let (gone, kept): (Vec<Hold>, Vec<Hold>) = self.held.drain(..).partition(|h| which(h));
        self.held = kept;
        let mut done = Vec::new();
        for hold in gone {
            if !done.contains(&hold.physical) && !self.held.iter().any(|h| h.physical == hold.physical) {
                done.push(hold.physical);
                self.release(machine, hold.physical);
            }
        }
    }
}

/// The button of the mouse that does what the phone means.
fn physical<M: Machine>(machine: &M, button: MouseButton) -> MouseButton {
    match (button, machine.buttons_swapped()) {
        (MouseButton::Left, true) => MouseButton::Right,
        (MouseButton::Right, true) => MouseButton::Left,
        (button, false) => button,
    }
}

#[derive(Default)]
pub struct Input {
    state: Mutex<State>,
    changed: Condvar,
}

pub struct Applied {
    pub result: Result<Option<Blocked>, CommandError>,
    /// A button is now held and nothing watches it: the caller starts [`Input::watch`].
    pub watch: bool,
}

impl Input {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Do what one message from `phone` says. An empty one only says "still here".
    pub fn apply<M: Machine>(
        &self,
        machine: &M,
        phone: Fingerprint,
        connection: u64,
        events: &[InputEvent],
    ) -> Applied {
        let mut state = self.state();
        if state.closed {
            return Applied { result: Err(CommandError::Unavailable), watch: false };
        }
        // A newer connection means the phone has given up on the older one and
        // no longer thinks it holds anything.
        state.let_go(machine, |h| h.phone == phone && h.connection < connection);
        let mut blocked = machine.input_blocked(false);
        let mut failed = false;
        for event in events {
            // Nothing is typed or clicked behind a lock screen. Letting go is
            // still tried.
            let locked = blocked == Some(Blocked::LockScreen);
            let done = match event {
                InputEvent::Button { button, down: false } => {
                    state.let_go(machine, |h| h.phone == phone && h.button == *button);
                    Ok(())
                }
                // A click on a button that is held ends the hold: that is its release.
                InputEvent::Click { button } if state.held.iter().any(|h| h.button == *button) => {
                    state.let_go(machine, |h| h.button == *button);
                    Ok(())
                }
                _ if locked => Ok(()),
                InputEvent::Move { dx, dy } => machine.mouse_move(*dx, *dy),
                InputEvent::Scroll { dy } => {
                    blocked = blocked.or_else(|| machine.input_blocked(true));
                    machine.mouse_wheel(*dy)
                }
                InputEvent::Button { button, down: true } => {
                    if state.held.iter().any(|h| h.phone == phone && h.button == *button) {
                        continue;
                    }
                    blocked = blocked.or_else(|| machine.input_blocked(true));
                    let physical = physical(machine, *button);
                    let pressed = if state.held.iter().any(|h| h.physical == physical) {
                        Ok(())
                    } else {
                        machine.mouse_button(physical, true)
                    };
                    if pressed.is_ok() {
                        state.unsent.retain(|b| *b != physical);
                        state.held.push(Hold { phone, connection, button: *button, physical });
                    }
                    pressed
                }
                InputEvent::Click { button } => {
                    blocked = blocked.or_else(|| machine.input_blocked(true));
                    machine.mouse_click(physical(machine, *button))
                }
                // Not built yet; the state says so.
                InputEvent::Hold { .. } => Err(CommandError::Unavailable),
                InputEvent::Key { key } => machine.key(*key),
                InputEvent::Text { text } => machine.type_text(text),
            };
            failed |= done.is_err();
        }
        state.heard.insert(phone, Instant::now());
        let watch = !state.idle() && !state.watching;
        state.watching |= watch;
        self.changed.notify_all();
        // Windows refusing because something is in the way is told as that.
        let result = if failed && blocked.is_none() { Err(CommandError::Failed) } else { Ok(blocked) };
        Applied { result, watch }
    }

    /// Let go of everything `phone` holds: it was removed.
    pub fn release<M: Machine>(&self, machine: &M, phone: Fingerprint) {
        self.state().let_go(machine, |h| h.phone == phone);
        self.changed.notify_all();
    }

    /// Let go of what one connection of `phone` holds: it ended.
    pub fn ended<M: Machine>(&self, machine: &M, phone: Fingerprint, connection: u64) {
        self.state().let_go(machine, |h| h.phone == phone && h.connection == connection);
        self.changed.notify_all();
    }

    /// Let go of everything and take no more input.
    pub fn close<M: Machine>(&self, machine: &M) {
        let mut state = self.state();
        state.closed = true;
        state.let_go(machine, |_| true);
        for button in std::mem::take(&mut state.unsent) {
            let _ = machine.mouse_button(button, false);
        }
        self.changed.notify_all();
    }

    pub fn watching(&self) -> bool {
        self.state().watching
    }

    /// Let go of the buttons of a phone that has been silent for `silence`. Returns
    /// as soon as nothing is held.
    pub fn watch<M: Machine>(&self, machine: &M, silence: Duration) {
        let again = (silence / 3).min(Duration::from_secs(1));
        let mut state = self.state();
        while !state.closed {
            let now = Instant::now();
            let quiet_for =
                |state: &State, phone| state.heard.get(&phone).map_or(silence, |at| now.saturating_duration_since(*at));
            let silent: Vec<Fingerprint> =
                state.held.iter().map(|h| h.phone).filter(|p| quiet_for(&state, *p) >= silence).collect();
            if !silent.is_empty() {
                log::info!("control: the phone fell silent; the mouse button is let go");
                state.let_go(machine, |h| silent.contains(&h.phone));
            }
            if !state.unsent.is_empty() && machine.input_blocked(true).is_none() {
                state.unsent.retain(|b| machine.mouse_button(*b, false).is_err());
            }
            if state.idle() {
                break;
            }
            let next = state.held.iter().map(|h| silence.saturating_sub(quiet_for(&state, h.phone))).min();
            let next = match next {
                Some(left) if state.unsent.is_empty() => left,
                Some(left) => left.min(again),
                None => again,
            };
            state = self.changed.wait_timeout(state, next).unwrap_or_else(|p| p.into_inner()).0;
        }
        state.watching = false;
    }

    /// The watching thread could not be started: nothing may stay held.
    pub fn unwatched<M: Machine>(&self, machine: &M) {
        let mut state = self.state();
        state.let_go(machine, |_| true);
        state.watching = false;
    }
}
