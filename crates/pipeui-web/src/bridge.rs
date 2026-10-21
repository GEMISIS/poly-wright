//! `window.pipeui`'s messages: what a page posts, checked here before
//! anything leaves the host, and what the host delivers back.
//!
//! The page posts JSON through the webview's IPC channel, each with a `t`:
//!
//! | `t` | Other fields | Meaning |
//! |---|---|---|
//! | `hello` | none | the page (re)loaded: it is sent the theme, and is not ready |
//! | `ready` | none | `pipeui.ready()`: replay the latest value of every accepted port |
//! | `emit` | `port`, `mime`, `encoding`, `data` | `pipeui.emit(port, value)` |
//! | `focus`, `blur` | none | the page took or gave up the keyboard |
//! | `problem` | `kind`, `text` | the page failed: an error, a rejection, a load, or blocked code ([`crate::problems`]) |
//!
//! An emit is checked against the instance's declared output ports: the
//! port must be one, the media type must fit it, and the payload is at
//! most [`MAX_EMIT`] bytes once decoded. Anything else (an unknown `t`, a
//! missing field, a message that is not JSON or is larger than
//! [`MAX_MESSAGE`]) is refused.
//!
//! The host delivers with `window.__pipeui_host.deliver({port, seq, mime,
//! encoding, data})` ([`Delivery`]): `json` data is the value itself,
//! `utf8` a string, `base64` bytes, and `url` an address the page loads
//! (a payload over [`crate::pipe::INLINE_MAX`] bytes, or a file).

use std::sync::Arc;

use pipeui_core::mime::Mime;
use pipeui_core::payload::{Payload, PortMode, Signal};
use pipeui_core::wellknown::{FILE_REF, FileRef};
use serde_json::{Value, json};

use crate::page::Ports;
use crate::pipe::{INLINE_MAX, PipeStore, Piped};
use crate::problems::{PageProblem, ProblemKind};
use crate::{Urls, base64};

/// The most bytes an emitted payload holds, once decoded.
pub const MAX_EMIT: usize = 2 * 1024 * 1024;

/// The largest message a page may post, in bytes: an emit of
/// [`MAX_EMIT`] bytes in base64, with room for its fields.
pub const MAX_MESSAGE: usize = MAX_EMIT / 3 * 4 + 64 * 1024;

/// How a delivery's or an emit's data is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// A string.
    Utf8,
    /// The JSON value itself.
    Json,
    /// Bytes, in standard base64.
    Base64,
    /// An address the page loads.
    Url,
}

impl Encoding {
    /// Its name in a message.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Utf8 => "utf8",
            Self::Json => "json",
            Self::Base64 => "base64",
            Self::Url => "url",
        }
    }

    /// The encoding named `name`.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Utf8, Self::Json, Self::Base64, Self::Url]
            .into_iter()
            .find(|encoding| encoding.as_str() == name)
    }
}

/// A message from a page.
#[derive(Debug, Clone, PartialEq)]
pub enum PageMessage {
    /// The page (re)loaded.
    Hello,
    /// The page listens: replay the latest values.
    Ready,
    /// The page took the keyboard.
    Focus,
    /// The page gave the keyboard up.
    Blur,
    /// The page sent a value.
    Emit {
        /// The output port.
        port: String,
        /// Its media type, as written.
        mime: String,
        /// How `data` is written.
        encoding: Encoding,
        /// The data.
        data: Value,
    },
    /// The page reported a problem.
    Problem(PageProblem),
}

