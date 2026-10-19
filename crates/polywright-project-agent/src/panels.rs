//! The panel designer's panels: from its builders' answers to panel files in
//! its task's worktree.
//!
//! The designer fans out, one builder per panel, and each builder's final
//! output is the panel as its file holds it. When a designer task finishes,
//! PolyWright reads those answers through the backend (the runs directly
//! below the task's run), checks each panel with polywright-a2ui against the
//! worktree's own files, and writes the valid ones there with
//! [`polywright_core::panel::write_panel`], before it commits the task, so
//! the panels arrive with the rest of the task's changes. A panel that cannot
//! be used is reported in the task's summary, for the Project Agent to fix
//! with propose_view.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use polywright_backend::WorkerOutput;
use polywright_backend::tools::{PANEL_BUILDER_STAGE, PanelsDesigned};
use polywright_core::panel::{self, PanelFile, PanelStorage};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use serde_json::Value;

use crate::service::Service;

/// The panel designer's id.
pub(crate) const PANEL_DESIGNER: &str = "panel_designer";

/// The largest bound file read to check a panel: a larger one draws as too
/// large, so the panel is checked as if it were missing.
pub(crate) const MAX_BOUND_BYTES: u64 = 1024 * 1024;

/// What a panel is called in a report before PolyWright can tell its id.
pub(crate) const UNNAMED: &str = "a panel";

/// What the summary says about panels that could not be added.
pub(crate) const FIX_THEM: &str = "Not added (fix each with propose_view, or ask the panel \
    designer again):";

/// What a designer task's builders came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Gathered {
    /// The panels written into the worktree, as their id and title, in the
    /// order the builders answered.
    pub(crate) added: Vec<(String, String)>,
    /// The panels that could not be used: their id (or [`UNNAMED`]), and why.
    pub(crate) refused: Vec<(String, String)>,
    /// Why the builders' answers could not be read, when they could not.
    pub(crate) unread: Option<String>,
}

impl Service {
    /// For a panel designer task that finished with a run, and was not
    /// cancelled: write its builders' valid panels into its worktree, in
    /// `storage`. `None` for any other task.
    pub(crate) fn gather_panels(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        storage: PanelStorage,
    ) -> Option<Gathered> {
        if record.specialist != PANEL_DESIGNER || *status == TaskStatus::Cancelled {
            return None;
        }
        let run = record.run_id.clone()?;
        let gathered = match self.runtime.block_on(self.backend.worker_outputs(run)) {
            Ok(outputs) => write_panels(&record.workdir, storage, &outputs),
            Err(error) => Gathered {
                unread: Some(error.to_string()),
                ..Gathered::default()
            },
        };
        self.designer_gathered(record, &gathered);
        Some(gathered)
    }
}

/// Check each builder's answer among `outputs`, and write the panels that
/// can be drawn into the project at `root`, in `storage`. A later panel with
/// the same id replaces an earlier one.
pub(crate) fn write_panels(
    root: &Path,
    storage: PanelStorage,
    outputs: &[WorkerOutput],
) -> Gathered {
    let mut gathered = Gathered::default();
    let answers = outputs
        .iter()
        .filter(|output| output.stage == PANEL_BUILDER_STAGE);
    for output in answers {
        match checked(root, &output.content).and_then(|panel| write(root, storage, panel)) {
            Ok(panel) => {
                gathered.added.retain(|(id, _)| *id != panel.id);
                gathered.added.push((panel.id, panel.title));
            }
            Err(refused) => gathered.refused.push(refused),
        }
    }
    gathered
}

