// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Bounded UTF-8 NDJSON framing for structured executables.

use std::io::{self, BufRead, Read, Write};

use ix_trace_rs::implements;
use serde::{
    de::{self, DeserializeOwned},
    Deserialize, Deserializer, Serialize,
};
use serde_json::value::RawValue;

use super::{Frame, ProtocolError, ProtocolErrorCode as Code, MAX_FRAME_BYTES, MAX_FRAME_DEPTH};

/// Reads one typed frame, or returns `None` for EOF at a frame boundary.
///
/// A failed decode is terminal for the exchange. The caller owns pipe scheduling
/// and deadlines. This method can block on a blocking reader.
#[implements("FR-002-AC-5")]
pub fn read_frame<M: DeserializeOwned>(
    reader: &mut impl BufRead,
) -> Result<Option<Frame<M>>, ProtocolError> {
    let mut bytes = Vec::new();
    let limit = u64::try_from(MAX_FRAME_BYTES)
        .map_err(|_| ProtocolError::new(Code::FrameTooLarge, "invalid frame limit"))?;
    reader
        .take(limit)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| ProtocolError::new(Code::Io, "could not read protocol frame"))?;

    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.last() != Some(&b'\n') {
        if bytes.len() == MAX_FRAME_BYTES {
            return Err(frame_too_large());
        }
        return Err(ProtocolError::new(
            Code::TruncatedFrame,
            "frame is missing its terminating line feed",
        ));
    }
    bytes.pop();
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(&bytes);
    if bytes.contains(&b'\r') {
        return Err(malformed());
    }
    // Raw provider objects preserve bytes, so check the entire input for UTF-8 first.
    let source = std::str::from_utf8(bytes).map_err(|_| malformed())?;
    if !source.trim_start().starts_with('{') {
        return Err(malformed());
    }
    check_depth(bytes)?;
    serde_json::from_str(source)
        .map(Some)
        .map_err(|_| malformed())
}

pub(super) fn deserialize_object<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    // Serde struct visitors also accept sequences. Require JSON objects without
    // normalizing duplicate keys before decoding with the owning type.
    let raw = <&RawValue>::deserialize(deserializer)?;
    if !raw.get().starts_with('{') {
        return Err(de::Error::custom("expected a protocol object"));
    }
    serde_json::from_str(raw.get()).map_err(de::Error::custom)
}

/// Encodes and flushes one bounded frame. A frame outside the limits writes no bytes.
///
/// A pipe write or flush failure is terminal because bytes may already be visible
/// to the other endpoint.
#[implements("FR-002-AC-5")]
pub fn write_frame<M: Serialize>(
    writer: &mut impl Write,
    frame: &Frame<M>,
) -> Result<(), ProtocolError> {
    let mut encoded = bounded_json(frame)?;
    if encoded.contains(&b'\n') || encoded.contains(&b'\r') {
        return Err(malformed());
    }
    encoded.push(b'\n');
    writer
        .write_all(&encoded)
        .and_then(|()| writer.flush())
        .map_err(|_| ProtocolError::new(Code::Io, "could not flush protocol frame"))
}

pub(super) fn bounded_json(value: &impl Serialize) -> Result<Vec<u8>, ProtocolError> {
    let mut buffer = FrameBuffer::default();
    match serde_json::to_writer(&mut buffer, value) {
        Ok(()) => Ok(buffer.bytes),
        Err(_) => Err(buffer.failure.unwrap_or_else(malformed)),
    }
}

#[derive(Default)]
struct FrameBuffer {
    bytes: Vec<u8>,
    nesting: Nesting,
    failure: Option<ProtocolError>,
}

impl Write for FrameBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let limits = if bytes.len() > (MAX_FRAME_BYTES - 1).saturating_sub(self.bytes.len()) {
            Err(frame_too_large())
        } else {
            self.nesting.consume(bytes)
        };
        if let Err(error) = limits {
            self.failure = Some(error.clone());
            return Err(io::Error::other(error));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
enum StringState {
    #[default]
    Outside,
    Inside,
    Escaped,
}

#[derive(Default)]
struct Nesting {
    depth: usize,
    string: StringState,
}

impl Nesting {
    fn consume(&mut self, bytes: &[u8]) -> Result<(), ProtocolError> {
        use StringState::{Escaped, Inside, Outside};

        // Only count containers. The JSON parser owns syntax and delimiter pairing.
        for &byte in bytes {
            match (&self.string, byte) {
                (Outside, b'{' | b'[') => {
                    if self.depth == MAX_FRAME_DEPTH {
                        return Err(ProtocolError::new(
                            Code::FrameTooDeep,
                            "frame exceeds the v1 depth limit",
                        ));
                    }
                    self.depth += 1;
                }
                (Outside, b'}' | b']') => self.depth = self.depth.saturating_sub(1),
                (Outside, b'"') | (Escaped, _) => self.string = Inside,
                (Inside, b'"') => self.string = Outside,
                (Inside, b'\\') => self.string = Escaped,
                _ => {}
            }
        }
        Ok(())
    }
}

pub(super) fn check_depth(bytes: &[u8]) -> Result<(), ProtocolError> {
    Nesting::default().consume(bytes)
}

fn frame_too_large() -> ProtocolError {
    ProtocolError::new(Code::FrameTooLarge, "frame exceeds the v1 byte limit")
}

pub(super) fn malformed() -> ProtocolError {
    ProtocolError::new(Code::MalformedFrame, "invalid structured protocol data")
}
