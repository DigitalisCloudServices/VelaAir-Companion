// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! One app's direct connection: sends it every message, measures the lag, and hears its feedback.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};

use super::apps::{Apps, Entry};
use super::report::{Line, LineBuffer};

/// The version of the line format, for the app to check.
pub(super) const FORMAT_VERSION: u8 = 1;

/// An app that accepts nothing for this long has gone; it can connect again.
const STALLED_AFTER: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(1);

/// Look after one app until it leaves.
pub(super) async fn attend(
    stream: TcpStream,
    address: SocketAddr,
    messages: broadcast::Receiver<Arc<str>>,
    apps: Apps,
) {
    tracing::info!(%address, "app connected");
    let reason = relay(stream, messages, &apps.join(address)).await.err();
    // Why it went is seldom of use: a phone that sleeps and an app that closes look the same.
    tracing::debug!(%address, ?reason, "connection ended");
    tracing::info!(%address, "app disconnected");
}

async fn relay(
    mut stream: TcpStream,
    mut messages: broadcast::Receiver<Arc<str>>,
    entry: &Entry,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let (mut reader, mut writer) = stream.split();
    let greeting =
        format!("VELASIM,{FORMAT_VERSION},Vela Air Companion,{}\n", env!("CARGO_PKG_VERSION"));
    writer.write_all(greeting.as_bytes()).await?;
    let mut lines = LineBuffer::default();
    let mut ping = Ping::default();
    let mut ping_due = interval(PING_EVERY);
    ping_due.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut buffer = [0; 512];
    loop {
        let text: Arc<str> = tokio::select! {
            heard = reader.read(&mut buffer) => {
                let count = heard?;
                if count == 0 {
                    return Ok(());
                }
                for line in lines.push(buffer.get(..count).unwrap_or_default()) {
                    take_in(line, &ping, entry);
                }
                continue;
            }
            _ = ping_due.tick() => ping.next().into(),
            message = messages.recv() => match message {
                Ok(text) => text,
                Err(RecvError::Lagged(count)) => {
                    entry.update(|app| app.skipped += count);
                    continue;
                }
                Err(RecvError::Closed) => return Ok(()),
            },
        };
        timeout(STALLED_AFTER, writer.write_all(text.as_bytes())).await??;
        let count = u64::try_from(text.len()).unwrap_or_default();
        entry.update(|app| app.sent_bytes += count);
    }
}

fn take_in(line: Line, ping: &Ping, entry: &Entry) {
    match line {
        Line::App(name) => entry.update(|app| app.name = Some(name)),
        Line::Seen(seen) => entry.update(|app| app.seen = Some(seen)),
        Line::Pong(number) => {
            if let Some(time) = ping.answered(number) {
                entry.update(|app| app.round_trip = Some(time));
            }
        }
    }
}

/// The last `PING` sent.
#[derive(Debug, Default)]
struct Ping {
    number: u64,
    sent_at: Option<Instant>,
}

impl Ping {
    fn next(&mut self) -> String {
        self.number += 1;
        self.sent_at = Some(Instant::now());
        format!("PING,{}\n", self.number)
    }

    /// The round trip, when `number` answers the last ping. A late answer to an older one is not
    /// used, because its time is no longer known.
    fn answered(&self, number: u64) -> Option<Duration> {
        self.sent_at.filter(|_| number == self.number).map(|at| at.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test(start_paused = true)]
    async fn only_the_last_ping_measures_the_round_trip() {
        let mut ping = Ping::default();
        assert_eq!(ping.answered(0), None);
        assert_eq!(ping.next(), "PING,1\n");
        assert_eq!(ping.next(), "PING,2\n");
        tokio::time::advance(Duration::from_millis(30)).await;
        assert_eq!(ping.answered(1), None);
        assert_eq!(ping.answered(2), Some(Duration::from_millis(30)));
    }

    #[tokio::test]
    async fn a_closed_channel_ends_the_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _app = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        let (stream, address) = listener.accept().await.unwrap();
        let (messages, receiver) = broadcast::channel(1);
        drop(messages);
        relay(stream, receiver, &Apps::default().join(address)).await.unwrap();
    }
}
