// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! X-Plane's UDP messages: asking for data (`RPOS`, `RREF`) and reading the replies.

use std::net::SocketAddr;

use crate::model::{Attitude, Ownship, Position, ground_vector};
use crate::wire::Reader;

/// The port X-Plane listens on unless the user changed it.
pub(super) const DEFAULT_PORT: u16 = 49_000;

const HEADER_BYTES: usize = 5;
const DATAREF_BYTES: usize = 400;

/// Ask for our own aircraft `hz` times a second; 0 stops it.
pub(super) fn position_request(hz: u8) -> Vec<u8> {
    let mut packet = b"RPOS\0".to_vec();
    packet.extend(hz.to_string().bytes());
    packet.push(0);
    packet
}

/// Ask for one dataref `hz` times a second under our own number `index`; 0 stops it.
pub(super) fn dataref_request(hz: u8, index: u32, dataref: &str) -> Vec<u8> {
    let mut packet = b"RREF\0".to_vec();
    packet.extend(u32::from(hz).to_le_bytes());
    packet.extend(index.to_le_bytes());
    packet.extend(dataref.bytes());
    packet.resize(HEADER_BYTES + 8 + DATAREF_BYTES, 0);
    packet
}

/// A message from X-Plane.
#[derive(Debug, PartialEq)]
pub(super) enum Reply {
    Ownship(Ownship),
    /// Values with the numbers we asked for them under.
    Datarefs(Vec<(u32, f32)>),
}

/// Read a datagram, or none when it is not one we asked for or is damaged.
pub(super) fn reply(datagram: &[u8]) -> Option<Reply> {
    let mut reader = Reader::new(datagram);
    // The byte after the four letters differs between versions.
    match reader.bytes(HEADER_BYTES)?.get(..4)? {
        b"RPOS" => ownship(&mut reader).map(Reply::Ownship),
        b"RREF" => Some(Reply::Datarefs(datarefs(&mut reader))),
        _ => None,
    }
}

fn ownship(reader: &mut Reader<'_>) -> Option<Ownship> {
    let longitude_deg = reader.f64()?;
    let latitude_deg = reader.f64()?;
    let altitude_msl_m = reader.f64()?;
    let _above_ground_m = reader.f32()?;
    let pitch_deg = f64::from(reader.f32()?);
    let heading_true_deg = f64::from(reader.f32()?);
    let roll_deg = f64::from(reader.f32()?);
    let east_ms = f64::from(reader.f32()?);
    let _up_ms = reader.f32()?;
    let south_ms = f64::from(reader.f32()?);
    let (ground_speed_ms, track_true_deg) = ground_vector(east_ms, -south_ms);
    Some(Ownship {
        position: Position {
            latitude_deg,
            longitude_deg,
            altitude_msl_m,
            track_true_deg,
            ground_speed_ms,
        },
        attitude: Attitude { heading_true_deg, pitch_deg, roll_deg },
    })
}

fn datarefs(reader: &mut Reader<'_>) -> Vec<(u32, f32)> {
    let mut values = Vec::new();
    while let Some(pair) = reader.bytes(8) {
        let mut pair = Reader::new(pair);
        if let (Some(index), Some(value)) = (pair.u32(), pair.f32()) {
            values.push((index, value));
        }
    }
    values
}

/// The port in X-Plane's announcement of itself, or none when it is something else.
pub(super) fn beacon_port(datagram: &[u8]) -> Option<u16> {
    const FORMAT: u8 = 1;
    const XPLANE: i32 = 1;
    const MASTER: u32 = 1;
    let mut reader = Reader::new(datagram);
    let header = reader.bytes(HEADER_BYTES)?;
    let (format, _minor) = (reader.u8()?, reader.u8()?);
    let (program, _version, role) = (reader.i32()?, reader.i32()?, reader.u32()?);
    let port = reader.u16()?;
    let ours = header == b"BECN\0" && format == FORMAT && program == XPLANE && role == MASTER;
    ours.then_some(port)
}

