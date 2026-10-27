//! The graph compiler and type checker: a document in, a [`Compiled`]
//! graph or a [`Report`] out.
//!
//! [`compile`] walks the raw JSON for precise diagnostics (pointers into the
//! submitted document, unknown keys, did-you-mean), parses it into a
//! [`Document`], resolves every node's ports (catalog for elements,
//! [`crate::catalog::nodes`] for sources, commands and sinks, declarations
//! for transforms and webviews), expands pipes and triggers into
//! [`Edge`]s, type-checks each edge (mime overlap, modes, schemas), and
//! orders the nodes topologically. [`check`] does all that and also
//! prepares each transform and runs its inline tests.
//!
//! # The compiled graph (the contract the engine consumes)
//!
//! - Every element with an `id`, every source, transform, command and sink
//!   is a [`Node`] in [`Compiled::nodes`], keyed by id.
//! - A builtin transform that declares no `in`/`out` has its builtin's
//!   ports filled in, and its mode set to the builtin's, both in
//!   [`Compiled::doc`] and in its [`NodeKind::Transform`].
//! - A lines-mode transform's one input port resolves as a `stream` port.
//! - A `file` source's `value` port resolves to exactly the source's
//!   `mime` (or its extension's type); a `file` sink's `write` port to its
//!   `mime` when it declares one (anything otherwise), and its `conflict`
//!   port to the file's type. A `form`'s `value`, `submit` and `draft`
//!   ports carry its `schema`; a `state` sink's `set` port carries the
//!   schema of the `state` source with the same key.
//! - `via` chains are expanded: a pipe `a.x -> [t1, t2] -> b.y` becomes
//!   `a.x -> t1.<in>`, `t1.<out> -> t2.<in>`, `t2.<out> -> b.y`. `collect`
//!   and `debounce_ms` go on the first hop, `min_interval_ms` on the last.
//! - A command's `triggers` become edges into `<command>.run`, each with
//!   its `min_interval_ms` (default [`crate::doc::DEFAULT_MIN_INTERVAL_MS`]).
//!   A pipe into a command's `run` carries `min_interval_ms` (the same
//!   default) unless the pipe starts at an element: a click is deliberate,
//!   so it gets only what the pipe sets.
//! - A host's source or sink has the ports its catalog declares, and a
//!   host sink's [`crate::doc::HostNode::category`] is its kind's.
//! - An edge into a `debounce` builtin carries its `config.ms` (default
//!   300) as `debounce_ms` unless the pipe sets one.
//! - A command with `surface` has the live-view ports
//!   ([`crate::catalog::nodes::SURFACE_ACCEPTS`] and `SURFACE_EMITS`) and
//!   its declared `ports` after its fixed ones. A `live_view` whose `src`
//!   prop names such a command gains the edges `<command>.surface ->
//!   <view>.src` and, unless `interactive` is false, `<view>.input ->
//!   <command>.input` and `<view>.size -> <command>.size`, each unless a
//!   pipe already makes it. A direct `live_view.input -> command.input` edge
//!   is marked [`Edge::fast`].
//! - A collected stream whose type the consumer doesn't take is labelled
//!   with [`Compiled::collect_label`] (a command's `text/plain` stdout
//!   collected into an `application/json` input is parsed as JSON).
//! - A port only the user may send to
//!   ([`crate::catalog::PortSpec::user_only`]) has [`ResolvedPort::user_only`]
//!   set, as does an edit, external, spending or destructive command's
//!   `run`. An edge into one that something besides the user could send
//!   on ([`unasked`]) is a `not-by-user` warning; [`check`] makes it an
//!   error, and the engine never delivers what it carries.
//! - [`Compiled::order`] lists node ids so that every edge goes forward,
//!   except edges into a `state` or `file` sink, which close a cycle
//!   through storage and are delivered on the next tick, and edges into an
//!   element: an element is a pure endpoint (what it emits comes from the
//!   user, never from what it is fed), so delivering to it is a
//!   presentation update, and a button may both run a command and show
//!   that command's `state` as `busy`.

mod assets;
mod by_user;
mod commands;
mod graph;
mod prepare;
mod structure;
mod surface;
mod types;
mod ui;
mod usage;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::catalog::Catalog;
use crate::diag::Report;
use serde::Deserialize;

use crate::doc::{Command, Document, PortRef, Sink, Source, Transform};
use crate::host::{AssetReader, TransformRunner};
use crate::mime::{Mime, MimePattern};
use crate::open::OpenTarget;
use crate::payload::PortMode;

pub use assets::{TEXT_CAP, WASM_CAP};
pub use by_user::{Unasked, set_off, unasked};

/// A document that passed every check, as a graph the engine runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    /// The parsed document (the renderer draws `doc.ui`).
    pub doc: Document,
    /// Every node, by id.
    pub nodes: BTreeMap<String, Node>,
    /// Every connection, `via` and triggers expanded.
    pub edges: Vec<Edge>,
    /// Node ids in evaluation order.
    pub order: Vec<String>,
    /// What its `open` sinks can open: the catalog's targets.
    pub open_targets: Vec<OpenTarget>,
    /// Warnings found along the way.
    pub warnings: Report,
}

impl Compiled {
    /// The type the engine labels the value `edge` collects with, when it
    /// is not the stream's own (see the module docs); `None` for an edge
    /// that doesn't collect or whose consumer takes the stream's type.
    pub fn collect_label(&self, edge: &Edge) -> Option<Mime> {
        if !edge.collect {
            return None;
        }
        let from = self.nodes.get(&edge.from.node)?;
        let to = self.nodes.get(&edge.to.node)?;
        let patterns: Vec<MimePattern> = from
            .emits
            .iter()
            .filter(|port| port.name == edge.from.port)
            .flat_map(|port| port.mimes.iter().cloned())
            .collect();
        let produced = types::exact(&patterns);
        let consumer = to.accepts.iter().find(|port| port.name == edge.to.port)?;
        types::collect_label(&produced, consumer)
    }

