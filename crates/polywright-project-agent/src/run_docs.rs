//! The documents a panel designer run wrote under `docs/` in its copy of
//! the project, as everything that reads one of the run's panels sees them.
//!
//! A document is in the copy until the task lands. The spec check while a
//! panel is written, the check when the task ends, and the look all read
//! the run's documents through one [`RunDocs`], so none of them sees a
//! different set:
//!
//! - **The model** ([`RunDocs::model`]): `file/docs/<path>` is a file of
//!   the project when the copy has it.
//! - **Slices** ([`RunDocs::store_for`]): a binding to one is resolved from
//!   the copy.
//! - **Diagrams** ([`RunDocs::diagram_errors`]): a `view.diagram` bound to
//!   one whose Mermaid source does not parse is refused, with the line in
//!   the document, so a delivered diagram is one that draws.
//! - **The look's key** ([`RunDocs::look_key`]): what a look is known by
//!   covers the spec and every document of the copy it binds, so a fix to
//!   the document alone is looked at again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use panel_spec::error::{ErrorCode, PanelError, Where};
use panel_spec::path::ProjectPath;
use panel_spec::{Binding, ItemRef, PanelSpec, Source};
use polywright_context::Store;

use crate::fence::DOCS;
use crate::known_agents::KnownAgents;

/// The hash a panel file's `text` is known by.
pub(crate) fn panel_hash(text: &str) -> String {
    leviath_core::mime::sha256_hex(text.as_bytes())
}

/// The component that draws a document's Mermaid.
pub(crate) const DIAGRAM: &str = "view.diagram";

/// A run's copy of the project, and the model read from it.
pub(crate) struct RunDocs {
    /// The copy.
    copy: PathBuf,
    /// The model read from it.
    store: Store,
}

impl RunDocs {
    /// The documents of the run whose copy is `copy`.
    pub(crate) fn new(copy: &Path) -> Self {
        Self {
            copy: copy.to_path_buf(),
            store: crate::context_mcp::core_view(copy),
        }
    }

    /// `known` with the copy's documents as files of the project.
    pub(crate) fn model<'a>(&'a self, known: KnownAgents<'a>) -> KnownAgents<'a> {
        known.with_docs(&self.copy, &self.store)
    }

    /// The store `binding` is resolved from, a named one through the
    /// spec's `named` bindings: the copy's for a document the copy has,
    /// else `project`.
    pub(crate) fn store_for<'a>(
        &'a self,
        binding: &Binding,
        named: &BTreeMap<String, Binding>,
        project: &'a Store,
    ) -> &'a Store {
        match doc_key(binding, named) {
            Some(key) if run_doc(&self.copy, key) => &self.store,
            _ => project,
        }
    }

    /// The documents of the copy `spec` binds, by project path, each once,
    /// in order.
    pub(crate) fn bound(&self, spec: &PanelSpec) -> Vec<String> {
        let mut paths = bound_docs(spec);
        paths.retain(|path| self.copy.join(path).is_file());
        paths
    }

    /// What a look at the panel whose spec is `text` is known by: the
    /// spec's hash when it binds no document of the copy, else the hash of
    /// the spec and each document it binds, as they are now.
    pub(crate) fn look_key(&self, text: &str) -> String {
        let Ok(spec) = panel_spec::yaml::parse_panel(text) else {
            return panel_hash(text);
        };
        let bound = self.bound(&spec);
        if bound.is_empty() {
            return panel_hash(text);
        }
        let mut seen = text.to_owned();
        for path in bound {
            // Read just now: gone since, it reads as empty, and differs.
            let body = std::fs::read_to_string(self.copy.join(&path)).unwrap_or_default();
            seen.push_str(&format!("\0{path}\0{body}"));
        }
        panel_hash(&seen)
    }

    /// Each `view.diagram` of `spec` bound to a document of the copy whose
    /// Mermaid source (as the view picks it, [`pipeui_graph::source_of`])
    /// does not parse: where, and what the parser says.
    pub(crate) fn diagram_errors(&self, spec: &PanelSpec) -> Vec<PanelError> {
        let placed = spec.components.iter().chain(&spec.header);
        let diagrams = placed.filter(|instance| instance.component.as_deref() == Some(DIAGRAM));
        diagrams
            .filter_map(|instance| {
                let key = doc_key(instance.bind.as_ref()?, &spec.bindings)?;
                let path = key.strip_prefix("file/")?;
                let body = std::fs::read_to_string(self.copy.join(path)).ok()?;
                let (line, column, message) = drawn(&body).err()?;
                let mut at = Where::new().panel(spec.panel_id.clone());
                if let Some(slot) = &instance.slot {
                    at = at.component(slot.clone());
                }
                Some(
                    PanelError::new(
                        ErrorCode::ParseError,
                        format!(
                            "the diagram in {path} can't be drawn: line {line}, column \
                             {column}: {message}"
                        ),
                    )
                    .at(at)
                    .suggest([format!(
                        "Fix line {line} of {path} and write it again with items__write_doc"
                    )]),
                )
            })
            .collect()
    }
}

/// Why the page `name` is not there, or `None` when it is: the name as
/// written must pass the project path rule, and a file of that name must be
/// in one of `places` (the run's copy, and the project itself, which the
/// copy leaves the ignored parts out of). With no place known, only the name
/// is checked. The host opens the page as written from the project root, so
/// nothing is trimmed.
pub(crate) fn page_problem(name: &str, places: &[&Path]) -> Option<PageProblem> {
    if let Some(problem) = panel_spec::path::project_path_error(name) {
        return Some(PageProblem::Name(problem));
    }
    let there = places.iter().any(|place| place.join(name).is_file());
    (!places.is_empty() && !there).then(|| PageProblem::Missing(name.to_owned()))
}

