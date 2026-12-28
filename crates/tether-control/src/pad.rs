//! The one controller the PC's games see while a phone has its gamepad page open.
//!
//! It is plugged in by a phone's question and by nothing else. A game must never see a
//! button that nobody holds: whenever the phone, the link or the right to use it is gone,
//! everything is let go first and the rest comes after.
//!
//! Every change happens under one lock, so what an older connection of the same phone
//! still sends can never reach a controller that a newer one has taken over.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tether_link::pad::{PadReply, PadState, LEAVE, LOCKED};
use tether_link::server::Paired;
use tether_link::types::{Blocked, PadNo};
use tether_link::Fingerprint;

use crate::machine::Machine;

/// How the driver behind the controller (ViGEmBus) is.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PadDriver {
    Ready,
    Missing,
    /// Installed, and switched off or waiting for a restart.
    Off,
    /// Too old to say when a controller is ready.
    Old,
}

/// What stands between a phone and the controller, for the person at the PC.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PadSays {
    /// Tether was run as administrator: then no phone is offered one, whatever the driver says.
    Admin,
    #[serde(untagged)]
    Driver(PadDriver),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadError {
    /// Refused this time, and not kept by the driver: it has to be sent again.
    NotTaken,
    /// The controller is no longer there.
    Gone,
}

/// A controller that is plugged in. Dropping it lets go of everything and unplugs it.
pub trait Pad: Send {
    /// What is pressed from now on.
    fn set(&mut self, state: &PadState) -> Result<(), PadError>;
    /// How strongly the game shakes it now: the large motor, the small one. Never waits.
    fn rumble(&self) -> (u8, u8);
    /// Forget what the game has asked: it shakes only from its next word on.
    fn hush(&self);
}

/// A refused state is sent again for this long, with this pause.
const REPEAT: Duration = Duration::from_millis(3);
const PAUSE: Duration = Duration::from_micros(250);
/// Whether the PC is locked is asked at most this often. Also how soon a lost right is
/// noticed while nobody sends.
const LOOK: Duration = Duration::from_millis(500);
/// Letting go was refused: again after this long.
const AGAIN: Duration = Duration::from_millis(50);

struct Seated {
    pad: Box<dyn Pad>,
    phone: Fingerprint,
    connection: u64,
    /// The last word of the phone.
    heard: Instant,
    /// The link was lost: when it goes out unless the phone is back.
    until: Option<Instant>,
    /// Everything is let go, and the driver has taken that.
    rest: bool,
}

/// `NotTaken` only after trying for [`REPEAT`].
fn put(pad: &mut dyn Pad, state: &PadState) -> Result<(), PadError> {
    let start = Instant::now();
    loop {
        match pad.set(state) {
            Err(PadError::NotTaken) if start.elapsed() < REPEAT => std::thread::sleep(PAUSE),
            done => return done,
        }
    }
}

impl Seated {
    fn set(&mut self, state: &PadState) -> Result<(), PadError> {
        self.rest = false;
        match put(self.pad.as_mut(), state) {
            // The next message brings it again.
            Err(PadError::NotTaken) => Ok(()),
            done => done,
        }
    }

    /// Let go of everything. `rest` says whether that worked.
    fn let_go(&mut self) -> Result<(), PadError> {
        if !self.rest {
            match put(self.pad.as_mut(), &PadState::default()) {
                Ok(()) => self.rest = true,
                Err(PadError::NotTaken) => {}
                Err(PadError::Gone) => return Err(PadError::Gone),
            }
        }
        Ok(())
    }
}

/// Why plugging in failed, for all who wait for it. Also tells one time from another.
type End = Arc<OnceLock<PadNo>>;

/// A controller is being plugged in, which nobody holds a lock for.
struct Plugging {
    phone: Fingerprint,
    /// Who gets it: the newest connection of the phone that asked.
    connection: u64,
    /// The phone was removed meanwhile. It still stands until the controller is out again,
    /// or the next one would be the second player.
    removed: bool,
    end: End,
}

enum Turn {
    Seated,
    Plug(End),
    /// Another connection of the same phone is at it.
    Wait(End),
}

