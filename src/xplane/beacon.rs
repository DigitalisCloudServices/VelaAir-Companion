// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Hears X-Plane announce itself on the local network.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};

use if_addrs::IfAddr;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::watch;

use super::protocol::beacon_port;

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 1, 1);
const PORT: u16 = 49_707;

/// Listen for announcements, and publish the address of the last one. Without a socket, X-Plane is
/// still found on this computer.
pub(super) async fn listen(found: watch::Sender<Option<SocketAddr>>) {
    if let Some(socket) = or_warn(open(PORT)) {
        hear(&socket, &found).await;
    }
}

fn or_warn(socket: io::Result<UdpSocket>) -> Option<UdpSocket> {
    socket.inspect_err(|error| tracing::warn!(%error, "cannot hear X-Plane elsewhere")).ok()
}

fn open(port: u16) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Other programs on this computer listen for X-Plane too.
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
    for interface in if_addrs::get_if_addrs().unwrap_or_default() {
        if let IfAddr::V4(address) = interface.addr {
            // An adapter that is down refuses, and that is no reason to stop.
            let _ = socket.join_multicast_v4(&GROUP, &address.ip);
        }
    }
    UdpSocket::from_std(socket.into())
}

async fn hear(socket: &UdpSocket, found: &watch::Sender<Option<SocketAddr>>) {
    let mut buffer = [0; 1_500];
    loop {
        let Ok((count, from)) = socket.recv_from(&mut buffer).await else { continue };
        if let Some(port) = buffer.get(..count).and_then(beacon_port) {
            found.send_replace(Some(SocketAddr::new(from.ip(), port)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xplane::protocol::tests::beacon_packet;

    #[tokio::test]
    async fn an_announcement_gives_xplanes_address() {
        let socket = open(0).unwrap();
        let port = socket.local_addr().unwrap().port();
        let (found, mut address) = watch::channel(None);
        let xplane = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        xplane.send_to(b"noise", ("127.0.0.1", port)).await.unwrap();
        xplane.send_to(&beacon_packet(1, 1, 49_010), ("127.0.0.1", port)).await.unwrap();
        tokio::select! {
            () = hear(&socket, &found) => {}
            changed = address.changed() => changed.unwrap(),
        }
        assert_eq!(*address.borrow(), Some("127.0.0.1:49010".parse().unwrap()));
    }

    #[test]
    fn a_refused_socket_is_not_fatal() {
        assert!(or_warn(Err(io::Error::other("refused"))).is_none());
    }

    #[tokio::test]
    async fn two_programs_can_listen_at_once() {
        let first = open(0).unwrap();
        assert!(open(first.local_addr().unwrap().port()).is_ok());
    }
}
