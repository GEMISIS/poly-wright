//! Opening, closing and reloading a graph, time, and the inputs that
//! don't belong to one kind of node (visibility, element events, cancel).

use serde_json::{Value, json};

use super::{DIRTY_PORT, Effect, ElementEvent, Engine, EngineMode, MIN_TIMER_MS, NodeState};
use crate::compile::{Compiled, NodeKind};
use crate::doc::{Sink, Source};
use crate::host::{StateKey, Storage, TransformSpec};
use crate::mime::Mime;
use crate::path::ProjectPath;
use crate::payload::{Payload, PortMode, Signal};
use crate::wellknown;

/// An event payload (`vnd.pipeui.event+json`) of `kind`.
pub(super) fn event(kind: &str) -> Payload {
    Payload::json_as(typed(wellknown::EVENT), &json!({ "type": kind }))
}

/// A well-known type.
pub(super) fn typed(mime: &str) -> Mime {
    Mime::parse(mime).expect("the well-known types parse")
}

impl Engine {
    /// Start every node.
    pub(super) fn open(&mut self) {
        if self.open {
            return;
        }
        self.open = true;
        let ids: Vec<String> = self.compiled.nodes.keys().cloned().collect();
        for id in ids {
            self.open_node(&id);
        }
    }

    /// Stop every node and forget every value.
    pub(super) fn close(&mut self) {
        if !self.open {
            return;
        }
        let ids: Vec<String> = self.compiled.nodes.keys().cloned().collect();
        for id in ids {
            self.drop_node(&id);
        }
        self.open = false;
        self.values.clear();
        self.inputs.clear();
        self.edges.clear();
        self.renamed.clear();
        self.updates.clear();
    }

    /// Swap in a new graph: nodes that went away or changed are stopped,
    /// new and changed ones started, and every kept value is replayed so
    /// new edges see it at once.
    pub(super) fn reload(&mut self, compiled: Compiled) {
        let old = std::mem::replace(&mut self.compiled, compiled);
        self.index();
        let mut fresh = Vec::new();
        for (id, node) in &self.compiled.nodes {
            if old.nodes.get(id).is_none_or(|was| was.kind != node.kind) {
                fresh.push(id.clone());
            }
        }
        for (id, was) in &old.nodes {
            if self
                .compiled
                .nodes
                .get(id)
                .is_none_or(|now| now.kind != was.kind)
            {
                self.drop_node(id);
            }
        }
        let edges = &self.compiled.edges;
        self.edges
            .retain(|(from, to), _| edges.iter().any(|e| e.from == *from && e.to == *to));
        if !self.open {
            return;
        }
        for id in &fresh {
            self.open_node(id);
        }
        for id in self.panel_sources() {
            if !fresh.contains(&id) {
                self.emit(&id, "open", Signal::Event(event("open")));
            }
        }
        for (from, signal) in self.values.clone() {
            if let Signal::Value(_) = signal {
                self.route(&from, &signal);
            }
        }
    }

    /// Start one node.
    fn open_node(&mut self, id: &str) {
        let node = self.compiled.nodes[id].clone();
        match node.kind {
            NodeKind::Element { .. } => {}
            NodeKind::Source(source) => self.open_source(id, &source),
            NodeKind::Transform(def) => {
                self.transforms.insert(id.to_owned(), def.clone().into());
                let spec = TransformSpec {
                    panel: self.panel(),
                    node: id.to_owned(),
                    def,
                };
                self.out.push(Effect::PrepareTransform(spec));
            }
            NodeKind::Command(def) => {
                self.commands.insert(id.to_owned(), def.into());
                self.disable(id);
            }
            NodeKind::Sink(sink) => {
                match &sink {
                    Sink::File { path, mime, create } => {
                        let state = super::sinks::FileSinkState::new(path, mime.as_ref(), *create);
                        self.file_sinks.insert(id.to_owned(), state);
                    }
                    Sink::State {
                        attach: Some(path), ..
                    } => self.watch(id, vec![path.to_string()]),
                    _ => {}
                }
                self.disable(id);
            }
        }
    }

    /// Start a source: read, list, load or schedule it.
    fn open_source(&mut self, id: &str, source: &Source) {
        let node = id.to_owned();
        match source {
            Source::File { path, .. } => {
                self.files.insert(node.clone(), Default::default());
                let path = path.clone();
                self.out.push(Effect::ReadFile {
                    node,
                    path: path.clone(),
                });
                self.watch(id, vec![path.to_string()]);
            }
            Source::Files { globs } => {
                self.out.push(Effect::ListFiles {
                    node,
                    globs: globs.clone(),
                });
                self.watch(id, globs.clone());
            }
            Source::State {
                key,
                storage,
                attach,
                ..
            } => {
                let key = self.key_for(id, key.as_ref(), *storage, attach.as_ref());
                self.out.push(Effect::LoadState { node, key });
                if let Some(path) = attach {
                    self.watch(id, vec![path.to_string()]);
                }
            }
            Source::Timer {
                every_ms,
                immediate,
            } => {
                let period = (*every_ms).max(MIN_TIMER_MS);
                self.timers
                    .insert(node, (self.now_ms.saturating_add(period), period));
                if *immediate {
                    self.emit(id, "tick", Signal::Event(event("tick")));
                }
            }
            Source::Panel {} => {
                self.emit(id, "open", Signal::Event(event("open")));
                let visible = Payload::json(&Value::Bool(self.visible));
                self.emit(id, "visible", Signal::Value(visible));
            }
            Source::Host(host) => self.subscribe(id, host),
        }
    }

