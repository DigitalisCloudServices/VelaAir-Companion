// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The aircraft data every simulator is converted into, in SI units and degrees.

use serde::{Deserialize, Serialize};

/// Where our own aircraft is and how it moves over the ground.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Position {
    /// Degrees, north positive.
    pub latitude_deg: f64,
    /// Degrees, east positive.
    pub longitude_deg: f64,
    /// Metres above mean sea level.
    pub altitude_msl_m: f64,
    /// Track over the ground, degrees true.
    pub track_true_deg: f64,
    /// Metres per second.
    pub ground_speed_ms: f64,
}

/// Which way our own aircraft points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Attitude {
    /// Degrees true.
    pub heading_true_deg: f64,
    /// Degrees, nose up positive.
    pub pitch_deg: f64,
    /// Degrees, right wing down positive.
    pub roll_deg: f64,
}

/// Our own aircraft at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ownship {
    /// Position and motion.
    pub position: Position,
    /// Attitude.
    pub attitude: Attitude,
}

/// One other aircraft in the simulator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Traffic {
    /// A 24-bit number that stays the same for as long as the aircraft exists.
    pub address: u32,
    /// Degrees, north positive.
    pub latitude_deg: f64,
    /// Degrees, east positive.
    pub longitude_deg: f64,
    /// Metres above mean sea level.
    pub altitude_msl_m: f64,
    /// Metres per second, climbing positive.
    pub vertical_speed_ms: f64,
    /// False while on the ground.
    pub airborne: bool,
    /// Track over the ground, degrees true.
    pub track_true_deg: f64,
    /// Metres per second.
    pub ground_speed_ms: f64,
    /// Registration or flight number; empty when the simulator gives none.
    pub callsign: String,
}

/// Speed over the ground, and true track, from east and north velocity.
#[must_use]
pub fn ground_vector(east_ms: f64, north_ms: f64) -> (f64, f64) {
    let track = east_ms.atan2(north_ms).to_degrees().rem_euclid(360.0);
    (east_ms.hypot(north_ms), track)
}

/// How far away a place is, metres, and in which direction, degrees true.
///
/// Good for the distances a simulator shows traffic at; it takes the Earth as a sphere.
#[must_use]
pub fn distance_and_bearing(from: &Position, latitude_deg: f64, longitude_deg: f64) -> (f64, f64) {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let (here, there) = (from.latitude_deg.to_radians(), latitude_deg.to_radians());
    let east = (longitude_deg - from.longitude_deg).to_radians();
    let half = ((there - here) / 2.0).sin().powi(2)
        + here.cos() * there.cos() * (east / 2.0).sin().powi(2);
    let distance = 2.0 * EARTH_RADIUS_M * half.sqrt().clamp(0.0, 1.0).asin();
    let north = here.cos() * there.sin() - here.sin() * there.cos() * east.cos();
    let (_, bearing) = ground_vector(east.sin() * there.cos(), north);
    (distance, bearing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_and_bearing_match_known_values() {
        let from = |latitude_deg, longitude_deg| Position {
            latitude_deg,
            longitude_deg,
            altitude_msl_m: 0.0,
            track_true_deg: 0.0,
            ground_speed_ms: 0.0,
        };
        // One degree of latitude is 60 nautical miles, near enough.
        let (distance, bearing) = distance_and_bearing(&from(51.0, -1.0), 52.0, -1.0);
        assert!((distance / 1_852.0 - 60.0).abs() < 0.1, "{distance}");
        assert_eq!(bearing, 0.0);
        let (distance, bearing) = distance_and_bearing(&from(0.0, 179.5), 0.0, -179.5);
        assert!((distance / 1_852.0 - 60.0).abs() < 0.1, "{distance}");
        assert!((bearing - 90.0).abs() < 1e-9, "{bearing}");
    }

    #[test]
    fn ground_vector_gives_compass_tracks() {
        assert_eq!(ground_vector(0.0, 10.0), (10.0, 0.0));
        assert_eq!(ground_vector(10.0, 0.0), (10.0, 90.0));
        assert_eq!(ground_vector(-10.0, 0.0), (10.0, 270.0));
        assert_eq!(ground_vector(3.0, -4.0).0, 5.0);
    }
}
