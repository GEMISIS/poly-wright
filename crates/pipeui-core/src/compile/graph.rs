//! The graph: every node with its ports resolved, every pipe and trigger
//! expanded into edges, cycles found, and the evaluation order.

use std::collections::{BTreeMap, BTreeSet};

use super::{Edge, Node, NodeKind, ResolvedPort};
use crate::builtins;
use crate::catalog::{Catalog, HostKind, PortSpec, nodes as fixed};
use crate::diag::{Code, Diagnostic, Report, did_you_mean};
use crate::doc::{
    DEFAULT_MIN_INTERVAL_MS, Document, Element, PortDecl, PortRef, Sink, Source, Transform,
    TransformEngine, TransformMode,
};
use crate::host::TransformSpec;
use crate::mime::{Mime, MimePattern};
use crate::payload::PortMode;
use crate::pointer;

/// The compiler's working state.
pub(super) struct Ctx<'a> {
    /// The parsed document (builtin ports filled in).
    pub doc: Document,
    /// The elements available.
    pub catalog: &'a Catalog,
    /// What is wrong so far.
    pub report: Report,
    /// Every node, by id.
    pub nodes: BTreeMap<String, Node>,
    /// Every edge.
    pub edges: Vec<Edge>,
    /// Element ids and their elements, for checks that read props.
    pub elements: BTreeMap<String, Element>,
}

impl<'a> Ctx<'a> {
    /// Start compiling `doc`.
    pub fn new(doc: Document, catalog: &'a Catalog) -> Self {
        Self {
            doc,
            catalog,
            report: Report::new(),
            nodes: BTreeMap::new(),
            edges: Vec::new(),
            elements: BTreeMap::new(),
        }
    }

    /// Record an error with an optional hint.
    pub fn error(&mut self, code: Code, at: &str, message: String, hint: Option<String>) {
        let diagnostic = Diagnostic::new(code, at, message);
        self.report.error(match hint {
            Some(hint) => diagnostic.with_hint(hint),
            None => diagnostic,
        });
    }

    /// Record a warning.
    pub fn warn(&mut self, code: Code, at: &str, message: String) {
        self.report.warning(Diagnostic::new(code, at, message));
    }

    /// The text of a schema in `schemas`.
    pub fn schema(&self, name: &str) -> Option<&serde_json::Value> {
        self.doc.schemas.get(name)
    }
}

/// The pointer of a top-level node: `/sources/history`.
pub(super) fn at(section: &str, id: &str) -> String {
    pointer::push(&pointer::push("", section), id)
}

// ── Nodes ────────────────────────────────────────────────────────────────────

