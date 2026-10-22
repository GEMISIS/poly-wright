//! The type checker: every edge's modes, media types and schemas, and
//! every `schema=` name.

use std::collections::BTreeSet;

use serde_json::Value;

use super::graph::{Ctx, at, transform};
use super::{Edge, NodeKind, ResolvedPort};
use crate::builtins;
use crate::diag::{Code, did_you_mean};
use crate::doc::{PortDecl, PortRef, Sink, Source, TransformEngine};
use crate::mime::{Mime, MimePattern};
use crate::payload::PortMode;
use crate::pointer;
use crate::schema;
use crate::wellknown;

/// Check that every `schema=` parameter and `schema` field names a schema
/// in `schemas`.
pub(super) fn schema_names(ctx: &mut Ctx<'_>) {
    let mut uses: Vec<(String, String)> = Vec::new();
    let decls = |base: &str, key: &str, ports: &std::collections::BTreeMap<String, PortDecl>| {
        ports
            .iter()
            .filter_map(|(name, decl)| {
                let here = pointer::push(&pointer::push(base, key), name);
                decl.mime.schema().map(|schema| (here, schema.to_owned()))
            })
            .collect::<Vec<_>>()
    };
    for (id, def) in &ctx.doc.transforms {
        let base = at("transforms", id);
        uses.extend(decls(&base, "in", &def.inputs));
        uses.extend(decls(&base, "out", &def.outputs));
    }
    for (id, command) in &ctx.doc.commands {
        if let Some(ports) = &command.ports {
            let base = pointer::push(&at("commands", id), "ports");
            uses.extend(decls(&base, "in", &ports.inputs));
            uses.extend(decls(&base, "out", &ports.outputs));
        }
    }
    ctx.doc.ui.walk("/ui", &mut |here, element| {
        if let Some(ports) = &element.ports {
            let base = pointer::push(here, "ports");
            uses.extend(decls(&base, "in", &ports.inputs));
            uses.extend(decls(&base, "out", &ports.outputs));
        }
    });
    for (id, source) in &ctx.doc.sources {
        let base = at("sources", id);
        match source {
            Source::File {
                mime: Some(mime), ..
            } => uses.extend(
                mime.schema()
                    .map(|s| (pointer::push(&base, "mime"), s.to_owned())),
            ),
            Source::State {
                schema: Some(schema),
                ..
            } => uses.push((pointer::push(&base, "schema"), schema.clone())),
            _ => {}
        }
    }
    for (id, sink) in &ctx.doc.sinks {
        if let Sink::File {
            mime: Some(mime), ..
        } = sink
        {
            uses.extend(
                mime.schema()
                    .map(|s| (pointer::push(&at("sinks", id), "mime"), s.to_owned())),
            );
        }
    }
    let names: Vec<String> = ctx.doc.schemas.keys().cloned().collect();
    for (here, name) in uses {
        if !ctx.doc.schemas.contains_key(&name) {
            let known: Vec<&str> = names.iter().map(String::as_str).collect();
            ctx.error(
                Code::UnknownSchema,
                &here,
                format!("there is no schema {name:?} in schemas"),
                Some(schema_hint(&name, &known)),
            );
        }
    }
}

/// How to fix a reference to the schema `name` that `schemas` doesn't
/// have, when it has `known`: the one it likely means, else what it has,
/// since a schema renamed in one place leaves every reference to the old
/// name unknown.
pub(super) fn schema_hint(name: &str, known: &[&str]) -> String {
    if let Some(hint) = did_you_mean(name, known) {
        return hint;
    }
    let quoted: Vec<String> = known.iter().map(|known| format!("{known:?}")).collect();
    match quoted.as_slice() {
        [] => "add it to the panel's \"schemas\"".to_owned(),
        [one] => {
            format!("schemas defines only {one}: name that here, or rename that key to {name:?}")
        }
        many => format!(
            "schemas defines {}: name one of those here, or add {name:?} to schemas",
            many.join(", ")
        ),
    }
}

