//! What a view is configured with: its [`Size`], the frame [`Layout`] that
//! follows from it, its declared [`Ports`], its [`Hidden`] policy and its
//! [`Timing`].

use std::fmt;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::proto::Format;

/// The largest frame side, in pixels.
pub const MAX_SIDE: u32 = 8192;

/// A view's size in physical pixels, and the display's scale factor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Size {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Physical pixels per point.
    pub scale: f64,
}

impl Size {
    /// A size.
    pub fn new(width: u32, height: u32, scale: f64) -> Self {
        Self {
            width,
            height,
            scale,
        }
    }

    /// The size the host can offer: each side clamped to `1..=`[`MAX_SIDE`],
    /// and a scale that isn't a positive finite number replaced by 1.
    pub fn clamped(self) -> Self {
        let scale = if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        };
        Self::new(
            self.width.clamp(1, MAX_SIDE),
            self.height.clamp(1, MAX_SIDE),
            scale,
        )
    }

    /// Parse `PIPEUI_VIEW_SIZE`, such as `1280x720@2`.
    pub fn parse(text: &str) -> Option<Self> {
        let (dims, scale) = text.split_once('@')?;
        let (width, height) = dims.split_once('x')?;
        Some(Self::new(
            width.parse().ok()?,
            height.parse().ok()?,
            scale.parse().ok()?,
        ))
    }
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}@{}", self.width, self.height, self.scale)
    }
}

/// The shape of one generation's frames.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Layout {
    /// The profile frames travel by: `file`, or a GPU backend's.
    pub profile: String,
    /// The pixel format.
    pub format: Format,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The display's scale factor.
    pub scale: f64,
    /// Bytes per row.
    pub stride: u32,
    /// Bytes per slot.
    pub slot_bytes: u64,
    /// How many slots there are.
    pub slots: u32,
}

impl Layout {
    /// The layout for `size`, with tightly packed rows.
    pub fn new(profile: &str, format: Format, size: Size, slots: u32) -> Self {
        let stride = size.width * 4;
        Self {
            profile: profile.to_owned(),
            format,
            width: size.width,
            height: size.height,
            scale: size.scale,
            stride,
            slot_bytes: u64::from(stride) * u64::from(size.height),
            slots,
        }
    }

    /// Bytes in the whole frames file.
    pub fn file_bytes(&self) -> u64 {
        self.slot_bytes * u64::from(self.slots)
    }
}

/// How a mime type's values travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MimeClass {
    /// `application/json` or `…+json`: `data` holds any JSON value.
    Json,
    /// `text/…`: `data` holds a string.
    Text,
    /// Anything else: `base64` holds the bytes.
    Binary,
}

impl MimeClass {
    /// How values of `mime` travel.
    pub fn of(mime: &str) -> Self {
        let essence = mime.split(';').next().unwrap_or_default().trim();
        if essence == "application/json" || essence.ends_with("+json") {
            Self::Json
        } else if essence.starts_with("text/") {
            Self::Text
        } else {
            Self::Binary
        }
    }

    /// How an agent writes a value of this class, for error hints.
    pub fn wire_form(self) -> &'static str {
        match self {
            Self::Json => "a JSON value in `data`",
            Self::Text => "a string in `data`",
            Self::Binary => "the bytes as base64 in `base64`",
        }
    }
}

/// A port value.
#[derive(Debug, Clone, PartialEq)]
pub enum PortData {
    /// A JSON value, for a JSON mime.
    Json(Value),
    /// Text, for a `text/…` mime.
    Text(String),
    /// Bytes, for any other mime.
    Bytes(Vec<u8>),
}

impl PortData {
    /// The class of mime this value belongs to.
    pub fn class(&self) -> MimeClass {
        match self {
            Self::Json(_) => MimeClass::Json,
            Self::Text(_) => MimeClass::Text,
            Self::Bytes(_) => MimeClass::Binary,
        }
    }

    /// The value's size in bytes: serialised JSON, UTF-8 text or raw bytes.
    pub fn len(&self) -> usize {
        match self {
            Self::Json(value) => serde_json::to_vec(value).map_or(0, |bytes| bytes.len()),
            Self::Text(text) => text.len(),
            Self::Bytes(bytes) => bytes.len(),
        }
    }

    /// Whether the value is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Whether an in port holds a value or carries events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortKind {
    /// The latest value is kept and sent again after every `welcome`.
    Value,
    /// Each value is sent once, to a connected app only.
    Event,
}

/// A port the host sends values on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InPort {
    /// Its name.
    pub name: String,
    /// The mime of its values.
    pub mime: String,
    /// Value or event.
    pub kind: PortKind,
}

/// A port the app may emit on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutPort {
    /// Its name.
    pub name: String,
    /// The mime of its values.
    pub mime: String,
}

/// A view's declared data ports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ports {
    /// Host to app.
    pub inputs: Vec<InPort>,
    /// App to host.
    pub outputs: Vec<OutPort>,
}

impl Ports {
    /// Add an in port.
    pub fn input(mut self, name: &str, mime: &str, kind: PortKind) -> Self {
        self.inputs.push(InPort {
            name: name.to_owned(),
            mime: mime.to_owned(),
            kind,
        });
        self
    }

    /// Add an out port.
    pub fn output(mut self, name: &str, mime: &str) -> Self {
        self.outputs.push(OutPort {
            name: name.to_owned(),
            mime: mime.to_owned(),
        });
        self
    }
}

/// What the host does while the view is hidden.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Hidden {
    /// Hold frames, and withhold `release` and `shown`, so the app idles.
    #[default]
    Throttle,
    /// The same, and also tell the app with `visible`.
    Pause,
}

/// The protocol's timers. The defaults are the protocol's; tests and the
/// conformance harness may shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// How long after connecting the app has to send `hello`.
    pub hello: Duration,
    /// How long without a frame, while visible, before the view is stalled.
    pub stall: Duration,
    /// The resize debounce's trailing edge.
    pub resize: Duration,
    /// The shortest gap between two emits on one port.
    pub emit: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            hello: Duration::from_secs(2),
            stall: Duration::from_secs(5),
            resize: Duration::from_millis(50),
            emit: Duration::from_millis(10),
        }
    }
}

#[cfg(test)]
mod tests;