/// Fill in builtins' ports, then build every node.
pub(super) fn nodes(ctx: &mut Ctx<'_>) {
    builtin_ports(ctx);
    let mut elements = Vec::new();
    ctx.doc.ui.walk("/ui", &mut |at, element| {
        if element.id.is_some() {
            elements.push((at.to_owned(), element.clone()));
        }
    });
    for (pointer, element) in elements {
        let id = element.id.clone().unwrap_or_default();
        let (accepts, emits) = element_ports(ctx, &element);
        let kind = NodeKind::Element {
            kind: element.kind.clone(),
        };
        if add(ctx, &id, &pointer, kind, accepts, emits) {
            ctx.elements.insert(id, element);
        }
    }
    let sources = ctx.doc.sources.clone();
    for (id, source) in sources {
        let emits = source_ports(ctx, &source);
        add(
            ctx,
            &id,
            &at("sources", &id),
            NodeKind::Source(source),
            Vec::new(),
            emits,
        );
    }
    let transforms = ctx.doc.transforms.clone();
    for (id, transform) in transforms {
        let pointer = at("transforms", &id);
        let lines = transform.mode == TransformMode::Lines;
        if lines && transform.inputs.len() != 1 {
            ctx.error(
                Code::BadValue,
                &pointer::push(&pointer, "in"),
                format!("{id} runs in lines mode, so it has exactly one input"),
                Some(
                    "a lines transform reads one stream; sample other values in a value transform"
                        .to_owned(),
                ),
            );
        }
        let accepts = transform
            .inputs
            .iter()
            .map(|(name, decl)| {
                let mut port = declared(name, decl);
                if lines {
                    port.mode = PortMode::Stream;
                }
                port
            })
            .collect();
        let emits = transform
            .outputs
            .iter()
            .map(|(name, decl)| declared(name, decl))
            .collect();
        for (index, fire) in transform.fire.iter().flatten().enumerate() {
            if !transform.inputs.contains_key(fire) {
                let names: Vec<&str> = transform.inputs.keys().map(String::as_str).collect();
                ctx.error(
                    Code::UnknownPort,
                    &pointer::push(&pointer::push(&pointer, "fire"), &index.to_string()),
                    format!(
                        "{id} has no input {fire:?} to fire on; its inputs are {}",
                        names.join(", ")
                    ),
                    did_you_mean(fire, &names),
                );
            }
        }
        add(
            ctx,
            &id,
            &pointer,
            NodeKind::Transform(transform),
            accepts,
            emits,
        );
    }
    let commands = ctx.doc.commands.clone();
    for (id, command) in commands {
        let (accepts, emits) = super::surface::command_ports(ctx, &id, &command);
        add(
            ctx,
            &id,
            &at("commands", &id),
            NodeKind::Command(command),
            accepts,
            emits,
        );
    }
    let catalog = ctx.catalog;
    for sink in ctx.doc.sinks.values_mut() {
        if let Sink::Host(host) = sink {
            let kind = catalog
                .host_sinks()
                .iter()
                .find(|kind| kind.kind == host.kind);
            host.category = kind.and_then(|kind| kind.category);
        }
    }
    let sinks = ctx.doc.sinks.clone();
    for (id, sink) in sinks {
        let (accepts, emits) = sink_ports(ctx, &id, &sink);
        add(
            ctx,
            &id,
            &at("sinks", &id),
            NodeKind::Sink(sink),
            accepts,
            emits,
        );
    }
}

/// Add a node; a second use of an id is an error. Whether it was added.
fn add(
    ctx: &mut Ctx<'_>,
    id: &str,
    pointer: &str,
    kind: NodeKind,
    accepts: Vec<ResolvedPort>,
    emits: Vec<ResolvedPort>,
) -> bool {
    if let Some(first) = ctx.nodes.get(id) {
        let first = first.pointer.clone();
        ctx.error(
            Code::DuplicateId,
            pointer,
            format!("the id {id:?} is already used at {first}"),
            Some(
                "every element id, source, transform, command and sink needs its own id".to_owned(),
            ),
        );
        return false;
    }
    ctx.nodes.insert(
        id.to_owned(),
        Node {
            id: id.to_owned(),
            pointer: pointer.to_owned(),
            kind,
            accepts,
            emits,
        },
    );
    true
}

/// Give each builtin node its builtin's ports (where it declares none) and
/// mode, and prepare it to check its config.
fn builtin_ports(ctx: &mut Ctx<'_>) {
    let ids: Vec<String> = ctx.doc.transforms.keys().cloned().collect();
    for id in ids {
        let pointer = at("transforms", &id);
        let transform = &ctx.doc.transforms[&id];
        let TransformEngine::Builtin { name } = &transform.engine else {
            continue;
        };
        let name = name.clone();
        let Some(builtin) = builtins::get(&name) else {
            let names = builtins::names();
            ctx.error(
                Code::BadValue,
                &pointer::push(&pointer, "name"),
                format!(
                    "there is no builtin transform {name:?}; the builtins are {}",
                    names.join(", ")
                ),
                did_you_mean(&name, &names),
            );
            continue;
        };
        let mut filled = transform.clone();
        if filled.inputs.is_empty() {
            filled.inputs = builtin.input_decls();
        }
        if filled.outputs.is_empty() {
            filled.outputs = builtin.output_decls();
        }
        filled.mode = builtin.mode;
        let spec = TransformSpec {
            panel: ctx.doc.id.clone(),
            node: id.clone(),
            def: filled.clone(),
        };
        if let Err(error) = builtins::prepare(&name, &spec) {
            let (code, here) = match error.kind {
                crate::host::TransformErrorKind::Syntax => {
                    (Code::TransformSyntax, pointer::push(&pointer, "config"))
                }
                _ => (Code::BadValue, pointer.clone()),
            };
            ctx.error(
                code,
                &here,
                format!("{id}: {}", error.message),
                Some(format!("{name}: {}", builtin.config)),
            );
        }
        ctx.doc.transforms.insert(id, filled);
    }
}

