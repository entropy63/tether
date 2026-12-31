//! "Find my phone": the calls waiting for paired phones.
//!
//! A call has a number of its own, so a phone rings once for it. It waits about a
//! minute for the phone to ask. The phone has picked it up when it asks again and
//! names that number as the last one it rang for.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tether_link::Fingerprint;

struct Call {
    id: u64,
    made: SystemTime,
    picked_up: bool,
}

#[derive(Default)]
struct State {
    calls: HashMap<Fingerprint, Call>,
    last_id: u64,
    /// How often a phone was removed, so its waiting requests leave.
    removed: HashMap<Fingerprint, u64>,
    /// Counts each phone's blocking waits: only its newest one stays.
    waits: HashMap<Fingerprint, u64>,
    /// How often [`Calls::nudge`] was called.
    nudges: u64,
    closed: bool,
}

impl State {
    /// The number of the call that still counts.
    fn current(&self, phone: Fingerprint, now: SystemTime, valid: Duration) -> Option<u64> {
        let call = self.calls.get(&phone)?;
        let age = now.duration_since(call.made).unwrap_or_else(|e| e.duration());
        (age <= valid).then_some(call.id)
    }
}

#[derive(Default)]
pub struct Calls {
    state: Mutex<State>,
    changed: Condvar,
}

impl Calls {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Call `phone`. The number is the time in milliseconds, but always larger than
    /// the one before.
    pub fn call(&self, phone: Fingerprint, now: SystemTime) -> u64 {
        let mut state = self.state();
        let millis = now.duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
        state.last_id = millis.max(state.last_id + 1);
        let id = state.last_id;
        state.calls.insert(phone, Call { id, made: now, picked_up: false });
        self.changed.notify_all();
        id
    }

    /// Whether the phone picked up call `id` (or a later one) within `wait`.
    pub fn picked_up(&self, phone: Fingerprint, id: u64, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        let mut state = self.state();
        loop {
            match state.calls.get(&phone) {
                Some(call) if call.id >= id && call.picked_up => return true,
                Some(call) if call.id >= id && !state.closed => {}
                _ => return false,
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            state = self.changed.wait_timeout(state, left).unwrap_or_else(|p| p.into_inner()).0;
        }
    }

    pub fn ringing(&self, phone: Fingerprint, now: SystemTime, valid: Duration) -> Option<u64> {
        self.state().current(phone, now, valid)
    }

    /// Block until there is a call for `phone` other than `seen`, or `timeout` has
    /// passed.
    pub fn wait(
        &self,
        phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        clock: &dyn Fn() -> SystemTime,
        valid: Duration,
    ) -> Option<u64> {
        self.wait_or(phone, seen, timeout, clock, valid, None)
    }

    /// Something that a wait may also return for has changed: look now.
    pub fn nudge(&self) {
        self.state().nudges += 1;
        self.changed.notify_all();
    }

    /// As [`Calls::wait`], also returning once `also` says so. It is looked at after every
    /// [`Calls::nudge`] and each time `every` has passed, without the lock held.
    pub fn wait_or(
        &self,
        phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        clock: &dyn Fn() -> SystemTime,
        valid: Duration,
        also: Option<(&dyn Fn() -> bool, Duration)>,
    ) -> Option<u64> {
        let until = Instant::now() + timeout;
        let mut state = self.state();
        if let Some(call) = state.calls.get_mut(&phone).filter(|c| c.id == seen) {
            call.picked_up = true;
            self.changed.notify_all();
        }
        let removed = state.removed.get(&phone).copied();
        // A wait that blocks replaces this phone's earlier one, so a phone never
        // has more than one thread waiting here.
        if !timeout.is_zero() {
            *state.waits.entry(phone).or_default() += 1;
            self.changed.notify_all();
        }
        let mine = state.waits.get(&phone).copied();
        loop {
            if state.closed || state.removed.get(&phone).copied() != removed {
                return None;
            }
            if !timeout.is_zero() && state.waits.get(&phone).copied() != mine {
                return None;
            }
            if let Some(id) = state.current(phone, clock(), valid).filter(|id| *id != seen) {
                return Some(id);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            match also {
                None => state = self.changed.wait_timeout(state, left).unwrap_or_else(|p| p.into_inner()).0,
                Some((also, every)) => {
                    let nudges = state.nudges;
                    drop(state);
                    if also() {
                        return None;
                    }
                    state = self.state();
                    // A call may have come while the lock was away.
                    if state.nudges == nudges && state.current(phone, clock(), valid).is_none_or(|id| id == seen) {
                        let step = left.min(every);
                        state = self.changed.wait_timeout(state, step).unwrap_or_else(|p| p.into_inner()).0;
                    }
                }
            }
        }
    }

    /// Take back every call that no phone has heard yet. Whether there was one, and whether
    /// a phone rings already: that one only stops by itself or with a tap on it.
    pub fn take_back(&self, now: SystemTime, valid: Duration) -> (bool, bool) {
        let mut state = self.state();
        let fresh = |call: &Call| now.duration_since(call.made).unwrap_or_else(|e| e.duration()) <= valid;
        let waiting = state.calls.values().any(|c| fresh(c) && !c.picked_up);
        let ringing = state.calls.values().any(|c| fresh(c) && c.picked_up);
        state.calls.retain(|_, c| c.picked_up);
        self.changed.notify_all();
        (waiting, ringing)
    }

    /// The phone was removed: its call is gone and its waiting requests return.
    pub fn forget(&self, phone: Fingerprint) {
        let mut state = self.state();
        state.calls.remove(&phone);
        *state.removed.entry(phone).or_default() += 1;
        self.changed.notify_all();
    }

    /// Wake everyone who waits, for good.
    pub fn close(&self) {
        self.state().closed = true;
        self.changed.notify_all();
    }
}
