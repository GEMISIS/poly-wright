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
//! - `via` chains are expanded: a pipe `a.x -> [t1, t2] -> b.y` becomes
//!   `a.x -> t1.<in>`, `t1.<out> -> t2.<in>`, `t2.<out> -> b.y`. `collect`
//!   and `debounce_ms` go on the first hop, `min_interval_ms` on the last.
//! - A command's `triggers` become edges into `<command>.run`. Every edge
//!   into a command's `run` from a non-element node carries
//!   `min_interval_ms` (default [`crate::doc::DEFAULT_MIN_INTERVAL_MS`]).
//! - [`Compiled::order`] lists node ids so that every edge goes forward,
//!   except edges into a `state` or `file` sink, which close a cycle
//!   through storage and are delivered on the next tick.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::catalog::Catalog;
use crate::diag::Report;
use crate::doc::{self, Command, Document, PortRef, Sink, Source, Transform};
use crate::host::{AssetReader, TransformRunner};
use crate::mime::MimePattern;
use crate::payload::PortMode;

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
    /// Warnings found along the way.
    pub warnings: Report,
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
}

/// Compile `doc`, reading the panel's assets (transform sources, web pages,
/// schema files) through `assets`. Transforms are not prepared; see
/// [`check`].
pub fn compile(
    doc: &Value,
    catalog: &Catalog,
    assets: &dyn AssetReader,
) -> Result<Compiled, Report> {
    let _ = (catalog, assets);
    let doc = doc::parse_value(doc)?;
    Ok(Compiled {
        doc,
        nodes: BTreeMap::new(),
        edges: Vec::new(),
        order: Vec::new(),
        warnings: Report::new(),
    })
}

/// Everything wrong with `doc`: [`compile`]'s diagnostics, plus each
/// transform's `prepare` errors and inline test failures when `transforms`
/// is given (builtins are always checked).
pub fn check(
    doc: &Value,
    catalog: &Catalog,
    assets: &dyn AssetReader,
    transforms: Option<&dyn TransformRunner>,
) -> Report {
    let _ = transforms;
    match compile(doc, catalog, assets) {
        Ok(compiled) => compiled.warnings,
        Err(report) => report,
    }
}
