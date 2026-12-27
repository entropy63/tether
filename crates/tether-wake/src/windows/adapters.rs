//! The network cards of this computer.

use std::net::Ipv4Addr;

use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

use crate::packet::Card;

pub fn list() -> Vec<Card> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        // 64-bit units keep the records aligned.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: the buffer is at least `size` bytes.
        let code = unsafe { GetAdaptersAddresses(u32::from(AF_INET.0), flags, None, Some(first), &mut size) };
        if code == ERROR_SUCCESS.0 {
            // SAFETY: Windows filled a linked list inside `buffer`, which outlives
            // the walk.
            return unsafe { walk(first) };
        }
        if code != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
    }
    Vec::new()
}

/// # Safety
/// `next` must be the list `GetAdaptersAddresses` wrote, still in memory.
unsafe fn walk(mut next: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Card> {
    let mut out = Vec::new();
    while !next.is_null() {
        unsafe {
            let a = &*next;
            next = a.Next;
            let mut ipv4 = Vec::new();
            let mut address = a.FirstUnicastAddress;
            while !address.is_null() {
                let u = &*address;
                address = u.Next;
                let raw = u.Address.lpSockaddr;
                if !raw.is_null() && (*raw).sa_family == AF_INET {
                    let ip = (*raw.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
                    ipv4.push((Ipv4Addr::from(ip.to_ne_bytes()), u.OnLinkPrefixLength));
                }
            }
            let mac = (a.PhysicalAddressLength == 6).then(|| {
                let mut mac = [0; 6];
                mac.copy_from_slice(&a.PhysicalAddress[..6]);
                mac
            });
            let named = |text: windows::core::PWSTR| {
                !text.is_null() && text.to_string().is_ok_and(|s| s.starts_with("Tailscale"))
            };
            out.push(Card {
                mac,
                ipv4,
                up: a.OperStatus == IfOperStatusUp,
                tailscale: named(a.Description) || named(a.FriendlyName),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads. What the cards are is this computer's own business.
    #[test]
    fn the_loopback_card_is_there_and_never_a_source() {
        let cards = list();
        assert!(cards.iter().any(|c| c.ipv4.contains(&(Ipv4Addr::LOCALHOST, 8))));
        assert!(crate::packet::sources(&cards).iter().all(|s| !s.from.is_loopback()));
    }
}
