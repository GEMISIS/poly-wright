//! How signals move: emitting on a port, the edges (collect, debounce,
//! loop guard), delivery with dedup, glitch-free rounds in rank order,
//! and what an input's effects end with (presentation, the next timer).

use std::mem;
use std::sync::Arc;

use super::{Effect, Engine, MAX_ROUNDS, NodeState, Update};
use crate::compile::{Edge, NodeKind, set_off, unasked};
use crate::diag::{Code, Diagnostic};
use crate::doc::PortRef;
use crate::mime::{Mime, MimePattern};
use crate::payload::{MAX_COLLECT, Payload, Signal};

/// What an edge holds between signals.
#[derive(Debug, Clone, Default)]
pub(super) struct EdgeState {
    /// The stream gathered so far (`collect`).
    buffer: Vec<u8>,
    /// The gathered stream's type.
    mime: Option<Mime>,
    /// Whether the stream passed [`MAX_COLLECT`] and is being dropped.
    overflow: bool,
    /// A signal held by `debounce_ms`, and when it goes.
    pub(super) debounce: Option<(u64, Edge, Signal)>,
    /// When the loop guard last let a signal through.
    last_pass: Option<u64>,
}

/// Whether `old` is a value equal to `payload`.
fn same(old: Option<&Signal>, payload: &Payload) -> bool {
    matches!(old, Some(Signal::Value(old)) if old.hash() == payload.hash())
}

impl Engine {
    /// Rebuild the routes and ranks from the graph.
    pub(super) fn index(&mut self) {
        self.routes.clear();
        for (index, edge) in self.compiled.edges.iter().enumerate() {
            self.routes
                .entry(edge.from.clone())
                .or_default()
                .push(index);
        }
        let nodes = &self.compiled.nodes;
        self.ranked = self
            .compiled
            .order
            .iter()
            .filter(|id| nodes.contains_key(*id))
            .cloned()
            .collect();
        self.rank = self
            .ranked
            .iter()
            .enumerate()
            .map(|(rank, id)| (id.clone(), rank))
            .collect();
        self.user_only = nodes
            .iter()
            .flat_map(|(id, node)| {
                let ports = node.accepts.iter().filter(|port| port.user_only);
                ports.map(move |port| PortRef::new(id, &port.name))
            })
            .collect();
        let edges = &self.compiled.edges;
        self.unasked = unasked(nodes, edges)
            .into_iter()
            .map(|found| {
                let edge = &edges[found.edge];
                (edge.from.clone(), edge.to.clone())
            })
            .collect();
    }

    /// Send `signal` from `node.port`: a value equal to the port's last one
    /// goes nowhere.
    pub(super) fn emit(&mut self, node: &str, port: &str, signal: Signal) {
        let from = PortRef::new(node, port);
        if let Signal::Value(payload) = &signal
            && same(self.values.get(&from), payload)
        {
            return;
        }
        if matches!(signal, Signal::Value(_) | Signal::Event(_)) {
            self.values.insert(from.clone(), signal.clone());
        }
        self.route(&from, &signal);
    }

    /// Send `signal` down every edge from `from`.
    pub(super) fn route(&mut self, from: &PortRef, signal: &Signal) {
        for index in self.routes.get(from).cloned().unwrap_or_default() {
            let edge = self.compiled.edges[index].clone();
            self.through(edge, signal.clone());
        }
    }

    /// One edge: collect, then debounce, then the loop guard.
    fn through(&mut self, edge: Edge, signal: Signal) {
        let signal = if edge.collect {
            match self.collect(&edge, signal) {
                Some(signal) => signal,
                None => return,
            }
        } else {
            signal
        };
        match (edge.debounce_ms, &signal) {
            (Some(ms), Signal::Value(_) | Signal::Event(_)) => {
                let due = self.now_ms.saturating_add(ms);
                let held = Some((due, edge.clone(), signal));
                self.edge(&edge).debounce = held;
            }
            _ => self.pass(&edge, signal),
        }
    }

    /// The state of `edge`.
    fn edge(&mut self, edge: &Edge) -> &mut EdgeState {
        self.edges
            .entry((edge.from.clone(), edge.to.clone()))
            .or_default()
    }

