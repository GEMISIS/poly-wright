//! Sinks: `file` (validated, type- and size-checked, debounced,
//! conflict-checked writes, text or binary), `state`, `agent`, `notify`,
//! `open` and the host's (see [`super::hosted`]). A preview engine's sinks
//! do nothing.

use std::sync::Arc;

use serde_json::Value;

use super::lifecycle::typed;
use super::sources::file_ref;
use super::{Effect, Engine, EngineMode, FILE_SINK_DEBOUNCE_MS, MAX_WRITE, NodeState};
use crate::doc::Sink;
use crate::host::{Base, WriteError};
use crate::mime::Mime;
use crate::open::OpenRequest;
use crate::path::ProjectPath;
use crate::payload::{ContentHash, Payload, Signal};
use crate::schema;
use crate::wellknown::{self, ErrorInfo, FieldError, FileRef};

/// What a `file` sink is doing.
#[derive(Debug, Clone)]
pub(super) struct FileSinkState {
    /// Its file.
    pub(super) path: ProjectPath,
    /// Its content's type.
    mime: Mime,
    /// Whether it may create the file.
    create: bool,
    /// The next write and when it is due.
    pub(super) pending: Option<(Arc<[u8]>, u64)>,
    /// The write in flight.
    pub(super) writing: Option<Arc<[u8]>>,
    /// What its writer last saw on disk; `None` before anything was read.
    pub(super) base: Option<Base>,
}

impl FileSinkState {
    /// A sink writing `path`.
    pub(super) fn new(path: &ProjectPath, mime: Option<&Mime>, create: bool) -> Self {
        Self {
            path: path.clone(),
            mime: mime
                .cloned()
                .unwrap_or_else(|| Mime::for_path(path.as_str())),
            create,
            pending: None,
            writing: None,
            base: None,
        }
    }
}

/// `value` as JSON text, pretty-printed, with a final newline.
fn pretty(value: &Value) -> Arc<[u8]> {
    let mut text = serde_json::to_vec_pretty(value).unwrap_or_default();
    text.push(b'\n');
    Arc::from(text)
}

/// The type that names bytes of no particular kind.
const OCTET: &str = "application/octet-stream";

/// Why `payload` can't be written to `path`, a file of type `mime`: more
/// than [`MAX_WRITE`] bytes, binary content of another type (or text for a
/// binary file), or bytes that don't start as that type's files do.
fn refusal(path: &ProjectPath, mime: &Mime, payload: &Payload) -> Option<String> {
    let size = payload.data.len();
    if size > MAX_WRITE {
        return Some(format!(
            "{size} bytes is more than a file sink writes ({MAX_WRITE}), so nothing was written \
             to {path}"
        ));
    }
    let (sent, kind) = (payload.mime.essence(), mime.essence());
    let fits = match (mime.is_binary(), payload.mime.is_binary()) {
        (false, false) => true,
        (true, _) if kind == OCTET => true,
        (true, true) => sent == kind || sent == OCTET,
        _ => false,
    };
    if !fits {
        return Some(format!(
            "{path} is {kind}, and {sent} can't be written to it, so nothing was written"
        ));
    }
    if !mime.signature_fits(&payload.data) {
        return Some(format!(
            "the bytes aren't {kind} data, so nothing was written to {path}"
        ));
    }
    None
}

/// The payloads `deliveries` carry, in order (a stream's end carries none).
fn payloads(deliveries: Vec<(String, Signal)>) -> impl DoubleEndedIterator<Item = Payload> {
    deliveries
        .into_iter()
        .filter_map(|(_, signal)| signal.payload().cloned())
}

impl Engine {
    /// Signals reached a sink.
    pub(super) fn sink_inputs(
        &mut self,
        node: &str,
        sink: &Sink,
        deliveries: Vec<(String, Signal)>,
    ) {
        if self.mode == EngineMode::Preview {
            return;
        }
        match sink {
            Sink::File { .. } => {
                if let Some(last) = payloads(deliveries).next_back() {
                    self.queue_write(node, &last);
                }
            }
            Sink::State {
                key,
                storage,
                attach,
            } => {
                if let Some(last) = payloads(deliveries).next_back() {
                    let key = self.key_for(node, key.as_ref(), *storage, attach.as_ref());
                    self.save_state(node, key, &last);
                }
            }
            Sink::Agent { mode, .. } => {
                for message in payloads(deliveries) {
                    let node = node.to_owned();
                    let mode = *mode;
                    self.out.push(Effect::Agent {
                        node,
                        mode,
                        message,
                    });
                }
            }
            Sink::Notify { title } => {
                for payload in payloads(deliveries) {
                    self.notify(node, title.as_deref(), &payload);
                }
            }
            Sink::Open {} => {
                for payload in payloads(deliveries) {
                    self.open_request(node, &payload);
                }
            }
            Sink::Host(host) => self.host_sink_inputs(node, host, deliveries),
        }
    }

