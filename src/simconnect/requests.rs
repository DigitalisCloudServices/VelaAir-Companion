// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The packets we send: open the connection, say which values we want, and ask for them.

const HEADER_BYTES: usize = 16;
/// The protocol of MSFS 2020, which MSFS 2024 also accepts.
const PROTOCOL: u32 = 5;
const REQUEST_FLAG: u32 = 0xf000_0000;
const NAME_BYTES: usize = 256;

const OPEN: u32 = 0x01;
const ADD_TO_DEFINITION: u32 = 0x0c;
const REQUEST_ON_OBJECT: u32 = 0x0e;
const REQUEST_ON_TYPE: u32 = 0x0f;

/// The user's own aircraft, wherever a request names an object.
const USER_OBJECT: u32 = 0;
const EVERY_VISUAL_FRAME: u32 = 2;
/// The furthest `SimConnect` looks, metres.
const TRAFFIC_RADIUS_M: u32 = 200_000;
const NO_DATUM_ID: u32 = u32::MAX;

/// The kinds of value we ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueType {
    F64,
    /// 32 bytes of text.
    Text32,
}

impl ValueType {
    fn code(self) -> u32 {
        match self {
            Self::F64 => 4,
            Self::Text32 => 6,
        }
    }
}

/// The kinds of aircraft that can be asked for together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Aeroplanes,
    Helicopters,
}

impl Kind {
    fn code(self) -> u32 {
        match self {
            Self::Aeroplanes => 2,
            Self::Helicopters => 3,
        }
    }
}

/// Builds packets, numbering each from 0 so that a refusal can name one.
#[derive(Debug, Default)]
pub(super) struct Requests {
    sent: u32,
}

impl Requests {
    /// The first packet of a connection.
    pub(super) fn open(&mut self) -> Vec<u8> {
        // The client version Microsoft's own library for MSFS 2020 gives: 11.0.62651.3.
        self.packet(OPEN, |p| {
            text(p, "Vela Air Companion");
            number(p, 0);
            p.extend(b"\0HK\0");
            for part in [11, 0, 62_651, 3] {
                number(p, part);
            }
        })
    }

    /// Add one simulation variable to the list `definition`. `unit` is empty for text.
    pub(super) fn define(
        &mut self,
        definition: u32,
        name: &str,
        unit: &str,
        value: ValueType,
    ) -> Vec<u8> {
        self.packet(ADD_TO_DEFINITION, |p| {
            number(p, definition);
            text(p, name);
            text(p, unit);
            number(p, value.code());
            p.extend(0f32.to_le_bytes());
            number(p, NO_DATUM_ID);
        })
    }

    /// Ask for `definition` of our own aircraft at every frame drawn, which goes on in a menu.
    pub(super) fn watch_own(&mut self, request: u32, definition: u32) -> Vec<u8> {
        self.packet(REQUEST_ON_OBJECT, |p| {
            for value in [request, definition, USER_OBJECT, EVERY_VISUAL_FRAME, 0, 0, 0, 0] {
                number(p, value);
            }
        })
    }

    /// Ask once for `definition` of every aircraft of one kind.
    pub(super) fn ask_all(&mut self, request: u32, definition: u32, kind: Kind) -> Vec<u8> {
        self.packet(REQUEST_ON_TYPE, |p| {
            for value in [request, definition, TRAFFIC_RADIUS_M, kind.code()] {
                number(p, value);
            }
        })
    }

    fn packet(&mut self, function: u32, body: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let sequence = self.sent;
        self.sent = self.sent.wrapping_add(1);
        let mut content = Vec::new();
        body(&mut content);
        let size = u32::try_from(HEADER_BYTES + content.len()).unwrap_or(u32::MAX);
        let mut packet = Vec::with_capacity(HEADER_BYTES + content.len());
        for value in [size, PROTOCOL, REQUEST_FLAG | function, sequence] {
            number(&mut packet, value);
        }
        packet.extend(content);
        packet
    }
}

fn number(packet: &mut Vec<u8>, value: u32) {
    packet.extend(value.to_le_bytes());
}

/// A text field of fixed width, filled with NULs.
fn text(packet: &mut Vec<u8>, value: &str) {
    let end = packet.len() + NAME_BYTES;
    packet.extend(value.bytes().take(NAME_BYTES - 1));
    packet.resize(end, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Turn hex into bytes, where `[n]` stands for `n` NUL bytes.
    fn bytes(hex: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut rest = hex;
        while !rest.is_empty() {
            if let Some((count, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
                out.resize(out.len() + count.parse::<usize>().unwrap(), 0);
                rest = after;
            } else {
                out.push(u8::from_str_radix(&rest[..2], 16).unwrap());
                rest = &rest[2..];
            }
        }
        out
    }

    /// Each packet as node-simconnect 4.2.1 sent it for the same calls, captured on 2026-12-23.
    #[test]
    fn packets_match_those_of_node_simconnect() {
        let mut requests = Requests::default();
        assert_eq!(
            requests.open(),
            bytes(
                "2801000005000000010000f00000000056656c612041697220436f6d70616e696f6e[243]\
                 484b000b00000000000000bbf4000003000000"
            )
        );
        assert_eq!(
            requests.define(1, "PLANE LATITUDE", "degrees", ValueType::F64),
            bytes(
                "20020000050000000c0000f00100000001000000504c414e45204c41544954554445[242]\
                 64656772656573[249]0400000000000000ffffffff"
            )
        );
        assert_eq!(
            requests.define(2, "ATC ID", "", ValueType::Text32),
            bytes(
                "20020000050000000c0000f00200000002000000415443204944[506]\
                 0600000000000000ffffffff"
            )
        );
        assert_eq!(
            requests.watch_own(1, 1),
            bytes(
                "30000000050000000e0000f0030000000100000001000000000000000200000000000000\
                 000000000000000000000000"
            )
        );
        assert_eq!(
            requests.ask_all(2, 2, Kind::Aeroplanes),
            bytes("20000000050000000f0000f0040000000200000002000000400d030002000000")
        );
    }

    #[test]
    fn helicopters_are_asked_for_by_their_own_number() {
        let packet = Requests::default().ask_all(3, 2, Kind::Helicopters);
        assert_eq!(packet[28..], 3u32.to_le_bytes());
    }
}