    /// Gather a stream on a `collect` edge: the whole value at its end.
    fn collect(&mut self, edge: &Edge, signal: Signal) -> Option<Signal> {
        match signal {
            Signal::Chunk(chunk) => {
                self.gather(edge, &chunk);
                None
            }
            Signal::End(end) => {
                let state = self.edge(edge);
                let data = mem::take(&mut state.buffer);
                let mime = state.mime.take();
                let whole = !mem::take(&mut state.overflow) && end.error.is_none();
                let mime = self.collected_mime(&edge.to, mime);
                whole.then(|| Signal::Value(Payload::new(mime, Arc::from(data))))
            }
            other => Some(other),
        }
    }

    /// Add `chunk` to a `collect` edge's buffer, dropping the stream once it
    /// passes [`MAX_COLLECT`].
    fn gather(&mut self, edge: &Edge, chunk: &Payload) {
        let state = self.edge(edge);
        if state.overflow {
            return;
        }
        if state.buffer.len() + chunk.len() > MAX_COLLECT {
            state.overflow = true;
            state.buffer = Vec::new();
            let message = format!(
                "the stream from {} passed the {} MB collect limit, so this run's output was \
                 dropped",
                edge.from,
                MAX_COLLECT >> 20
            );
            self.issue(&edge.to.node, message);
        } else {
            state.buffer.extend_from_slice(&chunk.data);
            state.mime = Some(chunk.mime.clone());
        }
    }

    /// The type of a collected value: what the accepting port declares
    /// when it names one type, else the stream's.
    fn collected_mime(&self, to: &PortRef, streamed: Option<Mime>) -> Mime {
        let declared = self.compiled.nodes.get(&to.node).and_then(|node| {
            node.accepts
                .iter()
                .find(|port| port.name == to.port)
                .and_then(|port| port.mimes.first())
        });
        match declared {
            Some(MimePattern::Exact(mime)) => mime.clone(),
            _ => streamed.unwrap_or_else(Mime::text_plain),
        }
    }

    /// The last hop: what only the user may send (see the module docs of
    /// [`super`]), the loop guard (`min_interval_ms`), then delivery.
    pub(super) fn pass(&mut self, edge: &Edge, signal: Signal) {
        if self.user_only.contains(&edge.to) {
            // A value the port already has (a replay after a reload) would
            // be dropped below anyway: nothing tried to act.
            if let Signal::Value(payload) = &signal
                && same(self.inputs.get(&edge.to), payload)
            {
                return;
            }
            let unasked = self.unasked.contains(&(edge.from.clone(), edge.to.clone()));
            if unasked || !self.by_user {
                return self.stop(edge);
            }
        }
        if let Some(min) = edge.min_interval_ms {
            let now = self.now_ms;
            let recent = |at: Option<u64>| at.is_some_and(|at| now < at.saturating_add(min));
            let ended = self.commands.get(&edge.to.node).and_then(|c| c.last_end);
            let state = self.edge(edge);
            if recent(state.last_pass) || recent(ended) {
                return;
            }
            state.last_pass = Some(now);
        }
        self.deliver(edge.to.clone(), signal);
    }

    /// Drop what `edge` carries into a port only the user may send to,
    /// saying so on its node's strip the first time.
    fn stop(&mut self, edge: &Edge) {
        let node = &edge.to.node;
        if !self.stopped.insert(node.clone()) {
            return;
        }
        let message = format!(
            "This panel tried to set off {} on its own (from {}), and it was stopped: only \
             something the user does, such as a click, may.",
            set_off(&self.compiled.nodes, &edge.to),
            edge.from,
        );
        let pointer = self.compiled.nodes[node].pointer.clone();
        let diagnostic = Diagnostic::new(Code::NotByUser, &pointer, message);
        self.raise(node, diagnostic);
    }

    /// Hand `signal` to `to`'s node, this round or (for a node this round
    /// already fired) the next. A value equal to the port's last is dropped.
    pub(super) fn deliver(&mut self, to: PortRef, signal: Signal) {
        let Some(&rank) = self.rank.get(&to.node) else {
            return;
        };
        if let Signal::Value(payload) = &signal
            && same(self.inputs.get(&to), payload)
        {
            return;
        }
        if matches!(signal, Signal::Value(_) | Signal::Event(_)) {
            self.inputs.insert(to.clone(), signal.clone());
        }
        if self.cursor.is_some_and(|at| rank <= at) {
            self.later.push((to, signal));
        } else {
            self.pending
                .entry(rank)
                .or_default()
                .push((to.port, signal));
        }
    }

