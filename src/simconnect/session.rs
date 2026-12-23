// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! One connection to the simulator, over a pipe or TCP: open it, ask, and read until it ends.

use std::io;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;
use tokio::time::{interval, timeout};

use super::aircraft::{Batch, OTHERS, OWN, ownship};
use super::frames::{FrameBuffer, ObjectData, Packet};
use super::requests::{Kind, Requests};
use crate::simulator::{Heard, Snapshot};

/// The simulator answers at once, even while it is loading.
const OPEN_WITHIN: Duration = Duration::from_secs(10);
const ASK_TRAFFIC_EVERY: Duration = Duration::from_secs(1);

// Our own numbers for the lists of values and for the requests.
const OWN_VALUES: u32 = 1;
const OTHER_VALUES: u32 = 2;
const OWN_REQUEST: u32 = 1;
const AEROPLANES_REQUEST: u32 = 2;
const HELICOPTERS_REQUEST: u32 = 3;

/// Read the simulator at the other end of `stream` into `news`, until it closes.
///
/// # Errors
/// When the connection breaks, or is not to a simulator.
pub(super) async fn run<S>(stream: S, news: &watch::Sender<Snapshot>) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut incoming = Incoming { reader, frames: FrameBuffer::default(), buffer: [0; 8_192] };
    let mut requests = Requests::default();
    writer.write_all(&requests.open()).await?;
    let name = timeout(OPEN_WITHIN, incoming.opened()).await??;
    tracing::info!(name, "connected to the simulator");
    writer.write_all(&setup(&mut requests)).await?;
    news.send_modify(|n| n.simulator = Some(display_name(&name)));

    let mut traffic = TrafficBatches::default();
    let mut ask = interval(ASK_TRAFFIC_EVERY);
    loop {
        tokio::select! {
            _ = ask.tick() => writer.write_all(&ask_traffic(&mut requests)).await?,
            packet = incoming.next() => match packet? {
                Packet::Object(data) => take_in(&data, &mut traffic, news),
                Packet::Quit => return Ok(()),
                // One value refused is no reason to lose the others.
                Packet::Exception { code, request_number } => {
                    tracing::warn!(code, request_number, "the simulator refused a request");
                }
                Packet::Open(_) | Packet::Other => {}
            },
        }
    }
}

/// Everything that is asked for once.
fn setup(requests: &mut Requests) -> Vec<u8> {
    let mut packets = Vec::new();
    for (list, variables) in [(OWN_VALUES, OWN.as_slice()), (OTHER_VALUES, OTHERS.as_slice())] {
        for (name, unit, value) in variables {
            packets.extend(requests.define(list, name, unit, *value));
        }
    }
    packets.extend(requests.watch_own(OWN_REQUEST, OWN_VALUES));
    packets
}

fn ask_traffic(requests: &mut Requests) -> Vec<u8> {
    let mut packets = requests.ask_all(AEROPLANES_REQUEST, OTHER_VALUES, Kind::Aeroplanes);
    packets.extend(requests.ask_all(HELICOPTERS_REQUEST, OTHER_VALUES, Kind::Helicopters));
    packets
}

#[derive(Debug, Default)]
struct TrafficBatches {
    aeroplanes: Batch,
    helicopters: Batch,
}

fn take_in(data: &ObjectData, traffic: &mut TrafficBatches, news: &watch::Sender<Snapshot>) {
    let batch = match data.request {
        OWN_REQUEST => {
            if let Some(own) = ownship(data) {
                news.send_modify(|n| n.hear_ownship(own));
            }
            return;
        }
        AEROPLANES_REQUEST => &mut traffic.aeroplanes,
        HELICOPTERS_REQUEST => &mut traffic.helicopters,
        _ => return,
    };
    if batch.add(data) {
        let all = [traffic.aeroplanes.complete(), traffic.helicopters.complete()].concat();
        news.send_modify(|n| n.traffic = Some(Heard::now(all)));
    }
}