/// Read a page's message.
///
/// # Errors
///
/// Why it is not one.
pub fn parse(body: &str) -> Result<PageMessage, String> {
    if body.len() > MAX_MESSAGE {
        return Err(format!("a message is larger than {MAX_MESSAGE} bytes"));
    }
    let value: Value =
        serde_json::from_str(body).map_err(|e| format!("a message isn't JSON: {e}"))?;
    let text = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("a message needs a \"{name}\" string"))
    };
    match value.get("t").and_then(Value::as_str) {
        Some("hello") => Ok(PageMessage::Hello),
        Some("ready") => Ok(PageMessage::Ready),
        Some("focus") => Ok(PageMessage::Focus),
        Some("blur") => Ok(PageMessage::Blur),
        Some("emit") => {
            let encoding = text("encoding")?;
            Ok(PageMessage::Emit {
                port: text("port")?.to_owned(),
                mime: text("mime")?.to_owned(),
                encoding: Encoding::parse(encoding)
                    .ok_or_else(|| format!("{encoding:?} is not an encoding"))?,
                data: value.get("data").cloned().unwrap_or(Value::Null),
            })
        }
        Some("problem") => {
            let kind = text("kind")?;
            let kind = ProblemKind::parse(kind)
                .ok_or_else(|| format!("{kind:?} is not a kind of problem"))?;
            Ok(PageMessage::Problem(PageProblem::new(kind, text("text")?)))
        }
        Some(other) => Err(format!(
            "{other:?} is not a message; they are hello, ready, emit, focus, blur and problem"
        )),
        None => Err("a message has no \"t\"".to_owned()),
    }
}

/// A value a page emitted, checked: for the UI to hand to the panel's
/// engine as the element's event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emitted {
    /// The view: its instance key.
    pub key: String,
    /// The output port.
    pub port: String,
    /// What it sent, as the port delivers: a value, an event or a chunk.
    pub signal: Signal,
}

/// The payload of an emit on `port` of `mime`, its `data` written in
/// `encoding`, checked against `ports`, wrapped as the port delivers.
///
/// # Errors
///
/// Why it is refused: an undeclared port, a media type that doesn't fit
/// it, data that doesn't match its encoding, or more than [`MAX_EMIT`]
/// bytes.
pub fn check_emit(
    ports: &Ports,
    port: &str,
    mime: &str,
    encoding: Encoding,
    data: &Value,
) -> Result<Signal, String> {
    let declared = ports.emit(port).ok_or_else(|| {
        let names: Vec<&str> = ports.emits.iter().map(|port| port.name.as_str()).collect();
        format!(
            "this page declares no output port {port:?}; it has [{}]",
            names.join(", ")
        )
    })?;
    let mime = Mime::parse(mime).map_err(|e| format!("{port}: {e}"))?;
    if !declared.fits(&mime) {
        return Err(format!("{port} doesn't send {mime}"));
    }
    let bytes = match (encoding, data) {
        (Encoding::Utf8, Value::String(text)) => text.as_bytes().to_vec(),
        (Encoding::Json, value) if mime.is_json() => value.to_string().into_bytes(),
        (Encoding::Json, _) => return Err(format!("{port}: JSON data needs a JSON media type")),
        (Encoding::Base64, Value::String(text)) => {
            base64::decode(text).ok_or_else(|| format!("{port}: the data isn't base64"))?
        }
        (Encoding::Url, _) => return Err(format!("{port}: a page can't emit an address")),
        (_, _) => {
            return Err(format!(
                "{port}: {} data must be a string",
                encoding.as_str()
            ));
        }
    };
    if bytes.len() > MAX_EMIT {
        return Err(format!("{port}: at most {MAX_EMIT} bytes can be emitted"));
    }
    let payload = Payload::new(mime, Arc::from(bytes));
    Ok(match declared.mode {
        PortMode::Value => Signal::Value(payload),
        PortMode::Event => Signal::Event(payload),
        PortMode::Stream => Signal::Chunk(payload),
    })
}

/// One delivery to a page's `pipeui.on` listeners.
#[derive(Debug, Clone, PartialEq)]
pub struct Delivery {
    /// The input port.
    pub port: String,
    /// Its number, rising per view.
    pub seq: u64,
    /// What it is.
    pub mime: String,
    /// How `data` is written.
    pub encoding: Encoding,
    /// The data.
    pub data: Value,
    /// The file's name, for a file.
    pub name: Option<String>,
    /// For the end of a stream, why it ended early (`""` when it didn't).
    pub end: Option<String>,
}

