//! The phone-audio reconnect rules, as a pure state machine.
//!
//! No clock, no threads, no Bluetooth in here: callers pass the time in milliseconds
//! and get back commands to carry out. That keeps every rule testable with a fake
//! Bluetooth layer and a fake clock (see the tests below and `runner.rs`).
//!
//! Rules:
//! * Connect when a phone is chosen, auto-connect is on and the pause switch is off.
//! * Start-up: connect straight away.
//! * After sleep: wait a few seconds for Bluetooth to wake, then connect.
//! * Phone drops or a try fails: try again after 2 s, then 4, 8, 16 ... up to 2 min.
//! * Phone seen in range again: try now, but not within 30 s of the last try, and
//!   without restarting the slow-down (Windows may report this often).
//! * "Reconnect": close, open another paired device for a moment if there is one,
//!   and open again ten seconds after the press. For sound that has stopped while
//!   the link still says it is open. (The app first tries `repair`.)
//! * "Disconnect" in the UI holds the connection off until "Connect" is pressed,
//!   the app restarts, or a related setting changes.
//! * "Connect" after a "Disconnect" of an open link does what "Reconnect" does.

use crate::settings::AudioSettings;
use serde::Serialize;

pub type Ms = u64;

/// Result of one connection attempt, as the Bluetooth layer reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Outcome {
    Connected,
    /// The phone did not answer in time (usually: out of range, Bluetooth off).
    TimedOut,
    /// Windows refused (usually: another receiver app or program holds the phone).
    Denied,
    /// The phone is no longer paired with this PC.
    NotFound,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioEvent {
    /// App started, or settings changed. Carries the settings to use from now on.
    Settings(AudioSettings),
    ConnectDone(Outcome),
    /// An open connection ended (phone left, Bluetooth switched off, ...).
    Dropped,
    /// The PC woke up from sleep.
    Resumed,
    /// Windows reports the phone nearby.
    InRange,
    /// The user pressed Connect.
    ConnectNow,
    /// The user pressed Disconnect.
    DisconnectNow,
    /// Make the link anew: the Reconnect button, or `repair` by itself.
    Reconnect,
    /// A timer the controller asked for has passed.
    Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Connect(String),
    Disconnect,
    /// Open another paired device for a moment and close it again.
    Detour,
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub first_retry_ms: Ms,
    pub max_retry_ms: Ms,
    /// Wait after waking from sleep before the first try.
    pub resume_settle_ms: Ms,
    /// No "in range" shortcut twice within this time.
    pub min_gap_ms: Ms,
}

impl Default for Timing {
    fn default() -> Self {
        Self { first_retry_ms: 2_000, max_retry_ms: 120_000, resume_settle_ms: 5_000, min_gap_ms: 30_000 }
    }
}

/// How long Reconnect leaves the link closed. Silent sound has come back after
/// picking another device and then the phone again, which keeps the link closed for
/// several seconds; whether the time is what helps is not known.
const RECONNECT_PAUSE_MS: Ms = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Connecting,
    Connected,
    Waiting { until: Ms },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    /// No phone chosen yet.
    NoPhone,
    /// Pause switch is on.
    Paused,
    /// User pressed Disconnect.
    Held,
    /// Auto-connect is off and nothing is connected.
    AutoOff,
    Connecting,
    Connected,
    /// Last try failed, waiting to try again.
    Waiting,
    /// Nothing wrong, nothing to do (rare: right after a manual single try failed).
    Idle,
}

/// What the UI and tray show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Status {
    pub kind: StatusKind,
    /// Tries since the last success (0 when connected).
    pub attempt: u32,
    /// Seconds until the next try, when `kind` is `Waiting`.
    pub retry_in_s: Option<u64>,
    /// Why the last try failed, if it did.
    pub last_failure: Option<Outcome>,
}