    /// Whether the `live_view` `view`'s input may go on a host's fast path:
    /// its `input` goes nowhere but a fast edge into one command's `input`,
    /// and its `src` comes from nowhere but that command's `surface`. Then
    /// the app showing in the view is the one the engine would reach, and
    /// nothing else on the graph misses the input. Anything else (a
    /// transform between, a second consumer, a view of another command's
    /// surface) goes through the engine.
    pub fn fast_input(&self, view: &str) -> bool {
        let edges = |keep: &dyn Fn(&Edge) -> bool| -> Vec<&Edge> {
            self.edges.iter().filter(|edge| keep(edge)).collect()
        };
        let input = PortRef::new(view, "input");
        let src = PortRef::new(view, "src");
        let [out] = edges(&|edge| edge.from == input)[..] else {
            return false;
        };
        let surface = PortRef::new(&out.to.node, "surface");
        out.fast && matches!(edges(&|edge| edge.to == src)[..], [shown] if shown.from == surface)
    }
}

/// One node of the graph.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Its id.
    pub id: String,
    /// A JSON Pointer to its declaration, for diagnostics.
    pub pointer: String,
    /// What it is.
    pub kind: NodeKind,
    /// The ports it accepts, resolved.
    pub accepts: Vec<ResolvedPort>,
    /// The ports it emits, resolved.
    pub emits: Vec<ResolvedPort>,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// An element of this catalog kind (its props are in `doc.ui`).
    Element {
        /// The catalog kind.
        kind: String,
    },
    /// A source.
    Source(Source),
    /// A transform.
    Transform(Transform),
    /// A command.
    Command(Command),
    /// A sink.
    Sink(Sink),
}

/// A port with its types parsed and schema names resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPort {
    /// Its name.
    pub name: String,
    /// What it accepts or may emit.
    pub mimes: Vec<MimePattern>,
    /// How it delivers.
    pub mode: PortMode,
    /// The schema (from `schemas`) its JSON must follow, if any.
    pub schema: Option<String>,
    /// Whether only what the user does may reach it
    /// ([`crate::catalog::PortSpec::user_only`]); an accepted port only.
    pub user_only: bool,
}

/// One hop of a pipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    /// The emitting port.
    pub from: PortRef,
    /// The accepting port.
    pub to: PortRef,
    /// Gather a stream into one value.
    pub collect: bool,
    /// Wait this long after the last signal.
    pub debounce_ms: Option<u64>,
    /// The least time between command runs this edge starts.
    pub min_interval_ms: Option<u64>,
    /// A JSON Pointer to the pipe or trigger it came from.
    pub pointer: String,
    /// A `live_view`'s `input` straight into its command's `input`. A
    /// host may deliver the view's input to the app itself, beside the
    /// engine, only where [`Compiled::fast_input`] holds, and then sends it
    /// as no element event. The engine still routes this edge for what the
    /// host didn't deliver, so each event takes exactly one path.
    pub fast: bool,
}

/// Compile `doc`, reading the panel's assets (transform sources, web pages,
/// schema files) through `assets`. Transforms are not prepared; see
/// [`check`].
pub fn compile(
    doc: &Value,
    catalog: &Catalog,
    assets: &dyn AssetReader,
) -> Result<Compiled, Report> {
    let mut report = Report::new();
    structure::Walk {
        report: &mut report,
        catalog,
        schemas: BTreeSet::new(),
    }
    .document(doc);
    // The structural pass accepts exactly the shapes serde reads, so a
    // document it passes always parses.
    let parsed = Document::deserialize(doc).ok();
    let Some(parsed) = parsed.filter(|_| report.is_ok()) else {
        return Err(report);
    };
    let mut ctx = graph::Ctx::new(parsed, catalog);
    graph::nodes(&mut ctx);
    types::schema_names(&mut ctx);
    graph::edges(&mut ctx);
    surface::expand(&mut ctx);
    commands::check(&mut ctx);
    types::edges(&mut ctx);
    surface::check(&mut ctx);
    let order = graph::order(&mut ctx);
    assets::check(&mut ctx, assets);
    usage::check(&mut ctx);
    by_user::check(&mut ctx);
    if !ctx.report.is_ok() {
        return Err(ctx.report);
    }
    Ok(Compiled {
        doc: ctx.doc,
        nodes: ctx.nodes,
        edges: ctx.edges,
        order,
        open_targets: catalog.open_targets().to_vec(),
        warnings: ctx.report,
    })
}

/// Everything wrong with `doc`: [`compile`]'s diagnostics, plus each
/// transform's `prepare` errors and inline test failures when `transforms`
/// is given (builtins are always checked). A pipe that would set off work
/// on its own ([`crate::diag::Code::NotByUser`]) is an error here: a panel
/// that has one still compiles, so one already saved keeps running with
/// the engine dropping what it sends, but none passes the check.
pub fn check(
    doc: &Value,
    catalog: &Catalog,
    assets: &dyn AssetReader,
    transforms: Option<&dyn TransformRunner>,
) -> Report {
    match compile(doc, catalog, assets) {
        Ok(compiled) => {
            let mut report = compiled.warnings.clone();
            let (unasked, warnings) = std::mem::take(&mut report.warnings)
                .into_iter()
                .partition(|warning| warning.code == crate::diag::Code::NotByUser);
            report.warnings = warnings;
            for diagnostic in unasked {
                report.error(diagnostic);
            }
            prepare::check(&compiled, assets, transforms, &mut report);
            report
        }
        Err(report) => report,
    }
}

#[cfg(test)]
mod tests;
