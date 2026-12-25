//! The arithmetic behind the PC's readings, kept apart from the Windows calls so it
//! is tested on any system.

use std::time::Duration;

use tether_link::types::{DiskStats, GpuStats, Stats, Usage, MAX_DISKS, MAX_GPUS};

/// Longest name of a graphics card that is shown.
const MAX_NAME_CHARS: usize = 80;

/// Leave out what cannot be right.
pub fn tidy(stats: Stats) -> Stats {
    let percent = |p: Option<u8>| p.map(|p| p.min(100));
    let celsius = |t: Option<i16>| t.filter(|t| (1..=150).contains(t));
    let usage = |u: Option<Usage>| u.filter(|u| u.total > 0 && u.used <= u.total);
    let name = |n: String| {
        let n: String = n.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
        Some(n.trim().to_string()).filter(|n| !n.is_empty())
    };
    let gpus = stats.gpus.into_iter().filter_map(|g| {
        Some(GpuStats {
            name: name(g.name)?,
            percent: percent(g.percent),
            celsius: celsius(g.celsius),
            memory: usage(g.memory),
        })
    });
    let disks = stats.disks.into_iter().filter_map(|d| {
        Some(DiskStats { name: name(d.name)?, space: usage(d.space), active_percent: percent(d.active_percent), ..d })
    });
    Stats {
        cpu_percent: percent(stats.cpu_percent),
        cpu_mhz: stats.cpu_mhz.filter(|m| (100..=10_000).contains(m)),
        cpu_celsius: celsius(stats.cpu_celsius),
        memory: usage(stats.memory),
        gpu_name: stats.gpu_name.and_then(name),
        gpu_percent: percent(stats.gpu_percent),
        gpu_celsius: celsius(stats.gpu_celsius),
        disk: usage(stats.disk),
        disk_name: stats.disk_name,
        net_down: stats.net_down,
        net_up: stats.net_up,
        uptime_secs: stats.uptime_secs,
        gpus: gpus.take(MAX_GPUS).collect(),
        disks: disks.take(MAX_DISKS).collect(),
    }
}

/// Processor use between two readings of Windows' counters, where the time in the
/// kernel includes the idle time.
pub fn busy_percent(idle: u64, kernel: u64, user: u64) -> Option<u8> {
    let all = kernel.checked_add(user).filter(|all| *all > 0)?;
    let busy = all.saturating_sub(idle);
    Some((busy as f64 * 100.0 / all as f64).round() as u8)
}

/// Use of one graphics card, as Task Manager shows it: each engine is the sum over
/// all programs, and the card is as busy as its busiest engine.
///
/// `items` are Windows' "GPU Engine" counters, named such as
/// `pid_4_luid_0x00000000_0x0000C2A3_phys_0_eng_3_engtype_3D`; `luid` is the card's
/// (high, low) id.
pub fn gpu_percent<'a>(items: impl IntoIterator<Item = (&'a str, f64)>, luid: (u32, u32)) -> Option<u8> {
    let card = format!("_luid_0x{:08x}_0x{:08x}_", luid.0, luid.1);
    let mut engines = std::collections::HashMap::<String, f64>::new();
    for (name, value) in items {
        let name = name.to_ascii_lowercase();
        let Some(at) = name.find(&card) else { continue };
        if value.is_finite() && value >= 0.0 {
            *engines.entry(name[at + card.len()..].to_string()).or_default() += value;
        }
    }
    engines.values().copied().reduce(f64::max).map(|busiest| busiest.min(100.0).round() as u8)
}

/// One graphics card as Windows lists it.
pub struct Card {
    pub name: String,
    /// Windows' (high, low) id of the card.
    pub luid: (u32, u32),
    /// Memory of its own, and the most of the PC's memory it may borrow.
    pub dedicated: u64,
    pub shared: u64,
    pub celsius: Option<i16>,
    pub device: Device,
}

/// What tells one card from another.
pub struct Device {
    /// Maker, model, board and revision.
    pub ids: [u32; 4],
    /// Windows' bits for the kind of adapter, where it tells.
    pub kind: Option<u32>,
    /// Bus, device and function in the PC, where it tells.
    pub place: Option<(u32, u32, u32)>,
}

/// An adapter that draws nothing by itself: a virtual display (Parsec, a dock,
/// remote desktop) or one made of software. Windows may list it under the name of
/// the card that draws for it.
pub fn is_virtual(kind: Option<u32>) -> bool {
    const SOFTWARE: u32 = 1 << 2;
    const INDIRECT_DISPLAY: u32 = 1 << 6;
    kind.is_some_and(|bits| bits & (SOFTWARE | INDIRECT_DISPLAY) != 0)
}

/// With less memory of its own than this a card is part of the processor, and its
/// memory is mostly borrowed.
const OWN_MEMORY: u64 = 512 << 20;