/// Check every edge.
pub(super) fn edges(ctx: &mut Ctx<'_>) {
    let edges = ctx.edges.clone();
    for edge in &edges {
        let from = port(ctx, &edge.from, true);
        let to = port(ctx, &edge.to, false);
        let produced = produced(ctx, &edge.from, &mut BTreeSet::new());
        modes(ctx, edge, &from, &to);
        if mimes(ctx, edge, &produced, &to) {
            schemas(ctx, edge, &from, &produced, &to);
        }
    }
}

/// The resolved port an edge end names (edges only hold resolved ends).
fn port(ctx: &Ctx<'_>, end: &PortRef, emits: bool) -> ResolvedPort {
    let node = &ctx.nodes[&end.node];
    let ports = if emits { &node.emits } else { &node.accepts };
    ports
        .iter()
        .find(|port| port.name == end.port)
        .cloned()
        .expect("edges hold resolved ends")
}

/// The concrete types a port may emit: its own, or, for a pass-through
/// builtin, whatever feeds its inputs.
pub(super) fn produced(ctx: &Ctx<'_>, end: &PortRef, seen: &mut BTreeSet<String>) -> Vec<Mime> {
    let own = || exact(&port(ctx, end, true).mimes);
    let passthrough = transform(&ctx.nodes, &end.node).is_some_and(|def| match &def.engine {
        TransformEngine::Builtin { name } => builtins::get(name).is_some_and(|b| b.passthrough),
        _ => false,
    });
    if !passthrough || !seen.insert(end.node.clone()) {
        return own();
    }
    let feeds: Vec<PortRef> = ctx
        .edges
        .iter()
        .filter(|edge| edge.to.node == end.node)
        .map(|edge| edge.from.clone())
        .collect();
    if feeds.is_empty() {
        return own();
    }
    let mut out: Vec<Mime> = Vec::new();
    for feed in feeds {
        for mime in produced(ctx, &feed, seen) {
            if !out.contains(&mime) {
                out.push(mime);
            }
        }
    }
    out
}

/// The concrete types among `patterns` (an emitted port's are all
/// concrete once resolved).
pub(super) fn exact(patterns: &[MimePattern]) -> Vec<Mime> {
    patterns
        .iter()
        .filter_map(|pattern| match pattern {
            MimePattern::Exact(mime) => Some(mime.clone()),
            _ => None,
        })
        .collect()
}

/// The mode rules: a stream reaches a value or event port only collected
/// or through a lines transform, and only a stream is collected.
fn modes(ctx: &mut Ctx<'_>, edge: &Edge, from: &ResolvedPort, to: &ResolvedPort) {
    let stream = from.mode == PortMode::Stream;
    if edge.collect && !stream {
        ctx.error(
            Code::ModeMismatch,
            &edge.pointer,
            format!(
                "{} is a {} port; collect gathers a stream",
                edge.from,
                from.mode.as_str()
            ),
            Some("remove \"collect\"".to_owned()),
        );
    } else if stream && to.mode != PortMode::Stream && !edge.collect {
        ctx.error(
            Code::ModeMismatch,
            &edge.pointer,
            format!(
                "{} is a stream and {} takes a {}",
                edge.from,
                edge.to,
                to.mode.as_str()
            ),
            Some(
                "add \"collect\": true to gather the whole stream into one value, or go \
                 through a lines-mode transform"
                    .to_owned(),
            ),
        );
    }
}

/// The type a collected stream is labelled with: the producer's when the
/// consumer takes it, else the consumer's first concrete text or JSON
/// type (a command's `text/plain` stdout collected into a JSON port is
/// parsed as JSON by the engine).
pub fn collect_label(produced: &[Mime], consumer: &ResolvedPort) -> Option<Mime> {
    if produced
        .iter()
        .any(|mime| crate::mime::matches(&consumer.mimes, mime))
    {
        return None;
    }
    if !produced.iter().any(Mime::is_text) {
        return None;
    }
    consumer.mimes.iter().find_map(|pattern| match pattern {
        MimePattern::Exact(mime) if mime.is_text() => Some(mime.clone()),
        _ => None,
    })
}

