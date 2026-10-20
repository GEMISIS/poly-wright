//! Sources: what a `file`, `files` or `state` source read, and what the
//! watcher saw (re-reads, listings, attached state following its file).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value;

use super::lifecycle::typed;
use super::{Effect, Engine, NodeState};
use crate::compile::NodeKind;
use crate::doc::{Sink, Source};
use crate::host::{Base, ChangeKind, FileChange, PortError};
use crate::mime::Mime;
use crate::path::{ProjectPath, glob_matches};
use crate::payload::{ContentHash, Payload, Signal};
use crate::wellknown::{self, Change, FileRef, Files};

/// What a `file` source knows about its file.
#[derive(Debug, Clone, Default)]
pub(super) struct FileState {
    /// What the last read found: `None` before the first read, `Some(None)`
    /// when the file was missing.
    pub(super) disk: Option<Option<ContentHash>>,
    /// The change the read in flight answers.
    change: Option<Change>,
}

/// A `file` source's declaration: its file, type and default.
struct FileSource {
    /// The file.
    path: ProjectPath,
    /// Its content's type.
    mime: Mime,
    /// The value while it is missing.
    default: Option<Value>,
}

/// The `files` payload (`vnd.pipeui.files+json`) for `files`.
fn files_payload(files: Vec<FileRef>) -> Payload {
    let value = serde_json::to_value(Files { files }).unwrap_or_default();
    Payload::json_as(typed(wellknown::FILES), &value)
}

/// A `file-ref` payload.
pub(super) fn file_ref(file: FileRef) -> Payload {
    let value = serde_json::to_value(file).unwrap_or_default();
    Payload::json_as(typed(wellknown::FILE_REF), &value)
}

/// What the document's `change` calls `kind`.
fn change_name(kind: &ChangeKind) -> Change {
    match kind {
        ChangeKind::Created => Change::Created,
        ChangeKind::Modified => Change::Modified,
        ChangeKind::Removed => Change::Removed,
        ChangeKind::Renamed { .. } => Change::Renamed,
    }
}

/// A `file` source's default as a payload of its type: a string as text
/// for a non-JSON type, anything else as JSON.
fn default_payload(mime: &Mime, default: Value) -> Payload {
    let text = match default {
        Value::String(text) if !mime.is_json() => text,
        other => other.to_string(),
    };
    Payload::new(mime.clone(), Arc::from(text.into_bytes()))
}

impl Engine {
    /// `node`'s declaration, if it is a `file` source.
    fn file_source(&self, node: &str) -> Option<FileSource> {
        match &self.compiled.nodes[node].kind {
            NodeKind::Source(Source::File {
                path,
                mime,
                default,
            }) => Some(FileSource {
                path: path.clone(),
                mime: mime
                    .clone()
                    .unwrap_or_else(|| Mime::for_path(path.as_str())),
                default: default.clone(),
            }),
            _ => None,
        }
    }

    /// Every open `file` source.
    fn file_sources(&self) -> Vec<(String, FileSource)> {
        self.files
            .keys()
            .filter_map(|id| self.file_source(id).map(|source| (id.clone(), source)))
            .collect()
    }

    /// The `file` sources reading `path`, with their content types.
    pub(super) fn file_sources_on(&self, path: &ProjectPath) -> Vec<(String, Mime)> {
        self.file_sources()
            .into_iter()
            .filter(|(_, source)| source.path == *path)
            .map(|(id, source)| (id, source.mime))
            .collect()
    }

    /// A [`Effect::ReadFile`] finished.
    pub(super) fn file_read(
        &mut self,
        node: &str,
        path: &ProjectPath,
        result: Result<Option<Arc<[u8]>>, PortError>,
    ) {
        if self.file_sinks.contains_key(node) {
            return self.conflict_read(node, result);
        }
        let Some(source) = self.file_source(node) else {
            return;
        };
        let bytes = match result {
            Ok(bytes) => bytes,
            Err(error) => return self.failed(node, error.message),
        };
        self.clear_issue(node);
        self.set_state(node, NodeState::Ok);
        let hash = bytes.as_deref().map(ContentHash::of);
        let state = self.files.entry(node.to_owned()).or_default();
        let before = state.disk.replace(hash);
        let change = state.change.take();
        let exists = bytes.is_some();
        let value = match bytes {
            Some(bytes) => Some(Payload::new(source.mime.clone(), bytes)),
            None => source.default.map(|d| default_payload(&source.mime, d)),
        };
        if let Some(value) = value {
            self.emit(node, "value", Signal::Value(value));
        }
        self.emit(
            node,
            "exists",
            Signal::Value(Payload::json(&Value::Bool(exists))),
        );
        if before.is_some_and(|before| before != hash) {
            let file = FileRef {
                path: path.to_string(),
                change,
                ..FileRef::default()
            };
            self.emit(node, "changed", Signal::Event(file_ref(file)));
        }
        self.sync_sink_bases(path, hash);
    }

    /// A read or listing failed.
    fn failed(&mut self, node: &str, message: String) {
        self.issue(node, message.clone());
        self.set_state(node, NodeState::Failed(message));
    }

    /// A [`Effect::ListFiles`] finished.
    pub(super) fn files_listed(&mut self, node: &str, result: Result<Vec<FileRef>, PortError>) {
        match result {
            Ok(files) => {
                self.clear_issue(node);
                self.set_state(node, NodeState::Ok);
                self.emit(node, "value", Signal::Value(files_payload(files)));
            }
            Err(error) => self.failed(node, error.message),
        }
    }

