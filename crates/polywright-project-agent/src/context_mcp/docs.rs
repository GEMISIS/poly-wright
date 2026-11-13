//! `write_doc` and `read_panel_spec`: a panel designer's writer writes the
//! document a diagram panel draws, under `docs/`, and reads the spec of a
//! panel it changes as it is.
//!
//! `write_doc` writes a diagram's document: a line or two on what it shows
//! and a fenced `mermaid` block (or a `.mmd` file of Mermaid alone), for
//! one panel the run may write. It goes into the run's copy of the project,
//! like a spec, and lands with the task when a panel that lands binds it
//! ([`crate::fence`]); History shows it as any file the task changed. It is
//! held before it is written:
//!
//! - **Where:** under `docs/` only, a project path ([`ProjectPath`]), named
//!   as Markdown or Mermaid ([`DOC_EXTENSIONS`]), and never through a link
//!   that leads out of the copy ([`confined`]).
//! - **What:** text, with no control characters but line breaks and tabs,
//!   of at most [`MAX_DOC_BYTES`].
//! - **Whose:** a file the project has is written over only when this run
//!   wrote it for the same panel, or a panel this run may change binds it
//!   in the project as it is: one the request only names is read
//!   (`items__read_item`), never replaced. A document this run wrote for
//!   another panel is that panel's.
//! - **What it draws:** its Mermaid source, picked as `view.diagram` picks
//!   it ([`pipeui_graph::source_of`]: the first fenced `mermaid` block,
//!   else the whole text), must parse and draw at least one node; the
//!   answer says how many nodes and edges it draws, and a refusal says the
//!   line and column in the document and what would be right. Every other
//!   `mermaid` block must parse too. A text with no diagram in it is
//!   refused as no diagram's document.
//!
//! Each document written is marked on the run's desk by a file of its own,
//! named by the hash of its path and holding the path and its panel
//! ([`DOCS_DIR`]), written whole before it is linked in place: the first
//! writer to claim a name keeps it, and writers running at once never read
//! a mark half made or lose each other's.

use std::path::{Path, PathBuf};

use panel_spec::error::{ErrorCode, PanelError, Where};
use panel_spec::path::ProjectPath;
use polywright_core::panel::{self, PanelStorage};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Run, answered, args, copy, failed, text};
use crate::fence::DOCS;
use crate::look_desk::panel_hash;

/// The tool that writes a document under `docs/`.
pub(crate) const DOC_TOOL: &str = "write_doc";

/// The tool that reads a panel's spec as it is.
pub(crate) const READ_SPEC_TOOL: &str = "read_panel_spec";

/// The names a document may end in: Markdown and Mermaid.
pub(crate) const DOC_EXTENSIONS: [&str; 3] = ["md", "markdown", "mmd"];

/// The largest document written, in bytes.
pub(crate) const MAX_DOC_BYTES: usize = 128 * 1024;

/// The folder of the staged run that marks each document it wrote, one
/// file each, named by the hash of the document's path.
const DOCS_DIR: &str = "docs";

/// What a document refused for its diagrams says to do next.
pub(crate) const FIX_DIAGRAMS: &str = "Nothing was written. Fix each diagram at the line and \
    column `errors` gives, as its message says, and write the document again.";

/// What a written document says to do next, before its key.
pub(crate) const BIND_IT: &str = "Bind view.diagram to it with";

/// What a text with no diagram in it is refused with, after its path.
pub(crate) const NO_DIAGRAM: &str = "holds no diagram, and this tool writes a diagram's \
    document: a line on what it shows, then a fenced block that starts ```mermaid, then \
    `flowchart TD`, then its nodes and edges, such as `a[Shell] --> b[Store]`, then ``` to \
    close it.";

/// Which panel a document of the run is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    /// The document, by project path.
    path: String,
    /// The panel it was written for, by id.
    panel: String,
}

