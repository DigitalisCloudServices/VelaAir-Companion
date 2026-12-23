// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Every way data reaches an EFB app, behind one `send`.

use std::io;
use std::net::SocketAddr;

use super::announce::Announcement;
use super::apps::AppStatus;
use super::direct::DirectServer;
use super::sender::Sender;
use crate::settings::Settings;

/// The direct connection, its announcement, and the datagrams for apps that only listen.
#[derive(Debug)]
pub struct Output {
    direct: DirectServer,
    datagrams: Sender,
    announcement: Option<Announcement>,
    settings: Settings,
}

impl Output {
    /// Open every output that `settings` asks for.
    ///
    /// # Errors
    /// When the operating system refuses a UDP socket.
    pub async fn open(settings: &Settings) -> io::Result<Self> {
        let datagrams = Sender::open(settings.send_to.clone(), settings.port).await?;
        let port = settings.direct_port;
        tracing::info!(port, datagrams = ?datagrams.destinations(), "ready for apps");
        Ok(Self {
            direct: DirectServer::start(port),
            datagrams,
            announcement: settings.announce.then(|| Announcement::start(port)).flatten(),
            settings: settings.clone(),
        })
    }

    /// Change to `new`. Whatever does not differ is left as it is, so connected apps stay connected.
    ///
    /// # Errors
    /// When the operating system refuses a UDP socket. The old datagram settings then stay.
    pub async fn apply(&mut self, new: &Settings) -> io::Result<()> {
        if (new.direct_port, new.announce) != (self.settings.direct_port, self.settings.announce) {
            if new.direct_port != self.settings.direct_port {
                self.direct = DirectServer::start(new.direct_port);
            }
            // The old announcement goes first, so that the two never contradict each other.
            self.announcement = None;
            self.announcement =
                new.announce.then(|| Announcement::start(new.direct_port)).flatten();
        }
        if (&new.send_to, new.port) != (&self.settings.send_to, self.settings.port) {
            self.datagrams = Sender::open(new.send_to.clone(), new.port).await?;
        }
        self.settings = new.clone();
        Ok(())
    }

    /// Where datagrams go now.
    #[must_use]
    pub fn destinations(&self) -> &[SocketAddr] {
        self.datagrams.destinations()
    }

    /// Bytes sent as datagrams since their settings last changed.
    #[must_use]
    pub fn datagram_bytes(&self) -> u64 {
        self.datagrams.sent_bytes()
    }

    /// The apps that are connected directly.
    #[must_use]
    pub fn apps(&self) -> Vec<AppStatus> {
        self.direct.apps()
    }

    /// True while no datagram can be sent.
    #[must_use]
    pub fn datagrams_failing(&self) -> bool {
        self.datagrams.is_failing()
    }

    /// Send `line` only to the apps connected directly. Others would not understand it.
    pub fn tell(&self, line: &str) {
        self.direct.send(line);
    }

    /// Send each of `messages` to every app.
    pub async fn send_all(&mut self, messages: &[String]) {
        for text in messages {
            self.direct.send(text);
            self.datagrams.send(text).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::{TcpListener, TcpStream, UdpSocket};
    use tokio::time::sleep;

    #[tokio::test]
    async fn a_change_keeps_what_it_does_not_touch() {
        let local = |port| Settings {
            send_to: vec![Ipv4Addr::LOCALHOST.into()],
            port,
            direct_port: 0,
            announce: false,
            ..Settings::default()
        };
        let mut output = Output::open(&local(9)).await.unwrap();
        output.send_all(&["hello".into()]).await;
        output.apply(&Settings { position_hz: 5, ..local(9) }).await.unwrap();
        // Still the same socket, which has sent this much.
        assert_eq!(output.datagram_bytes(), 5);
        output.apply(&local(10)).await.unwrap();
        assert_eq!(output.destinations()[0].port(), 10);
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let moved = Settings { direct_port: free, announce: true, ..local(10) };
        output.apply(&moved).await.unwrap();
        assert!(output.announcement.is_some());
        sleep(Duration::from_millis(50)).await;
        assert!(TcpStream::connect(("127.0.0.1", free)).await.is_ok());
        output.apply(&Settings { announce: false, ..moved }).await.unwrap();
        assert!(output.announcement.is_none());
    }

    #[tokio::test]
    async fn one_send_reaches_both_kinds_of_app() {
        let listening = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let settings = Settings {
            send_to: vec![Ipv4Addr::LOCALHOST.into()],
            port: listening.local_addr().unwrap().port(),
            direct_port: free,
            announce: true,
            ..Settings::default()
        };
        let mut output = Output::open(&settings).await.unwrap();
        // Any wait lets the server task run, and it listens as soon as it does.
        sleep(Duration::from_millis(50)).await;
        let stream = TcpStream::connect(("127.0.0.1", free)).await.unwrap();
        let mut lines = BufReader::new(stream).lines();
        lines.next_line().await.unwrap();
        output.send_all(&["hello".to_owned()]).await;
        let line = lines.next_line().await.unwrap().unwrap();
        assert!(line == "hello" || line == "PING,1", "{line}");
        assert_eq!(output.apps().len(), 1);
        assert!(!output.datagrams_failing());
        let mut buffer = [0; 16];
        let count = listening.recv(&mut buffer).await.unwrap();
        assert_eq!(&buffer[..count], b"hello");
    }
}
