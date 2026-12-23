// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! X-Plane's 63 slots for other aircraft: what to ask for, and the aircraft they hold.
//!
//! Asking for every value of every slot would be nearly a thousand requests. So we watch only the
//! identity of each slot, and ask for the rest of a slot while an aircraft is in it.

use super::protocol::dataref_request;
use crate::model::{Traffic, ground_vector};

/// Slot 0 is our own aircraft.
const SLOTS: std::ops::RangeInclusive<u32> = 1..=63;
const TARGETS: &str = "sim/cockpit2/tcas/targets";
/// Numbers for each slot: the identity, the seven details, then the eight callsign letters.
const NUMBERS_PER_SLOT: u32 = 16;
const DETAILS: [&str; 7] = ["lat", "lon", "ele", "vx", "vy", "vz", "weight_on_wheels"];
const CALLSIGN_LETTERS: usize = 8;

const ADDRESS_BITS: u32 = 0x00ff_ffff;

#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    identity: f32,
    details: [Option<f32>; DETAILS.len()],
    letters: [Option<f32>; CALLSIGN_LETTERS],
}

/// Every slot, as last heard.
#[derive(Debug)]
pub(super) struct TrafficTable {
    /// Index 0 is unused, so that a slot's number is its index.
    slots: Vec<Slot>,
}

impl TrafficTable {
    pub(super) fn new() -> Self {
        Self { slots: SLOTS.map(|_| Slot::default()).chain([Slot::default()]).collect() }
    }

    /// The requests that watch the identity of every slot.
    pub(super) fn watch_requests(hz: u8) -> impl Iterator<Item = Vec<u8>> {
        SLOTS.map(move |slot| {
            dataref_request(hz, slot * NUMBERS_PER_SLOT, &format!("{TARGETS}/modeS_id[{slot}]"))
        })
    }

    /// The requests that stop everything this table has asked for.
    pub(super) fn stop_requests(&self) -> impl Iterator<Item = Vec<u8>> {
        let used = (0..).zip(&self.slots).filter(|(_, slot)| slot.identity != 0.0);
        Self::watch_requests(0).chain(used.flat_map(|(number, _)| detail_requests(number, 0)))
    }

    /// Take in one value. Returns requests to send, when an aircraft has come into or left a slot.
    pub(super) fn ingest(&mut self, index: u32, value: f32) -> Vec<Vec<u8>> {
        let number = index / NUMBERS_PER_SLOT;
        let field = (index % NUMBERS_PER_SLOT) as usize;
        let slot = self.slots.get_mut(number as usize).filter(|_| SLOTS.contains(&number));
        let Some(slot) = slot else { return Vec::new() };
        if field == 0 {
            return slot.identify(number, value);
        }
        let detail = slot.details.iter_mut().chain(&mut slot.letters).nth(field - 1);
        if let Some(detail) = detail {
            *detail = Some(value);
        }
        Vec::new()
    }

    /// Every aircraft whose details have all arrived.
    pub(super) fn aircraft(&self) -> Vec<Traffic> {
        let mut found: Vec<Traffic> = Vec::new();
        for mut aircraft in self.slots.iter().filter_map(Slot::aircraft) {
            // Identities arrive rounded (see `address`), so two can look the same.
            while found.iter().any(|other| other.address == aircraft.address) {
                aircraft.address = (aircraft.address + 1) & ADDRESS_BITS;
            }
            found.push(aircraft);
        }
        found
    }
}

impl Slot {
    fn identify(&mut self, number: u32, identity: f32) -> Vec<Vec<u8>> {
        #[expect(clippy::float_cmp, reason = "the same identity always arrives as the same bits")]
        if identity == self.identity {
            return Vec::new();
        }
        let (was_empty, is_empty) = (self.identity == 0.0, identity == 0.0);
        // Another aircraft: nothing known about the last one applies to it.
        *self = Self { identity, ..Self::default() };
        if was_empty == is_empty {
            return Vec::new();
        }
        detail_requests(number, u8::from(!is_empty)).collect()
    }

    fn aircraft(&self) -> Option<Traffic> {
        if self.identity == 0.0 {
            return None;
        }
        let [latitude, longitude, altitude, east, up, south, on_wheels] =
            self.details.map(|detail| detail.map(f64::from));
        let (ground_speed_ms, track_true_deg) = ground_vector(east?, -south?);
        Some(Traffic {
            address: address(self.identity),
            latitude_deg: latitude?,
            longitude_deg: longitude?,
            altitude_msl_m: altitude?,
            vertical_speed_ms: up?,
            airborne: on_wheels? == 0.0,
            track_true_deg,
            ground_speed_ms,
            callsign: self.callsign(),
        })
    }

    fn callsign(&self) -> String {
        let letters = self.letters.iter().map_while(|letter| *letter);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "each value is one byte of text; anything else becomes a NUL or is dropped later"
        )]
        let letters = letters.map(|letter| letter as u8).take_while(|letter| *letter != 0);
        letters.map(char::from).collect()
    }
}

