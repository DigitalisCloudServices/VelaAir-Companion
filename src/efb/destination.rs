// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which addresses the datagrams go to.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

use if_addrs::IfAddr;

/// The addresses to send to: `chosen` when the user gave any, else every local network.
#[must_use]
pub fn resolve(chosen: &[IpAddr], port: u16) -> Vec<SocketAddr> {
    let addresses = if chosen.is_empty() { broadcast_addresses() } else { chosen.to_vec() };
    addresses.into_iter().map(|ip| SocketAddr::new(ip, port)).collect()
}

/// This computer's own addresses, for a person to type into an app. The likeliest is first.
#[must_use]
pub fn local_addresses() -> Vec<IpAddr> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    let own = interfaces.iter().filter(|i| !i.is_loopback() && !i.is_link_local());
    let mut own: Vec<IpAddr> = own.map(if_addrs::Interface::ip).filter(IpAddr::is_ipv4).collect();
    let main = main_address();
    own.sort_by_key(|address| Some(*address) != main);
    own
}

/// The address this computer uses to reach the internet, which is the one on the home network and
/// not a virtual machine's. Nothing is sent to find it out.
fn main_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // An address kept for documentation: anywhere outside the home network would do.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    socket.local_addr().ok().map(|address| address.ip())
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
    fn own_addresses_are_ones_another_device_can_use() {
        let own = local_addresses();
        assert!(own.iter().all(|a| a.is_ipv4() && !a.is_loopback()));
        // A build machine may have no network at all.
        if let Some(main) = main_address().filter(|main| own.contains(main)) {
            assert_eq!(own[0], main);
        }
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
