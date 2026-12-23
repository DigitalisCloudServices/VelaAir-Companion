// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps X-Plane sending: finds it, asks for data, and asks again whenever it goes quiet.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{Instant, interval};

use super::beacon;
use super::protocol::{Reply, candidates, dataref_request, position_request, reply};
use super::traffic::TrafficTable;
use crate::simulator::{Heard, STALE_AFTER, Snapshot};

/// Faster than the fastest rate we send at, so what we send is always recent.
const POSITION_HZ: u8 = 30;
const TRAFFIC_HZ: u8 = 1;
/// Quiet for this long, X-Plane is taken to have been closed rather than paused or busy.
const GONE_AFTER: Duration = Duration::from_secs(30);
/// The version, asked for under number 0, which no traffic slot uses.
const VERSION_INDEX: u32 = 0;
const VERSION: &str = "sim/version/xplane_internal_version";

/// The connection to X-Plane.
#[derive(Debug)]
struct Link {
    socket: UdpSocket,
    /// Where we last asked.
    target: Option<SocketAddr>,
    attempts: usize,
    heard_at: Option<Instant>,
    /// True once the present target has answered and been asked for traffic.
    watching: bool,
    traffic: TrafficTable,
}

/// Read X-Plane into `news` until the caller drops this future. `chosen` none means find it.
///
/// # Errors
/// When the operating system refuses a UDP socket.
pub async fn run(chosen: Option<SocketAddr>, news: &watch::Sender<Snapshot>) -> io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let (found, announced) = watch::channel(None);
    let mut link = Link {
        socket,
        target: None,
        attempts: 0,
        heard_at: None,
        watching: false,
        traffic: TrafficTable::new(),
    };
    let mut listener = JoinSet::new();
    listener.spawn(beacon::listen(found));
    link.keep_reading(chosen, &announced, news).await;
    Ok(())
}

impl Link {
    async fn keep_reading(
        &mut self,
        chosen: Option<SocketAddr>,
        announced: &watch::Receiver<Option<SocketAddr>>,
        news: &watch::Sender<Snapshot>,
    ) {
        let mut check = interval(STALE_AFTER);
        let mut publish = interval(Duration::from_secs(1));
        let mut buffer = [0; 1_500];
        loop {
            tokio::select! {
                _ = check.tick() => {
                    if self.is_silent() {
                        if self.is_gone() {
                            news.send_if_modified(|n| n.simulator.take().is_some());
                        }
                        let candidates = candidates(chosen, *announced.borrow());
                        self.ask_next(&candidates).await;
                    }
                }
                _ = publish.tick(), if !self.is_silent() => {
                    let aircraft = Heard::now(self.traffic.aircraft());
                    news.send_modify(|n| n.traffic = Some(aircraft));
                }
                received = self.socket.recv_from(&mut buffer) => {
                    // An error is only Windows saying that nothing listens at the last target.
                    // X-Plane answers from another port than the one it listens on.
                    if let Ok((count, from)) = received
                        && Some(from.ip()) == self.target.map(|t| t.ip())
                        && let Some(reply) = buffer.get(..count).and_then(reply)
                    {
                        self.take_in(reply, news).await;
                    }
                }
            }
        }
    }

    fn is_silent(&self) -> bool {
        self.heard_at.is_none_or(|at| at.elapsed() >= STALE_AFTER)
    }

    fn is_gone(&self) -> bool {
        self.heard_at.is_none_or(|at| at.elapsed() >= GONE_AFTER)
    }

    /// Ask the next candidate for our own aircraft. The traffic waits until it answers.
    async fn ask_next(&mut self, candidates: &[SocketAddr]) {
        self.target = candidates.get(self.attempts % candidates.len().max(1)).copied();
        self.attempts = self.attempts.wrapping_add(1);
        self.watching = false;
        self.traffic = TrafficTable::new();
        self.send(position_request(POSITION_HZ)).await;
        self.send(dataref_request(TRAFFIC_HZ, VERSION_INDEX, VERSION)).await;
    }

    async fn send(&self, request: Vec<u8>) {
        if let Some(target) = self.target {
            // Nothing to do about a failure: silence brings us back here in two seconds.
            let _ = self.socket.send_to(&request, target).await;
        }
    }