/// Why a page is not there ([`page_problem`]).
pub(crate) enum PageProblem {
    /// Its name can't name a project file: what the path rule said.
    Name(String),
    /// No file of that name (as written) is in the project.
    Missing(String),
}

impl PageProblem {
    /// What it comes to, in words.
    pub(crate) fn words(&self) -> String {
        match self {
            Self::Name(said) => said.clone(),
            Self::Missing(name) => format!("no page named {name:?} is in the project"),
        }
    }
}

/// Each component of `spec` (layout and header) with a prop that names a
/// file of the project ([`panel_spec::catalog::PROJECT_FILE_KEY`], the page
/// `view.web` shows) whose page is not in one of `places` ([`page_problem`]):
/// where, and what to show or say instead. A prop that is not a plain string
/// is left to the spec's own check.
pub(crate) fn page_errors(
    spec: &PanelSpec,
    catalog: &panel_spec::catalog::Catalog,
    places: &[&Path],
) -> Vec<PanelError> {
    let placed = spec.components.iter().chain(&spec.header);
    let mut errors = Vec::new();
    for instance in placed {
        let component = instance
            .component
            .as_deref()
            .and_then(|id| catalog.components.get(id));
        for prop in component.map(|one| one.project_files()).unwrap_or_default() {
            let Some(said) = instance
                .props
                .get(prop)
                .and_then(|value| value.as_str())
                .and_then(|name| page_problem(name, places))
            else {
                continue;
            };
            let advice = page_advice(
                catalog,
                "Show it with the built-in component that shows this",
                "leave it out and say in your answer what you left out and why",
            );
            let mut at = Where::new().panel(spec.panel_id.clone());
            if let Some(slot) = &instance.slot {
                at = at.component(slot.clone());
            }
            let said = format!("{}. {advice}", said.words());
            errors.push(PanelError::new(ErrorCode::SchemaViolation, said).at(at));
        }
    }
    errors
}

/// What a panel writer or planner is told when a page is not in the project:
/// a panel run can write a panel and documents, never a page, so `use_instead`
/// names the catalog's built-in views that show graphs, diagrams, charts and
/// tables (read from `catalog`), and `otherwise` what to do when none will do.
pub(crate) fn page_advice(
    catalog: &panel_spec::catalog::Catalog,
    use_instead: &str,
    otherwise: &str,
) -> String {
    let built: Vec<&str> = catalog
        .components
        .values()
        .filter(|one| one.project_files().is_empty())
        .map(|one| one.id.as_str())
        .filter(|id| id.starts_with("view."))
        .filter(|id| {
            ["graph", "diagram", "chart", "table"]
                .iter()
                .any(|word| id.ends_with(word))
        })
        .collect();
    format!(
        "A panel writer can write a panel and documents, never a page. {use_instead} ({}); or, \
         {otherwise}",
        built.join(", ")
    )
}

/// What a diagram that parses but has no node says: it draws nothing.
pub(crate) const DRAWS_NOTHING: &str = "This diagram draws nothing: add its nodes and edges \
    after its first line, such as `a[Shell] --> b[Store]`.";

/// The diagram `body` draws, as its nodes and edges, or where its Mermaid
/// source fails to parse, or that it draws nothing: the line in `body`,
/// the column, and what would be right.
pub(crate) fn drawn(body: &str) -> Result<(usize, usize), (usize, usize, String)> {
    let source = pipeui_graph::source_of(body);
    match pipeui_graph::parse(&source.text) {
        Ok(chart) if chart.nodes.is_empty() => Err((source.before + 1, 1, DRAWS_NOTHING.into())),
        Ok(chart) => Ok((chart.nodes.len(), chart.edges.len())),
        Err(error) => Err((source.before + error.line, error.column, error.message)),
    }
}

/// The item key `binding` names, a named binding read through `named`
/// (once: a name that names another name is none).
pub(crate) fn doc_key<'a>(
    binding: &'a Binding,
    named: &'a BTreeMap<String, Binding>,
) -> Option<&'a str> {
    let binding = match &binding.source {
        Source::Named(name) => named.get(name)?,
        _ => binding,
    };
    match &binding.source {
        Source::Item(ItemRef::Key(key)) => Some(key),
        _ => None,
    }
}

/// The documents under `docs/` that `spec` binds, by project path, each
/// once, in order: its components', its header's and its named bindings'.
pub(crate) fn bound_docs(spec: &PanelSpec) -> Vec<String> {
    let placed = spec.components.iter().chain(&spec.header);
    let bindings = placed.filter_map(|instance| instance.bind.as_ref());
    let mut paths: Vec<String> = bindings
        .chain(spec.bindings.values())
        .filter_map(|binding| doc_key(binding, &spec.bindings))
        .filter_map(|key| key.strip_prefix("file/"))
        .filter(|path| path.starts_with(DOCS) && ProjectPath::new(path).is_ok())
        .map(str::to_owned)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Whether `key` is a document under `docs/` that the run's copy at
/// `copy` has: `file/docs/<path>`.
pub(crate) fn run_doc(copy: &Path, key: &str) -> bool {
    let path = key.strip_prefix("file/").unwrap_or_default();
    path.starts_with(DOCS) && ProjectPath::new(path).is_ok() && copy.join(path).is_file()
}

#[cfg(test)]
mod tests;