impl Status {
    /// One plain-English line. A second line with advice comes from `hint`.
    pub fn text(&self) -> String {
        match self.kind {
            StatusKind::NoPhone => "No phone chosen".into(),
            StatusKind::Paused => "Paused".into(),
            StatusKind::Held => "Disconnected".into(),
            StatusKind::AutoOff => "Not connected".into(),
            StatusKind::Connecting => "Connecting\u{2026}".into(),
            StatusKind::Connected => "Connected".into(),
            StatusKind::Idle => "Not connected".into(),
            StatusKind::Waiting => match self.retry_in_s {
                Some(s) => format!("Not connected, trying again in {}", human_secs(s)),
                None => "Not connected, trying again soon".into(),
            },
        }
    }

    /// Without the countdown, for places that are not redrawn (tray tooltip, menu).
    pub fn text_short(&self) -> String {
        match self.kind {
            StatusKind::Waiting => "Not connected, will retry".into(),
            _ => self.text(),
        }
    }

    /// Advice for the person, or `None` when there is nothing to add.
    pub fn hint(&self) -> Option<&'static str> {
        match (self.kind, self.last_failure) {
            (StatusKind::NoPhone, _) => Some("Pick your phone above. It must be paired in Windows first."),
            (StatusKind::Paused, _) => Some("Turn off Pause connection to connect again."),
            (StatusKind::Held, _) => Some("Press Connect to use the phone again."),
            (StatusKind::Waiting | StatusKind::Idle, Some(Outcome::Denied)) => {
                Some("Windows refused the connection. Close any other Bluetooth receiver app, then it will retry.")
            }
            (StatusKind::Waiting | StatusKind::Idle, Some(Outcome::NotFound)) => {
                Some("Windows no longer has this phone paired. Pair it again in Windows Bluetooth settings.")
            }
            (StatusKind::Waiting | StatusKind::Idle, Some(Outcome::TimedOut)) => {
                Some("The phone did not answer. Check that its Bluetooth is on and it is close.")
            }
            (StatusKind::Waiting | StatusKind::Idle, Some(_)) => Some("Windows could not connect. It will retry."),
            _ => None,
        }
    }
}

fn human_secs(s: u64) -> String {
    if s < 90 {
        format!("{s} s")
    } else {
        format!("{} min", (s + 30) / 60)
    }
}

pub struct Controller {
    timing: Timing,
    cfg: AudioSettings,
    phase: Phase,
    attempt: u32,
    held: bool,
    /// When Disconnect closed a link that was open. The next Connect then makes the
    /// link as Reconnect does: closing and opening it at once can give the same
    /// silent sound back.
    closed_at: Option<Ms>,
    /// The user asked for a connection while auto-connect is off: one try, no retries.
    manual_once: bool,
    last_failure: Option<Outcome>,
    last_try_at: Option<Ms>,
    now: Ms,
}

impl Controller {
    pub fn new(timing: Timing) -> Self {
        Self {
            timing,
            cfg: AudioSettings { phone: None, auto_connect: false, paused: false },
            phase: Phase::Idle,
            attempt: 0,
            held: false,
            closed_at: None,
            manual_once: false,
            last_failure: None,
            last_try_at: None,
            now: 0,
        }
    }

    /// May we connect on our own right now?
    fn wanted(&self) -> bool {
        self.cfg.phone.is_some() && !self.cfg.paused && !self.held && (self.cfg.auto_connect || self.manual_once)
    }

    fn can_try(&self) -> bool {
        self.cfg.phone.is_some() && !self.cfg.paused
    }

    fn delay_for(&self, attempt: u32) -> Ms {
        // attempt 1 -> first_retry, 2 -> double, ... capped.
        let shift = attempt.saturating_sub(1).min(20);
        self.timing.first_retry_ms.saturating_mul(1u64 << shift).min(self.timing.max_retry_ms)
    }

    fn start_connect(&mut self, now: Ms, out: &mut Vec<Command>) {
        if let Some(p) = &self.cfg.phone {
            self.phase = Phase::Connecting;
            self.last_try_at = Some(now);
            out.push(Command::Connect(p.id.clone()));
        }
    }

