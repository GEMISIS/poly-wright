//! The rules about what a panel's areas show, read from its document and
//! the project's files: an area with nothing in it, and a Markdown view of
//! a file the project doesn't have.
//!
//! A live run's Docs panel passed every check as two tabs over empty
//! scrolls: its builder had taken out the Markdown views, which showed
//! `docs/architecture.md`, a file the project never had, and left their
//! tabs. Its screenshot was a row of tabs over nothing.

use std::collections::BTreeMap;

use pipeui_core::catalog::Children;
use pipeui_core::compile::Compiled;
use pipeui_core::diag::Report;
use pipeui_core::doc::{Element, Source};
use pipeui_core::pointer;

use super::{Rule, World, problem};

/// How many of the project's docs a fix line names.
const NAMED_DOCS: usize = 6;

/// The area rules: every container (`elements`, by pointer) holds
/// something, and every Markdown view `compiled` feeds from a file shows
/// one the project has, when `world` knows the project's files.
pub(super) fn area_rules(
    compiled: &Compiled,
    elements: &[(String, Element)],
    world: &World,
    report: &mut Report,
) {
    let catalog = polywright_core::pipe_catalog::catalog();
    for (at, element) in elements {
        let spec = catalog.get(&element.kind);
        let container = spec.is_some_and(|spec| spec.children == Children::Any);
        if container && element.children.is_empty() {
            let name = element.id.clone().unwrap_or_else(|| at.clone());
            report.error(problem(
                Rule::EmptyArea,
                at,
                format!(
                    "the {} {name} holds nothing, so it shows an empty area",
                    element.kind
                ),
                &format!(
                    "Put what it should show in it: polywright__panel_add_node {{\"parent\": \
                     \"{name}\", ...}}; or take it out: polywright__panel_remove_node {{\"id\": \
                     \"{name}\"}} (a tab goes with its label)."
                ),
            ));
        }
    }
    let Some(docs) = world.docs() else {
        return;
    };
    let views: BTreeMap<&str, &str> = elements
        .iter()
        .filter(|(_, element)| element.kind == "markdown")
        .filter_map(|(at, element)| Some((element.id.as_deref()?, at.as_str())))
        .collect();
    for edge in compiled.edges.iter().filter(|edge| edge.to.port == "value") {
        let view = edge.to.node.as_str();
        let source = edge.from.node.as_str();
        let file = match compiled.doc.sources.get(source) {
            Some(Source::File { path, .. }) if views.contains_key(view) => path.as_str(),
            _ => continue,
        };
        if world.file(file).is_some() {
            continue;
        }
        let at = pointer::push(&pointer::push("/sources", source), "path");
        report.error(problem(
            Rule::MissingFile,
            &at,
            format!(
                "{view} shows {file}, which the project doesn't have, so it shows nothing of it"
            ),
            &missing_fix((view, source, file), docs),
        ));
    }
}

/// How the Markdown view `view`, fed `file` by `source`, is fixed, in a
/// project whose docs are `docs`.
fn missing_fix((view, source, file): (&str, &str, &str), docs: &[String]) -> String {
    let out = format!("or take {view} out (a tab goes with its label)");
    let Some(first) = docs.first() else {
        return format!(
            "The project has no Markdown docs yet: write {file} first, under docs/; {out}."
        );
    };
    let named: Vec<&str> = docs.iter().take(NAMED_DOCS).map(String::as_str).collect();
    format!(
        "Point {source} at a doc the project has ({}): polywright__panel_patch {{\"id\": \
         \"{source}\", \"set\": {{\"path\": \"{first}\"}}}}; or write {file} first, under \
         docs/; {out}.",
        named.join(", ")
    )
}