/// Ask for the details of a slot `hz` times a second; 0 stops it.
fn detail_requests(slot: u32, hz: u8) -> impl Iterator<Item = Vec<u8>> {
    let details = DETAILS.iter().map(move |name| format!("{TARGETS}/position/{name}[{slot}]"));
    let first = slot * 8;
    let letters = (first..first + 8).map(|letter| format!("{TARGETS}/flight_id[{letter}]"));
    (slot * NUMBERS_PER_SLOT + 1..)
        .zip(details.chain(letters))
        .map(move |(index, dataref)| dataref_request(hz, index, &dataref))
}

/// The 24-bit address in a slot's identity.
///
/// X-Plane sends every number as a 32-bit float. A plain identity arrives exactly. One marked as
/// a real aircraft's has its top bit set, so it is negative and its last digits are rounded.
fn address(identity: f32) -> u32 {
    #[expect(clippy::cast_possible_truncation, reason = "the float holds a 32-bit integer")]
    let identity = identity as i32;
    identity.cast_unsigned() & ADDRESS_BITS
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOT: u32 = 3;
    const FIRST: u32 = SLOT * NUMBERS_PER_SLOT;

    fn fill(table: &mut TrafficTable, slot: u32, identity: f32) {
        let first = slot * NUMBERS_PER_SLOT;
        table.ingest(first, identity);
        for (index, value) in (first + 1..).zip([51.0, -1.0, 900.0, 0.0, 2.0, -60.0, 0.0]) {
            table.ingest(index, value);
        }
        for (index, letter) in (first + 8..).zip(*b"G-AB\0\0\0\0") {
            table.ingest(index, f32::from(letter));
        }
    }

    #[test]
    fn every_slot_but_our_own_is_watched() {
        let requests: Vec<_> = TrafficTable::watch_requests(1).collect();
        assert_eq!(requests.len(), 63);
        assert_eq!(requests[0], dataref_request(1, 16, "sim/cockpit2/tcas/targets/modeS_id[1]"));
    }

    #[test]
    fn a_full_slot_is_an_aircraft() {
        let mut table = TrafficTable::new();
        fill(&mut table, SLOT, 1234.0);
        let aircraft = table.aircraft();
        assert_eq!(aircraft.len(), 1);
        assert_eq!(aircraft[0].address, 1234);
        assert_eq!((aircraft[0].ground_speed_ms, aircraft[0].track_true_deg), (60.0, 0.0));
        assert_eq!((aircraft[0].vertical_speed_ms, aircraft[0].airborne), (2.0, true));
        assert_eq!(aircraft[0].callsign, "G-AB");
    }

    #[test]
    fn an_aircraft_waits_until_every_detail_has_arrived() {
        let mut table = TrafficTable::new();
        table.ingest(FIRST, 1234.0);
        table.ingest(FIRST + 1, 51.0);
        assert_eq!(table.aircraft().len(), 0);
    }

    #[test]
    fn details_are_asked_for_while_a_slot_is_in_use() {
        let mut table = TrafficTable::new();
        let start = table.ingest(FIRST, 1234.0);
        assert_eq!(start.len(), 15);
        let latitude = "sim/cockpit2/tcas/targets/position/lat[3]";
        assert_eq!(start[0], dataref_request(1, FIRST + 1, latitude));
        let last_letter = "sim/cockpit2/tcas/targets/flight_id[31]";
        assert_eq!(start[14], dataref_request(1, FIRST + 15, last_letter));
        assert_eq!(table.ingest(FIRST, 1234.0).len(), 0);
        assert_eq!(table.stop_requests().count(), 63 + 15);
        let stop = table.ingest(FIRST, 0.0);
        assert_eq!(stop[0], dataref_request(0, FIRST + 1, latitude));
    }

    #[test]
    fn a_new_aircraft_in_a_slot_does_not_inherit_the_last_one() {
        let mut table = TrafficTable::new();
        fill(&mut table, SLOT, 1234.0);
        assert_eq!(table.ingest(FIRST, 99.0).len(), 0);
        assert_eq!(table.aircraft().len(), 0);
    }

    #[test]
    fn real_addresses_stay_distinct_after_rounding() {
        #[expect(clippy::cast_precision_loss, reason = "X-Plane rounds them in the same way")]
        let real = |address: u32| (address | 0x8000_0000).cast_signed() as f32;
        let mut table = TrafficTable::new();
        fill(&mut table, 1, real(0x0040_0001));
        fill(&mut table, 2, real(0x0040_0002));
        let addresses: Vec<_> = table.aircraft().iter().map(|a| a.address).collect();
        assert_eq!(addresses, vec![0x0040_0000, 0x0040_0001]);
    }

    #[test]
    fn numbers_we_never_asked_for_are_ignored() {
        // Slot 0 is our own aircraft, and its numbers carry other values, such as the version.
        assert_eq!(TrafficTable::new().ingest(0, 121_400.0).len(), 0);
        assert_eq!(TrafficTable::new().ingest(u32::MAX, 1.0).len(), 0);
    }
}