    async fn take_in(&mut self, reply: Reply, news: &watch::Sender<Snapshot>) {
        self.heard_at = Some(Instant::now());
        if !self.watching {
            self.watching = true;
            for request in TrafficTable::watch_requests(TRAFFIC_HZ) {
                self.send(request).await;
            }
        }
        match reply {
            Reply::Ownship(ownship) => news.send_modify(|n| {
                n.simulator.get_or_insert_with(|| "X-Plane".into());
                n.ownship = Some(Heard::now(ownship));
                n.updates += 1;
            }),
            Reply::Datarefs(values) => {
                for (index, value) in values {
                    if index == VERSION_INDEX {
                        news.send_if_modified(|n| replace(&mut n.simulator, name(value)));
                    }
                    for request in self.traffic.ingest(index, value) {
                        self.send(request).await;
                    }
                }
            }
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // X-Plane goes on sending until it is told to stop, even to a program that has gone.
        let Some(target) = self.target.filter(|_| self.watching) else { return };
        let ours = [position_request(0), dataref_request(0, VERSION_INDEX, VERSION)];
        for request in ours.into_iter().chain(self.traffic.stop_requests()) {
            let _ = self.socket.try_send_to(&request, target);
        }
    }
}

/// `X-Plane 12` from a version such as 121000.
fn name(version: f32) -> Option<String> {
    (100_000.0..1_000_000.0)
        .contains(&version)
        .then(|| format!("X-Plane {:.0}", (version / 10_000.0).floor()))
}

/// Set `current` to `new` when there is a new value. Returns whether it changed.
fn replace(current: &mut Option<String>, new: Option<String>) -> bool {
    let changed = new.is_some() && *current != new;
    if changed {
        *current = new;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xplane::protocol::tests::rpos_packet;
    use tokio::time::timeout;

    const PATIENCE: Duration = Duration::from_secs(10);

    fn rref(values: &[(u32, f32)]) -> Vec<u8> {
        let mut packet = b"RREF,".to_vec();
        for (index, value) in values {
            packet.extend(index.to_le_bytes());
            packet.extend(value.to_le_bytes());
        }
        packet
    }

    /// Wait for a request that starts with `start`, and return who sent it.
    async fn request(xplane: &UdpSocket, start: &[u8]) -> SocketAddr {
        let mut buffer = [0; 500];
        loop {
            let (count, from) = xplane.recv_from(&mut buffer).await.unwrap();
            if buffer[..count].starts_with(start) {
                return from;
            }
        }
    }

    async fn until(news: &mut watch::Receiver<Snapshot>, wanted: impl FnMut(&Snapshot) -> bool) {
        timeout(PATIENCE, news.wait_for(wanted)).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn it_asks_reads_and_asks_again_after_a_silence() {
        let xplane = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        // X-Plane answers from its own sending port.
        let answers = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = xplane.local_addr().unwrap();
        let (sender, mut news) = watch::channel(Snapshot::default());
        let task = tokio::spawn(async move { run(Some(address), &sender).await });

        let us = request(&xplane, b"RPOS\x0030\0").await;
        answers.send_to(&rpos_packet(), us).await.unwrap();
        until(&mut news, |n| n.simulator.as_deref() == Some("X-Plane")).await;
        assert_eq!(news.borrow().fresh_ownship().unwrap().position.latitude_deg, 51.75);

        // Slot 1 is number 16. Its identity makes the link ask for the details, number 17 on.
        request(&xplane, b"RREF\0\x01\0\0\0\x10\0\0\0").await;
        answers.send_to(&rref(&[(0, 121_000.0), (16, 77.0)]), us).await.unwrap();
        request(&xplane, b"RREF\0\x01\0\0\0\x11\0\0\0").await;
        let details: Vec<_> = (17..).zip([51.0, -1.0, 900.0, 0.0, 0.0, -60.0, 0.0]).collect();
        answers.send_to(&rref(&details), us).await.unwrap();
        until(&mut news, |n| n.fresh_traffic().len() == 1).await;
        assert_eq!(news.borrow().simulator.as_deref(), Some("X-Plane 12"));

        // X-Plane says nothing more, as when it is restarted. It is not forgotten at once.
        timeout(PATIENCE, request(&xplane, b"RPOS\x0030\0")).await.unwrap();
        answers.send_to(&rpos_packet(), us).await.unwrap();
        let updates = news.borrow().updates;
        until(&mut news, |n| n.updates > updates).await;
        assert!(news.borrow().simulator.is_some());

        task.abort();
        timeout(PATIENCE, request(&xplane, b"RPOS\x000\0")).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_xplane_is_asked_again_at_once_and_forgotten_later() {
        let mut link = Link {
            socket: UdpSocket::bind("127.0.0.1:0").await.unwrap(),
            target: None,
            attempts: 0,
            heard_at: None,
            watching: false,
            traffic: TrafficTable::new(),
        };
        assert!(link.is_silent() && link.is_gone());
        link.heard_at = Some(Instant::now());
        tokio::time::advance(STALE_AFTER).await;
        assert!(link.is_silent() && !link.is_gone());
        tokio::time::advance(GONE_AFTER).await;
        assert!(link.is_gone());
    }

    #[test]
    fn the_name_comes_from_the_version() {
        assert_eq!(name(115_501.0).as_deref(), Some("X-Plane 11"));
        assert_eq!(name(121_400.0).as_deref(), Some("X-Plane 12"));
        assert_eq!(name(0.0), None);
        let mut current = Some("X-Plane 12".to_owned());
        assert!(!replace(&mut current, None));
        assert!(!replace(&mut current, Some("X-Plane 12".into())));
    }
}
