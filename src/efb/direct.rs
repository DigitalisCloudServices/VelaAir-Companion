// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The direct connection: apps connect to this computer on a fixed TCP port and are sent data.
//!
//! Each line is one message in the same text format as the datagrams. The first line is a
//! greeting: `VELASIM,<format version>,<program>,<program version>`. Nothing an app sends is read
//! as a command.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, timeout};

/// The version of the line format, for the app to check.
pub const FORMAT_VERSION: u8 = 1;

/// More than any home network needs; a limit only so that a fault cannot use up the computer.
const MAX_APPS: usize = 16;
/// About two seconds of data. An app that falls further behind skips to newer data.
const BACKLOG: usize = 32;
/// An app that accepts nothing for this long has gone; it can connect again.
const STALLED_AFTER: Duration = Duration::from_secs(5);
const RETRY_AFTER: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// Listens for apps and sends each of them every message.
#[derive(Debug)]
pub struct DirectServer {
    messages: broadcast::Sender<Arc<str>>,
    task: JoinHandle<()>,
}

impl DirectServer {
    /// Listen on `port`. While another program holds it, keep trying.
    #[must_use]
    pub fn start(port: u16) -> Self {
        let (messages, _) = broadcast::channel(BACKLOG);
        let task = tokio::spawn(keep_listening(port, messages.clone()));
        Self { messages, task }
    }

    /// Send `text` to every connected app.
    pub fn send(&self, text: &str) {
        // An error only means that no app is connected.
        let _ = self.messages.send(format!("{text}\n").into());
    }

    /// How many apps are connected.
    #[must_use]
    pub fn connected(&self) -> usize {
        self.messages.receiver_count()
    }
}

impl Drop for DirectServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn keep_listening(port: u16, messages: broadcast::Sender<Arc<str>>) {
    let listener = loop {
        match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            Ok(listener) => break listener,
            Err(error) => tracing::warn!(port, %error, "cannot listen for direct connections"),
        }
        sleep(RETRY_AFTER).await;
    };
    let mut apps = JoinSet::new();
    loop {
        let accepted = listener.accept().await;
        while apps.try_join_next().is_some() {}
        admit(accepted, &mut apps, &messages).await;
    }
}

/// Start looking after an app that connected, when there is room for it.
async fn admit(
    accepted: io::Result<(TcpStream, SocketAddr)>,
    apps: &mut JoinSet<()>,
    messages: &broadcast::Sender<Arc<str>>,
) {
    match accepted {
        Ok((stream, address)) if apps.len() < MAX_APPS => {
            apps.spawn(attend(stream, address, messages.subscribe()));
        }
        Ok((_, address)) => tracing::warn!(%address, "too many apps are connected"),
        Err(error) => {
            // The apps already here stay connected. The pause stops a lasting fault from
            // keeping the processor busy.
            tracing::warn!(%error, "could not accept an app");
            sleep(ACCEPT_PAUSE).await;
        }
    }
}

/// Look after one app until it leaves.
async fn attend(stream: TcpStream, address: SocketAddr, messages: broadcast::Receiver<Arc<str>>) {
    tracing::info!(%address, "app connected");
    let reason = relay(stream, messages).await.err();
    tracing::info!(%address, ?reason, "app disconnected");
}