/// Whether some produced type fits the consumer; an error otherwise.
fn mimes(ctx: &mut Ctx<'_>, edge: &Edge, produced: &[Mime], to: &ResolvedPort) -> bool {
    let fits = produced
        .iter()
        .any(|mime| crate::mime::matches(&to.mimes, mime))
        || (edge.collect && collect_label(produced, to).is_some());
    if !fits {
        let list = |items: Vec<String>| items.join(" or ");
        ctx.error(
            Code::MimeMismatch,
            &edge.pointer,
            format!(
                "{} emits {}, which {} doesn't accept; it accepts {}",
                edge.from,
                list(produced.iter().map(Mime::to_string).collect()),
                edge.to,
                list(to.mimes.iter().map(MimePattern::to_string).collect()),
            ),
            Some(mismatch_hint(produced, to)),
        );
    }
    fits
}

/// What to do about a pipe whose types never fit: the request an open
/// sink reads, when that is what takes it, and every builtin that turns
/// the produced type into one the consumer takes.
fn mismatch_hint(produced: &[Mime], to: &ResolvedPort) -> String {
    let mut fixes = Vec::new();
    if Mime::parse(wellknown::OPEN).is_ok_and(|open| crate::mime::matches(&to.mimes, &open)) {
        fixes.push(format!(
            "send {{\"target\": \"file\", \"path\": ...}} as {}",
            wellknown::OPEN
        ));
    }
    for builtin in builtins::BUILTINS
        .iter()
        // A converter takes one input; selection and merge combine theirs.
        .filter(|builtin| !builtin.passthrough && builtin.inputs.len() == 1)
    {
        let takes = builtin.input_decls().into_values().any(|decl| {
            produced
                .iter()
                .any(|mime| MimePattern::Exact(decl.mime.clone()).matches(mime))
        });
        let gives = builtin
            .output_decls()
            .into_values()
            .any(|decl| crate::mime::matches(&to.mimes, &decl.mime));
        if takes && gives {
            fixes.push(format!(
                "pipe it through the {name} builtin: add {{\"kind\": \"builtin\", \"name\": \"{name}\"}} to \"transforms\" and name it in \"via\"",
                name = builtin.name
            ));
        }
    }
    if fixes.is_empty() {
        "reshape the value with a transform in \"via\"".to_owned()
    } else {
        fixes.join(", or ")
    }
}

/// The schema check: when the consumer names a schema and the producer
/// has one (named, or a well-known type's), the producer's must fit.
fn schemas(
    ctx: &mut Ctx<'_>,
    edge: &Edge,
    from: &ResolvedPort,
    produced: &[Mime],
    to: &ResolvedPort,
) {
    let Some(wide_name) = &to.schema else {
        return;
    };
    let Some(wide) = ctx.schema(wide_name).cloned() else {
        return;
    };
    let (narrow, narrow_name): (Value, String) = match (&from.schema, produced) {
        (Some(name), _) if name == wide_name => return,
        (Some(name), _) => match ctx.schema(name) {
            Some(schema) => (schema.clone(), format!("schema {name:?}")),
            None => return,
        },
        (None, [mime]) => match wellknown::schema(&mime.without_params().essence()) {
            Some(schema) => (schema, mime.essence()),
            None => return,
        },
        (None, _) => return,
    };
    if let Err(problem) = schema::subset(&narrow, &wide) {
        let inside = if problem.pointer.is_empty() {
            String::new()
        } else {
            format!(" at {}", problem.pointer)
        };
        ctx.error(
            Code::SchemaMismatch,
            &edge.pointer,
            format!(
                "{}'s {narrow_name} doesn't fit {}'s schema {wide_name:?}{inside}: {}",
                edge.from, edge.to, problem.message
            ),
            Some("make the producer's schema at least as strict as the consumer's".to_owned()),
        );
    }
}

/// Whether `node` is a sink that writes outside the machine's local state:
/// a `file` sink or a `shared` state sink.
pub(super) fn writes_project(ctx: &Ctx<'_>, node: &str) -> bool {
    matches!(
        &ctx.nodes[node].kind,
        NodeKind::Sink(Sink::File { .. })
            | NodeKind::Sink(Sink::State {
                storage: crate::host::Storage::Shared,
                ..
            })
    )
}