impl Delivery {
    /// The delivery as the page gets it.
    pub fn to_json(&self) -> Value {
        let mut out = json!({
            "port": self.port,
            "seq": self.seq,
            "mime": self.mime,
            "encoding": self.encoding.as_str(),
            "data": self.data,
        });
        if let Some(name) = &self.name {
            out["name"] = json!(name);
        }
        if let Some(why) = &self.end {
            out["end"] = json!(true);
            out["error"] = json!(why);
        }
        out
    }
}

/// How [`encode`] hands a payload over.
#[derive(Debug, Clone, Copy)]
pub struct Encoder<'a> {
    /// How addresses are spelled.
    pub urls: Urls,
    /// Where payloads handed over by address go.
    pub pipes: &'a PipeStore,
    /// The view.
    pub key: &'a str,
}

/// `signal` on `port`, numbered `seq`, as the page gets it: a file
/// reference and anything over [`INLINE_MAX`] bytes by address, JSON as
/// itself, text as a string, and other bytes in base64.
///
/// # Errors
///
/// Why it can't be handed over: a file reference that isn't one, or a
/// payload larger than the pipe store.
pub fn encode(to: &Encoder<'_>, port: &str, seq: u64, signal: &Signal) -> Result<Delivery, String> {
    let delivery = |mime: String, encoding, data| Delivery {
        port: port.to_owned(),
        seq,
        mime,
        encoding,
        data,
        name: None,
        end: None,
    };
    let payload = match signal {
        Signal::Value(payload) | Signal::Event(payload) | Signal::Chunk(payload) => payload,
        Signal::End(end) => {
            let mut out = delivery(String::new(), Encoding::Json, Value::Null);
            out.end = Some(end.error.clone().unwrap_or_default());
            return Ok(out);
        }
    };
    let mime = payload.mime.to_string();
    if payload.mime.essence() == FILE_REF {
        let file: FileRef = payload
            .from_json()
            .map_err(|e| format!("{port}: not a file reference: {e}"))?;
        pipeui_core::path::check(&file.path)
            .map_err(|why| format!("{port}: {}: {why}", file.path))?;
        let file_mime = file
            .mime
            .as_deref()
            .and_then(|text| Mime::parse(text).ok())
            .unwrap_or_else(|| Mime::for_path(&file.path));
        let name = file
            .path
            .rsplit_once('/')
            .map_or(file.path.as_str(), |(_, name)| name);
        let neighbours = file_mime.subtype() == "gltf";
        let url = to.urls.pipe_url(to.key, port, seq, Some(name));
        let mut out = delivery(file_mime.to_string(), Encoding::Url, json!(url));
        out.name = Some(name.to_owned());
        let piped = Piped::File {
            path: file.path.clone(),
            mime: file_mime,
            neighbours,
        };
        return to.pipes.put(to.key, port, seq, piped).map(|()| out);
    }
    if payload.len() > INLINE_MAX {
        to.pipes
            .put(to.key, port, seq, Piped::Bytes(payload.clone()))?;
        let url = to.urls.pipe_url(to.key, port, seq, None);
        return Ok(delivery(mime, Encoding::Url, json!(url)));
    }
    let text = payload.as_text().ok();
    Ok(match (payload.as_json(), text) {
        (Ok(value), _) if payload.mime.is_json() => delivery(mime, Encoding::Json, value),
        (_, Some(text)) if payload.mime.is_text() => delivery(mime, Encoding::Utf8, json!(text)),
        _ => delivery(mime, Encoding::Base64, json!(base64::encode(&payload.data))),
    })
}

#[cfg(test)]
mod tests;
