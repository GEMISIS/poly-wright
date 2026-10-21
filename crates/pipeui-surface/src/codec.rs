//! The line codec, sans-IO: [`LineDecoder`] splits a byte stream into
//! `\n`-terminated lines under a hard cap, and [`encode`] writes one message
//! as a line. Nothing here panics or allocates past the cap.

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The largest line, in bytes, for every message but `port` and `emit`.
pub const MAX_LINE: usize = 64 * 1024;

/// The most data a `port` or `emit` carries, in bytes (base64 counts its
/// decoded size).
pub const MAX_PORT_DATA: usize = 1024 * 1024;

/// The largest `port` or `emit` line: [`MAX_PORT_DATA`] as base64, plus a
/// [`MAX_LINE`] envelope. The decoder's hard cap.
pub const MAX_LONG_LINE: usize = MAX_PORT_DATA.div_ceil(3) * 4 + MAX_LINE;

/// A line went past the decoder's cap before its `\n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLong {
    /// How many bytes the line had reached.
    pub len: usize,
}

/// Splits bytes into lines.
#[derive(Debug, Clone)]
pub struct LineDecoder {
    /// Bytes not yet returned as a line.
    buf: Vec<u8>,
    /// How much of `buf` is known to hold no `\n`.
    scanned: usize,
    /// The longest line accepted, without its `\n`.
    cap: usize,
}

impl LineDecoder {
    /// A decoder that accepts lines up to `cap` bytes.
    pub fn new(cap: usize) -> Self {
        Self {
            buf: Vec::new(),
            scanned: 0,
            cap,
        }
    }

    /// Add bytes read from the stream.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next complete line, without its `\n`; `None` until one has
    /// arrived. A line longer than the cap is an error, after which the
    /// stream can't be resynchronised and should be closed.
    pub fn next_line(&mut self) -> Result<Option<Vec<u8>>, TooLong> {
        let found = self
            .buf
            .iter()
            .skip(self.scanned)
            .position(|&byte| byte == b'\n');
        let Some(offset) = found else {
            self.scanned = self.buf.len();
            return self.within_cap(self.buf.len()).map(|()| None);
        };
        let end = self.scanned + offset;
        self.scanned = 0;
        self.within_cap(end)?;
        let rest = self.buf.split_off(end + 1);
        let mut line = std::mem::replace(&mut self.buf, rest);
        line.truncate(end);
        Ok(Some(line))
    }

    /// Whether bytes of an unfinished line are waiting.
    pub fn has_partial(&self) -> bool {
        !self.buf.is_empty()
    }

    /// `Ok` when a line of `len` bytes is within the cap.
    fn within_cap(&self, len: usize) -> Result<(), TooLong> {
        if len > self.cap {
            Err(TooLong { len })
        } else {
            Ok(())
        }
    }
}

/// `message` as one JSON line ending in `\n`.
pub fn encode<T: Serialize>(message: &T) -> Vec<u8> {
    let mut line = serde_json::to_vec(message).unwrap_or_default();
    line.push(b'\n');
    line
}

/// A line as a message, with a message that says what was wrong.
pub fn decode<T: DeserializeOwned>(line: &[u8]) -> Result<T, String> {
    let text =
        std::str::from_utf8(line).map_err(|error| format!("the line is not UTF-8 ({error})"))?;
    serde_json::from_str(text).map_err(|error| format!("the line is not a valid message: {error}"))
}

#[cfg(test)]
mod tests;
