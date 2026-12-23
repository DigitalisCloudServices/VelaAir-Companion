// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The companion's side: sends its status to each screen, and takes their requests.

use std::io;
use std::net::Ipv4Addr;

use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use super::{Request, lines};
use crate::status::Status;

/// Listen on `port`, on this computer only.
///
/// # Errors
/// When the port is taken, most likely by a companion that is already running.
pub async fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await
}

/// Serve every screen that connects, until the caller drops this future.
pub async fn serve(
    listener: TcpListener,
    status: watch::Receiver<Status>,
    requests: mpsc::Sender<Request>,
) {
    let mut screens = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    screens.spawn(attend(stream, status.clone(), requests.clone()));
                }
                Err(error) => {
                    tracing::warn!(%error, "could not accept a screen");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            },
            Some(_) = screens.join_next() => {}
        }
    }
}

/// One screen, until it leaves or sends something that is not a request.
async fn attend(
    stream: TcpStream,
    mut status: watch::Receiver<Status>,
    requests: mpsc::Sender<Request>,
) -> io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let show = async {
        while status.changed().await.is_ok() {
            let mut line = serde_json::to_vec(&*status.borrow_and_update())?;
            line.push(b'\n');
            writer.write_all(&line).await?;
        }
        Ok(())
    };
    let listen = async {
        let mut reader = BufReader::new(reader);
        while let Some(request) = lines::next(&mut reader).await? {
            let _ = requests.send(request).await;
        }
        Ok(())
    };
    tokio::select! {
        result = show => result,
        result = listen => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::client;
    use crate::settings::Settings;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn a_screen_sees_the_status_and_its_requests_arrive() {
        let listener = listen(0).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (status, seen) = watch::channel(Status::default());
        let (sender, mut requests) = mpsc::channel(4);
        tokio::spawn(serve(listener, seen, sender));

        let mut screen = client::connect(port).await.unwrap();
        let simulator = Some("MSFS 2020".to_owned());
        // The screen may not be attended to yet, so say it until it is heard.
        let shown = async {
            loop {
                status.send_modify(|s| s.simulator.clone_from(&simulator));
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            () = shown => {}
            found = screen.status.wait_for(|s| s.simulator == simulator) => drop(found.unwrap()),
        }
        let change = Request::Change(Settings { traffic: false, ..Settings::default() });
        screen.requests.send(change.clone()).await.unwrap();
        assert_eq!(requests.recv().await, Some(change));
        screen.requests.send(Request::Stop).await.unwrap();
        assert_eq!(requests.recv().await, Some(Request::Stop));
    }

    #[tokio::test]
    async fn a_web_page_cannot_make_a_request() {
        let listener = listen(0).await.unwrap();
        let address = listener.local_addr().unwrap();
        let (_status, seen) = watch::channel(Status::default());
        let (sender, mut requests) = mpsc::channel(4);
        tokio::spawn(serve(listener, seen, sender));
        let mut page = TcpStream::connect(address).await.unwrap();
        page.write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\n\r\n\"stop\"\n").await.unwrap();
        let mut answer = Vec::new();
        // Hung up on, whichever way the system reports that.
        let _ = page.read_to_end(&mut answer).await;
        assert_eq!(answer, b"");
        assert!(requests.try_recv().is_err());
    }

    #[tokio::test]
    async fn only_one_companion_can_listen() {
        let first = listen(0).await.unwrap();
        assert!(listen(first.local_addr().unwrap().port()).await.is_err());
    }
}
