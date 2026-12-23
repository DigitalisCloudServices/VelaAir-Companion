// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The `XGPS`, `XATT` and `XTRAFFIC` text datagrams EFB apps read on UDP port 49002.
//!
//! Units follow the published format: `XGPS` is metres and metres per second, `XTRAFFIC` is feet,
//! feet per minute and knots. This is the only place where anything leaves SI units.
//!
//! A value no aircraft can have gives no message at all. The receiving app then shows that the
//! data stopped, which is honest; a wrong position is not.

use crate::model::{Attitude, Position, Traffic};

/// The sender name fused to each keyword.
const NAME: &str = "Vela Air Companion";

const M_PER_FT: f64 = 0.3048;
const MS_PER_KT: f64 = 1852.0 / 3600.0;
const MS_PER_FPM: f64 = M_PER_FT / 60.0;

/// Below the Dead Sea to above any airliner, metres.
const ALTITUDE_M: (f64, f64) = (-1_000.0, 20_000.0);
const MAX_GROUND_SPEED_MS: f64 = 700.0;
const MAX_VERTICAL_SPEED_MS: f64 = 200.0;
const MAX_ADDRESS: u32 = 0x00ff_ffff;
const MAX_CALLSIGN_CHARS: usize = 8;

/// A compass angle rounded to `decimals`, with 360 written as 0.
fn compass(angle_deg: f64, decimals: usize) -> String {
    let text = format!("{:.decimals$}", angle_deg.rem_euclid(360.0));
    if text.starts_with("360") { format!("{:.decimals$}", 0.0) } else { text }
}

fn valid_place(latitude_deg: f64, longitude_deg: f64, altitude_m: f64) -> bool {
    (-90.0..=90.0).contains(&latitude_deg)
        && (-180.0..=180.0).contains(&longitude_deg)
        && (ALTITUDE_M.0..=ALTITUDE_M.1).contains(&altitude_m)
}

fn valid_speed(ground_speed_ms: f64) -> bool {
    (0.0..=MAX_GROUND_SPEED_MS).contains(&ground_speed_ms)
}

/// The `XGPS` datagram for our own position.
#[must_use]
pub fn gps(p: &Position) -> Option<String> {
    let valid = valid_place(p.latitude_deg, p.longitude_deg, p.altitude_msl_m)
        && valid_speed(p.ground_speed_ms)
        && p.track_true_deg.is_finite();
    valid.then(|| {
        format!(
            "XGPS{NAME},{:.6},{:.6},{:.1},{},{:.1}",
            p.longitude_deg,
            p.latitude_deg,
            p.altitude_msl_m,
            compass(p.track_true_deg, 2),
            p.ground_speed_ms,
        )
    })
}

/// The `XATT` datagram for our own attitude.
///
/// The nine empty fields at the end are there because Garmin Pilot reads only 13-field messages.
#[must_use]
pub fn attitude(a: &Attitude) -> Option<String> {
    let valid = a.heading_true_deg.is_finite()
        && (-90.0..=90.0).contains(&a.pitch_deg)
        && (-180.0..=180.0).contains(&a.roll_deg);
    valid.then(|| {
        format!(
            "XATT{NAME},{},{:.1},{:.1},,,,,,,,,",
            compass(a.heading_true_deg, 1),
            a.pitch_deg,
            a.roll_deg
        )
    })
}

/// The characters of `callsign` an EFB accepts, at most eight.
fn clean_callsign(callsign: &str) -> String {
    callsign
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(MAX_CALLSIGN_CHARS)
        .collect()
}