/// Ends the time of [`Slot::plugging`], however plugging in ended.
struct Over<'a> {
    seats: &'a Seats,
    end: &'a End,
}

impl Drop for Over<'_> {
    fn drop(&mut self) {
        let mut slot = self.seats.slot();
        if slot.plugging.as_ref().is_some_and(|p| Arc::ptr_eq(&p.end, self.end)) {
            self.end.get_or_init(|| PadNo::Failed);
            slot.plugging = None;
            self.seats.changed.notify_all();
        }
    }
}

#[derive(Default)]
struct Slot {
    seated: Option<Seated>,
    plugging: Option<Plugging>,
    /// A thread waits for the phone to come back.
    waiting: bool,
    /// How many questions are open that no phone may answer: some programs make clicks and
    /// keys of a controller.
    resting: u32,
    /// When anything was last pressed on it. What is held is said again all the time.
    acted: Option<Instant>,
    /// Tether is ending.
    closed: bool,
    /// Whether the PC was locked, and when that was asked.
    locked: Option<(bool, Instant)>,
}

impl Slot {
    fn of(&mut self, phone: Fingerprint, connection: u64) -> Option<&mut Seated> {
        self.seated.as_mut().filter(|s| s.phone == phone && s.connection == connection)
    }

    /// Let go, then unplug.
    fn out(&mut self) {
        self.locked = None;
        if let Some(mut seated) = self.seated.take() {
            let _ = seated.let_go();
            drop(seated);
            log::info!("control: the gamepad is out");
        }
    }
}

#[derive(Default)]
pub struct Seats {
    slot: Mutex<Slot>,
    changed: Condvar,
}

impl Seats {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Give the controller to this phone, plugged in if it is not yet. That may take seconds,
    /// so no lock is held meanwhile, and whether the phone still may is looked at again
    /// afterwards.
    pub fn take(
        &self,
        machine: &impl Machine,
        may: &dyn Fn() -> bool,
        paired: Paired,
        phone: Fingerprint,
        connection: u64,
    ) -> Result<(), PadNo> {
        let mut turn = Err(PadNo::NotAllowed);
        paired(&mut || turn = if may() { self.begin(phone, connection) } else { Err(PadNo::NotAllowed) });
        match turn? {
            Turn::Seated => Ok(()),
            Turn::Wait(end) => self.plugged_for(&end, phone, connection),
            Turn::Plug(end) => self.plug(machine, may, paired, &end, connection),
        }
    }

    fn begin(&self, phone: Fingerprint, connection: u64) -> Result<Turn, PadNo> {
        let mut slot = self.slot();
        if slot.closed {
            return Err(PadNo::Failed);
        }
        if let Some(plugging) = &mut slot.plugging {
            if plugging.phone != phone || plugging.removed || connection < plugging.connection {
                return Err(PadNo::Taken);
            }
            // It is for this connection now. A second one beside it would be the second player.
            plugging.connection = connection;
            self.changed.notify_all();
            return Ok(Turn::Wait(plugging.end.clone()));
        }
        if let Some(seated) = &mut slot.seated {
            // An older connection of the same phone that asks late has lost its turn.
            let late = seated.until.is_none() && connection < seated.connection;
            if seated.phone != phone || late {
                return Err(PadNo::Taken);
            }
            seated.connection = connection;
            seated.heard = Instant::now();
            seated.until = None;
            let there = seated.let_go().is_ok();
            self.changed.notify_all();
            if there {
                return Ok(Turn::Seated);
            }
            slot.seated = None;
        }
        let end = End::default();
        slot.plugging = Some(Plugging { phone, connection, removed: false, end: end.clone() });
        Ok(Turn::Plug(end))
    }