    pub fn handle(&mut self, ev: AudioEvent, now: Ms) -> Vec<Command> {
        self.now = now;
        let mut out = Vec::new();
        match ev {
            AudioEvent::Settings(new) => self.on_settings(new, now, &mut out),
            AudioEvent::ConnectDone(res) => self.on_connect_done(res, now, &mut out),
            AudioEvent::Dropped => {
                if self.phase == Phase::Connected || self.phase == Phase::Connecting {
                    // Let the old object go now, so that the wait passes with
                    // nothing held and the next try starts from nothing.
                    out.push(Command::Disconnect);
                    self.phase = Phase::Idle;
                    self.manual_once = false;
                    if self.wanted() {
                        self.attempt = 1;
                        self.phase = Phase::Waiting { until: now + self.delay_for(1) };
                    }
                }
            }
            AudioEvent::Resumed => {
                // The old connection is gone after sleep; clean it up and start fresh.
                let was_active = matches!(self.phase, Phase::Connected | Phase::Connecting);
                if was_active {
                    out.push(Command::Disconnect);
                }
                self.phase = Phase::Idle;
                self.attempt = 0;
                self.last_failure = None;
                if self.wanted() {
                    self.phase = Phase::Waiting { until: now + self.timing.resume_settle_ms };
                }
            }
            AudioEvent::InRange => {
                let recent = self.last_try_at.is_some_and(|t| now.saturating_sub(t) < self.timing.min_gap_ms);
                if self.wanted() && !recent && matches!(self.phase, Phase::Idle | Phase::Waiting { .. }) {
                    // The slow-down is kept: Windows may report this often.
                    self.start_connect(now, &mut out);
                }
            }
            AudioEvent::ConnectNow => {
                self.held = false;
                if self.can_try() && matches!(self.phase, Phase::Idle | Phase::Waiting { .. }) {
                    self.manual_once = !self.cfg.auto_connect;
                    self.attempt = 0;
                    match self.closed_at.take() {
                        Some(closed) => {
                            out.push(Command::Detour);
                            self.last_try_at = Some(now);
                            let until = now.max(closed + RECONNECT_PAUSE_MS);
                            self.phase = Phase::Waiting { until };
                        }
                        None => self.start_connect(now, &mut out),
                    }
                }
            }
            AudioEvent::DisconnectNow => {
                if self.phase == Phase::Connected {
                    self.closed_at = Some(now);
                }
                if self.phase != Phase::Idle {
                    out.push(Command::Disconnect);
                }
                self.held = true;
                self.manual_once = false;
                self.phase = Phase::Idle;
                self.attempt = 0;
            }
            AudioEvent::Reconnect => {
                if self.can_try() && self.phase != Phase::Connecting {
                    if self.phase == Phase::Connected {
                        out.push(Command::Disconnect);
                        out.push(Command::Detour);
                    }
                    self.held = false;
                    self.manual_once = !self.cfg.auto_connect;
                    self.attempt = 0;
                    self.last_failure = None;
                    // Counts as a try, so "seen nearby" does not cut the pause short.
                    self.last_try_at = Some(now);
                    self.phase = Phase::Waiting { until: now + RECONNECT_PAUSE_MS };
                }
            }
            AudioEvent::Tick => {
                if let Phase::Waiting { until } = self.phase {
                    if now >= until {
                        if self.wanted() {
                            self.start_connect(now, &mut out);
                        } else {
                            self.phase = Phase::Idle;
                        }
                    }
                }
            }
        }
        out
    }

    fn on_settings(&mut self, new: AudioSettings, now: Ms, out: &mut Vec<Command>) {
        let phone_changed = new.phone != self.cfg.phone;
        let pause_changed = new.paused != self.cfg.paused;
        let auto_changed = new.auto_connect != self.cfg.auto_connect;
        if new == self.cfg {
            return;
        }
        self.cfg = new;
        if phone_changed || pause_changed || auto_changed {
            self.held = false;
        }
        if phone_changed {
            self.last_failure = None;
        }
        let active = matches!(self.phase, Phase::Connected | Phase::Connecting);
        if active && (phone_changed || self.cfg.paused) {
            out.push(Command::Disconnect);
            self.phase = Phase::Idle;
        }
        if !self.cfg.auto_connect {
            self.manual_once = false;
        }
        if matches!(self.phase, Phase::Waiting { .. }) && !self.wanted() {
            self.phase = Phase::Idle;
        }
        self.attempt = if phone_changed || pause_changed || auto_changed { 0 } else { self.attempt };
        if self.wanted() && matches!(self.phase, Phase::Idle | Phase::Waiting { .. }) {
            self.start_connect(now, out);
        }
    }

