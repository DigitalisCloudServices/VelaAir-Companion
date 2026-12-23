// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns counters into the status: rates since the last look, and everything else as it is now.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use tokio::time::Instant;

use crate::efb::destination::local_addresses;
use crate::efb::output::Output;
use crate::journal::Journal;
use crate::settings::Settings;
use crate::simulator::Snapshot;
use crate::status::{Status, Transfer};

/// The counters at the last look.
#[derive(Debug)]
pub(crate) struct Monitor {
    journal: Journal,
    looked_at: Instant,
    updates: u64,
    datagram_bytes: u64,
    app_bytes: BTreeMap<SocketAddr, u64>,
}

impl Monitor {
    pub(crate) fn new(journal: Journal) -> Self {
        Self {
            journal,
            looked_at: Instant::now(),
            updates: 0,
            datagram_bytes: 0,
            app_bytes: BTreeMap::new(),
        }
    }

    /// The status now. Rates are the average since the last call.
    pub(crate) fn look(&mut self, news: &Snapshot, output: &Output, settings: &Settings) -> Status {
        let seconds = self.looked_at.elapsed().as_secs_f64().max(f64::EPSILON);
        self.looked_at = Instant::now();
        let rate = |now: u64, before: u64| {
            f64::from(u32::try_from(now.saturating_sub(before)).unwrap_or(u32::MAX)) / seconds
        };
        let received_hz = rate(news.updates, self.updates);
        self.updates = news.updates;
        let datagram_bytes = output.datagram_bytes();
        let datagrams_rate = rate(datagram_bytes, self.datagram_bytes);
        self.datagram_bytes = datagram_bytes;

        let apps = output.apps();
        let before = std::mem::take(&mut self.app_bytes);
        let transfers = apps.into_iter().map(|app| {
            self.app_bytes.insert(app.address, app.sent_bytes);
            let last = before.get(&app.address).copied().unwrap_or_default();
            Transfer { bytes_per_s: rate(app.sent_bytes, last), app }
        });
        Status {
            apps: transfers.collect(),
            simulator: news.simulator.clone(),
            activity: news.activity(),
            received_hz,
            age: news.ownship.as_ref().map(|own| own.at.elapsed()),
            ownship: news.ownship.as_ref().map(|own| own.value),
            traffic: news.fresh_traffic().to_vec(),
            datagrams_to: output.destinations().to_vec(),
            datagrams_bytes_per_s: datagrams_rate,
            datagrams_failing: output.datagrams_failing(),
            addresses: local_addresses(),
            settings: settings.clone(),
            messages: self.journal.lines(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use std::net::Ipv4Addr;
    use std::time::Duration;
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn each_app_has_its_own_rate() {
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let settings =
            Settings { port: 9, direct_port: free, announce: false, ..Settings::default() };
        let output = Output::open(&settings).await.unwrap();
        let mut monitor = Monitor::new(Journal::default());
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _app = TcpStream::connect(("127.0.0.1", free)).await.unwrap();
        while output.apps().first().is_none_or(|app| app.sent_bytes == 0) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let status = monitor.look(&Snapshot::default(), &output, &settings);
        assert!(status.apps[0].bytes_per_s > 0.0, "{status:?}");
    }

    #[tokio::test]
    async fn rates_are_measured_since_the_last_look() {
        let settings = Settings {
            send_to: vec![Ipv4Addr::LOCALHOST.into()],
            port: 9,
            direct_port: 0,
            announce: false,
            ..Settings::default()
        };
        let mut output = Output::open(&settings).await.unwrap();
        let mut monitor = Monitor::new(Journal::default());
        let mut news = Snapshot { simulator: Some("sim".into()), ..Snapshot::default() };
        news.hear_ownship(demo::ownship(0.0));
        output.send_all(&["x".repeat(1_000)]).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let status = monitor.look(&news, &output, &settings);
        // One position and a thousand bytes in at least a tenth of a second.
        assert!(status.received_hz > 0.0 && status.received_hz <= 10.0, "{status:?}");
        assert!(status.datagrams_bytes_per_s > 0.0, "{status:?}");
        assert!(status.datagrams_bytes_per_s <= 10_000.0, "{status:?}");
        assert_eq!(status.ownship, Some(demo::ownship(0.0)));
        tokio::time::sleep(Duration::from_millis(10)).await;
        let status = monitor.look(&news, &output, &settings);
        assert_eq!((status.received_hz, status.datagrams_bytes_per_s), (0.0, 0.0));
    }
}