/// The `XTRAFFIC` datagram for one other aircraft.
#[must_use]
pub fn traffic(t: &Traffic) -> Option<String> {
    let valid = t.address <= MAX_ADDRESS
        && valid_place(t.latitude_deg, t.longitude_deg, t.altitude_msl_m)
        && valid_speed(t.ground_speed_ms)
        && t.track_true_deg.is_finite()
        && t.vertical_speed_ms.abs() <= MAX_VERTICAL_SPEED_MS;
    valid.then(|| {
        format!(
            "XTRAFFIC{NAME},{},{:.6},{:.6},{:.1},{:.1},{},{},{:.1},{}",
            t.address,
            t.latitude_deg,
            t.longitude_deg,
            t.altitude_msl_m / M_PER_FT,
            t.vertical_speed_ms / MS_PER_FPM,
            u8::from(t.airborne),
            compass(t.track_true_deg, 1),
            t.ground_speed_ms / MS_PER_KT,
            clean_callsign(&t.callsign),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn position() -> Position {
        // The worked example in ForeFlight's published format: XGPSMy Sim,-80.11,34.55,1200.1,359.05,55.6
        Position {
            latitude_deg: 34.55,
            longitude_deg: -80.11,
            altitude_msl_m: 1200.1,
            track_true_deg: 359.05,
            ground_speed_ms: 55.6,
        }
    }

    fn target() -> Traffic {
        Traffic {
            address: 168,
            latitude_deg: 33.853_971_81,
            longitude_deg: -118.323_776_1,
            altitude_msl_m: 1_000.0 * 0.3048,
            vertical_speed_ms: -5.08,
            airborne: true,
            track_true_deg: 68.2,
            ground_speed_ms: 126.0 * 1852.0 / 3600.0,
            callsign: "KS6".into(),
        }
    }

    #[test]
    fn gps_puts_longitude_first_in_metres() {
        assert_eq!(
            gps(&position()).unwrap(),
            "XGPSVela Air Companion,-80.110000,34.550000,1200.1,359.05,55.6"
        );
    }

    #[test]
    fn attitude_is_heading_pitch_roll() {
        let a = Attitude { heading_true_deg: 180.2, pitch_deg: 0.1, roll_deg: -12.0 };
        assert_eq!(attitude(&a).unwrap(), "XATTVela Air Companion,180.2,0.1,-12.0,,,,,,,,,");
    }

    #[test]
    fn traffic_is_in_feet_feet_per_minute_and_knots() {
        assert_eq!(
            traffic(&target()).unwrap(),
            "XTRAFFICVela Air Companion,168,33.853972,-118.323776,1000.0,-1000.0,1,68.2,126.0,KS6"
        );
    }

    #[test]
    fn an_angle_that_rounds_up_to_360_is_written_as_north() {
        let p = Position { track_true_deg: 359.999, ..position() };
        assert!(gps(&p).unwrap().contains(",0.00,"));
        assert_eq!(compass(-90.0, 1), "270.0");
    }

    #[test]
    fn a_callsign_keeps_only_what_an_efb_accepts() {
        assert_eq!(clean_callsign(" G-ABCD "), "G-ABCD");
        assert_eq!(clean_callsign("A,B\u{e9}C"), "ABC");
        assert_eq!(clean_callsign("SPEEDBIRD12"), "SPEEDBIR");
    }

    #[test]
    fn impossible_positions_are_not_sent() {
        let p = position();
        for bad in [
            Position { latitude_deg: 90.1, ..p },
            Position { longitude_deg: -180.1, ..p },
            Position { altitude_msl_m: 20_001.0, ..p },
            Position { ground_speed_ms: -0.1, ..p },
            Position { ground_speed_ms: 701.0, ..p },
            Position { track_true_deg: f64::NAN, ..p },
        ] {
            assert_eq!(gps(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn impossible_attitudes_are_not_sent() {
        let a = Attitude { heading_true_deg: 1.0, pitch_deg: 0.0, roll_deg: 0.0 };
        assert_eq!(attitude(&Attitude { heading_true_deg: f64::NAN, ..a }), None);
        assert_eq!(attitude(&Attitude { pitch_deg: 91.0, ..a }), None);
        assert_eq!(attitude(&Attitude { roll_deg: -181.0, ..a }), None);
    }

    #[test]
    fn impossible_traffic_is_not_sent() {
        for bad in [
            Traffic { address: 0x0100_0000, ..target() },
            Traffic { latitude_deg: f64::NAN, ..target() },
            Traffic { ground_speed_ms: 701.0, ..target() },
            Traffic { track_true_deg: f64::NAN, ..target() },
            Traffic { vertical_speed_ms: 201.0, ..target() },
        ] {
            assert_eq!(traffic(&bad), None, "{bad:?}");
        }
    }

    proptest! {
        #[test]
        fn gps_is_always_six_printable_fields(
            lat in -90.0..=90.0f64, lon in -180.0..=180.0f64, alt in -1000.0..=20_000.0f64,
            track in -720.0..=720.0f64, speed in 0.0..=700.0f64,
        ) {
            let text = gps(&Position {
                latitude_deg: lat, longitude_deg: lon, altitude_msl_m: alt,
                track_true_deg: track, ground_speed_ms: speed,
            }).unwrap();
            let fields: Vec<_> = text.split(',').collect();
            prop_assert_eq!(fields.len(), 6);
            prop_assert!(text.bytes().all(|b| (0x20..0x7f).contains(&b)));
            let sent: f64 = fields[4].parse().unwrap();
            prop_assert!((0.0..360.0).contains(&sent));
        }
    }
}
