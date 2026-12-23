// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A screen's side: follows the status of a running companion, and sends it requests.

use std::io;
use std::net::Ipv4Addr;

use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};

use super::{Request, lines};
use crate::status::Status;

/// A connection to a running companion.
#[derive(Debug)]
pub struct Client {
    /// Its status. It closes when the companion stops.
    pub status: watch::Receiver<Status>,
    /// Requests to it.
    pub requests: mpsc::Sender<Request>,
}

/// Connect to the companion on this computer.
///
/// # Errors
/// When none is running.
pub async fn connect(port: u16) -> io::Result<Client> {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    let (reader, mut writer) = stream.into_split();
    let (status_sender, status) = watch::channel(Status::default());
    let (requests, mut waiting) = mpsc::channel::<Request>(8);
    tokio::spawn(async move {
        let mut reader = BufReader::new(reader);
        while let Ok(Some(status)) = lines::next(&mut reader).await {
            status_sender.send_replace(status);
        }
    });
    tokio::spawn(async move {
        while let Some(request) = waiting.recv().await {
            let mut line = serde_json::to_vec(&request)?;
            line.push(b'\n');
            writer.write_all(&line).await?;
        }
        io::Result::Ok(())
    });
    Ok(Client { status, requests })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::server::listen;

    #[tokio::test]
    async fn no_companion_is_an_error() {
        let port = listen(0).await.unwrap().local_addr().unwrap().port();
        assert!(connect(port).await.is_err());
    }

    #[tokio::test]
    async fn the_status_closes_when_the_companion_stops() {
        let listener = listen(0).await.unwrap();
        let mut client = connect(listener.local_addr().unwrap().port()).await.unwrap();
        drop(listener.accept().await.unwrap());
        assert!(client.status.changed().await.is_err());
    }
}