    /// Plug one in for whoever [`Slot::plugging`] names when it is there.
    fn plug(
        &self,
        machine: &impl Machine,
        may: &dyn Fn() -> bool,
        paired: Paired,
        end: &End,
        connection: u64,
    ) -> Result<(), PadNo> {
        // Whatever happens here, the next one gets its turn.
        let _over = Over { seats: self, end };
        let because = |why| *end.get_or_init(|| why);
        let mut pad = Some(machine.plug_pad().map_err(because)?);
        let mut seated = Err(PadNo::NotAllowed);
        paired(&mut || {
            if let Some(new) = pad.take() {
                seated = self.seat(new, may()).map_err(|(back, why)| {
                    pad = Some(back);
                    why
                });
            }
        });
        match seated {
            Ok(owner) if owner == connection => Ok(()),
            Ok(_) => Err(PadNo::Taken),
            Err(why) => {
                // Unplugged with no lock held, and before anybody else may plug one in.
                drop(pad);
                log::info!("control: the gamepad is out before it was used");
                Err(because(why))
            }
        }
    }

    /// The connection that has it now, or the pad back.
    fn seat(&self, pad: Box<dyn Pad>, may: bool) -> Result<u64, (Box<dyn Pad>, PadNo)> {
        let mut slot = self.slot();
        if slot.closed {
            return Err((pad, PadNo::Failed));
        }
        let Some(plugging) = slot.plugging.take_if(|p| may && !p.removed) else {
            return Err((pad, PadNo::NotAllowed));
        };
        let (phone, connection) = (plugging.phone, plugging.connection);
        slot.seated = Some(Seated { pad, phone, connection, heard: Instant::now(), until: None, rest: true });
        self.changed.notify_all();
        log::info!("control: the phone is the gamepad");
        Ok(connection)
    }

    /// Wait for what an older connection of the same phone is plugging in.
    fn plugged_for(&self, end: &End, phone: Fingerprint, connection: u64) -> Result<(), PadNo> {
        let mut slot = self.slot();
        loop {
            if slot.closed {
                return Err(PadNo::Failed);
            }
            let mine = slot.of(phone, connection).is_some();
            match slot.plugging.as_ref().filter(|p| Arc::ptr_eq(&p.end, end)) {
                Some(plugging) if plugging.removed => return Err(PadNo::NotAllowed),
                Some(plugging) if plugging.connection != connection => return Err(PadNo::Taken),
                Some(_) => slot = self.changed.wait(slot).unwrap_or_else(|p| p.into_inner()),
                None if mine => return Ok(()),
                None => return Err(end.get().copied().unwrap_or(PadNo::Taken)),
            }
        }
    }

    /// `may`: phones may use the mouse and keyboard now.
    pub fn set(
        &self,
        machine: &impl Machine,
        may: bool,
        phone: Fingerprint,
        connection: u64,
        state: &PadState,
    ) -> Result<PadReply, PadNo> {
        let mut slot = self.slot();
        if slot.of(phone, connection).is_none() {
            return Err(PadNo::Taken);
        }
        if !may {
            slot.out();
            return Err(PadNo::NotAllowed);
        }
        let now = Instant::now();
        let locked = match slot.locked {
            Some((locked, at)) if now.duration_since(at) < LOOK => locked,
            _ => {
                let locked = machine.input_blocked(false) == Some(Blocked::LockScreen);
                slot.locked = Some((locked, now));
                locked
            }
        };
        let resting = slot.resting > 0;
        let state = PadState { buttons: state.buttons & !LEAVE, ..*state };
        if !resting && state != PadState::default() {
            slot.acted = Some(now);
        }
        let seated = slot.of(phone, connection).ok_or(PadNo::Taken)?;
        seated.heard = now;
        let done = if locked || resting { seated.let_go() } else { seated.set(&state) };
        if locked {
            seated.pad.hush();
        }
        let (large, small) = seated.pad.rumble();
        if done.is_err() {
            log::warn!("control: the gamepad went away");
            slot.seated = None;
            return Err(PadNo::Failed);
        }
        Ok(PadReply { large, small, flags: if locked { LOCKED } else { 0 }, ..PadReply::default() })
    }

    /// The phone is silent: let go of everything. `false`: not taken yet, ask again.
    pub fn quiet(&self, may: bool, phone: Fingerprint, connection: u64) -> Result<bool, PadNo> {
        let mut slot = self.slot();
        let seated = slot.of(phone, connection).ok_or(PadNo::Taken)?;
        if !may {
            slot.out();
            return Err(PadNo::NotAllowed);
        }
        if seated.let_go().is_err() {
            slot.seated = None;
            return Err(PadNo::Failed);
        }
        Ok(seated.rest)
    }

