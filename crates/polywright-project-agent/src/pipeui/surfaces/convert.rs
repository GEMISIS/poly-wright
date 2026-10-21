//! Between the pipe model's live view types (pipeui-core's `wellknown` and
//! `host`) and the protocol host's (pipeui-surface): descriptors, emits,
//! cursors and log lines out; declared ports, sizes, input and port values
//! in. Both sides spell input as the protocol's own JSON, so it crosses as
//! JSON.

use std::collections::BTreeMap;

use pipeui_core::doc::{DeclaredPorts, PortDecl};
use pipeui_core::host::{LogLevel, PortError, PortErrorKind, SurfaceEvent};
use pipeui_core::mime::Mime;
use pipeui_core::payload::{Payload, PortMode};
use pipeui_core::wellknown::{
    PixelFormat, SurfaceDescriptor, SurfaceProblem, SurfaceSize, SurfaceStatus,
};
use pipeui_surface::proto::{self, Format};
use pipeui_surface::{
    Descriptor, EndReason, ErrorCode, Input, MimeClass, PortData, PortKind, Ports, Problem, Size,
    Status,
};
use serde_json::Value;

/// `descriptor`, as the pipe model shows it for `panel`'s command `node`,
/// with `error` when the view failed. A profile this build doesn't know
/// shows as the core `file`.
pub(super) fn descriptor(
    descriptor: &Descriptor,
    panel: &str,
    node: &str,
    error: Option<SurfaceProblem>,
) -> SurfaceDescriptor {
    let status = match descriptor.status {
        Status::Waiting => SurfaceStatus::Waiting,
        Status::Live => SurfaceStatus::Live,
        Status::Stalled => SurfaceStatus::Stalled,
        Status::Ended => SurfaceStatus::Ended,
    };
    let format = match descriptor.format {
        Some(Format::Rgba8) => PixelFormat::Rgba8,
        _ => PixelFormat::Bgra8,
    };
    SurfaceDescriptor {
        surface: descriptor.surface.clone(),
        panel: panel.to_owned(),
        producer: node.to_owned(),
        profile: serde_json::from_value(Value::String(descriptor.profile.clone()))
            .unwrap_or_default(),
        width: descriptor.width,
        height: descriptor.height,
        scale: descriptor.scale,
        format,
        generation: descriptor.generation,
        status,
        error,
    }
}

/// What the app emitted on `port`, labelled with the `mime` it gave.
pub(super) fn emit(port: String, mime: &str, data: PortData) -> SurfaceEvent {
    let mime = Mime::parse(mime).unwrap_or_else(|_| Mime::octet_stream());
    let payload = match data {
        PortData::Json(value) => Payload::json_as(mime, &value),
        PortData::Text(text) => Payload::new(mime, text.into_bytes().into()),
        PortData::Bytes(bytes) => Payload::new(mime, bytes.into()),
    };
    SurfaceEvent::Emit { port, payload }
}

/// The app's cursor, as the pipe model names it: the two spell the closed
/// set the same way.
pub(super) fn cursor(cursor: proto::Cursor) -> SurfaceEvent {
    let cursor = serde_json::to_value(cursor)
        .and_then(serde_json::from_value)
        .unwrap_or_default();
    SurfaceEvent::Cursor(cursor)
}

/// A line the app logged.
pub(super) fn log(level: proto::LogLevel, text: String) -> SurfaceEvent {
    let level = match level {
        proto::LogLevel::Info => LogLevel::Info,
        proto::LogLevel::Warn => LogLevel::Warn,
        proto::LogLevel::Error => LogLevel::Error,
    };
    SurfaceEvent::Log { level, text }
}

/// A problem, for the command's error strip: what happened, then what to
/// do about it.
pub(super) fn problem(problem: &Problem) -> SurfaceEvent {
    let kind = match problem.code {
        ErrorCode::Io | ErrorCode::FramesFile => PortErrorKind::Io,
        _ => PortErrorKind::Invalid,
    };
    let message = format!("{}; {}", problem.message, problem.hint);
    SurfaceEvent::Error(PortError::new(kind, message))
}

