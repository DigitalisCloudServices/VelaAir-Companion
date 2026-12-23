// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which addresses the datagrams go to.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use if_addrs::IfAddr;

/// The addresses to send to: `chosen` when the user gave any, else every local network.
#[must_use]
pub fn resolve(chosen: &[IpAddr], port: u16) -> Vec<SocketAddr> {
    let addresses = if chosen.is_empty() { broadcast_addresses() } else { chosen.to_vec() };
    addresses.into_iter().map(|ip| SocketAddr::new(ip, port)).collect()
}

/// The broadcast address of each network this computer is on.
///
/// Sending to `255.255.255.255` alone would leave by one adapter only, which on a computer with a
/// VPN or a virtual machine is often the wrong one.
fn broadcast_addresses() -> Vec<IpAddr> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    networks(&interfaces.into_iter().map(|i| i.addr).collect::<Vec<_>>())
}

/// The distinct broadcast addresses among `addresses`, or the general one when there are none.
fn networks(addresses: &[IfAddr]) -> Vec<IpAddr> {
    let mut found: Vec<IpAddr> = addresses
        .iter()
        .filter(|a| !a.is_loopback())
        .filter_map(|a| match a {
            IfAddr::V4(v4) => v4.broadcast.map(IpAddr::V4),
            IfAddr::V6(_) => None,
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    if found.is_empty() {
        found.push(IpAddr::V4(Ipv4Addr::BROADCAST));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use if_addrs::{Ifv4Addr, Ifv6Addr};

    fn v4(ip: [u8; 4], broadcast: Option<[u8; 4]>) -> IfAddr {
        IfAddr::V4(Ifv4Addr {
            ip: ip.into(),
            netmask: [255, 255, 255, 0].into(),
            prefixlen: 24,
            broadcast: broadcast.map(Into::into),
        })
    }

    #[test]
    fn chosen_addresses_replace_broadcast() {
        let phone: IpAddr = [192, 168, 1, 20].into();
        assert_eq!(resolve(&[phone], 49002), vec![SocketAddr::new(phone, 49002)]);
    }

    #[test]
    fn broadcast_always_has_somewhere_to_go() {
        assert_ne!(resolve(&[], 49002), Vec::new());
        assert_eq!(networks(&[]), vec![IpAddr::V4(Ipv4Addr::BROADCAST)]);
    }

    #[test]
    fn each_network_appears_once_without_loopback() {
        let found = networks(&[
            v4([127, 0, 0, 1], Some([127, 255, 255, 255])),
            v4([192, 168, 1, 5], Some([192, 168, 1, 255])),
            v4([192, 168, 1, 6], Some([192, 168, 1, 255])),
            v4([10, 8, 0, 2], None),
            IfAddr::V6(Ifv6Addr {
                ip: "2001:db8::1".parse().unwrap(),
                netmask: "ffff:ffff:ffff:ffff::".parse().unwrap(),
                prefixlen: 64,
                broadcast: None,
            }),
        ]);
        assert_eq!(found, vec![IpAddr::from([192, 168, 1, 255])]);
    }
}
