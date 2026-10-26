//! Only the user starts work or changes things: what reaches a port only
//! the user may send to ([`crate::catalog::PortSpec::user_only`]) must
//! come from something an element sent.
//!
//! An emitted port sends only because of the user when:
//!
//! - it is an element's (a click, a submit, a key, an editor's save: an
//!   element emits only what the user does);
//! - it is a transform's, and every pipe into the inputs that fire it (its
//!   `fire`, else all of them) carries only what the user did: a transform
//!   that also fires on an `items` refresh, as the `selection` builtin
//!   does, sends its `item` whenever the list loads or changes;
//! - it is an event a host sink answers with (`item_create`'s `created`),
//!   and every pipe into the sink's user-only ports carries only what the
//!   user did.
//!
//! A source, a command's output, a file sink's answer and a pipe that waits
//! for a pause (`debounce_ms`) all send on their own. The compiler warns of
//! each pipe that could ([`unasked`]); [`super::check`] refuses it; the
//! engine drops what such a pipe carries, and anything that reaches a
//! user-only port while it handles something the user didn't do.

use std::collections::{BTreeMap, BTreeSet};

use super::graph::Ctx;
use super::{Edge, Node, NodeKind};
use crate::diag::{Code, Diagnostic};
use crate::doc::{PortRef, Sink, Source, TransformMode};
use crate::payload::PortMode;

/// A pipe that could carry something the user didn't do into a port only
/// the user may send to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unasked {
    /// Its index in the graph's edges.
    pub edge: usize,
    /// What sends on it on its own, in words ("posts-items loads or
    /// changes").
    pub cause: String,
}

/// Every edge of the graph `nodes` and `edges` into a user-only port that
/// something other than the user could send on, in edge order.
pub fn unasked(nodes: &BTreeMap<String, Node>, edges: &[Edge]) -> Vec<Unasked> {
    let graph = Graph { nodes, edges };
    edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| graph.user_only(&edge.to))
        .filter_map(|(index, edge)| {
            let cause = graph.edge_cause(edge, &mut BTreeSet::new())?;
            Some(Unasked { edge: index, cause })
        })
        .collect()
}

/// Warn of each pipe [`unasked`] finds, with what it would set off and how
/// to have the user set it off instead.
pub(super) fn check(ctx: &mut Ctx<'_>) {
    for found in unasked(&ctx.nodes, &ctx.edges) {
        let edge = &ctx.edges[found.edge];
        let message = format!(
            "{} would set off {} on its own, whenever {}: only what the user does may reach {}",
            edge.from,
            set_off(&ctx.nodes, &edge.to),
            found.cause,
            edge.to,
        );
        let hint = format!(
            "pipe a button's click (or a form's submit) to {to} instead; to send {from} with it, \
             take {from} into a transform that fires only on the click (\"fire\": [\"click\"]) \
             and pipe that transform's output to {to}",
            to = edge.to,
            from = edge.from,
        );
        let diagnostic = Diagnostic::new(Code::NotByUser, &edge.pointer, message).with_hint(hint);
        ctx.report.warning(diagnostic);
    }
}

/// What reaching `to` sets off, as a sentence names it: its title and
/// port, or the port alone.
pub fn set_off(nodes: &BTreeMap<String, Node>, to: &PortRef) -> String {
    let title = nodes.get(&to.node).and_then(|node| match &node.kind {
        NodeKind::Sink(Sink::Host(host)) => host
            .config
            .get("title")
            .and_then(|title| title.as_str())
            .map(str::to_owned),
        NodeKind::Command(command) => command.title.clone(),
        _ => None,
    });
    match title {
        Some(title) => format!("{title:?} ({to})"),
        None => to.to_string(),
    }
}

/// The graph a search reads.
struct Graph<'a> {
    nodes: &'a BTreeMap<String, Node>,
    edges: &'a [Edge],
}

impl Graph<'_> {
    /// Whether `to` is an accepted port only the user may send to.
    fn user_only(&self, to: &PortRef) -> bool {
        self.nodes.get(&to.node).is_some_and(|node| {
            node.accepts
                .iter()
                .any(|port| port.name == to.port && port.user_only)
        })
    }

    /// What sends on `edge` on its own, if anything.
    fn edge_cause(&self, edge: &Edge, seen: &mut BTreeSet<String>) -> Option<String> {
        if let Some(ms) = edge.debounce_ms {
            return Some(format!(
                "the pipe from {} waits {ms} ms for a pause, which then sends it after the user \
                 is done",
                edge.from
            ));
        }
        self.cause(&edge.from, seen)
    }

    /// What makes `from` send on its own, if anything.
    fn cause(&self, from: &PortRef, seen: &mut BTreeSet<String>) -> Option<String> {
        let id = &from.node;
        // A node already followed adds nothing new.
        if !seen.insert(id.clone()) {
            return None;
        }
        let node = self.nodes.get(id)?;
        match &node.kind {
            NodeKind::Element { .. } => None,
            NodeKind::Source(source) => Some(source_cause(id, source)),
            NodeKind::Command(_) => Some(format!("{id}'s process runs or ends")),
            NodeKind::Transform(transform) => {
                let fires = |port: &str| {
                    transform.mode == TransformMode::Lines
                        || transform
                            .fire
                            .as_ref()
                            .is_none_or(|fire| fire.iter().any(|f| f == port))
                };
                self.into(id, &fires, seen)
            }
            NodeKind::Sink(Sink::Host(_)) => {
                let answers = node
                    .emits
                    .iter()
                    .any(|port| port.name == from.port && port.mode == PortMode::Event);
                let acts = node.accepts.iter().any(|port| port.user_only);
                if !(answers && acts) {
                    return Some(format!("{id} sends {} on its own", from.port));
                }
                let user_only = |port: &str| {
                    node.accepts
                        .iter()
                        .any(|accepted| accepted.name == port && accepted.user_only)
                };
                self.into(id, &user_only, seen)
            }
            NodeKind::Sink(_) => Some(format!("{id}'s writes land")),
        }
    }

    /// What sends on its own on a pipe into `node`'s ports that `wanted`
    /// picks, if anything.
    fn into(
        &self,
        node: &str,
        wanted: &dyn Fn(&str) -> bool,
        seen: &mut BTreeSet<String>,
    ) -> Option<String> {
        self.edges
            .iter()
            .filter(|edge| edge.to.node == node && wanted(&edge.to.port))
            .find_map(|edge| self.edge_cause(edge, seen))
    }
}

/// What makes the source `id` send.
fn source_cause(id: &str, source: &Source) -> String {
    match source {
        Source::File { .. } => format!("{id}'s file is read or changes"),
        Source::Files { .. } => format!("{id}'s files are listed or change"),
        Source::State { .. } => format!("{id}'s stored value loads or changes"),
        Source::Timer { .. } => format!("{id} ticks"),
        Source::Panel {} => "the panel opens or is shown".to_owned(),
        Source::Host(host) => format!("{id} ({}) loads or changes", host.kind),
    }
}
