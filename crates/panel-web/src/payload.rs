//! What travels over a web view's ports: typed values ([`Payload`]),
//! delivered as [`Signal`]s in the way each port takes them ([`PortMode`]).
//!
//! - A `value` port holds the latest value; an equal value (by its
//!   [`ContentHash`]) is not resent.
//! - A `stream` port sends [`Signal::Chunk`]s, then one [`Signal::End`].
//! - An `event` port sends discrete [`Signal::Event`]s; nothing is replayed.

use std::fmt;
use std::sync::Arc;

use panel_spec::hash::ContentHash;
use panel_spec::mime::Mime;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
        ContentHash::of_parts(&[self.mime.to_string().as_bytes(), &[0], &self.data])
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
    /// The lowercase name the bridge uses.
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
    /// The stream is over.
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
        let a = Payload::text("1");
        let b = Payload::json(&json!(1));
        assert_ne!(a.hash(), b.hash(), "same bytes, different types");
        assert_eq!(a.hash(), Payload::text("1").hash());
        assert_eq!(a.hash(), ContentHash::of(b"text/plain\x001"));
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
