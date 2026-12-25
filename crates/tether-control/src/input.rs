//! Mouse and keyboard from a phone.
//!
//! A mouse button, Ctrl, Alt, Shift, Win and fingers on the touch screen can be
//! held down, and every one is let go again: by the phone, when its connection ends, when it falls silent, when
//! it is removed or when Tether stops. Other keys and text are pressed and let go
//! in one call.
//!
//! Letting go of Win or Alt with nothing pressed since opens the Start menu or a
//! window's menu. That is wanted only for a tap, so any other such release is
//! preceded by a key that means nothing.
//!
//! This has its own lock, so input never waits for a reading of the state. Nothing
//! here logs what is typed or which keys are pressed.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_link::types::{Blocked, InputEvent, Key, Modifier, MouseButton, TouchPhase, MAX_FINGERS};
use tether_link::{CommandError, Fingerprint};

use crate::machine::{Contact, Machine};

/// Windows lifts a finger it hears nothing about, so a still one is said again.
const TOUCH_REFRESH: Duration = Duration::from_millis(80);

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

struct KeyHold {
    phone: Fingerprint,
    connection: u64,
    modifier: Modifier,
    /// Something was pressed while it was down.
    used: bool,
}

struct Finger {
    phone: Fingerprint,
    connection: u64,
    /// As the phone numbers it.
    id: u8,
    /// As Windows is told it: fingers of two phones must not share one.
    slot: u8,
    x: i32,
    y: i32,
}

impl Finger {
    fn contact(&self, phase: TouchPhase) -> Contact {
        Contact { slot: self.slot, phase, x: self.x, y: self.y }
    }
}

/// A release Windows did not take.
#[derive(Clone, Copy, PartialEq)]
enum Release {
    Button(MouseButton),
    Modifier(Modifier),
}

#[derive(Default)]
struct State {
    held: Vec<Hold>,
    keys: Vec<KeyHold>,
    fingers: Vec<Finger>,
    /// When the fingers were last said to Windows.
    touched: Option<Instant>,
    heard: HashMap<Fingerprint, Instant>,
    /// Let go while Windows was not taking input: sent again once it does.
    unsent: Vec<Release>,
    watching: bool,
    closed: bool,
}

impl State {
    fn idle(&self) -> bool {
        self.held.is_empty() && self.keys.is_empty() && self.fingers.is_empty() && self.unsent.is_empty()
    }

    fn release<M: Machine>(&mut self, machine: &M, physical: MouseButton) {
        let sent = machine.mouse_button(physical, false).is_ok();
        // Windows drops input without saying so: go by what is in the way.
        if !sent || machine.input_blocked(true).is_some() {
            self.keep(Release::Button(physical));
        }
    }

    /// `quiet`: it must not open a menu.
    fn release_key<M: Machine>(&mut self, machine: &M, modifier: Modifier, quiet: bool) {
        let sent = send_up(machine, modifier, quiet).is_ok();
        if !sent || machine.input_blocked(false).is_some() {
            self.keep(Release::Modifier(modifier));
        }
    }

    fn keep(&mut self, release: Release) {
        if !self.unsent.contains(&release) {
            self.unsent.push(release);
        }
    }

    /// Forget the key holds that match, and let go of the keys nothing else holds.
    /// `tap`: modifiers whose release is meant to be seen as one.
    fn let_go_keys<M: Machine>(&mut self, machine: &M, which: impl Fn(&KeyHold) -> bool, tap: &[Modifier]) {
        let (gone, kept): (Vec<KeyHold>, Vec<KeyHold>) = self.keys.drain(..).partition(|h| which(h));
        self.keys = kept;
        let mut done = Vec::new();
        for hold in &gone {
            let modifier = hold.modifier;
            if done.contains(&modifier) || self.keys.iter().any(|h| h.modifier == modifier) {
                continue;
            }
            done.push(modifier);
            let used = gone.iter().any(|h| h.modifier == modifier && h.used);
            self.release_key(machine, modifier, !used && !tap.contains(&modifier));
        }
    }

    /// Something is being pressed: every held key has now been used.
    fn used(&mut self) {
        for hold in &mut self.keys {
            hold.used = true;
        }
    }

    /// Say every finger that is down to Windows, and `changed`, whose finger is
    /// new or gone. A frame Windows refuses takes all its fingers with it.
    fn frame<M: Machine>(&mut self, machine: &M, changed: Option<Contact>) -> Result<(), CommandError> {
        let mut contacts: Vec<Contact> = self
            .fingers
            .iter()
            .filter(|f| changed.is_none_or(|c| c.slot != f.slot))
            .map(|f| f.contact(TouchPhase::Move))
            .collect();
        contacts.extend(changed);
        if contacts.is_empty() {
            return Ok(());
        }
        let sent = machine.touch(&contacts);
        self.touched = Some(Instant::now());
        if sent.is_err() {
            self.fingers.clear();
        }
        sent
    }