async fn relay(
    mut stream: TcpStream,
    mut messages: broadcast::Receiver<Arc<str>>,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let (mut reader, mut writer) = stream.split();
    let greeting =
        format!("VELASIM,{FORMAT_VERSION},Vela Air Companion,{}\n", env!("CARGO_PKG_VERSION"));
    writer.write_all(greeting.as_bytes()).await?;
    let mut ignored = [0; 64];
    loop {
        tokio::select! {
            heard = reader.read(&mut ignored) => if heard? == 0 { return Ok(()) },
            message = messages.recv() => match message {
                Ok(text) => timeout(STALLED_AFTER, writer.write_all(text.as_bytes())).await??,
                Err(RecvError::Lagged(skipped)) => tracing::debug!(skipped, "app is behind"),
                Err(RecvError::Closed) => return Ok(()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader, Lines};

    /// A port that was free a moment ago.
    async fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port()
    }

    /// Connect as an app would, trying again until the server is up, and read the greeting.
    async fn connect(port: u16) -> Lines<BufReader<TcpStream>> {
        let stream = loop {
            match TcpStream::connect(("127.0.0.1", port)).await {
                Ok(stream) => break stream,
                Err(_) => sleep(Duration::from_millis(20)).await,
            }
        };
        let mut lines = BufReader::new(stream).lines();
        let greeting = lines.next_line().await.unwrap().unwrap();
        assert!(greeting.starts_with("VELASIM,1,Vela Air Companion,"), "{greeting}");
        lines
    }

    async fn wait_for_apps(server: &DirectServer, count: usize) {
        while server.connected() != count {
            sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    async fn every_app_gets_every_message_as_a_line() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let (mut a, mut b) = (connect(port).await, connect(port).await);
        server.send("XATTx,1.0,2.0,3.0");
        for app in [&mut a, &mut b] {
            assert_eq!(app.next_line().await.unwrap().unwrap(), "XATTx,1.0,2.0,3.0");
        }
    }

    #[tokio::test]
    async fn an_app_that_leaves_can_come_back() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let app = connect(port).await;
        assert_eq!(server.connected(), 1);
        drop(app);
        wait_for_apps(&server, 0).await;
        let mut app = connect(port).await;
        server.send("again");
        assert_eq!(app.next_line().await.unwrap().unwrap(), "again");
    }

    #[tokio::test]
    async fn what_an_app_sends_is_ignored() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let mut app = connect(port).await;
        app.get_mut().get_mut().write_all(b"hello\n").await.unwrap();
        sleep(Duration::from_millis(50)).await;
        server.send("still here");
        assert_eq!(app.next_line().await.unwrap().unwrap(), "still here");
    }

    #[tokio::test]
    async fn an_app_that_falls_behind_skips_to_newer_data() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let mut app = connect(port).await;
        // No await between these, so the relay cannot run until all are queued.
        for number in 0..BACKLOG * 2 {
            server.send(&number.to_string());
        }
        assert_eq!(app.next_line().await.unwrap().unwrap(), BACKLOG.to_string());
    }

    #[tokio::test]
    async fn the_server_stopping_closes_the_connection() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let mut app = connect(port).await;
        drop(server);
        assert!(!matches!(app.next_line().await, Ok(Some(_))));
    }

    #[tokio::test]
    async fn a_closed_channel_ends_the_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _app = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let (messages, receiver) = broadcast::channel(1);
        drop(messages);
        relay(stream, receiver).await.unwrap();
    }

    #[tokio::test]
    async fn too_many_apps_are_turned_away() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let mut apps = Vec::new();
        for _ in 0..MAX_APPS {
            apps.push(connect(port).await);
        }
        let extra = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        assert!(!matches!(BufReader::new(extra).lines().next_line().await, Ok(Some(_))));
        assert_eq!(server.connected(), MAX_APPS);
    }

    #[tokio::test]
    async fn a_failed_accept_keeps_the_apps_that_are_connected() {
        let (messages, _) = broadcast::channel(1);
        let mut apps = JoinSet::new();
        apps.spawn(std::future::pending());
        admit(Err(io::Error::other("no sockets left")), &mut apps, &messages).await;
        assert_eq!(apps.len(), 1);
    }

    #[tokio::test]
    async fn a_busy_port_is_tried_again() {
        let holder = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await.unwrap();
        let port = holder.local_addr().unwrap().port();
        let _server = DirectServer::start(port);
        sleep(Duration::from_millis(100)).await;
        drop(holder);
        assert!(timeout(RETRY_AFTER * 3, connect(port)).await.is_ok());
    }
}
