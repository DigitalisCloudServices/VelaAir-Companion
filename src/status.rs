// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the app is doing now, for the window or the command line to show.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::efb::apps::AppStatus;
use crate::model::{Ownship, Traffic};
use crate::settings::Settings;
use crate::simulator::{Activity, Snapshot};

/// One app connected directly, and how much it is being sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    /// The app.
    pub app: AppStatus,
    /// Bytes sent to it each second.
    pub bytes_per_s: f64,
}

/// A picture of the whole connection, from the simulator to each app.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// The simulator's name. None while there is no simulator.
    pub simulator: Option<String>,
    /// Whether it is sending.
    pub activity: Activity,
    /// Positions received from the simulator each second.
    pub received_hz: f64,
    /// How old the last position is.
    pub age: Option<Duration>,
    /// Our own aircraft, as last heard.
    pub ownship: Option<Ownship>,
    /// Other aircraft.
    pub traffic: Vec<Traffic>,
    /// Apps connected directly.
    pub apps: Vec<Transfer>,
    /// Where datagrams go.
    pub datagrams_to: Vec<SocketAddr>,
    /// Bytes sent as datagrams each second.
    pub datagrams_bytes_per_s: f64,
    /// True while no datagram can be sent.
    pub datagrams_failing: bool,
    /// This computer's addresses, for a person to type into an app.
    pub addresses: Vec<IpAddr>,
    /// The settings in use.
    pub settings: Settings,
    /// The last log messages, oldest first.
    pub messages: Vec<String>,
}

/// The line that tells a connected app whether the simulator is sending.
#[must_use]
pub fn simulator_line(news: &Snapshot) -> String {
    let state = match news.activity() {
        Activity::Live => "LIVE",
        Activity::Quiet => "QUIET",
        Activity::None => "NONE",
    };
    format!("SIM,{state},{}", news.simulator.as_deref().unwrap_or_default())
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(name) = &self.simulator {
            write!(f, "{name}: {:.0} positions a second", self.received_hz)?;
            if let Some(age) = self.age {
                write!(f, ", last one {} ms ago", age.as_millis())?;
            }
            write!(f, ", {} other aircraft", self.traffic.len())?;
        } else {
            write!(f, "Looking for a simulator")?;
        }
        if self.datagrams_failing {
            write!(f, " | no network for datagrams")?;
        }
        if self.apps.is_empty() {
            write!(f, " | no app connected directly")?;
        }
        self.apps.iter().try_for_each(|transfer| write_app(f, &transfer.app))
    }
}

fn write_app(f: &mut fmt::Formatter<'_>, app: &AppStatus) -> fmt::Result {
    write!(f, " | {} at {}", app.name.as_deref().unwrap_or("App"), app.address.ip())?;
    if let Some(time) = app.round_trip {
        write!(f, ", {} ms there and back", time.as_millis())?;
    }
    if app.skipped > 0 {
        write!(f, ", {} messages skipped", app.skipped)?;
    }
    if let Some(seen) = app.seen {
        let (position, attitude) = (seen.position_hz, seen.attitude_hz);
        write!(f, ", sees {position:.1} positions and {attitude:.1} attitudes a second")?;
        if seen.rejected > 0 {
            write!(f, ", could not read {}", seen.rejected)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::efb::report::Seen;

    #[test]
    fn an_app_is_told_whether_the_simulator_is_sending() {
        let mut news = Snapshot::default();
        assert_eq!(simulator_line(&news), "SIM,NONE,");
        news.simulator = Some("X-Plane 11".into());
        assert_eq!(simulator_line(&news), "SIM,QUIET,X-Plane 11");
        news.ownship = Some(crate::simulator::Heard::now(crate::demo::ownship(0.0)));
        assert_eq!(simulator_line(&news), "SIM,LIVE,X-Plane 11");
    }

    #[test]
    fn nothing_connected_is_said_plainly() {
        let status = Status { datagrams_failing: true, ..Status::default() };
        assert_eq!(
            status.to_string(),
            "Looking for a simulator | no network for datagrams | no app connected directly"
        );
    }

    #[test]
    fn every_known_detail_is_shown() {
        let app = AppStatus {
            name: Some("Vela Air 1.0".into()),
            round_trip: Some(Duration::from_millis(8)),
            skipped: 2,
            seen: Some(Seen { position_hz: 1.0, attitude_hz: 9.9, rejected: 1 }),
            ..AppStatus::new("192.168.1.20:5000".parse().unwrap())
        };
        let status = Status {
            simulator: Some("X-Plane 12".into()),
            received_hz: 29.6,
            age: Some(Duration::from_millis(12)),
            traffic: vec![crate::demo::traffic(0.0).remove(0); 3],
            apps: vec![Transfer { app, bytes_per_s: 0.0 }],
            ..Status::default()
        };
        assert_eq!(
            status.to_string(),
            "X-Plane 12: 30 positions a second, last one 12 ms ago, 3 other aircraft \
             | Vela Air 1.0 at 192.168.1.20, 8 ms there and back, 2 messages skipped, \
             sees 1.0 positions and 9.9 attitudes a second, could not read 1"
        );
    }

    #[test]
    fn an_app_that_says_nothing_is_still_shown() {
        let app = AppStatus::new("192.168.1.20:5000".parse().unwrap());
        let status = Status { apps: vec![Transfer { app, bytes_per_s: 0.0 }], ..Status::default() };
        assert_eq!(status.to_string(), "Looking for a simulator | App at 192.168.1.20");
    }

    #[test]
    fn details_that_are_not_known_yet_are_left_out() {
        let seen = Seen { position_hz: 1.0, attitude_hz: 2.0, rejected: 0 };
        let address = "192.168.1.20:5000".parse().unwrap();
        let app = AppStatus { seen: Some(seen), ..AppStatus::new(address) };
        let simulator = Some("X-Plane".into());
        let status = Status {
            simulator,
            apps: vec![Transfer { app, bytes_per_s: 0.0 }],
            ..Status::default()
        };
        assert_eq!(
            status.to_string(),
            "X-Plane: 0 positions a second, 0 other aircraft \
             | App at 192.168.1.20, sees 1.0 positions and 2.0 attitudes a second"
        );
    }
}
