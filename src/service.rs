// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A running companion: the feed, the control connection, and the settings they share.

use std::io;
use std::path::PathBuf;

use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

use crate::control::{Request, server};
use crate::feed::{self, Source};
use crate::journal::Journal;
use crate::settings::Settings;
use crate::status::Status;

/// Everything a companion is started with.
#[derive(Debug)]
pub struct Service {
    /// Where the aircraft comes from.
    pub source: Source,
    /// The settings to begin with.
    pub settings: Settings,
    /// Where to keep changed settings. None does not keep them.
    pub settings_file: Option<PathBuf>,
    /// The log messages to show.
    pub journal: Journal,
    /// Where other screens connect.
    pub control: TcpListener,
}

impl Service {
    /// Run until a request to stop, or until `stop` completes.
    ///
    /// Requests from a screen in this process arrive on `requests`, by way of `sender`, which every
    /// other screen is given too.
    ///
    /// # Errors
    /// When the operating system refuses a socket.
    pub async fn run(
        self,
        status: watch::Sender<Status>,
        sender: mpsc::Sender<Request>,
        requests: mpsc::Receiver<Request>,
        stop: impl Future<Output = ()>,
    ) -> io::Result<()> {
        let screens = server::serve(self.control, status.subscribe(), sender);
        let (changes, settings) = watch::channel(self.settings);
        let stop = async {
            tokio::select! {
                () = stop => {}
                () = obey(requests, &changes, self.settings_file) => {}
            }
        };
        tokio::select! {
            result = feed::run(self.source, settings, status, self.journal, stop) => result,
            () = screens => Ok(()),
        }
    }
}

/// Carry out requests until one is to stop.
async fn obey(
    mut requests: mpsc::Receiver<Request>,
    changes: &watch::Sender<Settings>,
    file: Option<PathBuf>,
) {
    while let Some(Request::Change(settings)) = requests.recv().await {
        let settings = settings.normalised();
        if let Some(Err(error)) = file.as_deref().map(|path| settings.save(path)) {
            tracing::warn!(%error, "the change will be lost when the companion stops");
        }
        changes.send_replace(settings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::client;

    #[tokio::test]
    async fn a_screen_can_change_the_settings_and_stop_it() {
        let folder = std::env::temp_dir().join(format!("vela-air-service-{}", std::process::id()));
        let file = folder.join("settings.toml");
        let control = server::listen(0).await.unwrap();
        let port = control.local_addr().unwrap().port();
        let settings = Settings {
            send_to: vec![std::net::Ipv4Addr::LOCALHOST.into()],
            port: 9,
            direct_port: 0,
            announce: false,
            ..Settings::default()
        };
        let service = Service {
            source: Source::Demo,
            settings: settings.clone(),
            settings_file: Some(file.clone()),
            journal: Journal::default(),
            control,
        };
        let (status, _) = watch::channel(Status::default());
        let (sender, requests) = mpsc::channel(4);
        let screen = async {
            let mut screen = client::connect(port).await.unwrap();
            let changed = Settings { position_hz: 99, ..settings };
            screen.requests.send(Request::Change(changed)).await.unwrap();
            screen.status.wait_for(|s| s.settings.position_hz == 10).await.unwrap();
            assert_eq!(Settings::load(&file).unwrap().position_hz, 10);
            // A folder in the way of the file: the change is used, though it cannot be kept.
            std::fs::remove_file(&file).unwrap();
            std::fs::create_dir(&file).unwrap();
            let changed = Settings { position_hz: 3, ..screen.status.borrow().settings.clone() };
            screen.requests.send(Request::Change(changed)).await.unwrap();
            screen.status.wait_for(|s| s.settings.position_hz == 3).await.unwrap();
            screen.requests.send(Request::Stop).await.unwrap();
        };
        let run = service.run(status, sender, requests, std::future::pending());
        let (result, ()) = tokio::join!(run, screen);
        result.unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn it_stops_when_told_from_outside() {
        let (sender, requests) = mpsc::channel(1);
        let service = Service {
            source: Source::Demo,
            settings: Settings { port: 9, direct_port: 0, announce: false, ..Settings::default() },
            settings_file: None,
            journal: Journal::default(),
            control: server::listen(0).await.unwrap(),
        };
        let (status, _) = watch::channel(Status::default());
        service.run(status, sender, requests, async {}).await.unwrap();
    }
}
