//! The fixed ports of non-element nodes: sources, commands and sinks.
//! Transforms and webviews declare their own.

use super::PortSpec;
use crate::doc::{Sink, Source};
use crate::payload::PortMode::{self, Event, Stream, Value};
use crate::wellknown::{
    ERROR, EVENT, EXIT, FILE_REF, FILES, OPEN, RUN, SURFACE, SURFACE_INPUT, SURFACE_SIZE,
};

/// A port.
pub(super) const fn port(
    name: &'static str,
    mimes: &'static [&'static str],
    mode: PortMode,
    doc: &'static str,
) -> PortSpec {
    PortSpec {
        name,
        mimes,
        mode,
        doc,
        user_only: false,
    }
}

const ANY: &[&str] = &["*/*"];
const JSON: &[&str] = &["application/json"];
const PLAIN: &[&str] = &["text/plain"];

/// What a command accepts.
pub const COMMAND_ACCEPTS: &[PortSpec] = &[
    port(
        "run",
        ANY,
        Event,
        "Run it (approval rules apply, whatever sent the signal); an edit, external, spending or destructive command runs only from what the user does.",
    ),
    port("cancel", ANY, Event, "Stop the running process group."),
];

/// What a command emits.
pub const COMMAND_EMITS: &[PortSpec] = &[
    port("stdout", PLAIN, Stream, "Standard output, as it arrives."),
    port("stderr", PLAIN, Stream, "Standard error, as it arrives."),
    port(
        "output",
        PLAIN,
        Stream,
        "Both streams interleaved, as a terminal shows them.",
    ),
    port("exit", &[EXIT], Value, "How the last run ended."),
    port(
        "state",
        &[RUN],
        Value,
        "The run state: awaiting approval, running, succeeded...",
    ),
];

/// What a command with `surface` accepts besides [`COMMAND_ACCEPTS`] (and
/// its declared `ports.in`).
pub const SURFACE_ACCEPTS: &[PortSpec] = &[
    port(
        "input",
        &[SURFACE_INPUT],
        Stream,
        "The user's input from a live_view, for the app.",
    ),
    port(
        "size",
        &[SURFACE_SIZE],
        Value,
        "The frame size a live_view offers; the app resizes to it.",
    ),
];

/// What a command with `surface` emits besides [`COMMAND_EMITS`] (and its
/// declared `ports.out`).
pub const SURFACE_EMITS: &[PortSpec] = &[
    port(
        "surface",
        &[SURFACE],
        Value,
        "The current run's live view, for a live_view's src.",
    ),
    port("title", PLAIN, Value, "The title the app gives itself."),
    port(
        "cursor",
        JSON,
        Value,
        "The pointer shape the app asks for: \"default\", \"pointer\", \"text\"...",
    ),
];

/// What a `file` source emits. `value`'s type is the source's `mime`, or
/// its extension's.
pub const FILE_SOURCE_EMITS: &[PortSpec] = &[
    port(
        "value",
        ANY,
        Value,
        "The file's content (or the source's default while missing).",
    ),
    port(
        "exists",
        JSON,
        Value,
        "Whether the file exists (true/false).",
    ),
    port("changed", &[FILE_REF], Event, "The file changed on disk."),
];

/// What a `files` source emits.
pub const FILES_SOURCE_EMITS: &[PortSpec] = &[
    port("value", &[FILES], Value, "The matching files."),
    port("changed", &[FILES], Event, "Files that changed, with how."),
];

/// What a `state` source emits.
pub const STATE_SOURCE_EMITS: &[PortSpec] =
    &[port("value", JSON, Value, "The stored value (or initial).")];

/// What a `timer` source emits.
pub const TIMER_SOURCE_EMITS: &[PortSpec] = &[port("tick", &[EVENT], Event, "One period passed.")];

/// What a `panel` source emits.
pub const PANEL_SOURCE_EMITS: &[PortSpec] = &[
    port(
        "open",
        &[EVENT],
        Event,
        "The panel's engine started or reloaded.",
    ),
    port(
        "visible",
        JSON,
        Value,
        "Whether the panel is on screen (true/false).",
    ),
];

/// What a `file` sink accepts.
pub const FILE_SINK_ACCEPTS: &[PortSpec] = &[port(
    "write",
    ANY,
    Value,
    "Write this as the file's content (validated; JSON pretty-printed), from what the user does: a form's submit, an editor's save or change, a transform such a port fires.",
)
.only_by_user()];

/// What a `file` sink emits.
pub const FILE_SINK_EMITS: &[PortSpec] = &[
    port("written", &[FILE_REF], Event, "A write landed."),
    port(
        "conflict",
        ANY,
        Value,
        "A write was refused because the file changed on disk; its current content.",
    ),
    port(
        "error",
        &[ERROR],
        Event,
        "A write failed (invalid, denied, or I/O).",
    ),
];

/// What a `state` sink accepts.
pub const STATE_SINK_ACCEPTS: &[PortSpec] = &[port("set", JSON, Value, "Store this value.")];

/// What an `agent` sink accepts.
pub const AGENT_SINK_ACCEPTS: &[PortSpec] = &[port(
    "send",
    ANY,
    Event,
    "Send this to the project's agent as a message, from what the user does.",
)
.only_by_user()];

/// What a `notify` sink accepts.
pub const NOTIFY_SINK_ACCEPTS: &[PortSpec] = &[port(
    "send",
    &["text/plain", "application/json"],
    Event,
    "Show a notification: text, or {\"title\": ..., \"body\": ...}, from what the user does.",
)
.only_by_user()];

/// What an `open` sink accepts.
pub const OPEN_SINK_ACCEPTS: &[PortSpec] = &[port(
    "open",
    &[OPEN, FILE_REF, "text/plain", EVENT],
    Event,
    "Open this: a request, a file ref, a path (with #L12 or #L12C3), or an event's href or hit.",
)];

/// The ports a source emits.
pub fn source_emits(source: &Source) -> &'static [PortSpec] {
    match source {
        Source::File { .. } => FILE_SOURCE_EMITS,
        Source::Files { .. } => FILES_SOURCE_EMITS,
        Source::State { .. } => STATE_SOURCE_EMITS,
        Source::Timer { .. } => TIMER_SOURCE_EMITS,
        Source::Panel {} => PANEL_SOURCE_EMITS,
        // A host's source has the ports its catalog declares.
        Source::Host(_) => &[],
    }
}

/// The ports a sink accepts.
pub fn sink_accepts(sink: &Sink) -> &'static [PortSpec] {
    match sink {
        Sink::File { .. } => FILE_SINK_ACCEPTS,
        Sink::State { .. } => STATE_SINK_ACCEPTS,
        Sink::Agent { .. } => AGENT_SINK_ACCEPTS,
        Sink::Notify { .. } => NOTIFY_SINK_ACCEPTS,
        Sink::Open {} => OPEN_SINK_ACCEPTS,
        // A host's sink has the ports its catalog declares.
        Sink::Host(_) => &[],
    }
}

/// The ports a sink emits.
pub fn sink_emits(sink: &Sink) -> &'static [PortSpec] {
    match sink {
        Sink::File { .. } => FILE_SINK_EMITS,
        Sink::State { .. }
        | Sink::Agent { .. }
        | Sink::Notify { .. }
        | Sink::Open {}
        | Sink::Host(_) => &[],
    }
}
