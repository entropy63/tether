//! The one PC this program can wake, set when it was built. Tests use made-up values.

use std::marker::PhantomData;
use std::net::{Ipv4Addr, SocketAddr};

use crate::values;

#[cfg(not(test))]
const fn or_empty(value: Option<&'static str>) -> &'static str {
    match value {
        Some(v) => v,
        None => "",
    }
}

#[cfg(not(test))]
mod given {
    use super::or_empty;
    pub const NAME: &str = or_empty(option_env!("TETHER_WAKE_NAME"));
    pub const MAC: &str = or_empty(option_env!("TETHER_WAKE_MAC"));
    pub const LAN: &str = or_empty(option_env!("TETHER_WAKE_LAN"));
    pub const AWAY: &str = or_empty(option_env!("TETHER_WAKE_AWAY"));
    pub const PORT: &str = or_empty(option_env!("TETHER_WAKE_PORT"));
}

#[cfg(test)]
mod given {
    pub const NAME: &str = "My-PC";
    pub const MAC: &str = "02:00:00:00:00:01";
    pub const LAN: &str = "192.168.1.10";
    pub const AWAY: &str = "100.101.102.103";
    pub const PORT: &str = "47820";
}

pub use given::NAME;

struct Given<T>(PhantomData<T>);

impl<T> Given<T> {
    const ALL: () = assert!(
        !NAME.is_empty() && !given::MAC.is_empty(),
        "tether-wake needs to know which PC to wake: set TETHER_WAKE_NAME, TETHER_WAKE_MAC, TETHER_WAKE_LAN, \
         TETHER_WAKE_AWAY and TETHER_WAKE_PORT before building (see ci/build-wake.sh)"
    );
}

/// Stops a real build that has no values. Generic, so that `cargo check` and the
/// tests, which make no program, get by without them.
pub fn needed<T>() {
    let () = Given::<T>::ALL;
}

/// `build.rs` has checked the form, so the fallbacks are never used.
pub fn mac() -> [u8; 6] {
    values::parse_mac(given::MAC).unwrap_or_default()
}

/// Where Tether answers when the PC is on: at home and over Tailscale.
pub fn doors() -> Vec<SocketAddr> {
    let port = given::PORT.parse().unwrap_or(0);
    [given::LAN, given::AWAY].iter().filter_map(|a| Some((a.parse::<Ipv4Addr>().ok()?, port).into())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_never_know_the_real_pc() {
        needed::<()>();
        assert_eq!(NAME, "My-PC");
        assert_eq!(mac(), [2, 0, 0, 0, 0, 1]);
        assert_eq!(doors(), ["192.168.1.10:47820".parse().unwrap(), "100.101.102.103:47820".parse().unwrap()]);
    }
}
