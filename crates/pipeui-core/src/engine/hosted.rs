//! Host sources and sinks: subscribing, handing values to the host (asking
//! first for a sink whose kind has a category), and emitting what comes
//! back on the node's declared ports.

use std::collections::BTreeMap;

use super::{Effect, Engine, NodeState, RunId};
use crate::compile::NodeKind;
use crate::doc::{HostNode, Sink};
use crate::host::{Approval, HostCall, Named, PortError, ResolvedCommand};
use crate::payload::{ContentHash, Payload, PortMode, Signal};

/// A host sink's call not yet done.
#[derive(Debug, Clone)]
pub(super) struct HostRun {
    /// Its sink.
    node: String,
    /// Whether it was allowed: a call waiting for approval can still be
    /// cancelled.
    allowed: bool,
    /// Whether the user's doing made it: what it answers is then the
    /// user's doing too.
    by_user: bool,
}

/// The most characters of a value an approval strip shows.
pub(super) const SHOWN: usize = 200;

/// `payload` as one line for an approval strip: compact JSON, text, or its
/// size and type, cut to [`SHOWN`] characters.
fn shown(payload: &Payload) -> String {
    let text = match (payload.as_json(), payload.as_text()) {
        (Ok(json), _) => json.to_string(),
        (_, Ok(text)) => text.replace('\n', " "),
        _ => format!("{} bytes of {}", payload.len(), payload.mime),
    };
    match text.char_indices().nth(SHOWN) {
        Some((at, _)) => format!("{}...", text.split_at(at).0),
        None => text,
    }
}

impl Engine {
    /// The call that names the host node `node`.
    fn host_call(&self, node: &str, host: &HostNode) -> HostCall {
        let mut bound: Vec<String> = self
            .compiled
            .edges
            .iter()
            .filter(|edge| edge.to.node == node)
            .map(|edge| edge.to.port.clone())
            .collect();
        bound.sort();
        bound.dedup();
        HostCall {
            panel: self.panel(),
            node: node.to_owned(),
            kind: host.kind.clone(),
            config: host.config.clone(),
            bound,
            by_user: self.by_user,
        }
    }

    /// Start the host source `node`.
    pub(super) fn subscribe(&mut self, node: &str, host: &HostNode) {
        self.watched.insert(node.to_owned());
        let call = self.host_call(node, host);
        self.out.push(Effect::Subscribe(call));
    }

    /// Values reached the host sink `node`: hand each to the host, asking
    /// first when its kind says to and the port is an action (an event
    /// port). A value port (what the sink is bound to, such as the item a
    /// panel has open) is state, never an action: it is handed over at once.
    pub(super) fn host_sink_inputs(
        &mut self,
        node: &str,
        host: &HostNode,
        deliveries: Vec<(String, Signal)>,
    ) {
        let values = deliveries
            .into_iter()
            .filter_map(|(port, signal)| signal.payload().cloned().map(|value| (port, value)));
        for (port, payload) in values {
            let run = self.run_ids.next();
            let call = self.host_call(node, host);
            let state = self.compiled.nodes[node]
                .accepts
                .iter()
                .any(|accepted| accepted.name == port && accepted.mode == PortMode::Value);
            let category = host.category.filter(|_| !state);
            let approval = category.map(|category| ResolvedCommand {
                panel: call.panel.clone(),
                node: node.to_owned(),
                title: host
                    .config
                    .get("title")
                    .and_then(|title| title.as_str())
                    .unwrap_or(node)
                    .to_owned(),
                argv: vec![host.kind.clone(), shown(&payload)],
                cwd: None,
                env: BTreeMap::new(),
                category,
                timeout_ms: None,
                template: ContentHash::of(&serde_json::to_vec(host).unwrap_or_default()),
            });
            let state = match approval {
                Some(_) => NodeState::Waiting,
                None => NodeState::Running(run),
            };
            let pending = HostRun {
                node: node.to_owned(),
                allowed: approval.is_none(),
                by_user: self.by_user,
            };
            self.host_runs.insert(run, pending);
            self.set_state(node, state);
            let input = Named { port, payload };
            self.out.push(Effect::HostSend {
                run,
                call,
                input,
                approval,
            });
        }
    }

