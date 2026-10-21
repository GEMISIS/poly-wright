//! pipeui's UI-agnostic core: dynamic, pipe-based panels an agent can
//! author.
//!
//! A panel is a JSON document ([`doc`]) holding an element tree, sources,
//! transforms, commands, sinks and the pipes between them. Every port is
//! typed by a media type ([`mime`]) and a mode ([`payload::PortMode`]);
//! the elements and their ports come from one [`catalog`]. The compiler
//! ([`mod@compile`]) checks a document into a graph, reporting [`diag`]
//! diagnostics an agent can act on; the sans-IO [`engine`] runs the graph;
//! the [`driver`] runs engines on a thread and carries out their effects
//! through the [`host`] ports a host implements.
//!
//! This crate does no I/O of its own (outside the optional `std-ports`
//! feature), draws nothing, and never depends on a UI toolkit or an async
//! runtime: `pipeui-egui` renders, `pipeui-wasm` runs JS and wasm
//! transforms, and `pipeui-web` hosts web surfaces.

pub mod builtins;
pub mod catalog;
pub mod compile;
pub mod diag;
pub mod doc;
pub mod driver;
pub mod engine;
pub mod host;
pub mod html;
pub mod mime;
pub mod open;
pub mod path;
pub mod payload;
pub mod pointer;
pub mod recipes;
pub mod schema;
pub mod wellknown;

#[cfg(feature = "std-ports")]
pub mod std_ports;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use catalog::Catalog;
pub use compile::{Compiled, check, compile};
pub use diag::{Code, Diagnostic, Report};
pub use doc::{Document, PortRef};
pub use driver::{Driver, Ports};
pub use engine::{Effect, ElementEvent, Engine, Input, RunId, Update};
pub use mime::{Mime, MimePattern};
pub use payload::{Payload, PortMode, Signal};
