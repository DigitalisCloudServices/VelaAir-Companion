// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The simulation variables we ask for, and the aircraft made from their values.
//!
//! The order of each list is the order of the values in the reply, so a list and its reader below
//! must change together.

use super::frames::ObjectData;
use super::requests::ValueType::{self, F64, Text32};
use crate::model::{Attitude, Ownship, Position, Traffic};
use crate::wire::Reader;

type Variable = (&'static str, &'static str, ValueType);

/// Our own aircraft.
pub(super) const OWN: [Variable; 8] = [
    ("PLANE LATITUDE", "degrees", F64),
    ("PLANE LONGITUDE", "degrees", F64),
    ("PLANE ALTITUDE", "meters", F64),
    ("GPS GROUND TRUE TRACK", "degrees", F64),
    // Not GPS GROUND SPEED, which some aircraft report in the wrong unit.
    ("GROUND VELOCITY", "meters per second", F64),
    ("PLANE HEADING DEGREES TRUE", "degrees", F64),
    ("PLANE PITCH DEGREES", "degrees", F64),
    ("PLANE BANK DEGREES", "degrees", F64),
];

/// Any aircraft. Ours is among them, so the first value says which one that is.
pub(super) const OTHERS: [Variable; 9] = [
    ("IS USER SIM", "bool", F64),
    ("PLANE LATITUDE", "degrees", F64),
    ("PLANE LONGITUDE", "degrees", F64),
    ("PLANE ALTITUDE", "meters", F64),
    ("VERTICAL SPEED", "meters per second", F64),
    ("SIM ON GROUND", "bool", F64),
    // The simulator gives no track for aircraft it moves itself.
    ("PLANE HEADING DEGREES TRUE", "degrees", F64),
    ("GROUND VELOCITY", "meters per second", F64),
    ("ATC ID", "", Text32),
];

/// Whether this is the place beside 0° N 0° E where the simulator keeps aircraft while its menus
/// are open.
fn in_menu(latitude_deg: f64, longitude_deg: f64) -> bool {
    const BOX_DEG: f64 = 0.1;
    latitude_deg.abs() < BOX_DEG && longitude_deg.abs() < BOX_DEG
}

/// Our own aircraft, or none while no flight is loaded.
pub(super) fn ownship(data: &ObjectData) -> Option<Ownship> {
    let mut values = Reader::new(&data.values);
    let position = Position {
        latitude_deg: values.f64()?,
        longitude_deg: values.f64()?,
        altitude_msl_m: values.f64()?,
        track_true_deg: values.f64()?,
        ground_speed_ms: values.f64()?,
    };
    // The simulator counts nose down and left wing down as positive.
    let (heading_true_deg, nose_down, left_down) = (values.f64()?, values.f64()?, values.f64()?);
    let flying = !in_menu(position.latitude_deg, position.longitude_deg);
    flying.then_some(Ownship {
        position,
        attitude: Attitude { heading_true_deg, pitch_deg: -nose_down, roll_deg: -left_down },
    })
}

/// Another aircraft, or none when it is ours, belongs to the menus, or cannot be read.
pub(super) fn other(data: &ObjectData) -> Option<Traffic> {
    let mut values = Reader::new(&data.values);
    let is_ours = values.f64()? != 0.0;
    let traffic = Traffic {
        // The simulator's own number for the aircraft, which it keeps while the aircraft exists.
        address: data.object & 0x00ff_ffff,
        latitude_deg: values.f64()?,
        longitude_deg: values.f64()?,
        altitude_msl_m: values.f64()?,
        vertical_speed_ms: values.f64()?,
        airborne: values.f64()? == 0.0,
        track_true_deg: values.f64()?,
        ground_speed_ms: values.f64()?,
        callsign: values.text(32)?,
    };
    let real = !is_ours && !in_menu(traffic.latitude_deg, traffic.longitude_deg);
    real.then_some(traffic)
}

/// Gathers the replies to one question about every aircraft of a kind.
#[derive(Debug, Default)]
pub(super) struct Batch {
    arriving: Vec<Traffic>,
    complete: Vec<Traffic>,
}