/// A declared port, resolved.
pub(super) fn declared(name: &str, decl: &PortDecl) -> ResolvedPort {
    ResolvedPort {
        name: name.to_owned(),
        mimes: vec![MimePattern::Exact(decl.mime.clone())],
        mode: decl.mode,
        schema: decl.mime.schema().map(str::to_owned),
        user_only: false,
    }
}

/// A catalog port, resolved.
fn spec_port(spec: &PortSpec) -> ResolvedPort {
    ResolvedPort {
        name: spec.name.to_owned(),
        mimes: spec
            .mimes
            .iter()
            .filter_map(|mime| MimePattern::parse(mime).ok())
            .collect(),
        mode: spec.mode,
        schema: None,
        user_only: spec.user_only,
    }
}

/// A list of catalog ports, resolved.
pub(super) fn fixed_ports(specs: &[PortSpec]) -> Vec<ResolvedPort> {
    specs.iter().map(spec_port).collect()
}

/// A port of exactly `mime`.
fn typed(spec: &PortSpec, mime: &Mime) -> ResolvedPort {
    ResolvedPort {
        mimes: vec![MimePattern::Exact(mime.clone())],
        schema: mime.schema().map(str::to_owned),
        ..spec_port(spec)
    }
}

/// An element's ports: the catalog's, with a form's schema and a webview's
/// declared ports.
fn element_ports(ctx: &Ctx<'_>, element: &Element) -> (Vec<ResolvedPort>, Vec<ResolvedPort>) {
    let spec = ctx.catalog.get(&element.kind);
    let mut accepts = spec.map(|s| fixed_ports(s.accepts)).unwrap_or_default();
    let mut emits = spec.map(|s| fixed_ports(s.emits)).unwrap_or_default();
    if let Some(schema) = element.prop("schema").and_then(|v| v.as_str()) {
        for port in accepts.iter_mut().chain(emits.iter_mut()) {
            if ["value", "submit", "draft"].contains(&port.name.as_str()) {
                port.schema = Some(schema.to_owned());
            }
        }
    }
    if let Some(ports) = &element.ports {
        accepts.extend(ports.inputs.iter().map(|(name, decl)| declared(name, decl)));
        emits.extend(
            ports
                .outputs
                .iter()
                .map(|(name, decl)| declared(name, decl)),
        );
    }
    (accepts, emits)
}

/// The ports a host's source or sink of `kind` in `list` accepts and
/// emits, as its catalog declares them.
fn host_ports(list: &[HostKind], kind: &str) -> (Vec<ResolvedPort>, Vec<ResolvedPort>) {
    list.iter()
        .find(|host| host.kind == kind)
        .map(|host| (fixed_ports(host.accepts), fixed_ports(host.emits)))
        .unwrap_or_default()
}

/// A source's ports, `file` typed by its `mime` or extension, `state` by
/// its schema, and a host's as its catalog declares them.
fn source_ports(ctx: &Ctx<'_>, source: &Source) -> Vec<ResolvedPort> {
    let mut ports = fixed_ports(fixed::source_emits(source));
    match source {
        Source::Host(host) => ports = host_ports(ctx.catalog.host_sources(), &host.kind).1,
        Source::File { path, mime, .. } => {
            let mime = mime
                .clone()
                .unwrap_or_else(|| Mime::for_path(path.as_str()));
            ports[0] = typed(&fixed::FILE_SOURCE_EMITS[0], &mime);
        }
        Source::State {
            schema: Some(schema),
            ..
        } => ports[0].schema = Some(schema.clone()),
        _ => {}
    }
    ports
}

