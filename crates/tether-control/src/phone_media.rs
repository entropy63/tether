//! The phone's media sound: what each phone last said, and what the person at the
//! PC wants done, waiting for the phone to collect it (`docs/phone-sound.md`).
//!
//! Nothing runs by itself: a phone's own waiting request is what carries an action,
//! and an action nobody collects soon is dropped, so nothing happens late.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_link::types::{MediaAction, PhoneMedia};
use tether_link::Fingerprint;

/// How often a held wait looks whether its phone is still connected.
const LOOK: Duration = Duration::from_secs(1);
/// Most actions waiting for one phone.
const MAX_QUEUED: usize = 16;

/// A phone that can have its media controlled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneSound {
    pub phone: Fingerprint,
    /// `None` until it has reported since Tether started.
    pub media: Option<PhoneMedia>,
    /// It is waiting for something to do, or was a moment ago.
    pub reachable: bool,
}

#[derive(Default)]
struct Phone {
    media: Option<PhoneMedia>,
    /// Order of the last report, to choose between phones.
    reported: u64,
    queue: Vec<(Instant, MediaAction)>,
    /// Blocking waits held now.
    waiting: u32,
    answered: Option<Instant>,
    /// Counts blocking waits: only the newest one stays.
    waits: u64,
}

impl Phone {
    fn reachable(&self, linger: Duration) -> bool {
        self.waiting > 0 || self.answered.is_some_and(|at| at.elapsed() < linger)
    }
}

#[derive(Default)]
struct State {
    phones: HashMap<Fingerprint, Phone>,
    reports: u64,
    closed: bool,
}

#[derive(Default)]
pub struct Media {
    state: Mutex<State>,
    changed: Condvar,
}

impl Media {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The phone's media sound now. `true`: that is news.
    pub fn report(&self, phone: Fingerprint, media: PhoneMedia) -> bool {
        let mut state = self.state();
        state.reports += 1;
        let order = state.reports;
        let phone = state.phones.entry(phone).or_default();
        phone.reported = order;
        phone.media.replace(media) != Some(media)
    }

    /// Queue `action` for `phone`. `false` if it is not there to do it.
    pub fn push(&self, phone: Fingerprint, action: MediaAction, linger: Duration) -> bool {
        let mut state = self.state();
        let Some(phone) = state.phones.get_mut(&phone).filter(|p| p.reachable(linger)) else { return false };
        // Only where a slider or a switch ended up matters.
        phone.queue.retain(|(_, queued)| {
            !matches!(
                (queued, action),
                (MediaAction::SetVolume { .. }, MediaAction::SetVolume { .. })
                    | (MediaAction::SetMuted { .. }, MediaAction::SetMuted { .. })
            )
        });
        if phone.queue.len() >= MAX_QUEUED {
            return false;
        }
        phone.queue.push((Instant::now(), action));
        self.changed.notify_all();
        true
    }

    /// Block until there is something for `phone` to do, or `timeout` has passed,
    /// or `gone` says the phone has closed the connection. `changed` is called,
    /// with no lock held, when this makes the phone reachable or not.
    pub fn wait(
        &self,
        phone: Fingerprint,
        timeout: Duration,
        linger: Duration,
        valid: Duration,
        gone: &dyn Fn() -> bool,
        changed: &dyn Fn(),
    ) -> Vec<MediaAction> {
        let until = Instant::now() + timeout;
        let blocking = !timeout.is_zero();
        let (mine, news) = {
            let mut state = self.state();
            let entry = state.phones.entry(phone).or_default();
            let news = !entry.reachable(linger);
            if blocking {
                // Replaces this phone's earlier wait, so one thread at most.
                entry.waits += 1;
                entry.waiting += 1;
            } else {
                entry.answered = Some(Instant::now());
            }
            self.changed.notify_all();
            (entry.waits, news)
        };
        if news {
            changed();
        }
        let mut state = self.state();
        let mut left_us = false;
        let actions = loop {
            let closed = state.closed;
            // Forgotten meanwhile: nothing is left for it.
            let Some(entry) = state.phones.get_mut(&phone) else { return Vec::new() };
            if closed || (blocking && entry.waits != mine) {
                break Vec::new();
            }
            // Looked at before anything is taken, so nothing goes down a dead line.
            if blocking && gone() {
                left_us = true;
                break Vec::new();
            }
            let due: Vec<MediaAction> =
                entry.queue.drain(..).filter(|(at, _)| at.elapsed() <= valid).map(|(_, a)| a).collect();
            let left = until.saturating_duration_since(Instant::now());
            if !due.is_empty() || left.is_zero() {
                break due;
            }
            state = self.changed.wait_timeout(state, left.min(LOOK)).unwrap_or_else(|p| p.into_inner()).0;
        };
        let mut lost = false;
        if let Some(entry) = state.phones.get_mut(&phone) {
            if blocking {
                entry.waiting = entry.waiting.saturating_sub(1);
            }
            if left_us {
                entry.answered = None;
                lost = entry.waiting == 0;
            } else {
                entry.answered = Some(Instant::now());
            }
        }
        drop(state);
        if lost {
            changed();
        }
        actions
    }

    /// The phone to show, out of `able`: one that is there, then one that plays,
    /// then the one heard from last.
    pub fn choose(&self, able: &[Fingerprint], linger: Duration) -> Option<PhoneSound> {
        let state = self.state();
        able.iter()
            .map(|phone| {
                let known = state.phones.get(phone);
                let media = known.and_then(|p| p.media);
                let reachable = known.is_some_and(|p| p.reachable(linger));
                let order = known.map_or(0, |p| p.reported);
                ((reachable, media.is_some_and(|m| m.playing), order), PhoneSound { phone: *phone, media, reachable })
            })
            .max_by_key(|(rank, _)| *rank)
            .map(|(_, sound)| sound)
    }

    /// The phone was removed: its waiting request returns.
    pub fn forget(&self, phone: Fingerprint) {
        self.state().phones.remove(&phone);
        self.changed.notify_all();
    }

    /// Wake everyone who waits, for good.
    pub fn close(&self) {
        self.state().closed = true;
        self.changed.notify_all();
    }
}