    /// Open what `payload` names, if the user asked for it and it is
    /// something a target opens; an issue on the sink otherwise.
    fn open_request(&mut self, node: &str, payload: &Payload) {
        if !self.by_user {
            let message = "an open sink opens only in answer to the user (an element event, \
                           directly or through transforms), so this open was dropped"
                .to_owned();
            return self.issue(node, message);
        }
        match OpenRequest::from_payload(payload, &self.compiled.open_targets) {
            Ok(request) => {
                self.clear_issue(node);
                let node = node.to_owned();
                self.out.push(Effect::Open { node, request });
            }
            Err(message) => self.issue(node, format!("nothing was opened: {message}")),
        }
    }

    /// Check `payload` against the file's schema and hold it for the
    /// debounce; refuse it with `error` when it doesn't fit.
    fn queue_write(&mut self, node: &str, payload: &Payload) {
        let mime = self.file_sinks[node].mime.clone();
        if let Some(message) = refusal(&self.file_sinks[node].path, &mime, payload) {
            return self.write_failed(node, message, Vec::new());
        }
        let typed = Payload::new(mime.clone(), payload.data.clone());
        let schemas = &self.compiled.doc.schemas;
        let errors = schema::validate_payload(&typed, &|name| schemas.get(name).cloned());
        if !errors.is_empty() {
            let message = format!(
                "the value doesn't fit {}'s schema, so nothing was written",
                self.file_sinks[node].path
            );
            return self.write_failed(node, message, errors);
        }
        let data = if mime.is_json() {
            pretty(&typed.as_json().unwrap_or_default())
        } else {
            typed.data
        };
        let due = self.now_ms.saturating_add(FILE_SINK_DEBOUNCE_MS);
        self.file_sinks.get_mut(node).expect("a file sink").pending = Some((data, due));
    }

    /// A write was refused or failed: `error`, the strip, and the state.
    fn write_failed(&mut self, node: &str, message: String, errors: Vec<FieldError>) {
        let info = ErrorInfo {
            message: message.clone(),
            node: Some(node.to_owned()),
            port: Some("write".to_owned()),
            errors,
            ..ErrorInfo::default()
        };
        let value = serde_json::to_value(info).unwrap_or_default();
        let payload = Payload::json_as(typed(wellknown::ERROR), &value);
        self.emit(node, "error", Signal::Event(payload));
        self.issue(node, message.clone());
        self.set_state(node, NodeState::Failed(message));
    }

    /// Write every sink whose debounce passed and that isn't writing.
    pub(super) fn flush_writes(&mut self) {
        let now = self.now_ms;
        let due: Vec<(String, Arc<[u8]>)> = self
            .file_sinks
            .iter_mut()
            .filter(|(_, sink)| sink.writing.is_none())
            .filter_map(|(id, sink)| {
                let (data, _) = sink.pending.take_if(|pending| pending.1 <= now)?;
                Some((id.clone(), data))
            })
            .collect();
        for (node, data) in due {
            self.write(&node, data);
        }
    }

    /// Write `data` against the sink's base.
    fn write(&mut self, node: &str, data: Arc<[u8]>) {
        let sink = self.file_sinks.get_mut(node).expect("a file sink");
        let path = sink.path.clone();
        if sink.base == Some(Base::Absent) && !sink.create {
            let message = format!(
                "{path} doesn't exist, and this sink may not create it; set \"create\": true to \
                 let it"
            );
            return self.write_failed(node, message, Vec::new());
        }
        let base = sink.base.unwrap_or(Base::Any);
        sink.writing = Some(data.clone());
        let node = node.to_owned();
        self.out.push(Effect::WriteFile {
            node,
            path,
            data,
            base,
        });
    }

