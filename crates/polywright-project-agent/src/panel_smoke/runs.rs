//! The rules about a panel's commands, read from its document alone: one
//! event that both starts a command and stops it, and a command started on
//! its own before the program it runs is in the project.

use std::collections::BTreeMap;

use pipeui_core::compile::{Compiled, Edge, NodeKind};
use pipeui_core::diag::Report;
use pipeui_core::doc::PortRef;

use super::{Rule, World, problem};

/// The command rules.
pub(super) fn run_rules(compiled: &Compiled, world: &World, report: &mut Report) {
    start_and_stop(compiled, report);
    started_unbuilt(compiled, world, report);
    raw_exits(compiled, report);
}

/// A control `from` starting the runs of more than one command (`into`,
/// the edges it feeds commands through): they run side by side, so one
/// that needs another's output (a build before its configure is done)
/// fails. A source starting several (a file change running a check and a
/// lint) is left alone: those are usually independent.
fn at_once(compiled: &Compiled, from: &PortRef, into: &[&Edge], report: &mut Report) {
    let control = compiled
        .nodes
        .get(&from.node)
        .is_some_and(|node| matches!(node.kind, NodeKind::Element { .. }));
    if !control {
        return;
    }
    let mut started: Vec<&Edge> = into
        .iter()
        .copied()
        .filter(|edge| edge.to.port == "run")
        .collect();
    started.sort_by(|a, b| a.to.node.cmp(&b.to.node));
    started.dedup_by(|a, b| a.to.node == b.to.node);
    if let [first, rest @ ..] = started.as_slice() {
        for edge in rest {
            report.error(problem(
                Rule::AtOnce,
                &edge.pointer,
                format!(
                    "{}.{} starts {} and {} at once, side by side, so one that needs the \
                     other's output fails",
                    from.node, from.port, first.to.node, edge.to.node
                ),
                "Start the first from the event, and each next one from the exit of the one \
                 before it (pipe its exit to the next one's run).",
            ));
        }
    }
}

/// The text-like elements, which show a JSON object as raw JSON.
const TEXTS: [&str; 3] = ["text", "code", "markdown"];

/// A command's `exit` or `state` (a JSON record) piped straight into the
/// value of a text, code or markdown element, which shows it as raw JSON.
fn raw_exits(compiled: &Compiled, report: &mut Report) {
    for edge in &compiled.edges {
        let record = compiled.doc.commands.contains_key(&edge.from.node)
            && matches!(edge.from.port.as_str(), "exit" | "state");
        let texty = compiled.nodes.get(&edge.to.node).is_some_and(|node| {
            matches!(&node.kind, NodeKind::Element { kind } if TEXTS.contains(&kind.as_str()))
        });
        if record && texty && edge.to.port == "value" {
            report.error(problem(
                Rule::RawText,
                &edge.pointer,
                format!(
                    "{}.{} is a JSON record, and {} shows it as raw JSON",
                    edge.from.node, edge.from.port, edge.to.node
                ),
                "Feed the command's state to a badge or a progress, or turn its exit into words \
                 with a small transform that returns text, such as \"Failed (exit 2)\".",
            ));
        }
    }
}

/// One emitting port piped to both a command's `run` and its `cancel`: a
/// Stop that starts it again (a command that restarts when busy is
/// restarted), or a Run that stops it.
fn start_and_stop(compiled: &Compiled, report: &mut Report) {
    let mut fed: BTreeMap<&PortRef, Vec<&Edge>> = BTreeMap::new();
    for edge in &compiled.edges {
        if compiled.doc.commands.contains_key(&edge.to.node) {
            fed.entry(&edge.from).or_default().push(edge);
        }
    }
    for (from, into) in fed {
        let (node, port) = (&from.node, &from.port);
        at_once(compiled, from, &into, report);
        for edge in &into {
            let command = &edge.to.node;
            let runs = into
                .iter()
                .any(|other| other.to.node == *command && other.to.port == "run");
            if edge.to.port != "cancel" || !runs {
                continue;
            }
            report.error(problem(
                Rule::StartAndStop,
                &edge.pointer,
                format!(
                    "{node}.{port} both starts {command} and stops it, so pressing it never \
                     just stops it"
                ),
                "Pipe a stop control only to the command's cancel, and a run control only to \
                 its run.",
            ));
        }
    }
}

/// A command whose program is a file of the project's (a relative path,
/// such as `build/game`) that isn't there yet, started by a source on its
/// own (the panel opening, a file changing, a timer): it fails each time
/// until something makes the program.
fn started_unbuilt(compiled: &Compiled, world: &World, report: &mut Report) {
    for (id, command) in &compiled.doc.commands {
        let program = command.argv.first().map_or("", String::as_str);
        let relative = program.contains('/') && !program.starts_with(['/', '~', '$']);
        if !relative {
            continue;
        }
        let bare = program.trim_start_matches("./");
        let path = match &command.cwd {
            Some(cwd) => format!("{}/{bare}", cwd.as_str().trim_end_matches('/')),
            None => bare.to_owned(),
        };
        if world.file(&path).is_some() {
            continue;
        }
        let starts = compiled.edges.iter().filter(|edge| {
            edge.to.node == *id
                && edge.to.port == "run"
                && compiled
                    .nodes
                    .get(&edge.from.node)
                    .is_some_and(|node| matches!(node.kind, NodeKind::Source(_)))
        });
        for edge in starts {
            report.error(problem(
                Rule::StartedUnbuilt,
                &edge.pointer,
                format!(
                    "{}.{} starts {id} on its own, but its program {program} isn't in the \
                     project yet, so it fails every time until something builds it",
                    edge.from.node, edge.from.port
                ),
                "Start it from a button, or from the exit of the command that builds it, and \
                 say in the panel what to do first.",
            ));
        }
    }
}