    fn lift<M: Machine>(&mut self, machine: &M, which: impl Fn(&Finger) -> bool) {
        while let Some(i) = self.fingers.iter().position(&which) {
            let finger = self.fingers.remove(i);
            let _ = self.frame(machine, Some(finger.contact(TouchPhase::Up)));
        }
    }

    /// What one [`InputEvent::Touch`] says.
    fn touch<M: Machine>(
        &mut self,
        machine: &M,
        phone: Fingerprint,
        connection: u64,
        (id, phase, x, y): (u8, TouchPhase, i32, i32),
    ) -> Result<(), CommandError> {
        let at = self.fingers.iter().position(|f| f.phone == phone && f.id == id);
        match (phase, at) {
            (TouchPhase::Down, None) => {
                let Some(slot) = (0..MAX_FINGERS).find(|s| self.fingers.iter().all(|f| f.slot != *s)) else {
                    return Ok(());
                };
                let finger = Finger { phone, connection, id, slot, x, y };
                self.used();
                let sent = self.frame(machine, Some(finger.contact(TouchPhase::Down)));
                if sent.is_ok() {
                    self.fingers.push(finger);
                }
                sent
            }
            (TouchPhase::Move, Some(i)) => {
                (self.fingers[i].x, self.fingers[i].y) = (x, y);
                self.frame(machine, None)
            }
            // Lifted where it was last said to be, as Windows wants.
            (TouchPhase::Up, Some(i)) => {
                let finger = self.fingers.remove(i);
                self.frame(machine, Some(finger.contact(TouchPhase::Up)))
            }
            // Down twice, or about a finger that is not there.
            _ => Ok(()),
        }
    }

    /// Everything one set of connections holds, keys first so that a drag ends
    /// without them.
    fn let_go_all<M: Machine>(&mut self, machine: &M, which: impl Fn(Fingerprint, u64) -> bool) {
        self.lift(machine, |f| which(f.phone, f.connection));
        self.let_go(machine, |h| which(h.phone, h.connection));
        self.let_go_keys(machine, |h| which(h.phone, h.connection), &[]);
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

fn send_up<M: Machine>(machine: &M, modifier: Modifier, quiet: bool) -> Result<(), CommandError> {
    if quiet && matches!(modifier, Modifier::Alt | Modifier::Win) {
        machine.mask_tap()?;
    }
    machine.modifier(modifier, false)
}

fn again<M: Machine>(machine: &M, release: Release) -> Result<(), CommandError> {
    match release {
        Release::Button(button) => machine.mouse_button(button, false),
        Release::Modifier(modifier) => send_up(machine, modifier, true),
    }
}

/// Every phone that holds something.
fn holders(state: &State) -> impl Iterator<Item = Fingerprint> + '_ {
    let fingers = state.fingers.iter().map(|f| f.phone);
    state.held.iter().map(|h| h.phone).chain(state.keys.iter().map(|h| h.phone)).chain(fingers)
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
    /// Something is now held and nothing watches it: the caller starts [`Input::watch`].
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
        state.let_go_all(machine, |p, c| p == phone && c < connection);
        // Pressed by this message: letting them go in it too is a tap.
        let mut tapped: Vec<Modifier> = Vec::new();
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
                InputEvent::Hold { modifier, down: false } => {
                    state.let_go_keys(machine, |h| h.phone == phone && h.modifier == *modifier, &tapped);
                    Ok(())
                }
                InputEvent::Touch { id, phase: TouchPhase::Up, x, y } => {
                    state.touch(machine, phone, connection, (*id, TouchPhase::Up, *x, *y))
                }
                _ if locked => Ok(()),
                InputEvent::Touch { id, phase, x, y } => {
                    blocked = blocked.or_else(|| machine.input_blocked(false));
                    state.touch(machine, phone, connection, (*id, *phase, *x, *y))
                }
                InputEvent::Hold { modifier, down: true } => {
                    if state.keys.iter().any(|h| h.phone == phone && h.modifier == *modifier) {
                        continue;
                    }
                    blocked = blocked.or_else(|| machine.input_blocked(false));
                    let pressed = if state.keys.iter().any(|h| h.modifier == *modifier) {
                        Ok(())
                    } else {
                        machine.modifier(*modifier, true)
                    };
                    if pressed.is_ok() {
                        state.unsent.retain(|r| *r != Release::Modifier(*modifier));
                        state.keys.push(KeyHold { phone, connection, modifier: *modifier, used: false });
                        tapped.push(*modifier);
                    }
                    pressed
                }
                // Windows does not let a program type Win+L, so lock as asked.
                InputEvent::Key { key: Key::L } if state.keys.iter().any(|h| h.modifier == Modifier::Win) => {
                    state.let_go_keys(machine, |_| true, &[]);
                    blocked = Some(Blocked::LockScreen);
                    machine.lock()
                }
                InputEvent::Move { dx, dy } => machine.mouse_move(*dx, *dy),
                InputEvent::Scroll { dy } => {
                    // Ctrl and the wheel zoom.
                    state.used();
                    blocked = blocked.or_else(|| machine.input_blocked(true));
                    machine.mouse_wheel(*dy)
                }
                InputEvent::Button { button, down: true } => {
                    if state.held.iter().any(|h| h.phone == phone && h.button == *button) {
                        continue;
                    }
                    blocked = blocked.or_else(|| machine.input_blocked(true));
                    let physical = physical(machine, *button);
                    state.used();
                    let pressed = if state.held.iter().any(|h| h.physical == physical) {
                        Ok(())
                    } else {
                        machine.mouse_button(physical, true)
                    };
                    if pressed.is_ok() {
                        state.unsent.retain(|r| *r != Release::Button(physical));
                        state.held.push(Hold { phone, connection, button: *button, physical });
                    }
                    pressed
                }
                InputEvent::Click { button } => {
                    state.used();
                    blocked = blocked.or_else(|| machine.input_blocked(true));
                    machine.mouse_click(physical(machine, *button))
                }
                InputEvent::Key { key } => {
                    state.used();
                    machine.key(*key)
                }
                InputEvent::Text { text } => {
                    state.used();
                    machine.type_text(text)
                }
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
        self.state().let_go_all(machine, |p, _| p == phone);
        self.changed.notify_all();
    }

