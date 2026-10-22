//! Transforms: preparing, firing (latest-wins in `value` mode, batched
//! lines in `lines` mode), results, and cancelling. A `value` call's
//! inputs come in the order they last arrived, the latest last, so a
//! transform can tell which of two changes came after the other.

use std::collections::{BTreeMap, VecDeque};

use super::{Effect, Engine, LINES_BATCH, LINES_QUEUE, NodeState, RunId};
use crate::doc::{PortRef, Transform, TransformMode};
use crate::host::{Named, TransformCall, TransformError, TransformErrorKind};
use crate::payload::{PortMode, Signal};

/// What a transform node is doing.
#[derive(Debug, Clone)]
pub(super) struct TransformState {
    /// Its declaration.
    def: Transform,
    /// Whether the runner prepared it.
    ready: bool,
    /// The invocation running now; at most one per node.
    pub(super) in_flight: Option<RunId>,
    /// Whether the user caused what is waiting for the next call.
    by_user: bool,
    /// Whether the user caused the call in flight; its result is then the
    /// user's doing too.
    run_by_user: bool,
    /// Whether a fire input changed since the last call (`value` mode).
    pending: bool,
    /// Bytes after the last line ending (`lines` mode).
    partial: Vec<u8>,
    /// Whole lines waiting for a call (`lines` mode).
    lines: VecDeque<String>,
    /// When each input last arrived, by a count of arrivals.
    arrived: BTreeMap<String, u64>,
    /// How many inputs have arrived.
    arrivals: u64,
}

impl From<Transform> for TransformState {
    fn from(def: Transform) -> Self {
        Self {
            def,
            ready: false,
            in_flight: None,
            by_user: false,
            run_by_user: false,
            pending: false,
            partial: Vec::new(),
            lines: VecDeque::new(),
            arrived: BTreeMap::new(),
            arrivals: 0,
        }
    }
}

impl TransformState {
    /// Whether a new value on `port` runs it.
    fn fires(&self, port: &str) -> bool {
        self.def
            .fire
            .as_ref()
            .is_none_or(|fire| fire.iter().any(|f| f == port))
    }

    /// Add stream bytes, queueing each whole line.
    fn push(&mut self, bytes: &[u8]) {
        self.partial.extend_from_slice(bytes);
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else {
            return;
        };
        let rest = self.partial.split_off(end + 1);
        let whole = std::mem::replace(&mut self.partial, rest);
        let text = String::from_utf8_lossy(&whole[..end]);
        let lines = text
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line));
        self.lines.extend(lines.map(str::to_owned));
    }

    /// The stream ended: its last line needs no ending.
    fn flush(&mut self) {
        if !self.partial.is_empty() {
            self.push(b"\n");
        }
    }

    /// Drop the oldest lines past [`LINES_QUEUE`]; how many went.
    fn trim(&mut self) -> usize {
        let over = self.lines.len().saturating_sub(LINES_QUEUE);
        self.lines.drain(..over);
        over
    }
}

impl Engine {
    /// `node`'s transform state.
    fn transform(&mut self, node: &str) -> &mut TransformState {
        self.transforms.get_mut(node).expect("a transform node")
    }

    /// Signals reached a transform's inputs.
    pub(super) fn transform_inputs(&mut self, node: &str, deliveries: Vec<(String, Signal)>) {
        let by_user = self.by_user;
        let state = self.transform(node);
        let lines = state.def.mode == TransformMode::Lines;
        let fired = lines || deliveries.iter().any(|(port, _)| state.fires(port));
        state.by_user |= by_user && fired;
        for (port, signal) in deliveries {
            state.arrivals += 1;
            state.arrived.insert(port.clone(), state.arrivals);
            match signal {
                Signal::Chunk(chunk) => state.push(&chunk.data),
                Signal::End(_) => state.flush(),
                Signal::Value(payload) | Signal::Event(payload) if lines => {
                    state.push(&payload.data);
                    state.flush();
                }
                Signal::Value(_) | Signal::Event(_) => state.pending |= state.fires(&port),
            }
        }
        let dropped = state.trim();
        if dropped > 0 {
            let message = format!(
                "the transform fell behind and dropped its {dropped} oldest lines (it keeps \
                 {LINES_QUEUE})"
            );
            self.issue(node, message);
        }
        self.try_run(node);
    }