    /// The runner or the user decided on a host sink's call; `false` when
    /// `run` is not one.
    pub(super) fn host_approval(&mut self, run: RunId, approval: &Approval) -> bool {
        let Some(pending) = self.host_runs.get_mut(&run) else {
            return false;
        };
        let node = pending.node.clone();
        match approval {
            Approval::Ask => self.set_state(&node, NodeState::AwaitingApproval(run)),
            Approval::Allow => {
                pending.allowed = true;
                self.set_state(&node, NodeState::Running(run));
            }
            Approval::Deny { reason } => {
                self.host_runs.remove(&run);
                let message = format!("{node} did nothing: {reason}");
                self.issue(&node, message.clone());
                self.set_state(&node, NodeState::Failed(message));
            }
        }
        true
    }

    /// A host sink's call finished: what it answers is the user's doing
    /// when the call was.
    pub(super) fn host_done(&mut self, run: RunId, result: Result<Vec<Named>, PortError>) {
        if let Some(done) = self.host_runs.remove(&run) {
            self.by_user = done.by_user;
            self.host_emitted(&done.node, result);
        }
    }

    /// A host node delivered `result`: its values on its ports, or its
    /// failure on its strip.
    pub(super) fn host_emitted(&mut self, node: &str, result: Result<Vec<Named>, PortError>) {
        match result {
            Ok(outputs) => {
                self.clear_issue(node);
                self.set_state(node, NodeState::Ok);
                for output in outputs {
                    self.host_emit(node, output);
                }
            }
            Err(error) => {
                self.issue(node, error.message.clone());
                self.set_state(node, NodeState::Failed(error.message));
            }
        }
    }

    /// Emit `output` on the host node `node`'s port, when it has that port
    /// and the value's type fits it.
    fn host_emit(&mut self, node: &str, output: Named) {
        let Named { port, payload } = output;
        let declared = self.compiled.nodes[node]
            .emits
            .iter()
            .find(|declared| declared.name == port)
            .map(|declared| (declared.mode, declared.mimes.clone()));
        let Some((mode, mimes)) = declared else {
            let message = format!("{node} emitted on {port:?}, which it doesn't have");
            return self.issue(node, message);
        };
        if !mimes.iter().any(|mime| mime.matches(&payload.mime)) {
            let message = format!(
                "{node} emitted {} on {port}, which doesn't take it",
                payload.mime
            );
            return self.issue(node, message);
        }
        let signal = match mode {
            PortMode::Value => Signal::Value(payload),
            PortMode::Event => Signal::Event(payload),
            PortMode::Stream => Signal::Chunk(payload),
        };
        self.emit(node, &port, signal);
    }

    /// Whether `node` is a host sink.
    pub(super) fn is_host_sink(&self, node: &str) -> bool {
        matches!(
            self.compiled.nodes.get(node).map(|n| &n.kind),
            Some(NodeKind::Sink(Sink::Host(_)))
        )
    }

    /// Cancel the host sink `node`'s calls still waiting for approval; a
    /// call already allowed runs to its end.
    pub(super) fn cancel_host(&mut self, node: &str) {
        self.cancel_waiting(node);
        if !self.host_runs.values().any(|pending| pending.node == node) {
            self.set_state(node, NodeState::Idle);
        }
    }

    /// Forget `node`'s host calls: those waiting for approval are
    /// cancelled, and what the others return is dropped.
    pub(super) fn drop_host(&mut self, node: &str) {
        self.cancel_waiting(node);
        self.host_runs.retain(|_, pending| pending.node != node);
    }

    /// Cancel `node`'s host calls still waiting for approval.
    fn cancel_waiting(&mut self, node: &str) {
        let waiting: Vec<RunId> = self
            .host_runs
            .iter()
            .filter(|(_, pending)| pending.node == node && !pending.allowed)
            .map(|(run, _)| *run)
            .collect();
        for run in waiting {
            self.host_runs.remove(&run);
            self.out.push(Effect::CancelRun { run });
        }
    }
}
