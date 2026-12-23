// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Values as people read them.

use crate::simulator::Activity;
use crate::status::Status;

/// `51°45.12'N`, as pilots write a latitude or longitude.
pub(super) fn degrees_minutes(value: f64, [positive, negative]: [char; 2]) -> String {
    // Rounded first, so that 59.999' becomes the next degree and not 60.00'.
    let hundredths = (value.abs() * 6_000.0).round();
    let (degrees, rest) = ((hundredths / 6_000.0).floor(), hundredths.rem_euclid(6_000.0));
    let side = if value < 0.0 { negative } else { positive };
    format!("{degrees:.0}°{:05.2}'{side}", rest / 100.0)
}

/// `095°`, with north as 360.
pub(super) fn bearing(degrees: f64) -> String {
    let rounded = degrees.rem_euclid(360.0).round();
    format!("{:03.0}°", if rounded == 0.0 { 360.0 } else { rounded })
}

/// `1.4 kB/s`.
pub(super) fn data_rate(bytes_per_s: f64) -> String {
    // The sum of no apps is minus zero, and adding zero takes the sign away.
    let bytes_per_s = bytes_per_s + 0.0;
    if bytes_per_s < 1_000.0 {
        format!("{bytes_per_s:.0} B/s")
    } else {
        format!("{:.1} kB/s", bytes_per_s / 1_000.0)
    }
}

/// What the simulator is doing, in a few words.
pub(super) fn activity(status: &Status) -> &'static str {
    match status.activity {
        Activity::Live => "sending",
        Activity::Quiet if status.ownship.is_none() => {
            "connected, waiting for you to load a flight"
        }
        Activity::Quiet => "paused, or back in its menus",
        Activity::None => "looking for a simulator",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_in_degrees_and_minutes() {
        assert_eq!(degrees_minutes(51.752, ['N', 'S']), "51°45.12'N");
        assert_eq!(degrees_minutes(-1.5, ['E', 'W']), "1°30.00'W");
        assert_eq!(degrees_minutes(9.999_999, ['N', 'S']), "10°00.00'N");
    }

    #[test]
    fn north_is_360() {
        assert_eq!((bearing(0.2), bearing(359.8)), ("360°".into(), "360°".into()));
        assert_eq!(bearing(95.4), "095°");
    }

    #[test]
    fn data_rates_change_unit() {
        assert_eq!(data_rate(std::iter::empty::<f64>().sum()), "0 B/s");
        assert_eq!((data_rate(999.0), data_rate(1_440.0)), ("999 B/s".into(), "1.4 kB/s".into()));
    }

    #[test]
    fn every_activity_has_its_words() {
        let words = [Activity::Live, Activity::Quiet, Activity::None]
            .map(|a| activity(&Status { activity: a, ..Status::default() }));
        let waiting = "connected, waiting for you to load a flight";
        assert_eq!(words, ["sending", waiting, "looking for a simulator"]);
        let ownship = Some(crate::demo::ownship(0.0));
        let paused = Status { activity: Activity::Quiet, ownship, ..Status::default() };
        assert_eq!(activity(&paused), "paused, or back in its menus");
    }
}
