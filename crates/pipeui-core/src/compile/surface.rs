//! The live-view rules: a surface command's ports, the `live_view` `src`
//! shorthand, where descriptors may come from, the input fast path, and
//! warnings about a view nothing shows or several views driving one app.

use std::collections::BTreeSet;

use serde_json::Value;

use super::graph::{Ctx, at, declared, fixed_ports, transform};
use super::types::produced;
use super::{Edge, NodeKind, ResolvedPort};
use crate::catalog::nodes as fixed;
use crate::diag::{Code, did_you_mean};
use crate::doc::{Command, PortRef};
use crate::mime::MimePattern;
use crate::pointer;
use crate::wellknown::SURFACE;

/// The element kind that shows a live view.
const LIVE_VIEW: &str = "live_view";

/// The ports a command accepts and emits: the fixed ones, then, with
/// `surface`, the live-view ones and its declared `ports`. Declared ports
/// without `surface`, or named like a port it already has, are errors.
pub(super) fn command_ports(
    ctx: &mut Ctx<'_>,
    id: &str,
    command: &Command,
) -> (Vec<ResolvedPort>, Vec<ResolvedPort>) {
    let mut accepts = fixed_ports(fixed::COMMAND_ACCEPTS);
    // A command that changes things or costs runs only from what the user
    // does.
    let user_only = command.category.category().user_only();
    for port in accepts.iter_mut().filter(|port| port.name == "run") {
        port.user_only = user_only;
    }
    let mut emits = fixed_ports(fixed::COMMAND_EMITS);
    let base = pointer::push(&at("commands", id), "ports");
    if command.surface.is_none() {
        if command.ports.is_some() {
            ctx.error(
                Code::CommandPorts,
                &base,
                format!("{id} declares ports but has no surface"),
                Some(
                    "ports are a live app's data ports: add \"surface\": {} and a live_view, or \
                     remove ports"
                        .to_owned(),
                ),
            );
        }
        return (accepts, emits);
    }
    accepts.extend(fixed_ports(fixed::SURFACE_ACCEPTS));
    emits.extend(fixed_ports(fixed::SURFACE_EMITS));
    let ports = command.ports.clone().unwrap_or_default();
    let sides = [
        ("in", &mut accepts, &ports.inputs),
        ("out", &mut emits, &ports.outputs),
    ];
    for (side, list, decls) in sides {
        for (name, decl) in decls {
            if list.iter().any(|port| port.name == *name) {
                ctx.error(
                    Code::CommandPorts,
                    &pointer::push(&pointer::push(&base, side), name),
                    format!("{id} already has a port {name:?}"),
                    Some("give the app's port a name of its own".to_owned()),
                );
                continue;
            }
            list.push(declared(name, decl));
        }
    }
    (accepts, emits)
}

/// Whether `id` is a command with `surface`.
fn is_surface_command(ctx: &Ctx<'_>, id: &str) -> bool {
    matches!(
        ctx.nodes.get(id).map(|node| &node.kind),
        Some(NodeKind::Command(command)) if command.surface.is_some()
    )
}

/// Whether `id` is a `live_view`.
fn is_view(ctx: &Ctx<'_>, id: &str) -> bool {
    ctx.elements
        .get(id)
        .is_some_and(|element| element.kind == LIVE_VIEW)
}

/// The `src` shorthand: each `live_view` whose `src` names a surface
/// command gets the edges a hand-written wiring would have, unless a pipe
/// already makes them.
pub(super) fn expand(ctx: &mut Ctx<'_>) {
    let views: Vec<(String, String, bool)> = ctx
        .elements
        .iter()
        .filter(|(_, element)| element.kind == LIVE_VIEW)
        .filter_map(|(id, element)| {
            let src = element.prop("src").and_then(Value::as_str)?;
            let interactive = element.prop("interactive") != Some(&Value::Bool(false));
            Some((id.clone(), src.to_owned(), interactive))
        })
        .collect();
    for (view, src, interactive) in views {
        let here = pointer::push(&ctx.nodes[&view].pointer, "src");
        if !is_surface_command(ctx, &src) {
            refuse(ctx, &src, &here);
            continue;
        }
        let mut wanted = vec![(PortRef::new(&src, "surface"), PortRef::new(&view, "src"))];
        if interactive {
            wanted.push((PortRef::new(&view, "input"), PortRef::new(&src, "input")));
            wanted.push((PortRef::new(&view, "size"), PortRef::new(&src, "size")));
        }
        for (from, to) in wanted {
            if !ctx.edges.iter().any(|e| e.from == from && e.to == to) {
                ctx.edges.push(Edge {
                    from,
                    to,
                    collect: false,
                    debounce_ms: None,
                    min_interval_ms: None,
                    pointer: here.clone(),
                    fast: false,
                });
            }
        }
    }
}