/// The simulator's name for people. It gives the one it was developed under.
fn display_name(internal: &str) -> String {
    match internal {
        "KittyHawk" => "MSFS 2020",
        "SunRise" => "MSFS 2024",
        _ => "Microsoft Flight Simulator",
    }
    .into()
}

struct Incoming<R> {
    reader: R,
    frames: FrameBuffer,
    buffer: [u8; 8_192],
}

impl<R: AsyncRead + Unpin> Incoming<R> {
    /// The next packet. Safe to stop waiting for: what has arrived is kept.
    async fn next(&mut self) -> io::Result<Packet> {
        loop {
            if let Some(packet) = self.frames.next()? {
                return Ok(packet);
            }
            let count = self.reader.read(&mut self.buffer).await?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.frames.push(self.buffer.get(..count).unwrap_or_default());
        }
    }

    /// Wait for the simulator to accept us.
    async fn opened(&mut self) -> io::Result<String> {
        loop {
            if let Packet::Open(name) = self.next().await? {
                return Ok(name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::aircraft::tests::{other_reply, own_reply};
    use super::super::frames::tests::{
        exception_packet, object_packet, open_packet, packet, quit_packet,
    };
    use super::*;
    use tokio::io::DuplexStream;

    /// Run a session against a simulator that says `said`, then closes.
    async fn after(said: &[Vec<u8>]) -> (io::Result<()>, Snapshot) {
        let (ours, mut theirs): (DuplexStream, DuplexStream) = tokio::io::duplex(1 << 20);
        let (sender, news) = watch::channel(Snapshot::default());
        theirs.write_all(&said.concat()).await.unwrap();
        theirs.shutdown().await.unwrap();
        let result = run(ours, &sender).await;
        let snapshot = news.borrow().clone();
        (result, snapshot)
    }

    fn answer(request: u32, data: ObjectData) -> Vec<u8> {
        object_packet(&ObjectData { request, ..data })
    }

    #[tokio::test]
    async fn a_flight_is_read_until_the_simulator_quits() {
        let (result, news) = after(&[
            packet(99, &[]),
            open_packet("KittyHawk"),
            exception_packet(7, 3),
            answer(OWN_REQUEST, own_reply(51.75)),
            answer(AEROPLANES_REQUEST, other_reply(5, false)),
            answer(HELICOPTERS_REQUEST, other_reply(6, false)),
            answer(42, other_reply(7, false)),
            packet(99, &[]),
            quit_packet(),
        ])
        .await;
        assert!(result.is_ok());
        assert_eq!(news.simulator.as_deref(), Some("MSFS 2020"));
        assert_eq!(news.fresh_ownship().unwrap().position.latitude_deg, 51.75);
        let addresses: Vec<_> = news.fresh_traffic().iter().map(|t| t.address).collect();
        assert_eq!(addresses, vec![5, 6]);
    }

    #[tokio::test]
    async fn a_menu_is_a_simulator_without_an_aircraft() {
        let menu = ObjectData { values: vec![0; 64], ..own_reply(0.0) };
        let (_, news) = after(&[open_packet("SunRise"), answer(OWN_REQUEST, menu)]).await;
        assert_eq!(news.simulator.as_deref(), Some("MSFS 2024"));
        assert!(news.fresh_ownship().is_none());
    }

    #[tokio::test]
    async fn a_connection_that_drops_is_an_error() {
        let (result, news) = after(&[open_packet("Another")]).await;
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(news.simulator.as_deref(), Some("Microsoft Flight Simulator"));
    }

    #[tokio::test(start_paused = true)]
    async fn silence_instead_of_an_answer_is_an_error() {
        let (ours, _theirs) = tokio::io::duplex(1 << 20);
        let (sender, news) = watch::channel(Snapshot::default());
        assert!(run(ours, &sender).await.is_err());
        assert_eq!(news.borrow().simulator, None);
    }

    #[test]
    fn every_value_is_defined_before_it_is_asked_for() {
        let packets = setup(&mut Requests::default());
        assert_eq!(packets.len(), (OWN.len() + OTHERS.len()) * 544 + 48);
    }
}