    /// Let go of everything, and press nothing until [`Seats::rested`]. The controller stays in,
    /// so no game loses it.
    pub fn rest(&self) {
        let mut slot = self.slot();
        slot.resting += 1;
        if slot.seated.as_mut().is_some_and(|s| s.let_go().is_err()) {
            slot.seated = None;
        }
    }

    pub fn rested(&self) {
        self.slot().resting -= 1;
    }

    pub fn acted(&self) -> Option<Instant> {
        self.slot().acted
    }

    /// The person closed the page.
    pub fn leave(&self, phone: Fingerprint, connection: u64) {
        let mut slot = self.slot();
        if slot.of(phone, connection).is_some() {
            slot.out();
        }
    }

    /// The connection is over: let go now, and keep the controller in until `grace` after the
    /// phone's last word. `true`: somebody must run [`Seats::wait`] now.
    pub fn lost(&self, phone: Fingerprint, connection: u64, grace: Duration) -> bool {
        let mut slot = self.slot();
        let Some(seated) = slot.of(phone, connection) else { return false };
        let until = seated.heard + grace;
        seated.until = Some(until);
        if seated.let_go().is_err() || Instant::now() >= until {
            slot.out();
            return false;
        }
        let start = !slot.waiting;
        slot.waiting = true;
        self.changed.notify_all();
        start
    }

    /// Takes the controller out when its phone does not come back. Returns once there is
    /// nothing to wait for.
    pub fn wait(&self, may: &dyn Fn() -> bool) {
        let mut slot = self.slot();
        while let Some(seated) = &mut slot.seated {
            let Some(until) = seated.until else { break };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || seated.let_go().is_err() || !may() {
                slot.out();
                break;
            }
            let step = left.min(if seated.rest { LOOK } else { AGAIN });
            slot = self.changed.wait_timeout(slot, step).unwrap_or_else(|p| p.into_inner()).0;
        }
        slot.waiting = false;
    }

    /// Nobody could be started to run [`Seats::wait`].
    pub fn unwaited(&self) {
        let mut slot = self.slot();
        slot.waiting = false;
        if slot.seated.as_ref().is_some_and(|s| s.until.is_some()) {
            slot.out();
        }
    }

    /// The phone was removed.
    pub fn forget(&self, phone: Fingerprint) {
        let mut slot = self.slot();
        if let Some(plugging) = slot.plugging.as_mut().filter(|p| p.phone == phone) {
            plugging.removed = true;
            self.changed.notify_all();
        }
        if slot.seated.as_ref().is_some_and(|s| s.phone == phone) {
            slot.out();
            self.changed.notify_all();
        }
    }

    /// Out, and none is there after this. One that is just being plugged in goes out as soon
    /// as it is there, or with the end of the program.
    pub fn close(&self) {
        let mut slot = self.slot();
        slot.closed = true;
        slot.out();
        self.changed.notify_all();
    }

    /// The connection a controller is being plugged in for (for tests).
    pub fn awaited(&self) -> Option<u64> {
        self.slot().plugging.as_ref().map(|p| p.connection)
    }

    /// Whether a controller is plugged in, and whether a thread waits for its phone (for
    /// tests).
    pub fn holds(&self) -> (bool, bool) {
        let slot = self.slot();
        (slot.seated.is_some(), slot.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the words app/ui/phones.js knows.
    #[test]
    fn the_page_is_told_of_the_driver_or_of_the_administrator() {
        let says = |s: PadSays| serde_json::to_value(s).unwrap();
        assert_eq!(says(PadSays::Admin), "admin");
        for (driver, word) in [
            (PadDriver::Ready, "ready"),
            (PadDriver::Missing, "missing"),
            (PadDriver::Off, "off"),
            (PadDriver::Old, "old"),
        ] {
            assert_eq!(says(PadSays::Driver(driver)), word);
        }
    }
}
