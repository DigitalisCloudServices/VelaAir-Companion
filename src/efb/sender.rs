// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends each datagram to every destination.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;

use super::destination;

/// How often the network adapters are looked at again, so a Wi-Fi change is followed.
const RESOLVE_EVERY: Duration = Duration::from_secs(5);

/// The output socket and where it sends.
#[derive(Debug)]
pub struct Sender {
    socket: UdpSocket,
    chosen: Vec<IpAddr>,
    port: u16,
    destinations: Vec<SocketAddr>,
    resolved_at: Instant,
    failing: bool,
    sent_bytes: u64,
}

impl Sender {
    /// Open the socket. `chosen` empty means broadcast.
    ///
    /// # Errors
    /// When the operating system refuses a UDP socket.
    pub async fn open(chosen: Vec<IpAddr>, port: u16) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        socket.set_broadcast(true)?;
        let destinations = destination::resolve(&chosen, port);
        Ok(Self {
            socket,
            chosen,
            port,
            destinations,
            resolved_at: Instant::now(),
            failing: false,
            sent_bytes: 0,
        })
    }

    /// Where datagrams go now.
    #[must_use]
    pub fn destinations(&self) -> &[SocketAddr] {
        &self.destinations
    }

    /// Bytes sent since the socket was opened.
    #[must_use]
    pub fn sent_bytes(&self) -> u64 {
        self.sent_bytes
    }

    /// True while no destination accepts data.
    #[must_use]
    pub fn is_failing(&self) -> bool {
        self.failing
    }

    /// Send `text` to every destination. One that fails does not stop the others.
    pub async fn send(&mut self, text: &str) {
        if self.resolved_at.elapsed() >= RESOLVE_EVERY {
            self.destinations = destination::resolve(&self.chosen, self.port);
            self.resolved_at = Instant::now();
        }
        let mut delivered = false;
        for to in &self.destinations {
            match self.socket.send_to(text.as_bytes(), to).await {
                Ok(count) => {
                    delivered = true;
                    self.sent_bytes += u64::try_from(count).unwrap_or_default();
                }
                Err(error) => tracing::debug!(%to, %error, "datagram not sent"),
            }
        }
        if self.failing == delivered {
            self.failing = !delivered;
            if self.failing {
                tracing::warn!("no destination accepts data; is this computer on a network?");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_datagram_reaches_its_destination() {
        let efb = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = efb.local_addr().unwrap().port();
        let mut sender = Sender::open(vec![Ipv4Addr::LOCALHOST.into()], port).await.unwrap();
        sender.send("XATTx,1.0,2.0,3.0").await;
        let mut buffer = [0; 64];
        let count = efb.recv(&mut buffer).await.unwrap();
        assert_eq!(&buffer[..count], b"XATTx,1.0,2.0,3.0");
        assert!(!sender.is_failing());
        assert_eq!((sender.destinations().len(), sender.sent_bytes()), (1, 17));
    }

    #[tokio::test]
    async fn failure_is_reported_and_recovers() {
        // An IPv6 address cannot be reached from an IPv4 socket, on every system.
        let mut sender = Sender::open(vec!["::1".parse().unwrap()], 9).await.unwrap();
        sender.send("x").await;
        assert!(sender.is_failing());
        sender.chosen = vec![Ipv4Addr::LOCALHOST.into()];
        sender.resolved_at = Instant::now().checked_sub(RESOLVE_EVERY).unwrap();
        sender.send("x").await;
        assert!(!sender.is_failing());
    }
}
