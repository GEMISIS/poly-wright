//! What travels on a pipe: [`Payload`]s, carried as a [`Signal`] according to
//! the port's [`PortMode`].
//!
//! - A `value` port is hot: its latest [`Signal::Value`] is replayed to late
//!   subscribers, and an equal value (by [`ContentHash`]) is not resent.
//! - A `stream` port sends [`Signal::Chunk`]s, then one [`Signal::End`].
//!   A stream reaches a value port only through `collect: true` on the pipe
//!   (up to [`MAX_COLLECT`] bytes) or a `lines`-mode transform.
//! - An `event` port sends discrete [`Signal::Event`]s; nothing is replayed.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mime::Mime;

/// The most bytes `collect: true` gathers from a stream before it fails the
/// pipe with a diagnostic.
pub const MAX_COLLECT: usize = 16 * 1024 * 1024;

/// One immutable, typed value. Cloning shares the bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload {
    /// What the bytes are.
    pub mime: Mime,
    /// The bytes.
    pub data: Arc<[u8]>,
}

/// Why a payload could not be read as asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PayloadError {
    /// The bytes are not UTF-8.
    NotText,
    /// The bytes are not the JSON asked for; the parser's message.
    Json(String),
}

impl fmt::Display for PayloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotText => f.write_str("the value is not UTF-8 text"),
            Self::Json(why) => write!(f, "the value is not the JSON expected: {why}"),
        }
    }
}

impl std::error::Error for PayloadError {}

impl Payload {
    /// `data` as `mime`.
    pub fn new(mime: Mime, data: Arc<[u8]>) -> Self {
        Self { mime, data }
    }

    /// `text` as `text/plain`.
    pub fn text(text: &str) -> Self {
        Self::new(Mime::text_plain(), Arc::from(text.as_bytes()))
    }

    /// `value` as `application/json`.
    pub fn json(value: &Value) -> Self {
        Self::json_as(Mime::json(), value)
    }

    /// `value` serialized compactly, labelled `mime` (a `+json` type or one
    /// with a schema parameter).
    pub fn json_as(mime: Mime, value: &Value) -> Self {
        Self::new(mime, Arc::from(value.to_string().into_bytes()))
    }

    /// The bytes as UTF-8 text.
    pub fn as_text(&self) -> Result<&str, PayloadError> {
        std::str::from_utf8(&self.data).map_err(|_| PayloadError::NotText)
    }

    /// The bytes parsed as JSON.
    pub fn as_json(&self) -> Result<Value, PayloadError> {
        self.from_json()
    }

    /// The bytes parsed as JSON into `T`.
    pub fn from_json<T: DeserializeOwned>(&self) -> Result<T, PayloadError> {
        serde_json::from_slice(&self.data).map_err(|e| PayloadError::Json(e.to_string()))
    }

    /// How many bytes it holds.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Whether it holds no bytes.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// The hash that deduplicates values: of the media type (with its
    /// parameters) and the bytes, so equal bytes of different types differ.
    pub fn hash(&self) -> ContentHash {
        let mut hash = Fnv::new();
        hash.write(self.mime.to_string().as_bytes());
        hash.write(&[0]);
        hash.write(&self.data);
        ContentHash(hash.0)
    }
}

/// A stable 64-bit FNV-1a hash of some bytes: equal across runs, builds and
/// platforms, so it can be persisted (write echoes, remembered approvals,
/// conflict bases). Displayed and serialized as 16 lowercase hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContentHash(pub u64);

impl ContentHash {
    /// The hash of `bytes` alone (no media type): what a file's content
    /// hashes to.
    pub fn of(bytes: &[u8]) -> Self {
        let mut hash = Fnv::new();
        hash.write(bytes);
        Self(hash.0)
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

impl FromStr for ContentHash {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.len() != 16 {
            return Err(format!("{text:?} is not 16 hex digits"));
        }
        u64::from_str_radix(text, 16)
            .map(Self)
            .map_err(|_| format!("{text:?} is not 16 hex digits"))
    }
}

impl TryFrom<String> for ContentHash {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ContentHash> for String {
    fn from(hash: ContentHash) -> Self {
        hash.to_string()
    }
}

/// FNV-1a, 64-bit.
struct Fnv(u64);

impl Fnv {
    /// The offset basis.
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    /// Fold in `bytes`.
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// How a port delivers payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortMode {
    /// Hot: the latest value, replayed to late subscribers.
    #[default]
    Value,
    /// Chunks, then an end marker.
    Stream,
    /// Discrete signals, never replayed.
    Event,
}

impl PortMode {
    /// The lowercase name the document uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Stream => "stream",
            Self::Event => "event",
        }
    }
}

