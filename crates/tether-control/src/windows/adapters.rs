//! The network cards, and whether Windows treats the network as public.

use std::net::Ipv4Addr;

use windows::core::GUID;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GetIfEntry2, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    IF_TYPE_ETHERNET_CSMACD, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::NetworkListManager::{
    INetworkListManager, NetworkListManager, NLM_NETWORK_CATEGORY_PRIVATE, NLM_NETWORK_CATEGORY_PUBLIC,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, COINIT_MULTITHREADED};

use super::com::Com;
use crate::net::{self, Adapter, Category};

pub struct Card {
    pub adapter: Adapter,
    /// Windows' id of the card, as the network list knows it.
    id: Option<GUID>,
}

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
            let mut row = MIB_IF_ROW2 { InterfaceLuid: a.Luid, ..Default::default() };
            // The first flag bit is "this is real hardware".
            let physical = GetIfEntry2(&mut row) == ERROR_SUCCESS && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            let id = a.AdapterName.to_string().ok().and_then(|s| GUID::try_from(s.trim_matches(['{', '}'])).ok());
            let named = |text: windows::core::PWSTR| {
                !text.is_null() && text.to_string().is_ok_and(|s| s.starts_with("Tailscale"))
            };
            out.push(Card {
                adapter: Adapter {
                    mac,
                    ipv4,
                    up: a.OperStatus == IfOperStatusUp,
                    physical,
                    ethernet: a.IfType == IF_TYPE_ETHERNET_CSMACD,
                    tailscale: named(a.Description) || named(a.FriendlyName),
                },
                id,
            });
        }
    }
    out
}

/// Whether Windows calls the home network "Public", which the firewall rule does
/// not cover. Only read, never changed; `false` when Windows will not say.
pub fn public_network() -> bool {
    let real: Vec<GUID> = list().into_iter().filter(|c| c.adapter.physical).filter_map(|c| c.id).collect();
    let _com = Com::new(COINIT_MULTITHREADED);
    let read = || -> windows::core::Result<Vec<(bool, Category)>> {
        // SAFETY: plain COM reads.
        unsafe {
            let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
            let connections = manager.GetNetworkConnections()?;
            let mut out = Vec::new();
            // Bounded, so a confused enumerator cannot loop for ever.
            for _ in 0..32 {
                let mut one = [None];
                let mut fetched = 0;
                connections.Next(&mut one, Some(&mut fetched))?;
                let Some(connection) = one[0].take() else { break };
                let category = match connection.GetNetwork()?.GetCategory()? {
                    NLM_NETWORK_CATEGORY_PUBLIC => Category::Public,
                    NLM_NETWORK_CATEGORY_PRIVATE => Category::Private,
                    _ => Category::Domain,
                };
                out.push((real.contains(&connection.GetAdapterId()?), category));
            }
            Ok(out)
        }
    };
    read().is_ok_and(|networks| net::only_public(&networks))
}