    /// Let go of what one connection of `phone` holds: it ended.
    pub fn ended<M: Machine>(&self, machine: &M, phone: Fingerprint, connection: u64) {
        self.state().let_go_all(machine, |p, c| p == phone && c == connection);
        self.changed.notify_all();
    }

    /// Let go of everything and take no more input.
    pub fn close<M: Machine>(&self, machine: &M) {
        let mut state = self.state();
        state.closed = true;
        state.let_go_all(machine, |_, _| true);
        for release in std::mem::take(&mut state.unsent) {
            let _ = again(machine, release);
        }
        self.changed.notify_all();
    }

    pub fn watching(&self) -> bool {
        self.state().watching
    }

    /// Let go of what a phone holds that has been silent for `silence`. Returns
    /// as soon as nothing is held.
    pub fn watch<M: Machine>(&self, machine: &M, silence: Duration) {
        let retry = (silence / 3).min(Duration::from_secs(1));
        let mut state = self.state();
        while !state.closed {
            let now = Instant::now();
            let quiet_for =
                |state: &State, phone| state.heard.get(&phone).map_or(silence, |at| now.saturating_duration_since(*at));
            let silent: Vec<Fingerprint> = holders(&state).filter(|p| quiet_for(&state, *p) >= silence).collect();
            if !silent.is_empty() {
                log::info!("control: the phone fell silent; what it held is let go");
                state.let_go_all(machine, |p, _| silent.contains(&p));
            }
            if !state.unsent.is_empty() && machine.input_blocked(true).is_none() {
                state.unsent.retain(|r| again(machine, *r).is_err());
            }
            if state.idle() {
                break;
            }
            let next = holders(&state).map(|p| silence.saturating_sub(quiet_for(&state, p))).min();
            let mut next = match next {
                Some(left) if state.unsent.is_empty() => left,
                Some(left) => left.min(retry),
                None => retry,
            };
            if !state.fingers.is_empty() {
                let still = state.touched.map_or(TOUCH_REFRESH, |at| at.elapsed());
                if still >= TOUCH_REFRESH {
                    let _ = state.frame(machine, None);
                    if state.idle() {
                        break;
                    }
                }
                next = next.min(TOUCH_REFRESH.saturating_sub(state.touched.map_or(still, |at| at.elapsed())));
            }
            state = self.changed.wait_timeout(state, next).unwrap_or_else(|p| p.into_inner()).0;
        }
        state.watching = false;
    }

    /// The watching thread could not be started: nothing may stay held.
    pub fn unwatched<M: Machine>(&self, machine: &M) {
        let mut state = self.state();
        state.let_go_all(machine, |_, _| true);
        state.watching = false;
    }
}
