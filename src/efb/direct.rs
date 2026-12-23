// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The direct connection: apps connect to this computer on a fixed TCP port and are sent data.
//!
//! Each line is one message in the same text format as the datagrams. The first line is a
//! greeting: `VELASIM,<format version>,<program>,<program version>`. Every second there is a
//! `PING,<number>`, the heartbeat, and a `SIM,<state>,<name>`, so an app can tell a paused simulator
//! from a lost connection. See [`super::report`] for the lines an app may send back.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::sleep;

use super::apps::{AppStatus, Apps};
use super::session::attend;

/// More than any home network needs; a limit only so that a fault cannot use up the computer.
const MAX_APPS: usize = 16;
/// About two seconds of data. An app that falls further behind skips to newer data.
const BACKLOG: usize = 32;
const RETRY_AFTER: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// Listens for apps and sends each of them every message.
#[derive(Debug)]
pub struct DirectServer {
    messages: broadcast::Sender<Arc<str>>,
    apps: Apps,
    task: JoinHandle<()>,
}

impl DirectServer {
    /// Listen on `port`. While another program holds it, keep trying.
    #[must_use]
    pub fn start(port: u16) -> Self {
        let (messages, _) = broadcast::channel(BACKLOG);
        let apps = Apps::default();
        let task = tokio::spawn(keep_listening(port, messages.clone(), apps.clone()));
        Self { messages, apps, task }
    }

    /// Send `text` to every connected app.
    pub fn send(&self, text: &str) {
        // An error only means that no app is connected.
        let _ = self.messages.send(format!("{text}\n").into());
    }

    /// The connected apps.
    #[must_use]
    pub fn apps(&self) -> Vec<AppStatus> {
        self.apps.list()
    }
}

impl Drop for DirectServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn keep_listening(port: u16, messages: broadcast::Sender<Arc<str>>, apps: Apps) {
    let listener = loop {
        match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            Ok(listener) => break listener,
            Err(error) => tracing::warn!(port, %error, "cannot listen for direct connections"),
        }
        sleep(RETRY_AFTER).await;
    };
    let mut sessions = JoinSet::new();
    loop {
        let accepted = listener.accept().await;
        while sessions.try_join_next().is_some() {}
        admit(accepted, &mut sessions, &messages, &apps).await;
    }
}

/// Start looking after an app that connected, when there is room for it.
async fn admit(
    accepted: io::Result<(TcpStream, SocketAddr)>,
    sessions: &mut JoinSet<()>,
    messages: &broadcast::Sender<Arc<str>>,
    apps: &Apps,
) {
    match accepted {
        Ok((stream, address)) if sessions.len() < MAX_APPS => {
            sessions.spawn(attend(stream, address, messages.subscribe(), apps.clone()));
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
    use tokio::time::timeout;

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

    /// The next line that is not a ping.
    async fn next(app: &mut Lines<BufReader<TcpStream>>) -> String {
        loop {
            let line = app.next_line().await.unwrap().unwrap();
            if !line.starts_with("PING,") {
                return line;
            }
        }
    }

    async fn wait_for_apps(server: &DirectServer, count: usize) {
        while server.apps().len() != count {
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
            assert_eq!(next(app).await, "XATTx,1.0,2.0,3.0");
        }
    }

    #[tokio::test]
    async fn an_app_that_leaves_can_come_back() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let app = connect(port).await;
        assert_eq!(server.apps().len(), 1);
        drop(app);
        wait_for_apps(&server, 0).await;
        let mut app = connect(port).await;
        server.send("again");
        assert_eq!(next(&mut app).await, "again");
    }

    #[tokio::test]
    async fn an_app_can_give_its_name_lag_and_what_it_sees() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let mut app = connect(port).await;
        assert_eq!(app.next_line().await.unwrap().unwrap(), "PING,1");
        let answer = b"nonsense\nAPP,Vela Air,1.0\nPONG,1\nPONG,99\nSEEN,1.0,10.0,0\n";
        app.get_mut().get_mut().write_all(answer).await.unwrap();
        while server.apps()[0].seen.is_none() {
            sleep(Duration::from_millis(5)).await;
        }
        let status = server.apps().remove(0);
        assert_eq!(status.name.as_deref(), Some("Vela Air 1.0"));
        assert!(status.round_trip.is_some());
        assert_eq!(status.seen.unwrap().attitude_hz, 10.0);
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
        assert_eq!(next(&mut app).await, BACKLOG.to_string());
        assert_eq!(server.apps()[0].skipped, BACKLOG as u64);
    }

    #[tokio::test]
    async fn the_server_stopping_closes_the_connection() {
        let port = free_port().await;
        let server = DirectServer::start(port);
        let mut app = connect(port).await;
        drop(server);
        while let Ok(Some(line)) = app.next_line().await {
            assert!(line.starts_with("PING,"));
        }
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
        assert_eq!(server.apps().len(), MAX_APPS);
    }

    #[tokio::test]
    async fn a_failed_accept_keeps_the_apps_that_are_connected() {
        let (messages, _) = broadcast::channel(1);
        let mut sessions = JoinSet::new();
        sessions.spawn(std::future::pending());
        let failure = Err(io::Error::other("no sockets left"));
        admit(failure, &mut sessions, &messages, &Apps::default()).await;
        assert_eq!(sessions.len(), 1);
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