/// The end of a connection, as a line in the command's log; nothing when
/// the host closed it.
pub(super) fn ended(reason: EndReason) -> Option<SurfaceEvent> {
    let (level, text) = match reason {
        EndReason::Closed => return None,
        EndReason::AppBye => (LogLevel::Info, "the app closed its live view"),
        EndReason::Disconnected => (
            LogLevel::Warn,
            "the app's live view disconnected; it may connect again",
        ),
        EndReason::Refused => (LogLevel::Warn, "the app's live view handshake was refused"),
        EndReason::Limits => (
            LogLevel::Warn,
            "the app's live view broke a limit and was closed",
        ),
        EndReason::FramesFile => (
            LogLevel::Warn,
            "the app's live view was closed: its frames file was unusable",
        ),
        EndReason::Io => (
            LogLevel::Warn,
            "the app's live view was closed: writing to it failed",
        ),
    };
    Some(SurfaceEvent::Log {
        level,
        text: text.to_owned(),
    })
}

/// The view's ports from the command's declared `ports`: mimes without
/// their parameters (the engine checks a `schema=`, not the app), and
/// every in port that isn't a value an event.
pub(super) fn ports(declared: &DeclaredPorts) -> Ports {
    let essence = |decl: &PortDecl| decl.mime.essence();
    let ports = declared
        .inputs
        .iter()
        .fold(Ports::default(), |ports, (name, decl)| {
            let kind = match decl.mode {
                PortMode::Value => PortKind::Value,
                PortMode::Event | PortMode::Stream => PortKind::Event,
            };
            ports.input(name, &essence(decl), kind)
        });
    declared.outputs.iter().fold(ports, |ports, (name, decl)| {
        ports.output(name, &essence(decl))
    })
}

/// What reached a command's `input`: one input event, or its view going
/// on or off screen.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Arrived {
    /// Input for the app.
    Input(Input),
    /// Shown or hidden.
    Visible(bool),
}

/// `payload` on `input`, read as the protocol's message; why not, when it
/// isn't one.
pub(super) fn input(payload: &Payload) -> Result<Arrived, String> {
    let value = payload.as_json().map_err(|e| e.to_string())?;
    let field = |name: &str| value.get(name).cloned().unwrap_or(Value::Null);
    let whole = || value.clone();
    let parsed = match value.get("t").and_then(Value::as_str) {
        Some("pointer") => serde_json::from_value(whole()).map(Input::Pointer),
        Some("wheel") => serde_json::from_value(whole()).map(Input::Wheel),
        Some("key") => serde_json::from_value(whole()).map(Input::Key),
        Some("text") => serde_json::from_value(field("text")).map(Input::Text),
        Some("focus") => serde_json::from_value(field("focused")).map(Input::Focus),
        Some("visible") => {
            let visible = field("visible").as_bool();
            return visible
                .map(Arrived::Visible)
                .ok_or_else(|| "visible needs a boolean `visible`".to_owned());
        }
        other => return Err(format!("{other:?} is not an input message")),
    };
    parsed.map(Arrived::Input).map_err(|e| e.to_string())
}

/// `payload` on `size`, as the size the view offers.
pub(super) fn size(payload: &Payload) -> Result<Size, String> {
    payload
        .from_json::<SurfaceSize>()
        .map(|size| Size::new(size.width, size.height, size.scale))
        .map_err(|e| e.to_string())
}

/// `payload` for the in port `name`, as `ports` declares it; `None` when
/// it isn't declared or doesn't fit.
pub(super) fn port_data(ports: &Ports, name: &str, payload: &Payload) -> Option<PortData> {
    let port = ports.inputs.iter().find(|port| port.name == name)?;
    match MimeClass::of(&port.mime) {
        MimeClass::Json => payload.as_json().ok().map(PortData::Json),
        MimeClass::Text => payload
            .as_text()
            .ok()
            .map(|text| PortData::Text(text.to_owned())),
        MimeClass::Binary => Some(PortData::Bytes(payload.data.to_vec())),
    }
}

/// The variables a view's app is launched with.
pub(super) fn env(env: &[(String, String)]) -> BTreeMap<String, String> {
    env.iter().cloned().collect()
}

#[cfg(test)]
mod tests;