/// How a stream ended.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StreamEnd {
    /// Why it ended early, or `None` when it finished normally.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One delivery on a port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// A value port's new value.
    Value(Payload),
    /// A discrete event.
    Event(Payload),
    /// The next piece of a stream; the stream's media type is each chunk's.
    Chunk(Payload),
    /// The stream is over. The next chunk starts a new stream (a renderer
    /// such as `log` keeps what it has unless told to `clear`).
    End(StreamEnd),
}

impl Signal {
    /// The payload it carries, if any.
    pub fn payload(&self) -> Option<&Payload> {
        match self {
            Self::Value(payload) | Self::Event(payload) | Self::Chunk(payload) => Some(payload),
            Self::End(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_and_json_round_trip() {
        let text = Payload::text("héllo");
        assert_eq!(text.mime, Mime::text_plain());
        assert_eq!(text.as_text(), Ok("héllo"));
        assert_eq!(text.len(), 6);
        assert!(!text.is_empty());

        let json = Payload::json(&json!({"a": [1, 2]}));
        assert_eq!(json.mime, Mime::json());
        assert_eq!(json.as_json(), Ok(json!({"a": [1, 2]})));
        assert_eq!(
            json.from_json::<std::collections::BTreeMap<String, Vec<u8>>>()
                .unwrap()["a"],
            vec![1, 2]
        );
        assert!(Payload::text("").is_empty());
    }

    #[test]
    fn bad_bytes_say_why() {
        let binary = Payload::new(Mime::octet_stream(), Arc::from(&[0xff_u8, 0xfe][..]));
        assert_eq!(binary.as_text(), Err(PayloadError::NotText));
        let err = Payload::text("{").as_json().unwrap_err();
        assert!(
            err.to_string()
                .starts_with("the value is not the JSON expected: "),
            "{err}"
        );
        assert_eq!(
            PayloadError::NotText.to_string(),
            "the value is not UTF-8 text"
        );
    }

    #[test]
    fn hashes_are_stable_and_typed() {
        // FNV-1a test vectors.
        assert_eq!(ContentHash::of(b""), ContentHash(0xcbf2_9ce4_8422_2325));
        assert_eq!(ContentHash::of(b"a"), ContentHash(0xaf63_dc4c_8601_ec8c));
        let a = Payload::text("1");
        let b = Payload::json(&json!(1));
        assert_ne!(a.hash(), b.hash(), "same bytes, different types");
        assert_eq!(a.hash(), Payload::text("1").hash());
    }

    #[test]
    fn hashes_display_and_parse_as_hex() {
        let hash = ContentHash::of(b"a");
        assert_eq!(hash.to_string(), "af63dc4c8601ec8c");
        assert_eq!("af63dc4c8601ec8c".parse(), Ok(hash));
        assert!("af63".parse::<ContentHash>().is_err());
        assert!("zz63dc4c8601ec8c".parse::<ContentHash>().is_err());
        let json = serde_json::to_string(&hash).unwrap();
        assert_eq!(json, r#""af63dc4c8601ec8c""#);
        assert_eq!(serde_json::from_str::<ContentHash>(&json).unwrap(), hash);
    }

    #[test]
    fn modes_and_signals() {
        assert_eq!(PortMode::default(), PortMode::Value);
        for (mode, name) in [
            (PortMode::Value, "value"),
            (PortMode::Stream, "stream"),
            (PortMode::Event, "event"),
        ] {
            assert_eq!(mode.as_str(), name);
            assert_eq!(serde_json::to_value(mode).unwrap(), json!(name));
        }
        let text = Payload::text("x");
        for signal in [
            Signal::Value(text.clone()),
            Signal::Event(text.clone()),
            Signal::Chunk(text.clone()),
        ] {
            assert_eq!(signal.payload(), Some(&text));
        }
        assert_eq!(Signal::End(StreamEnd::default()).payload(), None);
    }
}