/// write_doc: the document `args` names, for the panel it names, checked
/// and written in the run's copy of the project; why not, when it may not
/// be.
pub(super) fn write_doc(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let args::Doc {
        path,
        text: body,
        panel,
    } = args::parse(args)?;
    let path = doc_path(&path)?;
    let root = copy(run)?;
    if body.len() > MAX_DOC_BYTES {
        return Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!(
                "{path} is {} bytes; a document is at most {MAX_DOC_BYTES}",
                body.len()
            ),
        ));
    }
    if let Some(at) = body.find(|c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{path} is not text: it has a control character at byte {at}"),
        ));
    }
    super::writable(run, &panel)?;
    let file = confined(root, &path)?;
    let staged = run.staged.dir();
    let marked = read_mark(staged, &path).is_some();
    if !marked && file.exists() && !scope_binds(run).contains(&path) {
        return Err(PanelError::new(
            ErrorCode::OutOfScope,
            format!(
                "{path} is the project's, and no panel this run may change binds it: read \
                     it with items__read_item {{\"item\": \"file/{path}\"}}, and write a \
                     document of your own"
            ),
        )
        .suggest([own_name(&path, &panel)])
        .actual(path));
    }
    let drawn = crate::run_docs::drawn(&body);
    let blocks = pipeui_graph::mermaid_blocks(&body);
    if blocks.is_empty() && drawn.is_err() {
        return Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{path} {NO_DIAGRAM}"),
        ));
    }
    let mut errors = diagram_errors(&body, blocks);
    if let (true, Err((line, column, message))) = (errors.is_empty(), &drawn) {
        errors.push(
            PanelError::new(ErrorCode::ParseError, message).at(Where::new().at(*line, *column)),
        );
    }
    if !errors.is_empty() {
        let answer = json!({"written": false, "errors": errors, "next": FIX_DIAGRAMS});
        return Ok(text(answer.to_string(), true));
    }
    if let Some(refused) = claim(staged, &path, &panel) {
        return Err(refused);
    }
    let (nodes, edges) = drawn.unwrap_or_default();
    let made = file.parent().map_or(Ok(()), std::fs::create_dir_all);
    made.and_then(|()| std::fs::write(&file, &body))
        .map_err(failed)?;
    Ok(answered(json!({
        "written": true,
        "path": path,
        "panel": panel,
        "nodes": nodes,
        "edges": edges,
        "next": format!("{BIND_IT} `bind: {{item: file/{path}, asset: content}}`."),
    })))
}

/// Why the document `path`, which this run wrote for the panel `owner`,
/// may not be written for `panel`.
fn theirs(path: &str, owner: &str, panel: &str) -> PanelError {
    PanelError::new(
        ErrorCode::OutOfScope,
        format!(
            "{path} is the document this run wrote for the panel {owner}: write one of this \
             panel's own"
        ),
    )
    .suggest([own_name(path, panel)])
    .actual(path.to_owned())
}

/// `path` as a document's path, or why it can't be one: a project path
/// under [`DOCS`], named as Markdown or Mermaid.
fn doc_path(path: &str) -> Result<String, PanelError> {
    let path = path.trim().trim_start_matches("./");
    let outside = || {
        PanelError::new(
            ErrorCode::OutOfScope,
            format!("a panel designer writes documents only under {DOCS}"),
        )
        .expected(format!("{DOCS}<name>.md"))
        .actual(path.to_owned())
    };
    let checked = ProjectPath::new(path).map_err(|_| outside())?;
    let inside = path.strip_prefix(DOCS).is_some_and(|rest| !rest.is_empty());
    if !inside {
        return Err(outside());
    }
    let extension = checked
        .file_name()
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.filter(|extension| DOC_EXTENSIONS.contains(&extension.as_str())) {
        Some(_) => Ok(path.to_owned()),
        None => Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{path} is not a diagram document's name"),
        )
        .expected(format!(".{}", DOC_EXTENSIONS.join(", .")))
        .actual(path.to_owned())),
    }
}

/// A name of the panel `panel`'s own beside `path`: `docs/a.md` is
/// `docs/a-<panel>.md`.
fn own_name(path: &str, panel: &str) -> String {
    match path.rsplit_once('.') {
        Some((stem, extension)) => format!("{stem}-{panel}.{extension}"),
        None => format!("{path}-{panel}.md"),
    }
}

/// `path` in the copy at `root`, or why it may not be written or read
/// there: it is a link, or a folder on the way to it leads out of the
/// copy.
pub(crate) fn confined(root: &Path, path: &str) -> Result<PathBuf, PanelError> {
    let leaves = || {
        PanelError::new(
            ErrorCode::OutOfScope,
            format!("{path} leads out of the run's copy of the project through a link"),
        )
        .actual(path.to_owned())
    };
    let base = dunce::canonicalize(root).map_err(failed)?;
    let file = root.join(path);
    let link = std::fs::symlink_metadata(&file).is_ok_and(|meta| meta.file_type().is_symlink());
    if link {
        return Err(leaves());
    }
    let folder = file.ancestors().skip(1).find(|folder| folder.exists());
    let resolved = folder.and_then(|folder| dunce::canonicalize(folder).ok());
    match resolved.is_some_and(|folder| folder.starts_with(&base)) {
        true => Ok(file),
        false => Err(leaves()),
    }
}

/// Every `mermaid` block of `body` (`blocks`) that the parser refuses:
/// where in the document, and what would be right.
fn diagram_errors(body: &str, blocks: Vec<pipeui_graph::Source>) -> Vec<PanelError> {
    blocks
        .into_iter()
        .filter_map(|source| {
            let error = pipeui_graph::parse(&source.text).err()?;
            let line = source.before + error.line;
            let found = body.lines().nth(line - 1).unwrap_or_default().trim();
            Some(
                PanelError::new(ErrorCode::ParseError, error.message)
                    .at(Where::new().at(line, error.column))
                    .actual(found.to_owned()),
            )
        })
        .collect()
}