/// One counter's value per name.
pub type Items = [(String, f64)];

/// The bytes a card's memory counter says, over all its parts. Names are such as
/// `luid_0x00000000_0x0000C2A3_phys_0`.
fn card_bytes(items: &Items, luid: (u32, u32)) -> Option<u64> {
    let card = format!("luid_0x{:08x}_0x{:08x}_", luid.0, luid.1);
    items
        .iter()
        .filter(|(name, value)| name.to_ascii_lowercase().contains(&card) && value.is_finite() && *value >= 0.0)
        .map(|(_, value)| *value as u64)
        .reduce(u64::saturating_add)
}

/// Every real graphics card once, in Windows' order, and which of them to show
/// where there is room for one. `engines`, `own` and `borrowed` are the counters for
/// how busy the cards are and how much memory of each kind is in use.
pub fn gpu_list(cards: &[Card], engines: &Items, own: &Items, borrowed: &Items) -> (Vec<GpuStats>, Option<usize>) {
    let read: Vec<(&Card, GpuStats)> = cards
        .iter()
        .filter(|card| !is_virtual(card.device.kind))
        .map(|card| {
            let used_own = card_bytes(own, card.luid);
            let (used, total) = if card.dedicated < OWN_MEMORY {
                let used = used_own.zip(card_bytes(borrowed, card.luid)).map(|(a, b)| a.saturating_add(b));
                (used, card.dedicated.saturating_add(card.shared))
            } else {
                (used_own, card.dedicated)
            };
            let stats = GpuStats {
                name: card.name.clone(),
                percent: gpu_percent(engines.iter().map(|(n, v)| (n.as_str(), *v)), card.luid),
                celsius: card.celsius,
                memory: used.filter(|_| total > 0).map(|used| Usage { used: used.min(total), total }),
            };
            (card, stats)
        })
        .collect();
    let counted = |g: &GpuStats| g.percent.is_some() || g.memory.is_some();
    let place = |card: &Card| card.device.place.filter(|p| *p != (0, 0, 0));
    let mut kept: Vec<(&Card, &GpuStats)> = Vec::new();
    for (card, stats) in &read {
        // Windows counts the memory of every real card, so one of a model that has
        // none while another has is that card listed again.
        if !counted(stats) && read.iter().any(|(c, g)| c.device.ids == card.device.ids && counted(g)) {
            continue;
        }
        // And two entries for one place in the PC are one card.
        match kept.iter_mut().find(|(c, _)| place(c).is_some() && place(c) == place(card)) {
            Some(same) if !counted(same.1) && counted(stats) => *same = (card, stats),
            Some(_) => {}
            None => kept.push((card, stats)),
        }
    }
    // The first of the best: with a reading, then with the most memory of its own.
    let main = (0..kept.len()).rev().max_by_key(|&i| {
        let (card, stats) = kept[i];
        (counted(stats), card.dedicated, stats.percent.is_some())
    });
    (kept.into_iter().map(|(_, stats)| stats.clone()).collect(), main)
}

/// Every disk with a letter, such as `C:`, with its space. `idle`, `read` and
/// `write` are Windows' counters per letter.
pub fn disk_list(drives: Vec<(String, Option<Usage>)>, idle: &Items, read: &Items, write: &Items) -> Vec<DiskStats> {
    let of = |items: &Items, name: &str| {
        items.iter().find(|(n, v)| n.eq_ignore_ascii_case(name) && v.is_finite() && *v >= 0.0).map(|(_, v)| *v)
    };
    drives
        .into_iter()
        .map(|(name, space)| DiskStats {
            active_percent: of(idle, &name).map(|idle| (100.0 - idle).clamp(0.0, 100.0).round() as u8),
            read: of(read, &name).map(|bytes| bytes.round() as u64),
            write: of(write, &name).map(|bytes| bytes.round() as u64),
            name,
            space,
        })
        .collect()
}

/// Bytes moved by one network card since it started.
#[derive(Clone, Copy)]
pub struct Traffic {
    pub card: u64,
    pub received: u64,
    pub sent: u64,
}