    /// Call `node` if it is ready, idle, and has something to do.
    fn try_run(&mut self, node: &str) {
        let state = self.transforms.get_mut(node).expect("a transform node");
        if !state.ready || state.in_flight.is_some() {
            return;
        }
        let call = match state.def.mode {
            TransformMode::Lines => {
                if state.lines.is_empty() {
                    return;
                }
                let port = state.def.inputs.keys().next().cloned().unwrap_or_default();
                let count = state.lines.len().min(LINES_BATCH);
                let lines = state.lines.drain(..count).collect();
                TransformCall::Lines { port, lines }
            }
            TransformMode::Value => {
                if !state.pending {
                    return;
                }
                let mut inputs = Vec::new();
                for (port, decl) in &state.def.inputs {
                    let at = PortRef::new(node, port);
                    match self.inputs.get(&at).and_then(Signal::payload) {
                        Some(payload) => inputs.push(Named {
                            port: port.clone(),
                            payload: payload.clone(),
                        }),
                        None if decl.optional => {}
                        None => return,
                    }
                }
                state.pending = false;
                inputs.sort_by_key(|input| state.arrived.get(&input.port).copied());
                TransformCall::Value(inputs)
            }
        };
        let run = self.run_ids.next();
        state.in_flight = Some(run);
        state.run_by_user = std::mem::take(&mut state.by_user);
        self.set_state(node, NodeState::Running(run));
        let node = node.to_owned();
        self.out.push(Effect::RunTransform { run, node, call });
    }

    /// The runner prepared `node`, or couldn't.
    pub(super) fn transform_ready(&mut self, node: &str, error: Option<TransformError>) {
        let Some(state) = self.transforms.get_mut(node) else {
            return;
        };
        match error {
            None => {
                state.ready = true;
                self.clear_issue(node);
                self.try_run(node);
            }
            Some(error) => {
                let message = format!("the transform couldn't be prepared: {error}");
                self.issue(node, message.clone());
                self.set_state(node, NodeState::Failed(message));
            }
        }
    }

    /// A call finished: emit its outputs by their declared modes, then run
    /// again if inputs changed meanwhile.
    pub(super) fn transform_done(
        &mut self,
        run: RunId,
        result: Result<Vec<Named>, TransformError>,
    ) {
        let Some(node) = self
            .transforms
            .iter()
            .find(|(_, state)| state.in_flight == Some(run))
            .map(|(id, _)| id.clone())
        else {
            return;
        };
        let state = self.transform(&node);
        state.in_flight = None;
        let outputs = state.def.outputs.clone();
        self.by_user = state.run_by_user;
        match result {
            Ok(named) => {
                self.clear_issue(&node);
                self.set_state(&node, NodeState::Ok);
                for Named { port, payload } in named {
                    let signal = match outputs.get(&port).map(|decl| decl.mode) {
                        Some(PortMode::Value) => Signal::Value(payload),
                        Some(PortMode::Event) => Signal::Event(payload),
                        Some(PortMode::Stream) => Signal::Chunk(payload),
                        None => continue,
                    };
                    self.emit(&node, &port, signal);
                }
            }
            Err(error) if error.kind == TransformErrorKind::Cancelled => {
                self.set_state(&node, NodeState::Idle);
            }
            Err(error) => {
                let message = error.to_string();
                self.issue(&node, message.clone());
                self.set_state(&node, NodeState::Failed(message));
            }
        }
        self.try_run(&node);
    }

    /// Stop `node`'s call and drop what was waiting.
    pub(super) fn cancel_transform(&mut self, node: &str) {
        let Some(state) = self.transforms.get_mut(node) else {
            return;
        };
        state.pending = false;
        state.by_user = false;
        state.lines.clear();
        if let Some(run) = state.in_flight {
            self.out.push(Effect::CancelRun { run });
        }
    }
}
