// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A made-up aircraft flying a circle, to check that an EFB app receives data.

use crate::model::{Attitude, Ownship, Position, Traffic};

/// Centre of the circle: over open farmland west of Oxford.
const CENTRE_DEG: (f64, f64) = (51.75, -1.50);
const RADIUS_M: f64 = 2_000.0;
const GROUND_SPEED_MS: f64 = 50.0;
const ALTITUDE_M: f64 = 600.0;
const METRES_PER_DEG: f64 = 111_320.0;
const GRAVITY_MS2: f64 = 9.806_65;

/// A place on the circle, and the track there when flying it clockwise.
fn on_circle(bearing_rad: f64) -> (f64, f64, f64) {
    let north_m = RADIUS_M * bearing_rad.cos();
    let east_m = RADIUS_M * bearing_rad.sin();
    let latitude = CENTRE_DEG.0 + north_m / METRES_PER_DEG;
    let longitude = CENTRE_DEG.1 + east_m / (METRES_PER_DEG * CENTRE_DEG.0.to_radians().cos());
    (latitude, longitude, (bearing_rad.to_degrees() + 90.0).rem_euclid(360.0))
}

/// Our own aircraft `seconds` into the flight.
#[must_use]
pub fn ownship(seconds: f64) -> Ownship {
    let (latitude_deg, longitude_deg, track) = on_circle(seconds * GROUND_SPEED_MS / RADIUS_M);
    let bank = (GROUND_SPEED_MS.powi(2) / (RADIUS_M * GRAVITY_MS2)).atan().to_degrees();
    Ownship {
        position: Position {
            latitude_deg,
            longitude_deg,
            altitude_msl_m: ALTITUDE_M,
            track_true_deg: track,
            ground_speed_ms: GROUND_SPEED_MS,
        },
        attitude: Attitude { heading_true_deg: track, pitch_deg: 2.0, roll_deg: bank },
    }
}

/// One other aircraft, on the far side of the circle and 150 m higher.
#[must_use]
pub fn traffic(seconds: f64) -> Vec<Traffic> {
    let bearing = seconds * GROUND_SPEED_MS / RADIUS_M + std::f64::consts::PI;
    let (latitude_deg, longitude_deg, track_true_deg) = on_circle(bearing);
    vec![Traffic {
        address: 1,
        latitude_deg,
        longitude_deg,
        altitude_msl_m: ALTITUDE_M + 150.0,
        vertical_speed_ms: 0.0,
        airborne: true,
        track_true_deg,
        ground_speed_ms: GROUND_SPEED_MS,
        callsign: "DEMO".into(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flight_starts_north_of_the_centre_heading_east_in_a_right_turn() {
        let start = ownship(0.0);
        assert!(start.position.latitude_deg > CENTRE_DEG.0);
        assert!((start.position.longitude_deg - CENTRE_DEG.1).abs() < 1e-9);
        assert_eq!(start.position.track_true_deg, 90.0);
        assert!(start.attitude.roll_deg > 0.0);
    }

    #[test]
    fn the_aircraft_moves_at_the_speed_it_reports() {
        let (a, b) = (ownship(10.0).position, ownship(11.0).position);
        let north = (b.latitude_deg - a.latitude_deg) * METRES_PER_DEG;
        let east =
            (b.longitude_deg - a.longitude_deg) * METRES_PER_DEG * CENTRE_DEG.0.to_radians().cos();
        assert!((north.hypot(east) - GROUND_SPEED_MS).abs() < 0.1);
    }

    #[test]
    fn the_other_aircraft_is_across_the_circle() {
        let other = traffic(0.0).remove(0);
        assert!(other.latitude_deg < CENTRE_DEG.0);
        assert!((other.track_true_deg - 270.0).abs() < 1e-9);
    }
}