/// Bytes a second (down, up) over all cards present in both readings.
pub fn net_rate(before: &[Traffic], after: &[Traffic], between: Duration) -> Option<(u64, u64)> {
    let secs = between.as_secs_f64();
    if secs <= 0.0 {
        return None;
    }
    let mut total = None;
    for now in after {
        let Some(then) = before.iter().find(|t| t.card == now.card) else { continue };
        let (down, up) = total.unwrap_or((0u64, 0u64));
        // A counter that went back was reset: that card counts as nothing.
        total = Some((
            down.saturating_add(now.received.saturating_sub(then.received)),
            up.saturating_add(now.sent.saturating_sub(then.sent)),
        ));
    }
    total.map(|(down, up)| ((down as f64 / secs).round() as u64, (up as f64 / secs).round() as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonsense_is_left_out() {
        let odd = Stats {
            cpu_percent: Some(140),
            cpu_mhz: Some(0),
            cpu_celsius: Some(-273),
            memory: Some(Usage { used: 9, total: 8 }),
            gpu_name: Some("  \u{0}  ".into()),
            gpu_percent: Some(255),
            gpu_celsius: Some(900),
            disk: Some(Usage { used: 0, total: 0 }),
            ..Stats::default()
        };
        let tidied = tidy(odd);
        assert_eq!((tidied.cpu_percent, tidied.gpu_percent), (Some(100), Some(100)));
        assert_eq!((tidied.cpu_mhz, tidied.cpu_celsius, tidied.gpu_celsius), (None, None, None));
        assert_eq!((tidied.memory, tidied.disk, tidied.gpu_name), (None, None, None));
        let long = Stats { gpu_name: Some("x".repeat(500)), ..Stats::default() };
        assert_eq!(tidy(long).gpu_name.unwrap().len(), MAX_NAME_CHARS);
    }

    #[test]
    fn processor_use() {
        assert_eq!(busy_percent(750, 800, 200), Some(25));
        assert_eq!(busy_percent(1000, 1000, 0), Some(0));
        assert_eq!(busy_percent(0, 0, 0), None);
    }

    #[test]
    fn the_busiest_engine_of_the_chosen_card() {
        let items = [
            ("pid_1_luid_0x00000000_0x0000C2A3_phys_0_eng_0_engtype_3D", 30.0),
            ("pid_2_luid_0x00000000_0x0000C2A3_phys_0_eng_0_engtype_3D", 11.4),
            ("pid_2_luid_0x00000000_0x0000C2A3_phys_0_eng_1_engtype_Copy", 35.0),
            ("pid_9_luid_0x00000000_0x0000FFFF_phys_0_eng_0_engtype_3D", 99.0),
            ("nonsense", 70.0),
        ];
        assert_eq!(gpu_percent(items, (0, 0xC2A3)), Some(41));
        assert_eq!(gpu_percent(items, (0, 0xFFFF)), Some(99));
        assert_eq!(gpu_percent(items, (0, 1)), None, "no counter for the card");
        assert_eq!(gpu_percent([(items[0].0, 80.0), (items[1].0, 80.0)], (0, 0xC2A3)), Some(100));
    }

    const GIB: u64 = 1 << 30;

    /// A real card: its own place in the PC, one model for each name.
    fn card(name: &str, low: u32, dedicated: u64, celsius: Option<i16>) -> Card {
        let ids = [0x1002, name.bytes().map(u32::from).sum(), 0, 0];
        let device = Device { ids, kind: Some(0b1011), place: Some((low, 0, 0)) };
        Card { name: name.into(), luid: (0, low), dedicated, shared: 8 * GIB, celsius, device }
    }

    fn memory_of(cards: &[u32]) -> Vec<(String, f64)> {
        cards.iter().map(|low| (format!("luid_0x00000000_0x{low:08x}_phys_0"), GIB as f64)).collect()
    }

    fn names(list: &[GpuStats]) -> Vec<&str> {
        list.iter().map(|g| g.name.as_str()).collect()
    }

    /// The laptop of 25 December: Parsec's display adapter shows up under the real
    /// card's name and ids, with no place in the PC and no counters.
    #[test]
    fn a_virtual_display_adapter_is_not_a_second_card() {
        let real = card("AMD Radeon(TM) Graphics", 0xA, 2 * GIB, Some(48));
        let mut ghost = card("AMD Radeon(TM) Graphics", 0xB, 2 * GIB, Some(48));
        // Render and indirect display.
        ghost.device.kind = Some(0b100_0011);
        ghost.device.place = Some((0, 0, 0));
        let engines = items(&[("pid_1_luid_0x00000000_0x0000000A_phys_0_eng_0_engtype_3D", 44.0)]);
        let cards = [real, ghost];
        let (list, main) = gpu_list(&cards, &engines, &memory_of(&[0xA]), &[]);
        assert_eq!(names(&list), ["AMD Radeon(TM) Graphics"]);
        assert_eq!(main.map(|i| list[i].percent), Some(Some(44)));

        // Should Windows not say what kind it is: it still has no counters where its
        // twin has.
        let mut cards = cards;
        cards[1].device.kind = None;
        let (list, main) = gpu_list(&cards, &engines, &memory_of(&[0xA]), &[]);
        assert_eq!((list.len(), main.map(|i| list[i].percent)), (1, Some(Some(44))));
        // In either order.
        cards.swap(0, 1);
        let (list, main) = gpu_list(&cards, &engines, &memory_of(&[0xA]), &[]);
        assert_eq!((list.len(), main.map(|i| list[i].percent)), (1, Some(Some(44))));
    }

    #[test]
    fn two_cards_of_the_same_model_are_both_shown() {
        let cards = [card("GeForce", 0xA, 8 * GIB, None), card("GeForce", 0xB, 8 * GIB, None)];
        // The second sits idle: no program uses it, but it has its memory.
        let engines = items(&[("pid_1_luid_0x00000000_0x0000000B_phys_0_eng_0_engtype_3D", 7.0)]);
        let (list, main) = gpu_list(&cards, &engines, &memory_of(&[0xA, 0xB]), &[]);
        assert_eq!(list.len(), 2);
        // The one card to show is one that has a reading.
        assert_eq!(main, Some(1));
        // Without any counters there is nothing to tell them apart, and both stay.
        assert_eq!(gpu_list(&cards, &[], &[], &[]).0.len(), 2);
    }

    #[test]
    fn one_place_in_the_pc_is_one_card() {
        let mut cards = [card("Radeon", 0xA, 8 * GIB, None), card("Radeon", 0xB, 8 * GIB, None)];
        cards[1].device.place = cards[0].device.place;
        assert_eq!(gpu_list(&cards, &[], &memory_of(&[0xA, 0xB]), &[]).0.len(), 1);
    }

    fn items(list: &[(&str, f64)]) -> Vec<(String, f64)> {
        list.iter().map(|(n, v)| (n.to_string(), *v)).collect()
    }

    #[test]
    fn no_card_one_card_and_several() {
        assert_eq!(gpu_list(&[], &[], &[], &[]), (Vec::new(), None));

        let one = [card("GeForce", 0xA, 8 * GIB, Some(51))];
        let engines = items(&[("pid_1_luid_0x00000000_0x0000000A_phys_0_eng_0_engtype_3D", 40.0)]);
        let own = items(&[("luid_0x00000000_0x0000000A_phys_0", GIB as f64)]);
        let (list, main) = gpu_list(&one, &engines, &own, &[]);
        assert_eq!((list.len(), main), (1, Some(0)));
        assert_eq!((list[0].percent, list[0].celsius), (Some(40), Some(51)));
        assert_eq!(list[0].memory, Some(Usage { used: GIB, total: 8 * GIB }));

        // A card in the processor counts what it borrows; one with no counters says nothing.
        let two =
            [card("Radeon", 0xA, 8 * GIB, None), card("Intel", 0xB, 128 << 20, None), card("Other", 0xC, 0, None)];
        let own = items(&[("luid_0x00000000_0x0000000B_phys_0", (64 << 20) as f64)]);
        let borrowed = items(&[("luid_0x00000000_0x0000000B_phys_0", GIB as f64)]);
        let (list, main) = gpu_list(&two, &[], &own, &borrowed);
        assert_eq!(names(&list), ["Radeon", "Intel", "Other"]);
        // The card with a reading, though another has more memory of its own.
        assert_eq!(main, Some(1));
        assert_eq!((list[0].percent, list[0].memory), (None, None));
        assert_eq!(list[1].memory, Some(Usage { used: GIB + (64 << 20), total: 8 * GIB + (128 << 20) }));
        assert_eq!(list[2].memory, None);
    }

    #[test]
    fn no_disk_one_disk_and_several() {
        assert_eq!(disk_list(Vec::new(), &[], &[], &[]), []);

        let space = Some(Usage { used: 1, total: 2 });
        let drives = vec![("C:".to_string(), space), ("D:".to_string(), None)];
        let idle = items(&[("_Total", 50.0), ("C:", 75.4), ("HarddiskVolume3", 0.0)]);
        let read = items(&[("C:", 1024.4)]);
        let write = items(&[("C:", 0.0)]);
        let list = disk_list(drives, &idle, &read, &write);
        assert_eq!(
            list[0],
            DiskStats { name: "C:".into(), space, active_percent: Some(25), read: Some(1024), write: Some(0) }
        );
        assert_eq!(list[1], DiskStats { name: "D:".into(), ..DiskStats::default() });
        assert_eq!(disk_list(vec![("C:".into(), None)], &idle, &[], &[]).len(), 1);
    }

    #[test]
    fn network_rates() {
        let card = |card, received, sent| Traffic { card, received, sent };
        let before = [card(1, 1_000, 500), card(2, 9_000, 9_000)];
        let after = [card(1, 2_000, 600), card(2, 100, 9_100), card(3, 1 << 40, 1 << 40)];
        assert_eq!(net_rate(&before, &after, Duration::from_millis(500)), Some((2_000, 400)));
        assert_eq!(net_rate(&[], &after, Duration::from_millis(500)), None);
        assert_eq!(net_rate(&before, &after, Duration::ZERO), None);
    }
}