/// The panel in a builder's answer `content`, when it is a panel whose view
/// can be drawn with the files under `root` it binds; otherwise its id and
/// why not.
pub(crate) fn checked(root: &Path, content: &str) -> Result<PanelFile, (String, String)> {
    let named = |why: String| (answer_id(content), why);
    let panel = panel::from_json(content.trim()).map_err(|error| named(error.to_string()))?;
    let refuse = |why: String| (panel.id.clone(), why);
    let surface = polywright_a2ui::parse(&panel.a2ui)
        .map_err(|error| refuse(format!("its view is not valid: {error}")))?;
    let files = read_bound(root, polywright_a2ui::files(&surface), MAX_BOUND_BYTES);
    polywright_a2ui::render_with_files(&surface, &files)
        .map_err(|error| refuse(format!("its view cannot be drawn: {error}")))?;
    Ok(panel)
}

/// The id an answer gives, when it is JSON with one; [`UNNAMED`] otherwise.
fn answer_id(content: &str) -> String {
    serde_json::from_str::<Value>(content.trim())
        .ok()
        .and_then(|answer| answer.get("id")?.as_str().map(str::to_string))
        .unwrap_or_else(|| UNNAMED.to_string())
}

/// Write `panel`'s file under `root`, or say why it could not be.
fn write(
    root: &Path,
    storage: PanelStorage,
    panel: PanelFile,
) -> Result<PanelFile, (String, String)> {
    match panel::write_panel(root, storage, &panel) {
        Ok(_) => Ok(panel),
        Err(error) => Err((
            panel.id,
            format!("PolyWright couldn't write its file: {error}"),
        )),
    }
}

/// The text of each of `paths` under `root` that can be read: a path inside
/// `root`, to a UTF-8 file of at most `max_bytes`. Any other is left out,
/// and its binding resolves as a missing file does.
pub(crate) fn read_bound(
    root: &Path,
    paths: BTreeSet<String>,
    max_bytes: u64,
) -> BTreeMap<String, String> {
    paths
        .into_iter()
        .filter(|path| inside(path))
        .filter_map(|path| {
            let file = root.join(&path);
            let small = std::fs::metadata(&file).ok()?.len() <= max_bytes;
            let text = small.then(|| std::fs::read_to_string(&file).ok())??;
            Some((path, text))
        })
        .collect()
}

/// Whether `path` names a file inside the project: relative, with no `..`.
fn inside(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
}

impl Gathered {
    /// Say in the task's summary what was added and what was not, after
    /// what the designer said: its answer, when it is a `PanelsDesigned`,
    /// becomes readable text.
    pub(crate) fn report(&self, result: &mut TaskResult) {
        let summary = result.summary.trim();
        let designed = serde_json::from_str::<PanelsDesigned>(summary).ok();
        let mut parts = Vec::new();
        if designed.is_none() && !summary.is_empty() {
            parts.push(summary.to_string());
        }
        let titles: Vec<&str> = self.added.iter().map(|(_, title)| title.as_str()).collect();
        parts.push(match titles.as_slice() {
            [] => "No panels were added.".to_string(),
            titles => format!("Added {}.", join(titles)),
        });
        let mut missing: Vec<String> = self
            .refused
            .iter()
            .map(|(id, why)| format!("- {id}: {why}"))
            .collect();
        if let Some(designed) = &designed {
            let built: BTreeSet<&str> = self.added.iter().map(|(id, _)| id.as_str()).collect();
            missing.extend(
                designed
                    .failed
                    .iter()
                    .filter(|failed| !built.contains(failed.id.as_str()))
                    .map(|failed| format!("- {}: {}", failed.id, failed.why)),
            );
        }
        if !missing.is_empty() {
            parts.push(format!("{FIX_THEM}\n{}", missing.join("\n")));
        }
        if let Some(error) = &self.unread {
            parts.push(format!(
                "PolyWright couldn't read the builders' panels: {error}"
            ));
        }
        let notes = designed.map(|designed| designed.notes);
        parts.extend(notes.filter(|notes| !notes.trim().is_empty()));
        result.summary = parts.join("\n\n");
    }
}

/// `items` in a sentence: "A", "A and B", "A, B and C".
pub(crate) fn join(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests;
