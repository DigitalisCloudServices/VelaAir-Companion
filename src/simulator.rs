// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The latest news from a simulator, which a link writes and the feed reads.

use serde::{Deserialize, Serialize};
use tokio::time::{Duration, Instant};

use crate::model::{Ownship, Traffic};

/// Older than this, data is not sent: the simulator has stopped or gone.
pub const STALE_AFTER: Duration = Duration::from_secs(2);

/// Whether a simulator is sending.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activity {
    /// Data is arriving.
    Live,
    /// There is a simulator, but it is paused or has just stopped.
    Quiet,
    /// There is no simulator.
    #[default]
    None,
}

/// A value and when it arrived.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard<T> {
    /// The value.
    pub value: T,
    /// When this computer received it.
    pub at: Instant,
}

impl<T> Heard<T> {
    /// `value`, received now.
    pub fn now(value: T) -> Self {
        Self { value, at: Instant::now() }
    }

    /// The value, unless it is stale.
    pub fn fresh(&self) -> Option<&T> {
        (self.at.elapsed() < STALE_AFTER).then_some(&self.value)
    }
}

/// What a simulator last said.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    /// The simulator's name, such as `X-Plane 12`. None while there is no simulator.
    pub simulator: Option<String>,
    /// Our own aircraft.
    pub ownship: Option<Heard<Ownship>>,
    /// How many times our own aircraft has been received, for the rate on the screen.
    pub updates: u64,
    /// Every other aircraft.
    pub traffic: Option<Heard<Vec<Traffic>>>,
}

/// Slower than this, an aircraft may well be standing still, metres per second.
const MOVING_MS: f64 = 1.0;

impl Snapshot {
    /// Take in our own aircraft.
    ///
    /// A paused simulator can go on sending the same place with the speed it had. That is not
    /// fresh news of a moving aircraft, so it is left to go stale and the pause shows.
    pub fn hear_ownship(&mut self, ownship: Ownship) {
        self.updates += 1;
        let last = self.ownship.as_ref().map(|own| own.value.position);
        let frozen = last == Some(ownship.position) && ownship.position.ground_speed_ms > MOVING_MS;
        if !frozen {
            self.ownship = Some(Heard::now(ownship));
        }
    }

    /// Whether the simulator is sending.
    #[must_use]
    pub fn activity(&self) -> Activity {
        if self.simulator.is_none() {
            Activity::None
        } else if self.fresh_ownship().is_some() {
            Activity::Live
        } else {
            Activity::Quiet
        }
    }

    /// Our own aircraft, unless the news of it is stale.
    #[must_use]
    pub fn fresh_ownship(&self) -> Option<&Ownship> {
        self.ownship.as_ref()?.fresh()
    }

    /// The other aircraft, or none when the news of them is stale.
    #[must_use]
    pub fn fresh_traffic(&self) -> &[Traffic] {
        self.traffic.as_ref().and_then(Heard::fresh).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    #[tokio::test(start_paused = true)]
    async fn data_goes_stale_after_two_seconds() {
        let snapshot = Snapshot {
            simulator: Some("X-Plane 11".into()),
            ownship: Some(Heard::now(demo::ownship(0.0))),
            traffic: Some(Heard::now(demo::traffic(0.0))),
            ..Snapshot::default()
        };
        tokio::time::advance(Duration::from_millis(1_999)).await;
        assert_eq!(snapshot.activity(), Activity::Live);
        assert!(snapshot.fresh_ownship().is_some());
        assert_eq!(snapshot.fresh_traffic().len(), 1);
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!(snapshot.activity(), Activity::Quiet);
        assert!(snapshot.fresh_ownship().is_none());
        assert_eq!(snapshot.fresh_traffic().len(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_aircraft_frozen_in_flight_is_a_pause_and_a_parked_one_is_not() {
        let mut news = Snapshot { simulator: Some("MSFS 2020".into()), ..Snapshot::default() };
        let mut parked = demo::ownship(0.0);
        parked.position.ground_speed_ms = 0.0;
        for (own, expected) in [
            (demo::ownship(0.0), Activity::Quiet),
            (demo::ownship(1.0), Activity::Quiet),
            (parked, Activity::Live),
        ] {
            news.hear_ownship(own);
            assert_eq!(news.activity(), Activity::Live);
            for _ in 0..30 {
                tokio::time::advance(Duration::from_millis(100)).await;
                news.hear_ownship(own);
            }
            assert_eq!(news.activity(), expected);
        }
        assert_eq!(news.updates, 93);
    }

    #[test]
    fn an_empty_snapshot_has_nothing() {
        assert_eq!(Snapshot::default().activity(), Activity::None);
        assert!(Snapshot::default().fresh_ownship().is_none());
        assert_eq!(Snapshot::default().fresh_traffic().len(), 0);
    }
}