/// A sink's ports: a `file` sink typed by its `mime`, else by a binary
/// file's own type (accepting anything for a text file), a `state` sink
/// by its source's schema.
fn sink_ports(ctx: &Ctx<'_>, id: &str, sink: &Sink) -> (Vec<ResolvedPort>, Vec<ResolvedPort>) {
    let mut accepts = fixed_ports(fixed::sink_accepts(sink));
    let mut emits = fixed_ports(fixed::sink_emits(sink));
    match sink {
        Sink::File { path, mime, .. } => {
            let on_disk = mime
                .clone()
                .unwrap_or_else(|| Mime::for_path(path.as_str()));
            let binary = on_disk.is_binary() && on_disk != Mime::octet_stream();
            if let Some(mime) = mime.as_ref().or(binary.then_some(&on_disk)) {
                accepts[0] = typed(&fixed::FILE_SINK_ACCEPTS[0], mime);
            }
            emits[1] = typed(&fixed::FILE_SINK_EMITS[1], &on_disk);
        }
        Sink::State { .. } => {
            let key = sink.state_key(id);
            accepts[0].schema =
                ctx.doc
                    .sources
                    .iter()
                    .find_map(|(source_id, source)| match source {
                        Source::State {
                            schema: Some(schema),
                            ..
                        } if source.state_key(source_id) == key => Some(schema.clone()),
                        _ => None,
                    });
        }
        Sink::Host(host) => (accepts, emits) = host_ports(ctx.catalog.host_sinks(), &host.kind),
        Sink::Agent { .. } | Sink::Notify { .. } | Sink::Open {} => {}
    }
    (accepts, emits)
}

// ── Edges ────────────────────────────────────────────────────────────────────

/// Which side of a node a reference names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    /// A port it emits (a pipe's `from`).
    Emits,
    /// A port it accepts (a pipe's `to`).
    Accepts,
}

/// The port `port` names on `side`, or an error at `at`.
pub(super) fn resolve(
    ctx: &mut Ctx<'_>,
    port: &PortRef,
    side: Side,
    at: &str,
) -> Option<ResolvedPort> {
    match lookup(&ctx.nodes, port, side) {
        Ok(found) => Some(found),
        Err((code, message, hint)) => {
            ctx.error(code, at, message, hint);
            None
        }
    }
}

/// A problem: its code, message and hint.
type Problem = (Code, String, Option<String>);

/// The port `port` names on `side` of its node.
fn lookup(
    nodes: &BTreeMap<String, Node>,
    port: &PortRef,
    side: Side,
) -> Result<ResolvedPort, Problem> {
    let Some(node) = nodes.get(&port.node) else {
        let ids: Vec<&str> = nodes.keys().map(String::as_str).collect();
        let hint = did_you_mean(&port.node, &ids).or_else(|| {
            Some(
                "give the element an \"id\", or declare the node in sources, transforms, \
                 commands or sinks"
                    .to_owned(),
            )
        });
        return Err((
            Code::UnknownNode,
            format!("there is no node {:?}", port.node),
            hint,
        ));
    };
    let (mine, other, verb, other_verb) = match side {
        Side::Emits => (&node.emits, &node.accepts, "emits", "accepts"),
        Side::Accepts => (&node.accepts, &node.emits, "accepts", "emits"),
    };
    if let Some(found) = mine.iter().find(|p| p.name == port.port) {
        return Ok(found.clone());
    }
    let names: Vec<&str> = mine.iter().map(|p| p.name.as_str()).collect();
    let listed = if names.is_empty() {
        "nothing".to_owned()
    } else {
        names.join(", ")
    };
    let hint = if other.iter().any(|p| p.name == port.port) {
        Some(format!(
            "{:?} is a port {} {other_verb}; a pipe goes from a port a node emits to a port a \
             node accepts",
            port.port, port.node
        ))
    } else {
        did_you_mean(&port.port, &names)
    };
    let message = format!(
        "{} has no port {:?} it {verb}; it {verb} {listed}",
        port.node, port.port
    );
    Err((Code::UnknownPort, message, hint))
}