/// A `live_view`'s `src` that names no surface command.
fn refuse(ctx: &mut Ctx<'_>, src: &str, here: &str) {
    let commands: Vec<String> = ctx
        .nodes
        .keys()
        .filter(|id| is_surface_command(ctx, id))
        .cloned()
        .collect();
    let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
    let (message, hint) = match ctx.nodes.get(src).map(|node| &node.kind) {
        Some(NodeKind::Command(_)) => (
            format!("{src} has no surface, so there is no live view to show"),
            Some(format!("add \"surface\": {{}} to the command {src}")),
        ),
        _ => (
            format!("src names no command with a surface: {src:?}"),
            match src.split_once('.') {
                Some((command, _)) if is_surface_command(ctx, command) => {
                    Some(format!("src is the command's id alone: \"{command}\""))
                }
                _ => did_you_mean(src, &commands),
            },
        ),
    };
    ctx.error(Code::BadProp, here, message, hint);
}

/// The rules after the edges are typed: descriptors' origins, the fast
/// path, and the two warnings.
pub(super) fn check(ctx: &mut Ctx<'_>) {
    origins(ctx);
    let fast: Vec<bool> = ctx
        .edges
        .iter()
        .map(|edge| {
            edge.from.port == "input"
                && edge.to.port == "input"
                && is_view(ctx, &edge.from.node)
                && is_surface_command(ctx, &edge.to.node)
        })
        .collect();
    for (edge, fast) in ctx.edges.iter_mut().zip(fast) {
        edge.fast = fast;
    }
    let commands: Vec<(String, String)> = ctx
        .nodes
        .values()
        .filter(|node| is_surface_command(ctx, &node.id))
        .map(|node| (node.id.clone(), node.pointer.clone()))
        .collect();
    for (id, here) in commands {
        if !ctx
            .edges
            .iter()
            .any(|edge| edge.from == PortRef::new(&id, "surface"))
        {
            ctx.warn(
                Code::Unused,
                &here,
                format!(
                    "nothing shows {id}'s live view; add {{\"kind\": \"live_view\", \"id\": \
                     \"view\", \"src\": \"{id}\", \"fill\": true}}"
                ),
            );
        }
        let views = senders(ctx, &PortRef::new(&id, "input"));
        if views.len() > 1 {
            let names: Vec<&str> = views.iter().map(String::as_str).collect();
            ctx.warn(
                Code::SurfaceInput,
                &here,
                format!(
                    "{} all send input to {id}; let one drive it and give the others \
                     \"interactive\": false",
                    names.join(", ")
                ),
            );
        }
    }
}

/// A live view descriptor may come only from a command's `surface` port,
/// or from a transform that something feeds one.
fn origins(ctx: &mut Ctx<'_>) {
    let mut problems = Vec::new();
    for node in ctx.nodes.values() {
        for port in &node.emits {
            let carries = port
                .mimes
                .iter()
                .any(|mime| matches!(mime, MimePattern::Exact(mime) if mime.essence() == SURFACE));
            if !carries {
                continue;
            }
            let (allowed, at): (bool, &[&str]) = match &node.kind {
                NodeKind::Command(_) => (port.name == "surface", &["ports", "out"]),
                NodeKind::Transform(_) => (passes_on(ctx, &node.id), &["out"]),
                NodeKind::Element { .. } => (false, &["ports", "out"]),
                NodeKind::Source(_) | NodeKind::Sink(_) => (false, &["mime"]),
            };
            if allowed {
                continue;
            }
            let mut here = at
                .iter()
                .fold(node.pointer.clone(), |here, key| pointer::push(&here, key));
            if at != ["mime"] {
                here = pointer::push(&here, &port.name);
            }
            problems.push((here, format!("{}.{} makes a live view", node.id, port.name)));
        }
    }
    for (here, message) in problems {
        ctx.error(
            Code::SurfaceOrigin,
            &here,
            message,
            Some(
                "only a command with \"surface\" makes one; pipe its surface port, through a \
                 transform if need be"
                    .to_owned(),
            ),
        );
    }
}

/// Whether something feeds transform `id` a live view to pass on.
fn passes_on(ctx: &Ctx<'_>, id: &str) -> bool {
    ctx.edges
        .iter()
        .filter(|edge| edge.to.node == id)
        .any(|edge| {
            produced(ctx, &edge.from, &mut BTreeSet::new())
                .iter()
                .any(|mime| mime.essence() == SURFACE)
        })
}

/// The `live_view`s whose `input` reaches `to`, directly or through
/// transforms.
fn senders(ctx: &Ctx<'_>, to: &PortRef) -> BTreeSet<String> {
    let mut views = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut todo = vec![to.clone()];
    while let Some(port) = todo.pop() {
        for edge in ctx.edges.iter().filter(|edge| edge.to == port) {
            let from = &edge.from.node;
            if is_view(ctx, from) && edge.from.port == "input" {
                views.insert(from.clone());
            } else if transform(&ctx.nodes, from).is_some() && seen.insert(from.clone()) {
                todo.extend(
                    ctx.nodes[from]
                        .accepts
                        .iter()
                        .map(|input| PortRef::new(from, &input.name)),
                );
            }
        }
    }
    views
}