/// The documents under `docs/` that the panels the run may change bind in
/// the project as it is (never as the run rewrote them in its copy), by
/// project path.
fn scope_binds(run: &Run) -> Vec<String> {
    let project = run.store.root().unwrap_or_default();
    let specs = run.desk.panels.iter();
    let specs = specs.filter_map(|id| read_spec_in(&[project.as_path()], id).ok());
    let specs = specs.filter_map(|(_, text)| panel_spec::yaml::parse_panel(&text).ok());
    specs
        .flat_map(|spec| crate::run_docs::bound_docs(&spec))
        .collect()
}

/// The marker of the document `path` in the staged folder `staged`: named
/// by the hash of its path, so a long one fits.
fn marker(staged: &Path, path: &str) -> PathBuf {
    staged.join(DOCS_DIR).join(panel_hash(path))
}

/// Which panel the run whose staged folder is `staged` wrote the document
/// `path` for, when it wrote it.
fn read_mark(staged: &Path, path: &str) -> Option<Mark> {
    let text = std::fs::read_to_string(marker(staged, path)).ok()?;
    serde_json::from_str(&text).ok()
}

/// A name for a writer's own mark file, used by no other writer: this
/// process, and a count it keeps.
fn own_name_for(marker: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let at = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = marker.as_os_str().to_owned();
    name.push(format!(".{}.{at}", std::process::id()));
    PathBuf::from(name)
}

/// Claim the document `path` for the panel `panel`, for the run whose
/// staged folder is `staged`: the first claim of a name keeps it. The
/// whole mark is written to a file of this writer's own and then linked in
/// place, which fails when the marker is there already, so no writer ever
/// reads one half made. Why this panel may not write it, when it may not:
/// another panel's claim, or a marker that can't be read as a mark. A claim
/// that can't be kept at all is only logged: the run then may not write it
/// over again.
fn claim(staged: &Path, path: &str, panel: &str) -> Option<PanelError> {
    let marker = marker(staged, path);
    let mark = Mark {
        path: path.to_owned(),
        panel: panel.to_owned(),
    };
    let text = serde_json::to_string(&mark).expect("a mark serializes");
    let own = own_name_for(&marker);
    let made = marker.parent().map_or(Ok(()), std::fs::create_dir_all);
    let linked = made
        .and_then(|()| std::fs::write(&own, &text))
        .and_then(|()| std::fs::hard_link(&own, &marker));
    // Gone already when it was never made: nothing to take back.
    let _ = std::fs::remove_file(&own);
    let Err(error) = linked else {
        return None;
    };
    match read_mark(staged, path) {
        Some(known) if known.panel == panel => None,
        Some(known) => Some(theirs(path, &known.panel, panel)),
        None if marker.exists() => Some(
            PanelError::new(
                ErrorCode::OutOfScope,
                format!(
                    "{path} is claimed by another writer of this run, and its claim can't be \
                     read: write one of this panel's own"
                ),
            )
            .suggest([own_name(path, panel)])
            .actual(path.to_owned()),
        ),
        None => {
            tracing::warn!(%error, doc = path, "a written document could not be noted");
            None
        }
    }
}

/// The spec of the panel `id` as it is now, and where it is shown from: in
/// the first of `roots` that has it, never through a link that leads out
/// of it.
fn read_spec_in(roots: &[&Path], id: &str) -> Result<(String, String), PanelError> {
    roots
        .iter()
        .flat_map(|root| {
            [PanelStorage::Committed, PanelStorage::Local]
                .map(|storage| (*root, crate::designer::panel_file(storage, id)))
        })
        .find_map(|(root, path)| {
            let file = confined(root, &path).ok()?;
            Some((path, std::fs::read_to_string(file).ok()?))
        })
        .ok_or_else(|| {
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!("there is no panel {id}"),
            )
        })
}

/// read_panel_spec: the panel `args` names as it is now, in the run's copy
/// of the project (as the run last wrote it, or as the project had it), else
/// in the project ([`read_spec_in`]).
pub(super) fn read_panel_spec(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let args::PanelId { panel: id } = args::parse(args)?;
    if !panel::valid_panel_id(&id) {
        return Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{id:?} is not a panel id"),
        ));
    }
    let project = run.store.root().unwrap_or_default();
    let mut roots: Vec<&Path> = run.desk.workspace.iter().map(PathBuf::as_path).collect();
    roots.push(&project);
    let (path, spec) = read_spec_in(&roots, &id)?;
    Ok(answered(json!({"panel": id, "path": path, "spec": spec})))
}

#[cfg(test)]
pub(crate) mod tests;
