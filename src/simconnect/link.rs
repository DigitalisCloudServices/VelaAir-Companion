// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps a connection to Microsoft Flight Simulator: tries, reads, and tries again.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

use super::session;
use crate::simulator::Snapshot;

/// The pipe MSFS 2020 and 2024 open on their own computer, with nothing to set up.
#[cfg(windows)]
const PIPE: &str = r"\\.\pipe\Microsoft Flight Simulator\SimConnect";

const TRY_EVERY: Duration = Duration::from_secs(2);
const CONNECT_WITHIN: Duration = Duration::from_secs(5);

/// Read the simulator into `news` until the caller drops this future.
///
/// `chosen` is the network address of a simulator on another computer. None means this computer.
pub async fn run(chosen: Option<SocketAddr>, news: &watch::Sender<Snapshot>) {
    loop {
        let ended = connect_and_read(chosen, news).await;
        // While the simulator is not running this is the normal answer, so it is not a warning.
        tracing::debug!(?ended, "no connection to Microsoft Flight Simulator");
        news.send_if_modified(|n| n.simulator.take().is_some());
        sleep(TRY_EVERY).await;
    }
}

async fn connect_and_read(
    chosen: Option<SocketAddr>,
    news: &watch::Sender<Snapshot>,
) -> io::Result<()> {
    if let Some(address) = chosen {
        let stream = timeout(CONNECT_WITHIN, TcpStream::connect(address)).await??;
        stream.set_nodelay(true)?;
        return session::run(stream, news).await;
    }
    #[cfg(windows)]
    return read_pipe(PIPE, news).await;
    #[cfg(not(windows))]
    Err(io::Error::new(io::ErrorKind::Unsupported, "MSFS runs on Windows; give its address"))
}

#[cfg(windows)]
async fn read_pipe(name: &str, news: &watch::Sender<Snapshot>) -> io::Result<()> {
    let pipe = tokio::net::windows::named_pipe::ClientOptions::new().open(name)?;
    session::run(pipe, news).await
}

#[cfg(test)]
mod tests {
    use super::super::aircraft::tests::own_reply;
    use super::super::frames::tests::{object_packet, open_packet, quit_packet};
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    fn flight() -> Vec<u8> {
        [open_packet("KittyHawk"), object_packet(&own_reply(51.75))].concat()
    }

    #[tokio::test]
    async fn it_connects_again_after_the_simulator_restarts() {
        let simulator = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = simulator.local_addr().unwrap();
        let (sender, mut news) = watch::channel(Snapshot::default());
        let task = tokio::spawn(async move { run(Some(address), &sender).await });
        for _ in 0..2 {
            let (mut stream, _) = simulator.accept().await.unwrap();
            stream.write_all(&flight()).await.unwrap();
            news.wait_for(|n| n.simulator.is_some() && n.ownship.is_some()).await.unwrap();
            stream.write_all(&quit_packet()).await.unwrap();
            news.wait_for(|n| n.simulator.is_none()).await.unwrap();
        }
        task.abort();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn it_reads_a_pipe_on_this_computer() {
        use tokio::net::windows::named_pipe::ServerOptions;
        let name = format!(r"\\.\pipe\vela-air-companion-test-{}", std::process::id());
        let mut server = ServerOptions::new().create(&name).unwrap();
        let (sender, news) = watch::channel(Snapshot::default());
        let simulator = async {
            server.connect().await.unwrap();
            server.write_all(&[flight(), quit_packet()].concat()).await.unwrap();
            // Stay until the reader has gone, as closing a pipe throws away what is unread.
            server
        };
        let (_server, result) = tokio::join!(simulator, read_pipe(&name, &sender));
        result.unwrap();
        assert_eq!(news.borrow().fresh_ownship().unwrap().position.latitude_deg, 51.75);
    }

    #[tokio::test]
    async fn no_simulator_is_an_error_to_try_again_after() {
        let nobody = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
        let (sender, _news) = watch::channel(Snapshot::default());
        assert!(connect_and_read(Some(nobody), &sender).await.is_err());
        // Not the real pipe: the simulator may be running on the computer that runs this test.
        #[cfg(windows)]
        assert!(read_pipe(r"\\.\pipe\vela-air-companion-nobody", &sender).await.is_err());
        #[cfg(not(windows))]
        assert!(connect_and_read(None, &sender).await.is_err());
    }
}