    /// Fire every node with deliveries, once each per round, in rank order,
    /// until nothing is left (or [`MAX_ROUNDS`] says it is a loop).
    pub(super) fn settle(&mut self) {
        for _ in 0..MAX_ROUNDS {
            while let Some((rank, deliveries)) = self.pending.pop_first() {
                self.cursor = Some(rank);
                let node = self.ranked[rank].clone();
                self.fire(&node, deliveries);
            }
            self.cursor = None;
            for (to, signal) in mem::take(&mut self.later) {
                let rank = self.rank[&to.node];
                self.pending
                    .entry(rank)
                    .or_default()
                    .push((to.port, signal));
            }
            if self.pending.is_empty() {
                return;
            }
        }
        self.pending.clear();
        let message = format!(
            "a loop of pipes through storage was still going after {MAX_ROUNDS} rounds, so it \
             was stopped"
        );
        let diagnostic = Diagnostic::new(Code::Cycle, "/pipes", message)
            .with_hint("make sure a value that goes round the loop settles, or break the loop");
        self.out.push(Effect::Diagnostic(diagnostic));
    }

    /// Fire `node` with this round's deliveries to it.
    fn fire(&mut self, node: &str, deliveries: Vec<(String, Signal)>) {
        match self.compiled.nodes[node].kind.clone() {
            NodeKind::Element { .. } => {
                for (port, signal) in deliveries {
                    let node = node.to_owned();
                    self.updates.push(Update::Port { node, port, signal });
                }
            }
            NodeKind::Transform(_) => self.transform_inputs(node, deliveries),
            NodeKind::Command(_) => self.command_inputs(node, &deliveries),
            NodeKind::Sink(sink) => self.sink_inputs(node, &sink, deliveries),
            NodeKind::Source(_) => {}
        }
    }

    /// Show `message` on `node`'s error strip, and report it.
    pub(super) fn issue(&mut self, node: &str, message: String) {
        let pointer = self.compiled.nodes[node].pointer.clone();
        self.raise(node, Diagnostic::new(Code::Runtime, &pointer, message));
    }

    /// Show `diagnostic` on `node`'s error strip, and report it.
    fn raise(&mut self, node: &str, diagnostic: Diagnostic) {
        self.issues.insert(node.to_owned(), diagnostic.clone());
        self.updates.push(Update::Issue {
            node: node.to_owned(),
            issue: Some(diagnostic.clone()),
        });
        self.out.push(Effect::Diagnostic(diagnostic));
    }

    /// Clear `node`'s error strip, if it has one.
    pub(super) fn clear_issue(&mut self, node: &str) {
        if self.issues.remove(node).is_some() {
            self.updates.push(Update::Issue {
                node: node.to_owned(),
                issue: None,
            });
        }
    }

    /// Set `node`'s state, telling the drawer when it changed.
    pub(super) fn set_state(&mut self, node: &str, state: NodeState) {
        if self.states.get(node) != Some(&state) {
            self.states.insert(node.to_owned(), state.clone());
            self.updates.push(Update::State {
                node: node.to_owned(),
                state,
            });
        }
    }

    /// This input's effects: what was asked, then what to show, then the
    /// next timer when it changed.
    pub(super) fn finish(&mut self) -> Vec<Effect> {
        let mut out = mem::take(&mut self.out);
        if !self.updates.is_empty() {
            out.push(Effect::Present(mem::take(&mut self.updates)));
        }
        let due = self.next_due();
        if due != self.timer_at {
            if let Some(at_ms) = due {
                out.push(Effect::SetTimer { at_ms });
            }
            self.timer_at = due;
        }
        out
    }

    /// When the engine next needs a tick: a debounce, a timer, a write, or a
    /// crash restart.
    fn next_due(&self) -> Option<u64> {
        let edges = self
            .edges
            .values()
            .filter_map(|edge| edge.debounce.as_ref().map(|held| held.0));
        let timers = self.timers.values().map(|timer| timer.0);
        let writes = self
            .file_sinks
            .values()
            .filter(|sink| sink.writing.is_none())
            .filter_map(|sink| sink.pending.as_ref().map(|pending| pending.1));
        let restart = self.next_restart();
        edges.chain(timers).chain(writes).chain(restart).min()
    }
}
