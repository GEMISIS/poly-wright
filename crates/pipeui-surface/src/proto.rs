//! The wire messages of protocol §2, both directions, as serde types.
//!
//! Each message is one line of JSON with a `"t"` field naming its type.
//! [`AppMsg`] is what an app sends and [`HostMsg`] what the host sends. Both
//! derive both directions so the host and the test client share them.
//! Unknown `t` values decode as `Unknown` and unknown fields are ignored,
//! which is how minor versions stay compatible.

mod input;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

pub use input::{Button, Key, KeyKind, Mod, Pointer, PointerKind, Wheel, WheelUnit};

/// The protocol major version this host speaks.
pub const VERSION: u32 = 1;

/// A message from the app to the host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum AppMsg {
    /// The handshake's first line.
    Hello(Hello),
    /// A slot holds a finished frame.
    Frame(Frame),
    /// A value on one of the app's declared out ports.
    Emit(PortMsg),
    /// The view's title.
    Title {
        /// The title text.
        text: String,
    },
    /// The pointer's shape over the view.
    Cursor {
        /// The shape.
        shape: Cursor,
    },
    /// A line for the panel's log.
    Log {
        /// How serious it is.
        level: LogLevel,
        /// The text.
        text: String,
    },
    /// The app is going away.
    Bye {},
    /// A type this host doesn't know, from a newer minor version: ignored.
    #[serde(other)]
    Unknown,
}

impl AppMsg {
    /// The message's `t` value.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Hello(_) => "hello",
            Self::Frame(_) => "frame",
            Self::Emit(_) => "emit",
            Self::Title { .. } => "title",
            Self::Cursor { .. } => "cursor",
            Self::Log { .. } => "log",
            Self::Bye {} => "bye",
            Self::Unknown => "unknown",
        }
    }
}

/// A message from the host to the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum HostMsg {
    /// The handshake succeeded.
    Welcome(Welcome),
    /// The handshake failed; the host closes the connection next.
    Refuse {
        /// Why.
        code: RefuseCode,
        /// What went wrong, for a person.
        message: String,
    },
    /// A slot is the app's again.
    Release {
        /// The slot.
        slot: u32,
    },
    /// A frame reached the screen.
    Shown {
        /// The frame's `seq`.
        seq: u64,
    },
    /// A new size, file and generation.
    Resize(Resize),
    /// Pointer input.
    Pointer(Pointer),
    /// Wheel or trackpad scrolling.
    Wheel(Wheel),
    /// A key went down or up.
    Key(Key),
    /// Committed text.
    Text {
        /// The text.
        text: String,
    },
    /// The view gained or lost keyboard focus.
    Focus {
        /// Whether it has focus.
        focused: bool,
    },
    /// The view was shown or hidden.
    Visible {
        /// Whether it is visible.
        visible: bool,
    },
    /// A value on one of the app's declared in ports.
    Port(PortMsg),
    /// The host is closing the connection.
    Bye {
        /// Why.
        reason: ByeReason,
    },
    /// A type this client doesn't know: ignored.
    #[serde(other)]
    Unknown,
}

impl HostMsg {
    /// The message's `t` value.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Welcome(_) => "welcome",
            Self::Refuse { .. } => "refuse",
            Self::Release { .. } => "release",
            Self::Shown { .. } => "shown",
            Self::Resize(_) => "resize",
            Self::Pointer(_) => "pointer",
            Self::Wheel(_) => "wheel",
            Self::Key(_) => "key",
            Self::Text { .. } => "text",
            Self::Focus { .. } => "focus",
            Self::Visible { .. } => "visible",
            Self::Port(_) => "port",
            Self::Bye { .. } => "bye",
            Self::Unknown => "unknown",
        }
    }
}

/// The app's `hello`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    /// The protocol major version the app speaks.
    pub v: u32,
    /// `PIPEUI_VIEW_TOKEN`, proving the app is the one the host launched.
    pub token: String,
    /// The app's name, for diagnostics.
    #[serde(default)]
    pub name: String,
    /// The pixel formats the app can write, best first. Strings, so an
    /// unknown one is skipped rather than failing the whole hello.
    pub formats: Vec<String>,
    /// The optional GPU profiles the app can use.
    #[serde(default)]
    pub profiles: Vec<String>,
}

