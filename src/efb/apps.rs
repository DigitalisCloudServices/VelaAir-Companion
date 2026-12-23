// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of apps connected directly, and what is known about each connection.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::report::Seen;

/// One connected app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppStatus {
    /// Its address on the network.
    pub address: SocketAddr,
    /// Its name and version, when it has said.
    pub name: Option<String>,
    /// The time for a message to reach the app and an answer to come back.
    pub round_trip: Option<Duration>,
    /// Bytes sent to it since it connected.
    pub sent_bytes: u64,
    /// Messages it was too slow to be sent.
    pub skipped: u64,
    /// What it says has reached it.
    pub seen: Option<Seen>,
}

impl AppStatus {
    /// An app that has only just connected.
    #[must_use]
    pub fn new(address: SocketAddr) -> Self {
        Self { address, name: None, round_trip: None, sent_bytes: 0, skipped: 0, seen: None }
    }
}

/// Every connected app.
#[derive(Debug, Clone, Default)]
pub(super) struct Apps(Arc<Mutex<BTreeMap<SocketAddr, AppStatus>>>);

impl Apps {
    fn with<T>(&self, use_it: impl FnOnce(&mut BTreeMap<SocketAddr, AppStatus>) -> T) -> T {
        use_it(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Everyone connected now.
    pub(super) fn list(&self) -> Vec<AppStatus> {
        self.with(|apps| apps.values().cloned().collect())
    }

    /// Add the app at `address`. It is listed until the returned entry is dropped.
    pub(super) fn join(&self, address: SocketAddr) -> Entry {
        self.with(|apps| apps.insert(address, AppStatus::new(address)));
        Entry { apps: self.clone(), address }
    }
}

/// An app's place in the list.
#[derive(Debug)]
pub(super) struct Entry {
    apps: Apps,
    address: SocketAddr,
}

impl Entry {
    pub(super) fn update(&self, change: impl FnOnce(&mut AppStatus)) {
        self.apps.with(|apps| apps.get_mut(&self.address).map(change));
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.apps.with(|apps| apps.remove(&self.address));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_listed_while_it_is_connected() {
        let apps = Apps::default();
        let entry = apps.join("127.0.0.1:5000".parse().unwrap());
        entry.update(|app| app.skipped = 4);
        assert_eq!(apps.list()[0].skipped, 4);
        drop(entry);
        assert_eq!(apps.list(), vec![]);
    }
}