/// Every pipe and trigger as edges.
pub(super) fn edges(ctx: &mut Ctx<'_>) {
    let pipes = ctx.doc.pipes.clone();
    for (index, pipe) in pipes.iter().enumerate() {
        let here = pointer::push("/pipes", &index.to_string());
        let from = resolve(ctx, &pipe.from, Side::Emits, &pointer::push(&here, "from")).is_some();
        let to = resolve(ctx, &pipe.to, Side::Accepts, &pointer::push(&here, "to")).is_some();
        let Some(chain) = via(ctx, &pipe.via, &here) else {
            continue;
        };
        if !(from && to) {
            continue;
        }
        let mut ends: Vec<PortRef> = vec![pipe.from.clone()];
        for (input, output) in chain {
            ends.push(input);
            ends.push(output);
        }
        ends.push(pipe.to.clone());
        let hops = ends.len() / 2;
        let element_origin = ctx.elements.contains_key(&pipe.from.node);
        for (hop, pair) in ends.chunks(2).enumerate() {
            let last = hop + 1 == hops;
            let into_run = last && is_run(ctx, &pair[1]);
            let min_interval_ms = match (into_run, element_origin) {
                (true, false) => Some(pipe.min_interval_ms.unwrap_or(DEFAULT_MIN_INTERVAL_MS)),
                (true, true) => pipe.min_interval_ms,
                _ => None,
            };
            ctx.edges.push(Edge {
                from: pair[0].clone(),
                to: pair[1].clone(),
                collect: hop == 0 && pipe.collect,
                debounce_ms: if hop == 0 { pipe.debounce_ms } else { None },
                min_interval_ms,
                pointer: here.clone(),
                fast: false,
            });
        }
    }
    let commands = ctx.doc.commands.clone();
    for (id, command) in &commands {
        for (index, trigger) in command.triggers.iter().enumerate() {
            let here = pointer::push(
                &pointer::push(&at("commands", id), "triggers"),
                &index.to_string(),
            );
            if resolve(
                ctx,
                &trigger.from,
                Side::Emits,
                &pointer::push(&here, "from"),
            )
            .is_none()
            {
                continue;
            }
            ctx.edges.push(Edge {
                from: trigger.from.clone(),
                to: PortRef::new(id, "run"),
                collect: false,
                debounce_ms: trigger.debounce_ms,
                min_interval_ms: Some(trigger.min_interval()),
                pointer: here,
                fast: false,
            });
        }
    }
    debounce_builtins(ctx);
}

/// Whether `port` is a command's `run`.
fn is_run(ctx: &Ctx<'_>, port: &PortRef) -> bool {
    port.port == "run" && matches!(ctx.nodes[&port.node].kind, NodeKind::Command(_))
}

/// A pipe's `via` chain as each transform's (input, output), or `None`
/// after reporting what is wrong.
fn via(ctx: &mut Ctx<'_>, ids: &[String], pipe: &str) -> Option<Vec<(PortRef, PortRef)>> {
    let mut chain = Vec::new();
    let mut ok = true;
    for (index, id) in ids.iter().enumerate() {
        let here = pointer::push(&pointer::push(pipe, "via"), &index.to_string());
        let Some(node) = ctx.nodes.get(id) else {
            let transforms: Vec<&str> = ctx.doc.transforms.keys().map(String::as_str).collect();
            let hint = did_you_mean(id, &transforms);
            ctx.error(
                Code::UnknownNode,
                &here,
                format!("there is no transform {id:?}"),
                hint,
            );
            ok = false;
            continue;
        };
        let problem = match (&node.kind, node.accepts.as_slice(), node.emits.as_slice()) {
            (NodeKind::Transform(_), [input], [output]) => {
                chain.push((
                    PortRef::new(id, &input.name),
                    PortRef::new(id, &output.name),
                ));
                None
            }
            (NodeKind::Transform(_), ins, outs) => Some(format!(
                "{id} has {} inputs and {} outputs; a via transform has exactly one of each",
                ins.len(),
                outs.len()
            )),
            _ => Some(format!(
                "{id} is not a transform; via lists transforms only"
            )),
        };
        if let Some(message) = problem {
            ctx.error(
                Code::BadVia,
                &here,
                message,
                Some("pipe to and from its ports directly instead".to_owned()),
            );
            ok = false;
        }
    }
    ok.then_some(chain)
}

/// Give edges into a `debounce` builtin its quiet time.
fn debounce_builtins(ctx: &mut Ctx<'_>) {
    for edge in &mut ctx.edges {
        if edge.debounce_ms.is_some() {
            continue;
        }
        if let NodeKind::Transform(def) = &ctx.nodes[&edge.to.node].kind
            && def.engine
                == (TransformEngine::Builtin {
                    name: "debounce".to_owned(),
                })
        {
            let spec = TransformSpec {
                panel: String::new(),
                node: edge.to.node.clone(),
                def: def.clone(),
            };
            edge.debounce_ms = builtins::debounce_ms(&spec).ok();
        }
    }
}