    /// A [`Effect::LoadState`] finished: the stored value, else the
    /// source's `initial`.
    pub(super) fn state_loaded(&mut self, node: &str, result: Result<Option<Value>, PortError>) {
        let NodeKind::Source(Source::State { initial, .. }) = &self.compiled.nodes[node].kind
        else {
            return;
        };
        let initial = initial.clone();
        match result {
            Ok(value) => {
                self.clear_issue(node);
                if let Some(value) = value.or(initial) {
                    self.emit(node, "value", Signal::Value(Payload::json(&value)));
                }
            }
            Err(error) => self.failed(node, error.message),
        }
    }

    /// The watcher saw `changes`: re-read `file` sources, re-list `files`
    /// sources (with a `changed` event), and move or orphan attached state.
    pub(super) fn files_changed(&mut self, changes: Vec<FileChange>) {
        let mut reads = BTreeMap::new();
        let mut listed: BTreeMap<String, (Vec<String>, Vec<FileRef>)> = BTreeMap::new();
        let file_sources = self.file_sources();
        let files_sources: Vec<(String, Vec<String>)> = self
            .compiled
            .nodes
            .iter()
            .filter_map(|(id, node)| match &node.kind {
                NodeKind::Source(Source::Files { globs }) => Some((id.clone(), globs.clone())),
                _ => None,
            })
            .collect();
        for change in changes {
            let from = match &change.kind {
                ChangeKind::Renamed { from } => Some(from.clone()),
                _ => None,
            };
            let name = change_name(&change.kind);
            for (id, source) in &file_sources {
                if source.path == change.path || from.as_ref() == Some(&source.path) {
                    reads.insert(id.clone(), (source.path.clone(), name));
                }
            }
            let entry = FileRef {
                path: change.path.to_string(),
                change: Some(name),
                from: from.as_ref().map(ProjectPath::to_string),
                ..FileRef::default()
            };
            for (id, globs) in &files_sources {
                let hit = |path: &ProjectPath| globs.iter().any(|g| glob_matches(g, path.as_str()));
                if hit(&change.path) || from.as_ref().is_some_and(hit) {
                    let (_, files) = listed
                        .entry(id.clone())
                        .or_insert_with(|| (globs.clone(), Vec::new()));
                    files.push(entry.clone());
                }
            }
            self.attached_changed(&change.path, &change.kind);
        }
        for (node, (path, name)) in reads {
            self.files.entry(node.clone()).or_default().change = Some(name);
            self.out.push(Effect::ReadFile { node, path });
        }
        for (node, (globs, files)) in listed {
            self.emit(&node, "changed", Signal::Event(files_payload(files)));
            self.out.push(Effect::ListFiles { node, globs });
        }
    }

    /// The state nodes attached to a file: id, declared path, path now.
    fn attached(&self) -> Vec<(String, ProjectPath, ProjectPath)> {
        self.compiled
            .nodes
            .iter()
            .filter_map(|(id, node)| match &node.kind {
                NodeKind::Source(Source::State {
                    attach: Some(path), ..
                })
                | NodeKind::Sink(Sink::State {
                    attach: Some(path), ..
                }) => {
                    let now = self.renamed.get(path).unwrap_or(path).clone();
                    Some((id.clone(), path.clone(), now))
                }
                _ => None,
            })
            .collect()
    }

    /// Attached state follows a rename, is orphaned when its file goes, and
    /// is adopted again when it comes back.
    fn attached_changed(&mut self, path: &ProjectPath, kind: &ChangeKind) {
        let attached = self.attached();
        match kind {
            ChangeKind::Renamed { from } => {
                let moved: Vec<_> = attached.iter().filter(|(_, _, now)| now == from).collect();
                for (id, declared, _) in &moved {
                    self.renamed.insert(declared.clone(), path.clone());
                    self.out.push(Effect::Unwatch { node: id.clone() });
                    self.out.push(Effect::Watch {
                        node: id.clone(),
                        globs: vec![path.to_string()],
                    });
                }
                if !moved.is_empty() {
                    self.out.push(Effect::RenameState {
                        from: from.clone(),
                        to: path.clone(),
                    });
                }
            }
            ChangeKind::Removed => {
                for (id, _, _) in attached.iter().filter(|(_, _, now)| now == path) {
                    self.orphaned.insert(id.clone());
                    let message = format!(
                        "{path}, which this state belongs to, was deleted; the value is kept \
                         until the file comes back or the value is removed"
                    );
                    self.issue(id, message);
                    self.set_state(id, NodeState::Orphaned);
                }
            }
            ChangeKind::Created | ChangeKind::Modified => {
                for (id, _, _) in attached.iter().filter(|(_, _, now)| now == path) {
                    if self.orphaned.remove(id) {
                        self.clear_issue(id);
                        self.set_state(id, NodeState::Idle);
                    }
                }
            }
        }
    }

    /// A `file` source read its file: sinks on the same file whose writer
    /// has no unsaved edits take what it found as their base.
    fn sync_sink_bases(&mut self, path: &ProjectPath, hash: Option<ContentHash>) {
        let base = hash.map_or(Base::Absent, Base::Hash);
        let writers: BTreeSet<String> = self
            .compiled
            .edges
            .iter()
            .filter(|edge| self.dirty.contains(&edge.from.node))
            .map(|edge| edge.to.node.clone())
            .collect();
        for (id, sink) in &mut self.file_sinks {
            if sink.path == *path && !writers.contains(id) {
                sink.base = Some(base);
            }
        }
    }
}
