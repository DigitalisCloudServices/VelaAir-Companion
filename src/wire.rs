// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounds-checked little-endian reading for datagrams and packets from a simulator.

/// Reads fields one after another; every read is `None` past the end.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    /// A reader at the start of `bytes`.
    #[must_use]
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    /// The next `count` bytes.
    pub(crate) fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.rest.split_at_checked(count)?;
        self.rest = tail;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }

    /// The next byte.
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.array().map(u8::from_le_bytes)
    }

    /// The next 16-bit unsigned integer.
    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    /// The next 32-bit unsigned integer.
    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    /// The next 32-bit signed integer.
    pub(crate) fn i32(&mut self) -> Option<i32> {
        self.array().map(i32::from_le_bytes)
    }

    /// The next 32-bit float, only when it is finite.
    pub(crate) fn f32(&mut self) -> Option<f32> {
        self.array().map(f32::from_le_bytes).filter(|v| v.is_finite())
    }

    /// The next 64-bit float, only when it is finite.
    pub(crate) fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_le_bytes).filter(|v| v.is_finite())
    }

    /// A text field of fixed `width`, up to its first NUL.
    pub(crate) fn text(&mut self, width: usize) -> Option<String> {
        let field = self.bytes(width)?;
        let text = field.split(|&b| b == 0).next().unwrap_or_default();
        Some(String::from_utf8_lossy(text).into_owned())
    }

    /// Everything not yet read.
    pub(crate) fn rest(self) -> &'a [u8] {
        self.rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_read_in_order_and_little_endian() {
        let mut r = Reader::new(&[7, 0x34, 0x12, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
        assert_eq!(r.u8(), Some(7));
        assert_eq!(r.u16(), Some(0x1234));
        assert_eq!(r.u32(), Some(1));
        assert_eq!(r.i32(), Some(-1));
        assert_eq!(r.u8(), None);
    }

    #[test]
    fn a_short_buffer_gives_none_and_keeps_its_bytes() {
        let mut r = Reader::new(&[1, 2]);
        assert_eq!(r.u32(), None);
        assert_eq!(r.u16(), Some(0x0201));
    }

    #[test]
    fn floats_that_are_not_numbers_are_refused() {
        assert_eq!(Reader::new(&f32::NAN.to_le_bytes()).f32(), None);
        assert_eq!(Reader::new(&f64::INFINITY.to_le_bytes()).f64(), None);
        assert_eq!(Reader::new(&1.5f64.to_le_bytes()).f64(), Some(1.5));
    }

    #[test]
    fn text_stops_at_the_first_nul() {
        assert_eq!(Reader::new(b"G-ABCD\0junk").text(11).as_deref(), Some("G-ABCD"));
        assert_eq!(Reader::new(b"FULL").text(4).as_deref(), Some("FULL"));
        assert_eq!(Reader::new(b"abc").text(4), None);
    }
}
