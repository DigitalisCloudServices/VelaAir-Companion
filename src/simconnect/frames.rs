// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The packets we receive: cutting the stream into packets, and reading the few kinds we use.

use std::io;

use crate::wire::Reader;

/// Size, protocol and kind.
const HEADER_BYTES: usize = 12;
/// Far more than anything we ask for; a larger size means the stream is not `SimConnect`.
const MAX_PACKET_BYTES: usize = 65_536;

const EXCEPTION: u32 = 1;
const OPEN: u32 = 2;
const QUIT: u32 = 3;
const OBJECT_DATA: u32 = 8;
const OBJECT_DATA_BY_TYPE: u32 = 9;

/// The values of one aircraft, in the order they were defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ObjectData {
    /// The request this answers.
    pub(super) request: u32,
    pub(super) object: u32,
    /// Which one this is of `out_of`, from 1. Both are 0 when there is no aircraft at all.
    pub(super) entry: u32,
    pub(super) out_of: u32,
    pub(super) values: Vec<u8>,
}

/// A packet from the simulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Packet {
    /// The simulator accepted us. The text is its internal name.
    Open(String),
    /// The simulator is closing.
    Quit,
    /// It refused the request with this number.
    Exception {
        code: u32,
        request_number: u32,
    },
    Object(ObjectData),
    /// Anything we did not ask for.
    Other,
}

/// Joins what arrives into packets.
#[derive(Debug, Default)]
pub(super) struct FrameBuffer {
    bytes: Vec<u8>,
}

impl FrameBuffer {
    pub(super) fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// The next whole packet, or none until more has arrived.
    ///
    /// # Errors
    /// When the stream cannot be `SimConnect`. There is no way to find the next packet after that.
    pub(super) fn next(&mut self) -> io::Result<Option<Packet>> {
        let Some(size) = Reader::new(&self.bytes).u32() else { return Ok(None) };
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        if !(HEADER_BYTES..=MAX_PACKET_BYTES).contains(&size) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a SimConnect stream"));
        }
        if self.bytes.len() < size {
            return Ok(None);
        }
        let packet: Vec<u8> = self.bytes.drain(..size).collect();
        Ok(Some(read(&packet).unwrap_or(Packet::Other)))
    }
}

fn read(packet: &[u8]) -> Option<Packet> {
    let mut reader = Reader::new(packet);
    let (_size, _protocol, kind) = (reader.u32()?, reader.u32()?, reader.u32()?);
    match kind {
        OPEN => reader.text(256).map(Packet::Open),
        QUIT => Some(Packet::Quit),
        EXCEPTION => Some(Packet::Exception { code: reader.u32()?, request_number: reader.u32()? }),
        OBJECT_DATA | OBJECT_DATA_BY_TYPE => object(&mut reader).map(Packet::Object),
        _ => None,
    }
}

fn object(reader: &mut Reader<'_>) -> Option<ObjectData> {
    let (request, object) = (reader.u32()?, reader.u32()?);
    let (_definition, _flags) = (reader.u32()?, reader.u32()?);
    let (entry, out_of, _count) = (reader.u32()?, reader.u32()?, reader.u32()?);
    Some(ObjectData { request, object, entry, out_of, values: reader.rest().to_vec() })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A packet as the simulator sends it.
    pub(in crate::simconnect) fn packet(kind: u32, content: &[u8]) -> Vec<u8> {
        let size = u32::try_from(HEADER_BYTES + content.len()).unwrap();
        let mut packet = Vec::new();
        for value in [size, 5, kind] {
            packet.extend(value.to_le_bytes());
        }
        packet.extend(content);
        packet
    }

    pub(in crate::simconnect) fn open_packet(name: &str) -> Vec<u8> {
        let mut content = name.as_bytes().to_vec();
        content.resize(256 + 40, 0);
        packet(OPEN, &content)
    }

    pub(in crate::simconnect) fn object_packet(data: &ObjectData) -> Vec<u8> {
        let mut content = Vec::new();
        for value in [data.request, data.object, 1, 0, data.entry, data.out_of, 1] {
            content.extend(value.to_le_bytes());
        }
        content.extend(&data.values);
        packet(OBJECT_DATA_BY_TYPE, &content)
    }

    pub(in crate::simconnect) fn quit_packet() -> Vec<u8> {
        packet(QUIT, &[])
    }

    pub(in crate::simconnect) fn exception_packet(code: u32, request_number: u32) -> Vec<u8> {
        let numbers = [code, request_number, 0];
        packet(EXCEPTION, &numbers.map(u32::to_le_bytes).concat())
    }

    fn data() -> ObjectData {
        ObjectData { request: 2, object: 77, entry: 1, out_of: 3, values: vec![1, 2, 3] }
    }

    #[test]
    fn packets_are_found_however_the_stream_is_cut() {
        let stream =
            [open_packet("KittyHawk"), object_packet(&data()), exception_packet(7, 4)].concat();
        let mut frames = FrameBuffer::default();
        let mut found = Vec::new();
        for piece in stream.chunks(5) {
            frames.push(piece);
            found.extend(frames.next().unwrap());
        }
        assert_eq!(
            found,
            vec![
                Packet::Open("KittyHawk".into()),
                Packet::Object(data()),
                Packet::Exception { code: 7, request_number: 4 },
            ]
        );
    }

    #[test]
    fn several_packets_in_one_piece_are_all_found() {
        let mut frames = FrameBuffer::default();
        frames.push(&[quit_packet(), packet(99, &[]), packet(OBJECT_DATA, &[0; 8])].concat());
        assert_eq!(frames.next().unwrap(), Some(Packet::Quit));
        assert_eq!(frames.next().unwrap(), Some(Packet::Other));
        // Object data too short to read is not used.
        assert_eq!(frames.next().unwrap(), Some(Packet::Other));
        assert_eq!(frames.next().unwrap(), None);
    }

    #[test]
    fn a_stream_that_is_something_else_is_refused() {
        for start in [*b"HTTP", [0; 4], 11u32.to_le_bytes()] {
            let mut frames = FrameBuffer::default();
            frames.push(&start);
            assert!(frames.next().is_err());
        }
    }
}
