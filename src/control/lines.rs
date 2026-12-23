// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads one JSON value a line, up to a limit.

use std::io;

use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

/// More than any status with a sky full of aircraft.
const MAX_LINE_BYTES: u64 = 1 << 20;

/// The next value, or none at the end.
///
/// # Errors
/// When the connection breaks, a line is too long, or it is not a `T`. The caller then hangs up:
/// a web page can make a browser send to this port, and its first line is never valid.
pub(super) async fn next<T: DeserializeOwned>(
    reader: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    let count = reader.take(MAX_LINE_BYTES).read_until(b'\n', &mut line).await?;
    if count == 0 {
        return Ok(None);
    }
    serde_json::from_slice(&line).map(Some).map_err(io::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn each_line_is_a_value_and_the_end_is_none() {
        let mut reader = &b"1\n22\n"[..];
        assert_eq!(next::<u32>(&mut reader).await.unwrap(), Some(1));
        assert_eq!(next::<u32>(&mut reader).await.unwrap(), Some(22));
        assert_eq!(next::<u32>(&mut reader).await.unwrap(), None);
    }

    #[tokio::test]
    async fn anything_else_is_an_error() {
        assert!(next::<u32>(&mut &b"POST / HTTP/1.1\r\n"[..]).await.is_err());
        let endless = tokio::io::repeat(b'1').take(MAX_LINE_BYTES * 2);
        assert!(next::<u32>(&mut tokio::io::BufReader::new(endless)).await.is_err());
    }
}
