//! Warnings about how nodes are used: nodes connected to nothing, and
//! secret fields that would reach a project file.

use std::collections::BTreeSet;

use serde_json::Value;

use super::NodeKind;
use super::graph::Ctx;
use super::types::writes_project;
use crate::diag::Code;

/// Warn about nodes nothing reads or feeds, and refuse secrets that reach
/// project files.
pub(super) fn check(ctx: &mut Ctx<'_>) {
    let mut params: BTreeSet<String> = BTreeSet::new();
    for command in ctx.doc.commands.values() {
        params.extend(command.params.values().map(|p| p.from.node.clone()));
    }
    let nodes: Vec<(String, String, NodeKind)> = ctx
        .nodes
        .values()
        .map(|node| (node.id.clone(), node.pointer.clone(), node.kind.clone()))
        .collect();
    for (id, here, kind) in nodes {
        let feeds = ctx.edges.iter().any(|edge| edge.from.node == id) || params.contains(&id);
        let fed = ctx.edges.iter().any(|edge| edge.to.node == id);
        let message = match kind {
            NodeKind::Element { .. } if !feeds && !fed => Some(format!(
                "no pipe or param uses {id}; an element needs an id only when one does"
            )),
            NodeKind::Source(_) | NodeKind::Transform(_) if !feeds => {
                Some(format!("nothing reads {id}'s output"))
            }
            NodeKind::Command(_) if !fed => Some(format!(
                "nothing runs {id}; pipe a button's click to {id}.run, or add a trigger"
            )),
            NodeKind::Sink(_) if !fed => Some(format!("nothing is sent to {id}")),
            _ => None,
        };
        if let Some(message) = message {
            ctx.warn(Code::Unused, &here, message);
        }
    }
    secrets(ctx);
}

/// Every node reachable forwards from `start`'s outputs `ports`.
fn downstream(ctx: &Ctx<'_>, start: &str, ports: &[&str]) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    let mut todo: Vec<String> = ctx
        .edges
        .iter()
        .filter(|edge| edge.from.node == start && ports.contains(&edge.from.port.as_str()))
        .map(|edge| edge.to.node.clone())
        .collect();
    while let Some(id) = todo.pop() {
        if reached.insert(id.clone()) {
            todo.extend(
                ctx.edges
                    .iter()
                    .filter(|edge| edge.from.node == id)
                    .map(|edge| edge.to.node.clone()),
            );
        }
    }
    reached
}

/// A secret `text_input` that reaches a project file is an error; a form
/// with secret fields that does is a warning (the engine strips them and
/// keeps them in local state).
fn secrets(ctx: &mut Ctx<'_>) {
    let elements = ctx.elements.clone();
    for (id, element) in &elements {
        let here = ctx.nodes[id].pointer.clone();
        let secret_input =
            element.kind == "text_input" && element.prop("secret") == Some(&Value::Bool(true));
        let secret_fields = element.kind == "form"
            && element
                .prop("fields")
                .and_then(Value::as_object)
                .is_some_and(|fields| {
                    fields
                        .values()
                        .any(|field| field.get("secret") == Some(&Value::Bool(true)))
                });
        if !secret_input && !secret_fields {
            continue;
        }
        let ports: &[&str] = if secret_input {
            &["value", "draft"]
        } else {
            &["submit", "draft"]
        };
        let reached = downstream(ctx, id, ports);
        let Some(sink) = reached
            .iter()
            .find(|node| writes_project(ctx, node))
            .cloned()
        else {
            continue;
        };
        if secret_input {
            ctx.error(
                Code::Secret,
                &here,
                format!("{id} is secret, but its text reaches {sink}, which writes to the project"),
                Some(
                    "keep secrets in a local state sink; never write them to project files"
                        .to_owned(),
                ),
            );
        } else {
            ctx.warn(
                Code::Secret,
                &here,
                format!(
                    "{id}'s secret fields are left out of what {sink} writes and kept in local state"
                ),
            );
        }
    }
}