    /// Watch `globs` for `id`.
    fn watch(&mut self, id: &str, globs: Vec<String>) {
        self.watched.insert(id.to_owned());
        self.out.push(Effect::Watch {
            node: id.to_owned(),
            globs,
        });
    }

    /// Show a preview engine's sink or command as off.
    fn disable(&mut self, id: &str) {
        if self.mode == EngineMode::Preview {
            self.set_state(id, NodeState::Disabled);
        }
    }

    /// Stop one node: cancel its run, drop its watch and transform, and
    /// forget its values.
    fn drop_node(&mut self, id: &str) {
        if let Some(command) = self.commands.remove(id)
            && let Some(run) = command.run
        {
            self.out.push(Effect::CancelRun { run });
            if command.def.surface.is_some() {
                self.out.push(Effect::CloseSurface { run });
            }
        }
        if let Some(transform) = self.transforms.remove(id) {
            if let Some(run) = transform.in_flight {
                self.out.push(Effect::CancelRun { run });
            }
            let node = id.to_owned();
            self.out.push(Effect::DropTransform { node });
        }
        if self.watched.remove(id) {
            let node = id.to_owned();
            self.out.push(Effect::Unwatch { node });
        }
        self.drop_host(id);
        self.timers.remove(id);
        self.files.remove(id);
        self.file_sinks.remove(id);
        self.dirty.remove(id);
        self.orphaned.remove(id);
        self.states.remove(id);
        self.values.retain(|port, _| port.node != id);
        self.inputs.retain(|port, _| port.node != id);
        self.clear_issue(id);
    }

    /// The time moved on: release debounced signals, tick timers, write,
    /// restart crashed apps.
    pub(super) fn tick(&mut self) {
        let now = self.now_ms;
        if self.timer_at.is_some_and(|at| at <= now) {
            self.timer_at = None;
        }
        let held: Vec<_> = self
            .edges
            .values_mut()
            .filter_map(|edge| edge.debounce.take_if(|held| held.0 <= now))
            .collect();
        for (_, edge, signal) in held {
            self.pass(&edge, signal);
        }
        let due: Vec<(String, u64)> = self
            .timers
            .iter()
            .filter(|(_, timer)| timer.0 <= now)
            .map(|(id, timer)| (id.clone(), timer.1))
            .collect();
        for (id, period) in due {
            self.timers
                .insert(id.clone(), (now.saturating_add(period), period));
            self.emit(&id, "tick", Signal::Event(event("tick")));
        }
        self.flush_writes();
        self.restart_due();
    }

    /// The panel went on or off screen.
    pub(super) fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        let payload = Payload::json(&Value::Bool(visible));
        for id in self.panel_sources() {
            self.emit(&id, "visible", Signal::Value(payload.clone()));
        }
    }

    /// The `panel` sources.
    fn panel_sources(&self) -> Vec<String> {
        self.compiled
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.kind, NodeKind::Source(Source::Panel {})))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// An element emitted.
    pub(super) fn element(&mut self, event: ElementEvent) {
        let ElementEvent { node, port, signal } = event;
        if port == DIRTY_PORT {
            if signal.as_json().ok() == Some(Value::Bool(true)) {
                self.dirty.insert(node.clone());
            } else {
                self.dirty.remove(&node);
            }
        }
        let mode = self.compiled.nodes[&node]
            .emits
            .iter()
            .find(|p| p.name == port)
            .map(|p| p.mode);
        let signal = match mode {
            Some(PortMode::Value) => Signal::Value(signal),
            Some(PortMode::Stream) => Signal::Chunk(signal),
            Some(PortMode::Event) | None => Signal::Event(signal),
        };
        self.emit(&node, &port, signal);
    }

    /// The user cancelled `node`'s run.
    pub(super) fn cancel(&mut self, node: &str) {
        if self.commands.contains_key(node) {
            self.cancel_command(node);
        } else if self.is_host_sink(node) {
            self.cancel_host(node);
        } else {
            self.cancel_transform(node);
        }
    }

    /// The key a state node stores under, following a rename of its file.
    pub(super) fn key_for(
        &self,
        node: &str,
        key: Option<&String>,
        storage: Storage,
        attach: Option<&ProjectPath>,
    ) -> StateKey {
        StateKey {
            panel: self.panel(),
            key: key.cloned().unwrap_or_else(|| node.to_owned()),
            attach: attach.map(|path| self.renamed.get(path).unwrap_or(path).clone()),
            storage,
        }
    }
}
