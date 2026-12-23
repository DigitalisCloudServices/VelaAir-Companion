// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Every way data reaches an EFB app, behind one `send`.

use std::io;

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
    _announcement: Option<Announcement>,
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
            _announcement: settings.announce.then(|| Announcement::start(port)).flatten(),
        })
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
