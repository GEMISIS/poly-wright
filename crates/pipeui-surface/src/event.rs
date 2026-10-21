//! What a session tells its embedder: [`Event`]s, the view's
//! [`Descriptor`], and [`Problem`]s worded for a person or an agent.

use serde::Serialize;

use crate::model::{Layout, PortData};
use crate::proto::{Cursor, Format, LogLevel, Rect};

/// Something the embedder should act on.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The view's descriptor changed: status, size or generation.
    Descriptor(Descriptor),
    /// A frame is ready to draw. For the `file` profile its pixels are
    /// already in the view's [`crate::FrameBoard`]; for a GPU profile the
    /// backend has them. Call `presented(seq)` once it is on screen.
    FrameReady(FrameReady),
    /// The app emitted on a declared out port.
    Emit {
        /// The port.
        port: String,
        /// The value's mime.
        mime: String,
        /// The value.
        data: PortData,
    },
    /// The app set its title (sanitised).
    Title(String),
    /// The app set its cursor.
    Cursor(Cursor),
    /// The app logged a line.
    Log {
        /// How serious it is.
        level: LogLevel,
        /// The text (sanitised).
        text: String,
    },
    /// Something went wrong; the view keeps running unless an
    /// [`Event::Ended`] follows.
    Error(Problem),
    /// The connection ended. The app may connect again.
    Ended(EndReason),
}

/// A frame ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameReady {
    /// The slot it came from.
    pub slot: u32,
    /// Its generation.
    pub generation: u64,
    /// Its `seq`.
    pub seq: u64,
    /// The rectangles that changed since the previous frame; `None` means
    /// all of it.
    pub damage: Option<Vec<Rect>>,
    /// The frame's layout.
    pub layout: Layout,
    /// Frames dropped so far on this connection: copied, then replaced by a
    /// newer one before they were presented.
    pub dropped: u64,
}

/// A live view, as the pipe graph sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Descriptor {
    /// The view's 128-bit random id.
    pub surface: String,
    /// Where it is in its life.
    pub status: Status,
    /// The profile frames travel by; empty until the first `welcome`.
    pub profile: String,
    /// The pixel format, once negotiated.
    pub format: Option<Format>,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The display's scale factor.
    pub scale: f64,
    /// The current generation; 0 before the first `welcome`.
    pub generation: u64,
}

/// Where a view is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// No app is connected.
    Waiting,
    /// An app is connected and sending frames.
    Live,
    /// An app is connected, but sent no frame for a while.
    Stalled,
    /// The view closed.
    Ended,
}

/// A problem, with what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// What kind of problem.
    pub code: ErrorCode,
    /// What happened.
    pub message: String,
    /// How to fix it.
    pub hint: String,
}

impl Problem {
    /// A problem.
    pub fn new(code: ErrorCode, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: hint.into(),
        }
    }
}

/// What kind of problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The hello's token was wrong.
    BadToken,
    /// The app speaks another major version.
    Version,
    /// The first message wasn't a usable hello.
    BadHello,
    /// No hello arrived in time.
    HelloTimeout,
    /// A second connection was refused while one was live.
    Busy,
    /// A line wasn't a valid message; it was dropped.
    BadMessage,
    /// A frame broke the slot, seq, generation or damage rules; it was
    /// dropped.
    BadFrame,
    /// Frames keep arriving for a generation that has been replaced.
    StaleGeneration,
    /// An emit wasn't for a declared out port, or its value didn't fit it.
    BadEmit,
    /// The embedder posted a value the view's in ports don't take.
    BadPort,
    /// The app broke a limit; the connection was closed.
    Limits,
    /// The frames file couldn't be read: the app truncated or resized it.
    FramesFile,
    /// A GPU profile failed; the view fell back to `file`.
    Backend,
    /// The host couldn't create a file or write to the app.
    Io,
}

/// Why a connection ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// The app said `bye`.
    AppBye,
    /// The connection dropped.
    Disconnected,
    /// The handshake was refused.
    Refused,
    /// The app broke a limit.
    Limits,
    /// The frames file was unusable.
    FramesFile,
    /// The host closed it.
    Closed,
    /// Writing to the app failed, or a file couldn't be created.
    Io,
}