// ── Order ────────────────────────────────────────────────────────────────────

/// Whether an edge into `node` is left out of the order: a `state` or
/// `file` sink (storage, delivered next tick, so it may close a cycle) or
/// an element (what an element emits never depends on what it is fed, so
/// a button may run a command and show that command's busy state).
pub(super) fn is_boundary(nodes: &BTreeMap<String, Node>, node: &str) -> bool {
    matches!(
        nodes[node].kind,
        NodeKind::Sink(Sink::State { .. } | Sink::File { .. }) | NodeKind::Element { .. }
    )
}

/// The evaluation order; a cycle that crosses no storage boundary is an
/// error.
pub(super) fn order(ctx: &mut Ctx<'_>) -> Vec<String> {
    let mut indegree: BTreeMap<&str, usize> = ctx.nodes.keys().map(|id| (id.as_str(), 0)).collect();
    let mut next: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for edge in &ctx.edges {
        if is_boundary(&ctx.nodes, &edge.to.node) {
            continue;
        }
        if next
            .entry(edge.from.node.as_str())
            .or_default()
            .insert(edge.to.node.as_str())
        {
            *indegree.entry(edge.to.node.as_str()).or_default() += 1;
        }
    }
    let mut ready: BTreeSet<&str> = indegree
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::new();
    while let Some(id) = ready.pop_first() {
        order.push(id.to_owned());
        for after in next.get(id).into_iter().flatten() {
            let count = indegree.entry(after).or_default();
            *count -= 1;
            if *count == 0 {
                ready.insert(after);
            }
        }
    }
    if order.len() < ctx.nodes.len() {
        let placed: BTreeSet<&str> = order.iter().map(String::as_str).collect();
        let start = ctx
            .nodes
            .keys()
            .map(String::as_str)
            .find(|id| !placed.contains(id))
            .unwrap_or_default();
        let cycle = find_cycle(&next, &placed, start);
        let first = cycle.first().cloned().unwrap_or_default();
        let last = cycle.last().cloned().unwrap_or_default();
        let at = ctx
            .edges
            .iter()
            .find(|edge| edge.from.node == last && edge.to.node == first)
            .map(|edge| edge.pointer.clone())
            .unwrap_or_default();
        let path = cycle
            .iter()
            .chain(cycle.first())
            .cloned()
            .collect::<Vec<_>>()
            .join(" -> ");
        ctx.error(
            Code::Cycle,
            &at,
            format!("these nodes feed each other with no state or file in between: {path}"),
            Some(
                "break the loop, or close it through a state sink and its state source".to_owned(),
            ),
        );
    }
    order
}

/// One cycle among the nodes not `placed`, as node ids in order. Every
/// unplaced node has an unplaced predecessor (its count never reached
/// zero), so walking backwards from one must come round to a node already
/// visited, and the walk from there is a cycle.
fn find_cycle(
    next: &BTreeMap<&str, BTreeSet<&str>>,
    placed: &BTreeSet<&str>,
    start: &str,
) -> Vec<String> {
    let mut prev: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (from, tos) in next {
        for to in tos {
            prev.entry(to).or_default().push(from);
        }
    }
    let mut path: Vec<&str> = vec![start];
    loop {
        let here = path[path.len() - 1];
        let step = prev
            .get(here)
            .into_iter()
            .flatten()
            .find(|before| !placed.contains(*before))
            .copied()
            .unwrap_or(here);
        if let Some(at) = path.iter().position(|id| *id == step) {
            let mut cycle: Vec<String> = path
                .split_off(at)
                .iter()
                .map(|id| (*id).to_owned())
                .collect();
            cycle.reverse();
            return cycle;
        }
        path.push(step);
    }
}

/// The transform a node is, if it is one.
pub(super) fn transform<'n>(nodes: &'n BTreeMap<String, Node>, id: &str) -> Option<&'n Transform> {
    match nodes.get(id).map(|node| &node.kind) {
        Some(NodeKind::Transform(def)) => Some(def),
        _ => None,
    }
}
