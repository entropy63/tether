//! The lights, through SignalRGB's link handler (the free version refuses its API).
//!
//! The only things that ever go into a link are the fixed "off" link and the effect
//! and color typed on this PC, checked here and percent-encoded. Nothing from the
//! phone gets in.

use serde::{Deserialize, Serialize};

const START: &str = "signalrgb://effect/apply/";
/// SignalRGB's documented switch that keeps it from coming to the front when a
/// link is opened ("Game/App Integrations" in its developer pages). Without it the
/// window shows up. Every link ends with it.
const SILENT: &str = "-silentlaunch-";
/// Solid black.
pub const OFF_LINK: &str = "signalrgb://effect/apply/Solid%20Color?color=%23000000&-silentlaunch-";
pub const MAX_EFFECT_CHARS: usize = 80;

/// What "lights on" applies.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LightsSetting {
    pub effect: String,
    /// `#RRGGBB`, or empty to leave the effect's own colors.
    pub color: String,
}

impl Default for LightsSetting {
    fn default() -> Self {
        Self { effect: "Solid Color".into(), color: "#F6000F".into() }
    }
}

impl LightsSetting {
    /// The checked setting, or what to tell the person.
    pub fn new(effect: &str, color: &str) -> Result<Self, &'static str> {
        if effect.chars().any(char::is_control) {
            return Err("The effect name has characters that cannot be used.");
        }
        let effect = effect.trim();
        if effect.is_empty() {
            return Err("Type the name of an effect.");
        }
        if effect.chars().count() > MAX_EFFECT_CHARS {
            return Err("The effect name is too long (80 characters at most).");
        }
        let color = color.trim();
        let hex = color.strip_prefix('#').is_some_and(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()));
        if !color.is_empty() && !hex {
            return Err("Write the color as # and six digits, such as #F6000F, or leave it empty.");
        }
        Ok(Self { effect: effect.to_string(), color: color.to_ascii_uppercase() })
    }

    /// The link that turns the lights on.
    pub fn on_link(&self) -> String {
        let mut link = format!("{START}{}", encode(&self.effect));
        if let Some(color) = self.color.strip_prefix('#') {
            link.push_str("?color=%23");
            link.push_str(&encode(color));
            link.push('&');
        } else {
            link.push('?');
        }
        link.push_str(SILENT);
        link
    }
}

/// True for a link this module could have made: one more guard before Windows opens it.
pub fn is_lights_link(link: &str) -> bool {
    link.strip_prefix(START)
        .and_then(|rest| rest.strip_suffix(SILENT))
        .filter(|rest| rest.ends_with(['?', '&']))
        .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~%?=&".contains(&b)))
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_links_are_exactly_the_tested_ones() {
        assert_eq!(OFF_LINK, "signalrgb://effect/apply/Solid%20Color?color=%23000000&-silentlaunch-");
        assert_eq!(
            LightsSetting::default().on_link(),
            "signalrgb://effect/apply/Solid%20Color?color=%23F6000F&-silentlaunch-"
        );
        let no_color = LightsSetting::new("Rainbow Wave", "").unwrap();
        assert_eq!(no_color.on_link(), "signalrgb://effect/apply/Rainbow%20Wave?-silentlaunch-");
    }

    #[test]
    fn a_link_that_would_open_the_window_is_refused() {
        assert!(!is_lights_link("signalrgb://effect/apply/Solid%20Color?color=%23000000"));
        assert!(!is_lights_link("signalrgb://effect/apply/Rainbow%20Wave"));
        assert!(!is_lights_link("signalrgb://effect/apply/x-silentlaunch-"));
    }

    #[test]
    fn a_name_cannot_change_the_shape_of_the_link() {
        let odd = LightsSetting::new("a/b?c=d&e#f%\"é", "#000000").unwrap().on_link();
        assert_eq!(odd, "signalrgb://effect/apply/a%2Fb%3Fc%3Dd%26e%23f%25%22%C3%A9?color=%23000000&-silentlaunch-");
        assert!(is_lights_link(&odd));
        assert!(is_lights_link(OFF_LINK));
        assert!(!is_lights_link("https://example.com"));
        assert!(!is_lights_link("signalrgb://effect/apply/a b?-silentlaunch-"));
        assert!(!is_lights_link("signalrgb://effect/apply/a\" --x?-silentlaunch-"));
    }

    #[test]
    fn bad_settings_are_refused() {
        for (effect, color) in [
            ("", "#000000"),
            ("  ", ""),
            ("a\nb", ""),
            ("Solid Color\0", ""),
            ("x", "red"),
            ("x", "#12345"),
            ("x", "#1234567"),
            ("x", "123456"),
            ("x", "#gggggg"),
        ] {
            assert!(LightsSetting::new(effect, color).is_err(), "{effect:?} {color:?}");
        }
        assert!(LightsSetting::new(&"x".repeat(81), "").is_err());
        assert!(LightsSetting::new(&"é".repeat(80), "").is_ok());
        assert_eq!(LightsSetting::new(" x ", " #abcdef ").unwrap().color, "#ABCDEF");
    }
}
