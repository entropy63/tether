//! The real network, and a pretend one for pictures and measuring.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::packet::{self, Card};
use crate::pc::Pc;
use crate::server::World;
use crate::{probe, values};

/// How long the PC has to take a connection.
const ANSWERS_WITHIN: Duration = Duration::from_secs(1);

pub struct Real {
    pc: Pc,
    start: Instant,
    cards: fn() -> Vec<Card>,
}

impl Real {
    pub fn new(pc: Pc, cards: fn() -> Vec<Card>) -> Real {
        Real { pc, start: Instant::now(), cards }
    }
}

impl World for Real {
    fn name(&self) -> &str {
        &self.pc.name
    }
    fn welcome(&self, from: Ipv4Addr) -> bool {
        values::is_tailscale(from)
    }
    fn now(&self) -> Duration {
        self.start.elapsed()
    }
    fn awake(&self) -> bool {
        probe::any_opens(&self.pc.doors(), ANSWERS_WITHIN)
    }
    fn send(&self) {
        packet::send(&packet::sources(&(self.cards)()), &packet::PORTS, &packet::magic(self.pc.mac));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    /// The PC is on.
    On,
    /// It sleeps, and is on a few seconds after the button.
    Wakes,
    /// It sleeps and never answers. The clock runs ten times as fast.
    Never,
}

impl Play {
    pub fn named(name: &str) -> Option<Play> {
        match name {
            "on" => Some(Play::On),
            "wakes" => Some(Play::Wakes),
            "never" => Some(Play::Never),
            _ => None,
        }
    }
}

/// No PC and no packets: only the page, on this computer.
pub struct Pretend {
    play: Play,
    start: Instant,
    /// Milliseconds at the first press, 0 before.
    pressed: AtomicU64,
}

impl Pretend {
    pub fn new(play: Play) -> Pretend {
        Pretend { play, start: Instant::now(), pressed: AtomicU64::new(0) }
    }
}

impl World for Pretend {
    fn name(&self) -> &str {
        "My-PC"
    }
    fn welcome(&self, from: Ipv4Addr) -> bool {
        from.is_loopback()
    }
    fn now(&self) -> Duration {
        self.start.elapsed() * if self.play == Play::Never { 10 } else { 1 }
    }
    fn awake(&self) -> bool {
        let pressed = self.pressed.load(Ordering::Relaxed);
        match self.play {
            Play::On => true,
            Play::Never => false,
            Play::Wakes => pressed != 0 && self.now() > Duration::from_millis(pressed) + Duration::from_secs(8),
        }
    }
    fn send(&self) {
        let now = (self.now().as_millis() as u64).max(1);
        let _ = self.pressed.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tailscale_may_ask() {
        let real = Real::new(crate::pc::pretend(), Vec::new);
        for (from, yes) in [("100.101.102.103", true), ("192.168.1.5", false), ("127.0.0.1", false), ("8.8.8.8", false)]
        {
            assert_eq!(real.welcome(from.parse().unwrap()), yes, "{from}");
        }
        let pretend = Pretend::new(Play::On);
        assert!(pretend.welcome(Ipv4Addr::LOCALHOST) && !pretend.welcome(Ipv4Addr::new(100, 101, 102, 103)));
        assert_eq!(Play::named("wakes"), Some(Play::Wakes));
        assert_eq!(Play::named("x"), None);
    }
}
