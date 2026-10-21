//! The host side of pipeui's live view protocol: a running app renders live
//! into a panel and receives the user's input. CPU and file profile; GPU
//! profiles plug in through [`Backend`].
//!
//! [`PROTOCOL`] is the protocol text an agent writes a client from. This
//! crate is its host:
//!
//! - [`proto`] and [`codec`]: every message as a serde type, and the
//!   line codec with its caps.
//! - [`Session`]: the sans-IO state machine. Handshake, negotiation, slot
//!   ownership, latest-wins, pacing, resize, hidden behaviour, input,
//!   ports and limits, driven by bytes and a clock and reporting
//!   [`Event`]s.
//! - [`frames`]: the private per-view folder, the shared frames file and
//!   the [`FrameBoard`] canvas, read with safe positional reads.
//! - [`transport`] and [`Hub`]: sockets (named pipes on Windows) behind
//!   [`Listener`] and [`Conn`], and the threads that run each [`View`]
//!   without ever blocking the embedder.
//! - [`conformance`]: the harness behind `surface-test`, which drives a
//!   client through the protocol and reports what to fix.
//! - [`registry`]: the [`SurfaceRegistry`] a host's UI reaches each view's
//!   frames and fast path by, keyed by surface id.
//! - `fake` (feature `test-support`): a scripted client, `FakeApp`, with
//!   misbehaviours, and fake seams; the `pipeui-fakeapp` binary runs one as
//!   a program of its own.
//!
//! ```text
//! app ── hello, frame, emit ──▶ transport ──▶ Hub thread: Session ──▶ Event
//!  ▲                                              │  └─ copy damage ─▶ FrameBoard ◀── UI
//!  └──── welcome, release, shown, input, port ────┘◀── post_* ── UI
//! ```

pub mod codec;
pub mod conformance;
pub mod event;
#[cfg(feature = "test-support")]
pub mod fake;
pub mod frames;
pub mod hub;
pub mod model;
pub mod proto;
pub mod registry;
pub mod seams;
pub mod session;
pub mod transport;

pub use event::{Descriptor, EndReason, ErrorCode, Event, FrameReady, Problem, Status};
pub use frames::{Backend, Canvas, FileStore, FrameBoard, FrameStore, FramesDir, Handle};
pub use hub::{Hub, HubConfig, Seams, View, ViewConfig};
pub use model::{
    Hidden, InPort, Layout, MAX_SIDE, MimeClass, OutPort, PortData, PortKind, Ports, Size, Timing,
};
pub use registry::{GpuTexture, LiveView, OnVisible, Readback, SurfaceRegistry, TextureSlot, Wake};
pub use seams::{Clock, OsRng, Rng, Spawner, SystemClock, ThreadSpawner};
pub use session::{Arrived, Input, Session, SessionConfig};
pub use transport::{Conn, Listener, PlatformTransport, Transport, Writer};

/// The protocol text, for agents writing a client.
pub const PROTOCOL: &str = include_str!("protocol.md");

/// The variable naming where the app connects: `unix:<path>` or
/// `pipe:<name>`.
pub const ENV_VIEW: &str = "PIPEUI_VIEW";

/// The variable holding the session token.
pub const ENV_TOKEN: &str = "PIPEUI_VIEW_TOKEN";

/// The variable holding the initial size, such as `1280x720@2`.
pub const ENV_SIZE: &str = "PIPEUI_VIEW_SIZE";