/// The host's `welcome`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    /// The protocol major version.
    pub v: u32,
    /// The negotiated profile: `file`, or a GPU profile the app offered.
    pub profile: String,
    /// The negotiated pixel format.
    pub format: Format,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// The display's scale factor.
    pub scale: f64,
    /// Bytes per row.
    pub stride: u32,
    /// How many slots the file holds.
    pub slots: u32,
    /// The frames file's path, for the `file` profile; a GPU profile has
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Bytes per slot.
    pub slot_bytes: u64,
    /// The generation frames are tagged with.
    pub generation: u64,
    /// Fields a GPU profile adds, such as `iosurface`'s `mach`.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The host's `resize`: everything about the frames that changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Resize {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// The display's scale factor.
    pub scale: f64,
    /// Bytes per row.
    pub stride: u32,
    /// Bytes per slot.
    pub slot_bytes: u64,
    /// The new frames file's path, for the `file` profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The new generation.
    pub generation: u64,
    /// The profile from now on, when it changed: `file` after a GPU
    /// profile failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Fields a GPU profile adds, such as `iosurface`'s `mach`.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The app's `frame`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// The slot holding the frame.
    pub slot: u32,
    /// One more than the previous frame's, starting at 1.
    pub seq: u64,
    /// The generation the slot belongs to.
    pub generation: u64,
    /// The rectangles that changed; `None` means all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<Vec<Rect>>,
}

/// A rectangle in frame pixels, `[x, y, w, h]` on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "[u32; 4]", into = "[u32; 4]")]
pub struct Rect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

impl Rect {
    /// A rectangle.
    pub fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    /// Whether it is non-empty and lies inside a `width × height` frame.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        let right = u64::from(self.x) + u64::from(self.w);
        let bottom = u64::from(self.y) + u64::from(self.h);
        self.w > 0 && self.h > 0 && right <= u64::from(width) && bottom <= u64::from(height)
    }
}

impl From<[u32; 4]> for Rect {
    fn from([x, y, w, h]: [u32; 4]) -> Self {
        Self { x, y, w, h }
    }
}

impl From<Rect> for [u32; 4] {
    fn from(rect: Rect) -> Self {
        [rect.x, rect.y, rect.w, rect.h]
    }
}

/// A port value on the wire: `data` for JSON and text, `base64` for binary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortMsg {
    /// The port's name.
    pub name: String,
    /// The value's mime type.
    pub mime: String,
    /// A JSON value, or a string for a text mime. `null` counts as present.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub data: Option<Value>,
    /// The bytes of a binary value, base64-encoded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
}

/// A field that was given, even as `null`.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

/// A pixel format: 4 bytes a pixel, sRGB, straight alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// B, G, R, A.
    Bgra8,
    /// R, G, B, A.
    Rgba8,
}

impl Format {
    /// The format named `name`, if this host supports it.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "bgra8" => Some(Self::Bgra8),
            "rgba8" => Some(Self::Rgba8),
            _ => None,
        }
    }
}

/// Why the host refused a handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefuseCode {
    /// The token didn't match `PIPEUI_VIEW_TOKEN`.
    BadToken,
    /// The app speaks another major version.
    Version,
    /// Another connection is already live.
    Busy,
    /// The app broke a limit before the handshake finished.
    Limits,
    /// The first message wasn't a usable `hello`.
    BadHello,
    /// The host couldn't set the view up; not the app's fault.
    Host,
}

/// Why the host is closing the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ByeReason {
    /// The view closed.
    Closed,
    /// The host is restarting the app.
    Restart,
    /// The app broke a limit.
    Limits,
}

/// The pointer shapes an app may ask for: a closed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cursor {
    /// The platform's arrow.
    Default,
    /// A pointing hand.
    Pointer,
    /// A text caret.
    Text,
    /// A crosshair.
    Crosshair,
    /// An open hand.
    Grab,
    /// A closed hand.
    Grabbing,
    /// Four arrows.
    Move,
    /// No pointer at all.
    #[serde(rename = "none")]
    Hidden,
}

/// How serious a log line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    /// Information.
    Info,
    /// A warning.
    Warn,
    /// An error.
    Error,
}

#[cfg(test)]
mod tests;