    fn on_connect_done(&mut self, res: Outcome, now: Ms, out: &mut Vec<Command>) {
        if self.phase != Phase::Connecting {
            // A stale answer (settings changed while we were trying): the backend has
            // been told to disconnect already. If it actually connected, undo it.
            if res == Outcome::Connected && !matches!(self.phase, Phase::Connected) && !self.wanted() {
                out.push(Command::Disconnect);
            }
            return;
        }
        if !self.can_try() || self.held {
            // We were told to stop while the try was running.
            if res == Outcome::Connected {
                out.push(Command::Disconnect);
            }
            self.phase = Phase::Idle;
            return;
        }
        match res {
            Outcome::Connected => {
                self.closed_at = None;
                self.phase = Phase::Connected;
                self.attempt = 0;
                self.last_failure = None;
                self.manual_once = false;
            }
            fail => {
                self.attempt += 1;
                self.last_failure = Some(fail);
                if self.cfg.auto_connect {
                    self.phase = Phase::Waiting { until: now + self.delay_for(self.attempt) };
                } else {
                    self.phase = Phase::Idle;
                    self.manual_once = false;
                }
            }
        }
    }

    /// When the controller next wants a `Tick`, if ever.
    pub fn next_wake(&self) -> Option<Ms> {
        match self.phase {
            Phase::Waiting { until } => Some(until),
            _ => None,
        }
    }