impl Batch {
    /// Take in one reply. True when it is the last, and [`Self::complete`] is new.
    pub(super) fn add(&mut self, data: &ObjectData) -> bool {
        if data.entry <= 1 {
            self.arriving.clear();
        }
        self.arriving.extend(other(data));
        let last = data.entry >= data.out_of;
        if last {
            self.complete = std::mem::take(&mut self.arriving);
        }
        last
    }

    /// The answer to the last question that was answered in full.
    pub(super) fn complete(&self) -> &[Traffic] {
        &self.complete
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn reply(object: u32, numbers: &[f64], text: &str) -> ObjectData {
        let mut values: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        if !text.is_empty() {
            let mut text = text.as_bytes().to_vec();
            text.resize(32, 0);
            values.extend(text);
        }
        ObjectData { request: 1, object, entry: 1, out_of: 1, values }
    }

    pub(in crate::simconnect) fn own_reply(latitude: f64) -> ObjectData {
        reply(1, &[latitude, -1.5, 600.0, 90.0, 50.0, 95.0, -2.0, 10.0], "")
    }

    pub(in crate::simconnect) fn other_reply(object: u32, ours: bool) -> ObjectData {
        let numbers = [f64::from(u8::from(ours)), 51.8, -1.4, 900.0, -2.0, 0.0, 270.0, 60.0];
        reply(object, &numbers, "G-ABCD")
    }

    #[test]
    fn our_aircraft_is_nose_up_and_right_wing_down_positive() {
        let own = ownship(&own_reply(51.75)).unwrap();
        assert_eq!((own.position.latitude_deg, own.position.longitude_deg), (51.75, -1.5));
        assert_eq!(own.position.ground_speed_ms, 50.0);
        assert_eq!((own.attitude.pitch_deg, own.attitude.roll_deg), (2.0, -10.0));
        assert_eq!(own.attitude.heading_true_deg, 95.0);
    }

    #[test]
    fn the_position_in_a_menu_is_not_an_aircraft() {
        let menu = reply(1, &[0.0004, 0.014, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "");
        assert_eq!(ownship(&menu), None);
        // Flying over the equator, or along the Greenwich meridian, is a flight.
        let equator = reply(1, &[0.0, -1.5, 600.0, 90.0, 50.0, 95.0, 0.0, 0.0], "");
        assert!(ownship(&equator).is_some());
        let greenwich = reply(1, &[51.0, 0.0, 600.0, 90.0, 50.0, 95.0, 0.0, 0.0], "");
        assert!(ownship(&greenwich).is_some());
    }

    #[test]
    fn another_aircraft_is_read_and_ours_is_not_traffic() {
        let traffic = other(&other_reply(0x0100_0007, false)).unwrap();
        assert_eq!((traffic.address, traffic.airborne), (7, true));
        assert_eq!(traffic.callsign, "G-ABCD");
        assert_eq!((traffic.vertical_speed_ms, traffic.track_true_deg), (-2.0, 270.0));
        assert_eq!(other(&other_reply(1, true)), None);
    }

    /// In its menus the real MSFS 2020 has a second aircraft, at almost exactly 0, 0.
    #[test]
    fn the_aircraft_the_menus_keep_is_not_traffic() {
        let menu = reply(2, &[0.0, 1.9e-6, -4.0e-7, 1.1, 0.0, 1.0, 359.9, 0.0], "ASXGS");
        assert_eq!(other(&menu), None);
    }

    #[test]
    fn a_short_reply_is_no_aircraft() {
        assert_eq!(ownship(&reply(1, &[51.0, -1.0], "")), None);
        assert_eq!(other(&reply(1, &[0.0, 51.0], "")), None);
    }

    #[test]
    fn a_batch_is_complete_at_its_last_reply() {
        let entry = |object, entry| ObjectData { entry, out_of: 2, ..other_reply(object, false) };
        let mut batch = Batch::default();
        assert!(!batch.add(&entry(5, 1)));
        assert_eq!(batch.complete().len(), 0);
        assert!(batch.add(&entry(6, 2)));
        assert_eq!(batch.complete().len(), 2);
        // The next answer replaces it, also when nobody is left.
        let nobody = ObjectData { entry: 0, out_of: 0, values: Vec::new(), ..entry(0, 0) };
        assert!(batch.add(&nobody));
        assert_eq!(batch.complete().len(), 0);
    }
}