    /// A [`Effect::WriteFile`] finished.
    pub(super) fn file_written(
        &mut self,
        node: &str,
        path: &ProjectPath,
        result: Result<ContentHash, WriteError>,
    ) {
        let Some(sink) = self.file_sinks.get_mut(node) else {
            return;
        };
        let Some(data) = sink.writing.take() else {
            return;
        };
        match result {
            Ok(hash) => {
                sink.base = Some(Base::Hash(hash));
                self.clear_issue(node);
                self.set_state(node, NodeState::Ok);
                let file = FileRef {
                    path: path.to_string(),
                    ..FileRef::default()
                };
                self.emit(node, "written", Signal::Event(file_ref(file)));
                self.emit(node, "conflict", Signal::Value(Payload::json(&Value::Null)));
                self.own_write(path, hash, data);
            }
            Err(WriteError::Conflict { current }) => {
                sink.base = Some(current.map_or(Base::Absent, Base::Hash));
                let node = node.to_owned();
                let path = path.clone();
                let message = format!(
                    "{path} changed on disk since it was read, so nothing was written; save \
                     again to overwrite it"
                );
                self.issue(&node, message.clone());
                self.set_state(&node, NodeState::Failed(message));
                self.out.push(Effect::ReadFile { node, path });
            }
            Err(WriteError::Port(error)) => self.write_failed(node, error.message, Vec::new()),
        }
        self.flush_writes();
    }

    /// The panel wrote `path`: its `file` sources take the content without
    /// reading it back, so the watcher's echo matches and is ignored.
    fn own_write(&mut self, path: &ProjectPath, hash: ContentHash, data: Arc<[u8]>) {
        for (id, mime) in self.file_sources_on(path) {
            self.files.entry(id.clone()).or_default().disk = Some(Some(hash));
            let value = Payload::new(mime, data.clone());
            self.emit(&id, "value", Signal::Value(value));
            self.emit(
                &id,
                "exists",
                Signal::Value(Payload::json(&Value::Bool(true))),
            );
        }
    }

    /// After a conflict: the file's current content on `conflict` (empty
    /// when it is gone).
    pub(super) fn conflict_read(
        &mut self,
        node: &str,
        result: Result<Option<Arc<[u8]>>, crate::host::PortError>,
    ) {
        match result {
            Ok(bytes) => {
                let mime = self.file_sinks[node].mime.clone();
                let payload = Payload::new(mime, bytes.unwrap_or_default());
                self.emit(node, "conflict", Signal::Value(payload));
            }
            Err(error) => self.issue(node, error.message),
        }
    }

    /// Store a `state` sink's value; the sources with the same key see it
    /// on the next round.
    fn save_state(&mut self, node: &str, key: crate::host::StateKey, payload: &Payload) {
        let value = match payload.as_json() {
            Ok(value) => value,
            Err(error) => return self.issue(node, format!("the value can't be stored: {error}")),
        };
        self.out.push(Effect::SaveState {
            key: key.clone(),
            value: value.clone(),
        });
        let payload = Payload::json(&value);
        let sources: Vec<String> = self
            .compiled
            .nodes
            .iter()
            .filter_map(|(id, n)| match &n.kind {
                crate::compile::NodeKind::Source(crate::doc::Source::State {
                    key: k,
                    storage,
                    attach,
                    ..
                }) => (self.key_for(id, k.as_ref(), *storage, attach.as_ref()) == key)
                    .then_some(id.clone()),
                _ => None,
            })
            .collect();
        for id in sources {
            self.emit(&id, "value", Signal::Value(payload.clone()));
        }
    }

    /// Show a notification: text is the body; JSON may set the title and
    /// body. The title falls back to the sink's, then the panel's.
    fn notify(&mut self, node: &str, title: Option<&str>, payload: &Payload) {
        let (set, body) = match payload.as_json() {
            Ok(Value::Object(fields)) => {
                let text = |key: &str| fields.get(key).and_then(Value::as_str).map(str::to_owned);
                (text("title"), text("body").unwrap_or_default())
            }
            _ => (None, payload.as_text().unwrap_or_default().to_owned()),
        };
        let title = set
            .or(title.map(str::to_owned))
            .unwrap_or(self.compiled.doc.title.clone());
        let node = node.to_owned();
        self.out.push(Effect::Notify { node, title, body });
    }
}