    pub fn status(&self) -> Status {
        let kind = if self.cfg.phone.is_none() {
            StatusKind::NoPhone
        } else if self.cfg.paused {
            StatusKind::Paused
        } else if self.phase == Phase::Connected {
            StatusKind::Connected
        } else if self.phase == Phase::Connecting {
            StatusKind::Connecting
        } else if self.held {
            StatusKind::Held
        } else if let Phase::Waiting { .. } = self.phase {
            StatusKind::Waiting
        } else if !self.cfg.auto_connect {
            StatusKind::AutoOff
        } else {
            StatusKind::Idle
        };
        let retry_in_s = match self.phase {
            Phase::Waiting { until } => Some(until.saturating_sub(self.now).div_ceil(1000)),
            _ => None,
        };
        let last_failure =
            if matches!(kind, StatusKind::Connected | StatusKind::Held | StatusKind::Paused | StatusKind::NoPhone) {
                None
            } else {
                self.last_failure
            };
        Status { kind, attempt: self.attempt, retry_in_s, last_failure }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PhoneRef;

    fn phone() -> Option<PhoneRef> {
        Some(PhoneRef { id: "p1".into(), name: "Phone".into() })
    }
    fn cfg(auto: bool, paused: bool) -> AudioSettings {
        AudioSettings { phone: phone(), auto_connect: auto, paused }
    }
    fn connect() -> Vec<Command> {
        vec![Command::Connect("p1".into())]
    }
    fn ctl() -> Controller {
        Controller::new(Timing::default())
    }
    /// Controller that has started with a phone and connected successfully at t=0.
    fn connected() -> Controller {
        let mut c = ctl();
        assert_eq!(c.handle(AudioEvent::Settings(cfg(true, false)), 0), connect());
        c.handle(AudioEvent::ConnectDone(Outcome::Connected), 100);
        assert_eq!(c.status().kind, StatusKind::Connected);
        c
    }

    #[test]
    fn no_phone_means_no_connecting() {
        let mut c = ctl();
        let cmds = c.handle(AudioEvent::Settings(AudioSettings::default()), 0);
        assert!(cmds.is_empty());
        assert_eq!(c.status().kind, StatusKind::NoPhone);
        assert!(c.handle(AudioEvent::InRange, 10).is_empty());
        assert!(c.handle(AudioEvent::ConnectNow, 20).is_empty());
        assert!(c.next_wake().is_none());
    }

    #[test]
    fn connects_at_startup_and_shows_connected() {
        let c = connected();
        assert_eq!(c.status().text(), "Connected");
        assert!(c.status().hint().is_none());
        assert!(c.next_wake().is_none());
    }

    #[test]
    fn retries_get_slower_each_time_and_stop_growing_at_the_cap() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        let mut now = 0;
        let mut waits = vec![];
        for _ in 0..10 {
            c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), now);
            let at = c.next_wake().unwrap();
            waits.push(at - now);
            now = at;
            assert_eq!(c.handle(AudioEvent::Tick, now), connect());
        }
        assert_eq!(waits, vec![2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 120_000, 120_000, 120_000, 120_000]);
    }

    #[test]
    fn tick_before_the_time_does_nothing() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 0);
        assert!(c.handle(AudioEvent::Tick, 1_999).is_empty());
        assert_eq!(c.handle(AudioEvent::Tick, 2_000), connect());
    }

    #[test]
    fn success_resets_the_slow_down() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 0);
        c.handle(AudioEvent::Tick, 2_000);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 2_000);
        c.handle(AudioEvent::Tick, 6_000);
        c.handle(AudioEvent::ConnectDone(Outcome::Connected), 6_000);
        assert_eq!(c.status().attempt, 0);
        c.handle(AudioEvent::Dropped, 100_000);
        assert_eq!(c.next_wake(), Some(102_000), "back to the short first wait");
    }

    #[test]
    fn drop_retries_by_itself() {
        let mut c = connected();
        // The old object is let go at once, so Windows has the wait to release it.
        assert_eq!(c.handle(AudioEvent::Dropped, 60_000), vec![Command::Disconnect]);
        assert_eq!(c.status().kind, StatusKind::Waiting);
        assert_eq!(c.status().retry_in_s, Some(2));
        assert_eq!(c.handle(AudioEvent::Tick, 62_000), connect());
    }

    #[test]
    fn in_range_tries_now_without_restarting_the_slow_down() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 0);
        c.handle(AudioEvent::Tick, 2_000);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 2_000);
        c.handle(AudioEvent::Tick, 6_000);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 6_000); // next wait 8 s
        assert_eq!(c.handle(AudioEvent::InRange, 50_000), connect());
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 51_000);
        assert_eq!(c.next_wake(), Some(67_000), "16 s: the slow-down went on");
    }

    #[test]
    fn frequent_in_range_reports_cannot_cause_frequent_tries() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 100);
        assert!(c.handle(AudioEvent::InRange, 6_000).is_empty());
        assert!(c.handle(AudioEvent::InRange, 29_000).is_empty());
        assert_eq!(c.handle(AudioEvent::InRange, 30_000), connect());
    }

    #[test]
    fn in_range_while_connected_or_connecting_does_nothing() {
        let mut c = connected();
        assert!(c.handle(AudioEvent::InRange, 50_000).is_empty());
        let mut c2 = ctl();
        c2.handle(AudioEvent::Settings(cfg(true, false)), 0);
        assert!(c2.handle(AudioEvent::InRange, 60_000).is_empty());
    }

    #[test]
    fn resume_cleans_up_then_waits_for_bluetooth_before_trying() {
        let mut c = connected();
        assert_eq!(c.handle(AudioEvent::Resumed, 1_000_000), vec![Command::Disconnect]);
        assert_eq!(c.next_wake(), Some(1_005_000));
        assert!(c.handle(AudioEvent::Tick, 1_003_000).is_empty());
        assert_eq!(c.handle(AudioEvent::Tick, 1_005_000), connect());
    }

    #[test]
    fn resume_while_paused_or_auto_off_stays_quiet() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, true)), 0);
        assert!(c.handle(AudioEvent::Resumed, 10).is_empty());
        assert!(c.next_wake().is_none());
        let mut d = ctl();
        d.handle(AudioEvent::Settings(cfg(false, false)), 0);
        assert!(d.handle(AudioEvent::Resumed, 10).is_empty());
        assert!(d.next_wake().is_none());
    }

    #[test]
    fn pausing_disconnects_and_stops_retries_unpausing_reconnects() {
        let mut c = connected();
        assert_eq!(c.handle(AudioEvent::Settings(cfg(true, true)), 1_000), vec![Command::Disconnect]);
        assert_eq!(c.status().kind, StatusKind::Paused);
        assert!(c.handle(AudioEvent::InRange, 20_000).is_empty());
        assert!(c.handle(AudioEvent::Resumed, 30_000).is_empty());
        assert_eq!(c.handle(AudioEvent::Settings(cfg(true, false)), 40_000), connect());
    }

    #[test]
    fn pausing_while_waiting_cancels_the_retry() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 0);
        c.handle(AudioEvent::Settings(cfg(true, true)), 1_000);
        assert!(c.next_wake().is_none());
        assert!(c.handle(AudioEvent::Tick, 99_000).is_empty());
    }

    #[test]
    fn pausing_during_a_try_undoes_a_late_success() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::Settings(cfg(true, true)), 500);
        // The try that started at t=0 now finishes.
        let cmds = c.handle(AudioEvent::ConnectDone(Outcome::Connected), 900);
        assert_eq!(c.status().kind, StatusKind::Paused);
        assert!(cmds.is_empty() || cmds == vec![Command::Disconnect]);
    }

    #[test]
    fn auto_connect_off_never_connects_by_itself_but_connect_now_tries_once() {
        let mut c = ctl();
        assert!(c.handle(AudioEvent::Settings(cfg(false, false)), 0).is_empty());
        assert_eq!(c.status().kind, StatusKind::AutoOff);
        assert!(c.handle(AudioEvent::InRange, 10_000).is_empty());
        assert_eq!(c.handle(AudioEvent::ConnectNow, 11_000), connect());
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 12_000);
        assert!(c.next_wake().is_none(), "one try, no retries");
        assert_eq!(c.status().kind, StatusKind::AutoOff);
        assert_eq!(c.handle(AudioEvent::ConnectNow, 13_000), connect());
        c.handle(AudioEvent::ConnectDone(Outcome::Connected), 14_000);
        assert_eq!(c.status().kind, StatusKind::Connected);
        c.handle(AudioEvent::Dropped, 20_000);
        assert!(c.next_wake().is_none(), "a manual connection is not re-made by itself");
    }

    #[test]
    fn disconnect_holds_until_connect_is_pressed() {
        let mut c = connected();
        assert_eq!(c.handle(AudioEvent::DisconnectNow, 1_000), vec![Command::Disconnect]);
        assert_eq!(c.status().kind, StatusKind::Held);
        assert!(c.handle(AudioEvent::InRange, 20_000).is_empty());
        assert!(c.handle(AudioEvent::Resumed, 30_000).is_empty());
        // Connect after that makes the link as Reconnect does: the other paired
        // device for a moment first.
        assert_eq!(c.handle(AudioEvent::ConnectNow, 40_000), vec![Command::Detour]);
        assert_eq!(c.handle(AudioEvent::Tick, 40_000), connect());
    }

    #[test]
    fn a_quick_connect_after_disconnect_still_leaves_the_link_closed_long_enough() {
        let mut c = connected();
        c.handle(AudioEvent::DisconnectNow, 50_000);
        assert_eq!(c.handle(AudioEvent::ConnectNow, 50_800), vec![Command::Detour]);
        assert_eq!(c.next_wake(), Some(60_000));
        assert!(c.handle(AudioEvent::InRange, 55_000).is_empty());
        assert_eq!(c.handle(AudioEvent::Tick, 60_000), connect());
        c.handle(AudioEvent::ConnectDone(Outcome::Connected), 61_000);
        assert_eq!(c.status().kind, StatusKind::Connected);
    }

    #[test]
    fn connect_without_an_open_link_before_it_tries_at_once() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(false, false)), 0);
        assert_eq!(c.handle(AudioEvent::ConnectNow, 1_000), connect());
        // Disconnect while still trying closed nothing that had worked.
        c.handle(AudioEvent::DisconnectNow, 2_000);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 3_000);
        assert_eq!(c.handle(AudioEvent::ConnectNow, 4_000), connect());
    }

    #[test]
    fn app_restart_clears_a_hold() {
        let mut c = connected();
        c.handle(AudioEvent::DisconnectNow, 1_000);
        let mut fresh = ctl();
        assert_eq!(fresh.handle(AudioEvent::Settings(cfg(true, false)), 0), connect());
    }

    #[test]
    fn choosing_another_phone_switches_over() {
        let mut c = connected();
        let mut other = cfg(true, false);
        other.phone = Some(PhoneRef { id: "p2".into(), name: "Other".into() });
        let cmds = c.handle(AudioEvent::Settings(other), 5_000);
        assert_eq!(cmds, vec![Command::Disconnect, Command::Connect("p2".into())]);
    }

    #[test]
    fn same_settings_again_do_nothing() {
        let mut c = connected();
        assert!(c.handle(AudioEvent::Settings(cfg(true, false)), 5_000).is_empty());
    }

    #[test]
    fn denied_explains_the_other_app_problem() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::Denied), 0);
        let st = c.status();
        assert_eq!(st.last_failure, Some(Outcome::Denied));
        assert!(st.hint().unwrap().contains("other Bluetooth receiver app"));
        assert_eq!(st.text(), "Not connected, trying again in 2 s");
    }

    #[test]
    fn not_paired_and_timeout_have_their_own_advice() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::NotFound), 0);
        assert!(c.status().hint().unwrap().contains("paired"));
        c.handle(AudioEvent::Tick, 2_000);
        c.handle(AudioEvent::ConnectDone(Outcome::TimedOut), 2_000);
        assert!(c.status().hint().unwrap().contains("Bluetooth is on"));
    }

    #[test]
    fn status_text_uses_minutes_for_long_waits() {
        let st = Status { kind: StatusKind::Waiting, attempt: 7, retry_in_s: Some(300), last_failure: None };
        assert_eq!(st.text(), "Not connected, trying again in 5 min");
    }

    #[test]
    fn a_new_phone_clears_the_old_failure_message() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        c.handle(AudioEvent::ConnectDone(Outcome::Denied), 0);
        let mut other = cfg(true, false);
        other.phone = Some(PhoneRef { id: "p2".into(), name: "B".into() });
        c.handle(AudioEvent::Settings(other), 1_000);
        assert_eq!(c.status().last_failure, None);
    }

    #[test]
    fn reconnect_closes_waits_a_moment_and_opens_again() {
        let mut c = connected();
        // The other paired device is opened for a moment in between: it is what has
        // brought silent sound back.
        assert_eq!(c.handle(AudioEvent::Reconnect, 50_000), vec![Command::Disconnect, Command::Detour]);
        assert_eq!(c.next_wake(), Some(60_000));
        // Nothing hurries it: the phone needs the time.
        assert!(c.handle(AudioEvent::InRange, 55_000).is_empty());
        assert_eq!(c.handle(AudioEvent::Tick, 60_000), connect());
        c.handle(AudioEvent::ConnectDone(Outcome::Connected), 61_000);
        assert_eq!(c.status().kind, StatusKind::Connected);
    }

    #[test]
    fn reconnect_respects_the_pause_switch_and_works_with_auto_connect_off() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, true)), 0);
        assert!(c.handle(AudioEvent::Reconnect, 1_000).is_empty());
        assert!(c.next_wake().is_none());

        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(false, false)), 0);
        assert!(c.handle(AudioEvent::Reconnect, 1_000).is_empty(), "nothing open to close");
        assert_eq!(c.handle(AudioEvent::Tick, 11_000), connect());
    }

    #[test]
    fn reconnect_while_a_try_is_running_changes_nothing() {
        let mut c = ctl();
        c.handle(AudioEvent::Settings(cfg(true, false)), 0);
        assert!(c.handle(AudioEvent::Reconnect, 10).is_empty());
        assert_eq!(c.status().kind, StatusKind::Connecting);
    }
}
