// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The aircraft data every simulator is converted into, in SI units and degrees.

/// Where our own aircraft is and how it moves over the ground.
#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attitude {
    /// Degrees true.
    pub heading_true_deg: f64,
    /// Degrees, nose up positive.
    pub pitch_deg: f64,
    /// Degrees, right wing down positive.
    pub roll_deg: f64,
}

/// Our own aircraft at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ownship {
    /// Position and motion.
    pub position: Position,
    /// Attitude.
    pub attitude: Attitude,
}

/// One other aircraft in the simulator.
#[derive(Debug, Clone, PartialEq)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_vector_gives_compass_tracks() {
        assert_eq!(ground_vector(0.0, 10.0), (10.0, 0.0));
        assert_eq!(ground_vector(10.0, 0.0), (10.0, 90.0));
        assert_eq!(ground_vector(-10.0, 0.0), (10.0, 270.0));
        assert_eq!(ground_vector(3.0, -4.0).0, 5.0);
    }
}
