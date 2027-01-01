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
    closed: bool,
    /// Counts all that may concern someone who waits.
    turn: u64,
}

impl State {
    /// The number of the call that still counts.
    fn current(&self, phone: Fingerprint, now: SystemTime, valid: Duration) -> Option<u64> {
        let call = self.calls.get(&phone)?;
        let age = now.duration_since(call.made).unwrap_or_else(|e| e.duration());
        (age <= valid).then_some(call.id)
    }
}

/// What someone who waits finds when it looks at something outside.
pub enum Look {
    /// It has what it waits for.
    Now,
    /// Not yet: look again after this, or when there is a [`Calls::nudge`].
    Not(Duration),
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

    fn stir(&self, state: &mut State) {
        state.turn += 1;
        self.changed.notify_all();
    }

    /// Something outside has changed that waits may look at: see [`Calls::wait_or`].
    pub fn nudge(&self) {
        self.stir(&mut self.state());
    }

    /// Call `phone`. The number is the time in milliseconds, but always larger than
    /// the one before.
    pub fn call(&self, phone: Fingerprint, now: SystemTime) -> u64 {
        let mut state = self.state();
        let millis = now.duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
        state.last_id = millis.max(state.last_id + 1);
        let id = state.last_id;
        state.calls.insert(phone, Call { id, made: now, picked_up: false });
        self.stir(&mut state);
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

    /// As [`Calls::wait`], also returning once `also` says so. It is asked without the lock
    /// held, so it may take its time and call back into here.
    pub fn wait_or(
        &self,
        phone: Fingerprint,
        seen: u64,
        timeout: Duration,
        clock: &dyn Fn() -> SystemTime,
        valid: Duration,
        also: Option<&dyn Fn() -> Look>,
    ) -> Option<u64> {
        let until = Instant::now() + timeout;
        let mut state = self.state();
        if let Some(call) = state.calls.get_mut(&phone).filter(|c| c.id == seen) {
            call.picked_up = true;
            self.stir(&mut state);
        }
        let removed = state.removed.get(&phone).copied();
        // A wait that blocks replaces this phone's earlier one, so a phone never
        // has more than one thread waiting here.
        if !timeout.is_zero() {
            *state.waits.entry(phone).or_default() += 1;
            self.stir(&mut state);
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
                Some(also) => {
                    let turn = state.turn;
                    drop(state);
                    let Look::Not(step) = also() else { return None };
                    state = self.state();
                    // Nothing may have happened while the lock was away.
                    if state.turn == turn {
                        let step = left.min(step);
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
        self.stir(&mut state);
        (waiting, ringing)
    }

    /// The phone was removed: its call is gone and its waiting requests return.
    pub fn forget(&self, phone: Fingerprint) {
        let mut state = self.state();
        state.calls.remove(&phone);
        *state.removed.entry(phone).or_default() += 1;
        self.stir(&mut state);
    }

    /// Wake everyone who waits, for good.
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        self.stir(&mut state);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use super::*;

    const VALID: Duration = Duration::from_secs(60);

    fn waits(calls: &Calls, timeout: Duration, also: &dyn Fn() -> Look) -> Option<u64> {
        calls.wait_or(Fingerprint::of(b"a"), 0, timeout, &SystemTime::now, VALID, Some(also))
    }

    #[test]
    fn a_nudge_ends_a_wait_at_once_and_is_never_missed() {
        let calls = Arc::new(Calls::default());
        for _ in 0..50 {
            let (asked, other) = (Arc::new(AtomicUsize::new(0)), calls.clone());
            let (count, start) = (asked.clone(), Instant::now());
            let nudge = std::thread::spawn(move || {
                while count.load(Ordering::SeqCst) == 0 {
                    std::hint::spin_loop();
                }
                other.nudge();
            });
            // The nudge comes while this looks, or just after.
            let look = || match asked.fetch_add(1, Ordering::SeqCst) {
                0 => Look::Not(Duration::MAX),
                _ => Look::Now,
            };
            assert_eq!(waits(&calls, Duration::from_secs(20), &look), None);
            assert!(start.elapsed() < Duration::from_secs(5));
            nudge.join().unwrap();
        }
    }

    #[test]
    fn who_has_nothing_to_look_for_sleeps() {
        let (calls, asked) = (Calls::default(), AtomicUsize::new(0));
        let look = || {
            asked.fetch_add(1, Ordering::SeqCst);
            Look::Not(Duration::MAX)
        };
        waits(&calls, Duration::from_millis(600), &look);
        assert!(asked.load(Ordering::SeqCst) <= 2);
    }
}
