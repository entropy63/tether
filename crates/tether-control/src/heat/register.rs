//! What the one register that is read says, and on which processors.
//!
//! The numbers are facts of the hardware, as AMD's documents and Linux' `k10temp` have them.

/// `THM_TCON_CUR_TMP`, the temperature the processor controls itself by (Tctl), on AMD's
/// internal bus. The only address that Tether ever has read.
pub const ADDRESS: u64 = 0x0005_9800;

/// Eighths of a degree are in the bits from here up.
const SHIFT: u32 = 21;
/// Either of these: the scale begins at -49 degrees.
const LOW_RANGE: u32 = 1 << 19;
const LOW_SELECT: u32 = 0b11 << 16;
const LOW_BY: i32 = 49_000;

/// On these Tctl is higher than the processor is (Tdie), by so many degrees.
const TOO_HIGH: [(&str, i32); 6] = [
    ("Ryzen 5 1600X", 20),
    ("Ryzen 7 1700X", 20),
    ("Ryzen 7 1800X", 20),
    ("Ryzen 7 2700X", 10),
    ("Ryzen Threadripper 19", 27),
    ("Ryzen Threadripper 29", 27),
];

/// Outside of this it is no temperature of a processor that runs: they turn themselves off
/// before the upper end.
const SENSE: std::ops::RangeInclusive<i32> = 1..=115;

/// The temperature of the processor itself in whole degrees. `None`: the number makes no sense.
pub fn celsius(raw: u64, processor: &str) -> Option<u8> {
    let raw = u32::try_from(raw).ok()?;
    let low = raw & LOW_RANGE != 0 || raw & LOW_SELECT == LOW_SELECT;
    let tctl = (raw >> SHIFT) as i32 * 125 - if low { LOW_BY } else { 0 };
    let above = TOO_HIGH.iter().find(|(name, _)| processor.contains(name)).map_or(0, |(_, by)| by * 1000);
    let degrees = (tctl - above + 500).div_euclid(1000);
    SENSE.contains(&degrees).then_some(degrees as u8)
}

/// Which processor this is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cpu {
    pub vendor: String,
    pub family: u32,
    pub name: String,
}

impl Cpu {
    /// This PC's. `None`: not a kind that can say so.
    #[cfg(target_arch = "x86_64")]
    pub fn this() -> Option<Cpu> {
        use std::arch::x86_64::__cpuid;
        let text = |words: &[u32]| {
            let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).take_while(|b| *b != 0).collect();
            String::from_utf8_lossy(&bytes).trim().to_string()
        };
        let first = __cpuid(0);
        let name = if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
            let words: Vec<u32> = (0x8000_0002u32..=0x8000_0004)
                .map(__cpuid)
                .flat_map(|leaf| [leaf.eax, leaf.ebx, leaf.ecx, leaf.edx])
                .collect();
            text(&words)
        } else {
            String::new()
        };
        Some(Cpu { vendor: text(&[first.ebx, first.edx, first.ecx]), family: family(__cpuid(1).eax), name })
    }

    #[cfg(not(target_arch = "x86_64"))]
    pub fn this() -> Option<Cpu> {
        None
    }

    /// AMD's Zen in all its generations: the families that the module takes.
    pub fn is_zen(&self) -> bool {
        self.vendor == "AuthenticAMD" && (0x17..=0x1a).contains(&self.family)
    }
}

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
fn family(signature: u32) -> u32 {
    let base = signature >> 8 & 0xf;
    base + if base == 0xf { signature >> 20 & 0xff } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const X3D: &str = "AMD Ryzen 7 7800X3D 8-Core Processor";

    /// So many eighths of a degree, with these bits below.
    fn raw(eighths: u32, bits: u32) -> u64 {
        u64::from(eighths << 21 | bits)
    }

    #[test]
    fn eighths_of_a_degree_from_zero_or_from_49_below() {
        assert_eq!(celsius(raw(70 * 8, 0), X3D), Some(70));
        // The range bit, and both bits of the other field; what else is there means nothing.
        assert_eq!(celsius(raw((74 + 49) * 8 + 4, 1 << 19), X3D), Some(75), "74.5 is shown as 75");
        assert_eq!(celsius(raw((69 + 49) * 8, 0b11 << 16), X3D), Some(69));
        assert_eq!(celsius(raw(70 * 8, 0b01 << 16), X3D), Some(70));
        assert_eq!(celsius(raw(70 * 8, 0b10 << 16 | 0xffff), X3D), Some(70));
        assert_eq!(celsius(raw(70 * 8 + 3, 0), X3D), Some(70));
        assert_eq!(celsius(raw(70 * 8 + 4, 0), X3D), Some(71));
    }

    #[test]
    fn first_processors_that_say_too_much_are_corrected() {
        for (name, shown) in [
            ("AMD Ryzen 5 1600X Six-Core Processor", 50),
            ("AMD Ryzen 7 1700X Eight-Core Processor", 50),
            ("AMD Ryzen 7 1800X Eight-Core Processor", 50),
            ("AMD Ryzen 7 2700X Eight-Core Processor", 60),
            ("AMD Ryzen Threadripper 1950X 16-Core Processor", 43),
            ("AMD Ryzen Threadripper 2990WX 32-Core Processor", 43),
            ("AMD Ryzen 7 1700 Eight-Core Processor", 70),
            ("AMD Ryzen 5 2600X Six-Core Processor", 70),
            ("AMD Ryzen Threadripper 3970X 32-Core Processor", 70),
            (X3D, 70),
            ("", 70),
        ] {
            assert_eq!(celsius(raw(70 * 8, 0), name), Some(shown), "{name}");
        }
    }

    #[test]
    fn what_no_processor_has_is_no_temperature() {
        for bad in [0, u64::from(u32::MAX), u64::MAX, 1 << 32 | raw(70 * 8, 0), raw(20 * 8, 1 << 19), raw(116 * 8, 0)] {
            assert_eq!(celsius(bad, X3D), None, "{bad:#x}");
        }
        assert_eq!(celsius(raw(10 * 8, 0), "AMD Ryzen 7 1800X"), None);
        assert_eq!((celsius(raw(8, 0), X3D), celsius(raw(115 * 8, 0), X3D)), (Some(1), Some(115)));
        // Never 0: that is the reader's word for "none".
        assert!((0..=u32::MAX).step_by(0x1_0001).all(|n| celsius(n.into(), X3D) != Some(0)));
    }

    #[test]
    fn only_zen_is_asked() {
        // The signatures of a 1800X, 3700X, 5800X, 7800X3D, 9950X, and of older and other ones.
        let sums = [0x0080_0f11, 0x0087_0f10, 0x00a2_0f10, 0x00a6_0f12, 0x00b4_0f40, 0x0060_0f20, 0x000b_0671];
        assert_eq!(sums.map(family), [0x17, 0x17, 0x19, 0x19, 0x1a, 0x15, 6]);
        let is = |vendor: &str, family| Cpu { vendor: vendor.into(), family, name: String::new() }.is_zen();
        assert!((0x17..=0x1a).all(|f| is("AuthenticAMD", f)));
        assert!(!is("AuthenticAMD", 0x16) && !is("AuthenticAMD", 0x1b));
        assert!(!is("GenuineIntel", 0x19) && !is("HygonGenuine", 0x18) && !is("", 0));
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn this_processor_says_what_it_is() {
        let cpu = Cpu::this().unwrap();
        assert!(cpu.vendor.len() == 12 && cpu.family >= 6 && !cpu.name.is_empty(), "{cpu:?}");
    }
}
