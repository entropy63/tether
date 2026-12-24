//! Keyboard rules, free of Windows calls: which shortcuts are allowed and which
//! keys to send for a paste.

use tether_core::Shortcut;

const VK_C: u32 = 0x43;
const VK_V: u16 = 0x56;
const VK_X: u32 = 0x58;
const VK_LSHIFT: u16 = 0xa0;
const VK_RSHIFT: u16 = 0xa1;
const VK_LCONTROL: u16 = 0xa2;
const VK_LMENU: u16 = 0xa4;
const VK_RMENU: u16 = 0xa5;
const VK_LWIN: u16 = 0x5b;
const VK_RWIN: u16 = 0x5c;
/// A key that means nothing. Sent so that letting go of Win or Alt is not taken as a
/// lone tap (which would open the Start menu or a window's menu bar).
pub const VK_NOTHING: u16 = 0xe8;

/// Keys that would change what Ctrl+V means if still held.
pub const HELD_MATTERS: [u16; 6] = [VK_LWIN, VK_RWIN, VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT];

/// The modifier bits `RegisterHotKey` takes, for a shortcut that may be used.
pub fn hotkey_modifiers(s: &Shortcut) -> Result<u32, &'static str> {
    if s.key == 0 || s.key > 0xfe {
        return Err("Press a letter, digit or F-key together with Win, Ctrl or Alt");
    }
    if !(s.win || s.ctrl || s.alt) {
        return Err("The shortcut needs Win, Ctrl or Alt");
    }
    let only_ctrl = s.ctrl && !s.win && !s.alt && !s.shift;
    if only_ctrl && (s.key == VK_C || s.key == u32::from(VK_V) || s.key == VK_X) {
        return Err("That shortcut is needed for copy and paste");
    }
    let bit = |on: bool, value: u32| if on { value } else { 0 };
    Ok(bit(s.alt, 1) | bit(s.ctrl, 2) | bit(s.shift, 4) | bit(s.win, 8))
}

/// The key presses (`true` = release) that paste, given which of `HELD_MATTERS` are
/// down. Ctrl goes down before anything is released.
pub fn paste_keys(held: &[u16]) -> Vec<(u16, bool)> {
    let mut out = vec![(VK_LCONTROL, false)];
    if !held.is_empty() {
        out.push((VK_NOTHING, false));
        out.push((VK_NOTHING, true));
        out.extend(held.iter().map(|&k| (k, true)));
    }
    out.extend([(VK_V, false), (VK_V, true), (VK_LCONTROL, true)]);
    out
}

/// Keys on the extended part of the keyboard, which must be marked as such.
pub fn is_extended(vk: u16) -> bool {
    matches!(vk, VK_LWIN | VK_RWIN | VK_RMENU)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcut_is_win_alt() {
        assert_eq!(hotkey_modifiers(&Shortcut::default()), Ok(1 | 8));
    }

    #[test]
    fn shortcuts_need_a_real_key_and_a_modifier() {
        let s = |ctrl, shift, key| Shortcut { win: false, ctrl, alt: false, shift, key };
        assert!(hotkey_modifiers(&s(false, true, 0x56)).is_err());
        assert!(hotkey_modifiers(&s(true, false, 0)).is_err());
        assert!(hotkey_modifiers(&s(true, false, 0x156)).is_err());
        for key in [0x43, 0x56, 0x58] {
            assert!(hotkey_modifiers(&s(true, false, key)).is_err());
            assert_eq!(hotkey_modifiers(&s(true, true, key)), Ok(2 | 4));
        }
        assert_eq!(hotkey_modifiers(&s(true, false, 0x70)), Ok(2));
    }

    #[test]
    fn plain_paste_is_ctrl_v() {
        assert_eq!(paste_keys(&[]), vec![(0xa2, false), (0x56, false), (0x56, true), (0xa2, true)]);
    }

    #[test]
    fn held_keys_are_released_after_ctrl_is_down() {
        let keys = paste_keys(&[VK_LWIN, VK_LMENU]);
        assert_eq!(
            keys,
            vec![
                (VK_LCONTROL, false),
                (VK_NOTHING, false),
                (VK_NOTHING, true),
                (VK_LWIN, true),
                (VK_LMENU, true),
                (VK_V, false),
                (VK_V, true),
                (VK_LCONTROL, true)
            ]
        );
        assert!(is_extended(VK_LWIN) && !is_extended(VK_LMENU));
    }
}
