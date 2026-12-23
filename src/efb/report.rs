// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a connected app tells us about itself.
//!
//! An app may send these lines. All are optional, and none can control anything:
//!
//! - `APP,<name>,<version>`: which app this is.
//! - `PONG,<number>`: the answer to our `PING,<number>`, which gives the lag.
//! - `SEEN,<positions a second>,<attitudes a second>,<messages not understood>`: what arrived.

use serde::{Deserialize, Serialize};

/// Longer lines are thrown away.
const MAX_LINE_BYTES: usize = 200;
const MAX_NAME_CHARS: usize = 40;

/// What an app says has reached it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// Positions a second.
    pub position_hz: f32,
    /// Attitudes a second.
    pub attitude_hz: f32,
    /// Messages the app could not read.
    pub rejected: u32,
}

/// A line from an app.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Line {
    App(String),
    Pong(u64),
    Seen(Seen),
}

impl Line {
    /// Read one line, or none when it is not one of ours.
    pub(super) fn parse(line: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(line).ok()?.trim();
        let mut fields = text.split(',');
        match (fields.next()?, fields.next()?, fields.next(), fields.next()) {
            ("PONG", number, ..) => number.parse().ok().map(Self::Pong),
            ("APP", name, version, _) => {
                Some(Self::App(printable(&format!("{name} {}", version.unwrap_or_default()))))
            }
            ("SEEN", position_hz, Some(attitude_hz), Some(rejected)) => Some(Self::Seen(Seen {
                position_hz: rate(position_hz)?,
                attitude_hz: rate(attitude_hz)?,
                rejected: rejected.parse().ok()?,
            })),
            _ => None,
        }
    }
}

fn rate(text: &str) -> Option<f32> {
    text.parse().ok().filter(|rate| (0.0..=1_000.0).contains(rate))
}

/// Text safe to show and to write in a log.
fn printable(text: &str) -> String {
    let kept: String = text.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    kept.trim().to_owned()
}

/// Joins what arrives into lines.
#[derive(Debug, Default)]
pub(super) struct LineBuffer {
    line: Vec<u8>,
    too_long: bool,
}

impl LineBuffer {
    /// Add `bytes`, and return the lines they complete that are ours.
    pub(super) fn push(&mut self, bytes: &[u8]) -> Vec<Line> {
        let mut lines = Vec::new();
        for &byte in bytes {
            if byte == b'\n' {
                let line = std::mem::take(&mut self.line);
                if !std::mem::take(&mut self.too_long) {
                    lines.extend(Line::parse(&line));
                }
            } else if self.line.len() < MAX_LINE_BYTES {
                self.line.push(byte);
            } else {
                self.too_long = true;
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_line_is_read() {
        assert_eq!(Line::parse(b"PONG,12\r"), Some(Line::Pong(12)));
        assert_eq!(Line::parse(b"APP,Vela Air,4.2.0"), Some(Line::App("Vela Air 4.2.0".into())));
        assert_eq!(Line::parse(b"APP,Vela Air"), Some(Line::App("Vela Air".into())));
        let seen = Seen { position_hz: 1.0, attitude_hz: 9.8, rejected: 3 };
        assert_eq!(Line::parse(b"SEEN,1.0,9.8,3"), Some(Line::Seen(seen)));
    }

    #[test]
    fn anything_else_is_ignored() {
        for line in ["", "PONG", "PONG,x", "SEEN,1,2", "SEEN,NaN,1,0", "SEEN,1,-1,0", "QUIT,1"] {
            assert_eq!(Line::parse(line.as_bytes()), None, "{line}");
        }
        assert_eq!(Line::parse(b"SEEN,1,1,x"), None);
        assert_eq!(Line::parse(b"APP,\xff"), None);
    }

    #[test]
    fn a_name_cannot_hide_control_characters_or_run_on() {
        assert_eq!(Line::parse(b"APP,\x1b[31mRed,1"), Some(Line::App("[31mRed 1".into())));
        let long = format!("APP,{}", "x".repeat(100));
        assert_eq!(Line::parse(long.as_bytes()), Some(Line::App("x".repeat(40))));
    }

    #[test]
    fn lines_arrive_in_pieces_and_a_long_one_is_thrown_away() {
        let mut buffer = LineBuffer::default();
        assert_eq!(buffer.push(b"PON"), vec![]);
        assert_eq!(buffer.push(b"G,1\nPONG,2\n"), vec![Line::Pong(1), Line::Pong(2)]);
        assert_eq!(buffer.push(&[b'x'; 5_000]), vec![]);
        assert_eq!(buffer.push(b"\nPONG,3\n"), vec![Line::Pong(3)]);
    }
}