/// Where to look for X-Plane, best first.
pub(super) fn candidates(
    chosen: Option<SocketAddr>,
    announced: Option<SocketAddr>,
) -> Vec<SocketAddr> {
    chosen.map_or_else(
        || {
            let here = SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT));
            std::iter::once(here).chain(announced).collect()
        },
        |address| vec![address],
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A reply laid out as in the published description, `<4sxdddffffffffff`.
    pub(in crate::xplane) fn rpos_packet() -> Vec<u8> {
        let mut packet = b"RPOS4".to_vec();
        for value in [-1.5f64, 51.75, 600.0] {
            packet.extend(value.to_le_bytes());
        }
        // Above ground, pitch, heading, roll; east, up, south; roll, pitch and yaw rates.
        for value in [500.0f32, 2.0, 95.0, -10.0, 30.0, 1.0, 40.0, 0.0, 0.0, 0.0] {
            packet.extend(value.to_le_bytes());
        }
        packet
    }

    /// An announcement, laid out as `<4sxBBiiIH` and the computer's name.
    pub(in crate::xplane) fn beacon_packet(program: i32, role: u32, port: u16) -> Vec<u8> {
        let mut packet = b"BECN\0\x01\x02".to_vec();
        packet.extend(program.to_le_bytes());
        packet.extend(121_000i32.to_le_bytes());
        packet.extend(role.to_le_bytes());
        packet.extend(port.to_le_bytes());
        packet.extend(b"sim-pc\0");
        packet
    }

    #[test]
    fn requests_match_the_published_layout() {
        assert_eq!(position_request(60), b"RPOS\x0060\0");
        let packet = dataref_request(1, 258, "sim/test");
        assert_eq!(packet.len(), 413);
        assert_eq!(&packet[..13], b"RREF\0\x01\0\0\0\x02\x01\0\0");
        assert_eq!(&packet[13..22], b"sim/test\0");
    }

    #[test]
    fn a_position_reply_becomes_our_aircraft() {
        let Some(Reply::Ownship(own)) = reply(&rpos_packet()) else { panic!("not a position") };
        assert_eq!((own.position.latitude_deg, own.position.longitude_deg), (51.75, -1.5));
        assert_eq!(own.position.altitude_msl_m, 600.0);
        assert_eq!(own.position.ground_speed_ms, 50.0);
        // 30 m/s east and 40 m/s south.
        assert!((own.position.track_true_deg - 143.13).abs() < 0.01);
        assert_eq!(own.attitude.heading_true_deg, 95.0);
        assert_eq!((own.attitude.pitch_deg, own.attitude.roll_deg), (2.0, -10.0));
    }

    #[test]
    fn one_datagram_can_hold_several_datarefs() {
        let mut packet = b"RREF,".to_vec();
        for (index, value) in [(7u32, 1.5f32), (8, f32::NAN), (9, -2.0)] {
            packet.extend(index.to_le_bytes());
            packet.extend(value.to_le_bytes());
        }
        packet.push(0);
        assert_eq!(reply(&packet), Some(Reply::Datarefs(vec![(7, 1.5), (9, -2.0)])));
    }

    #[test]
    fn damaged_and_unknown_datagrams_are_refused() {
        let packet = rpos_packet();
        for length in 0..45 {
            assert_eq!(reply(&packet[..length]), None, "{length} bytes");
        }
        assert_eq!(reply(b"DATA*12345678"), None);
    }

    #[test]
    fn only_the_main_xplane_is_a_beacon() {
        assert_eq!(beacon_port(&beacon_packet(1, 1, 49_000)), Some(49_000));
        assert_eq!(beacon_port(&beacon_packet(2, 1, 49_000)), None);
        assert_eq!(beacon_port(&beacon_packet(1, 2, 49_000)), None);
        assert_eq!(beacon_port(b"BECN\0"), None);
    }

    #[test]
    fn a_chosen_address_is_the_only_candidate() {
        let chosen = "192.168.1.5:49000".parse().unwrap();
        let announced = "192.168.1.6:49000".parse().unwrap();
        assert_eq!(candidates(Some(chosen), Some(announced)), vec![chosen]);
        let here = "127.0.0.1:49000".parse().unwrap();
        assert_eq!(candidates(None, Some(announced)), vec![here, announced]);
        assert_eq!(candidates(None, None), vec![here]);
    }
}
