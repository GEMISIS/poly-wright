//! The panel designer's panels: from its builders' answers to panel files in
//! its task's workspace, and what the task's summary says about them.
//!
//! The panel builder fans out, one builder per panel, and each builder's
//! final output is the panel as its file holds it. PolyWright reads those
//! answers through the backend (the runs directly below the builder's run)
//! while it works ([`crate::pipeline`]), checks each panel with
//! polywright-a2ui against the workspace's own files, and writes the valid
//! ones there with [`polywright_core::panel::write_panel`]. When the task
//! finishes, its summary says what was added. A panel that cannot be used is
//! reported there, for the Project Agent to fix with propose_view.
//!
//! Each run is boxed in ([`crate::fence`]): a panel outside its scope is not
//! added, and its workspace keeps only docs and the panel files it may
//! write.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use polywright_backend::tools::{PanelsDesigned, PanelsPlanned};
use polywright_core::panel::{self, PanelFile, PanelStorage};
use polywright_core::task::{TaskLanding, TaskRecord, TaskResult};
use serde_json::Value;

use crate::pipeline::Phase;
use crate::service::Service;

/// The panel designer's id.
pub(crate) const PANEL_DESIGNER: &str = "panel_designer";

/// The largest bound file read to check a panel: a larger one draws as too
/// large, so the panel is checked as if it were missing.
pub(crate) const MAX_BOUND_BYTES: u64 = 1024 * 1024;

/// What a panel is called in a report before PolyWright can tell its id.
pub(crate) const UNNAMED: &str = "a panel";

/// What the summary says about panels outside a run's scope.
pub(crate) const OUTSIDE: &str = "Outside this run's scope, so not added:";

/// What the summary says before the panel files it put back.
pub(crate) const REVERTED: &str = "Put back panel files outside this run's scope, or not \
    written from a builder's panel:";

/// What the summary says after the files it kept out.
pub(crate) const KEPT_OUT: &str = "Panel designers only write docs/ and panel files.";

/// The note when a designer task's workspace could not be checked.
pub(crate) const UNFENCED: &str = "PolyWright couldn't check what the panel designer wrote: ";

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
    /// The builders' panels outside the run's scope: their id, and why.
    pub(crate) outside: Vec<(String, String)>,
    /// The panels the run may own: those in its scope, and the new ones it
    /// had room for, built or not.
    pub(crate) owned: BTreeSet<String>,
    /// Panel files put back as they were: outside the scope, or not written
    /// by PolyWright.
    pub(crate) reverted: Vec<String>,
    /// Other files put back: a panel designer writes only docs and panel
    /// files.
    pub(crate) kept_out: Vec<String>,
    /// Why the workspace could not be checked, when it could not.
    pub(crate) unfenced: Option<String>,
    /// The paths that alone may land, when what the run may not keep could
    /// not be put back; `None` with [`Gathered::unfenced`] set when even
    /// they could not be told, and then nothing lands.
    pub(crate) allowed: Option<Vec<String>>,
}

impl Service {
    /// For a panel designer task that ended: what its builder built, read
    /// as it worked ([`crate::pipeline`]), with its workspace fenced. `None`
    /// for any other task.
    pub(crate) fn gather_panels(&self, record: &TaskRecord) -> Option<Gathered> {
        if record.specialist != PANEL_DESIGNER {
            return None;
        }
        let known = self.state().panel_tasks.remove(&record.id);
        self.end_plan(&record.id);
        let mut gathered = match known.map(|known| known.phase) {
            Some(Phase::Building(building)) => building.gathered(),
            _ => Gathered::default(),
        };
        self.fence(record, &mut gathered);
        self.designer_gathered(record, &gathered);
        Some(gathered)
    }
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
pub(crate) fn answer_id(content: &str) -> String {
    serde_json::from_str::<Value>(content.trim())
        .ok()
        .and_then(|answer| answer.get("id")?.as_str().map(str::to_string))
        .unwrap_or_else(|| UNNAMED.to_string())
}

/// Write `panel`'s file under `root`, or say why it could not be.
pub(crate) fn write(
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
    /// Hold `record`'s landing to what the fence lets through, when the
    /// fence could not put back what the run may not keep: only
    /// [`Gathered::allowed`] lands, or, when even that could not be told,
    /// nothing does.
    pub(crate) fn hold(&self, record: &mut TaskRecord) {
        let Some(why) = &self.unfenced else {
            return;
        };
        let landing = record.landing.get_or_insert_with(TaskLanding::default);
        match &self.allowed {
            Some(allowed) => landing.fence = Some(allowed.clone()),
            None => landing.unfenced = Some(why.clone()),
        }
    }

    /// Say in the task's summary what was added and what was not, after
    /// what the designer said: its answer, when it is a `PanelsDesigned`
    /// (or a plan, for a task that ended before it built), becomes readable
    /// text.
    pub(crate) fn report(&self, result: &mut TaskResult) {
        let summary = result.summary.trim();
        let designed = serde_json::from_str::<PanelsDesigned>(summary).ok();
        let planned = serde_json::from_str::<PanelsPlanned>(summary).ok();
        let mut parts = Vec::new();
        if designed.is_none() && planned.is_none() && !summary.is_empty() {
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
        if !self.outside.is_empty() {
            let outside: Vec<String> = self
                .outside
                .iter()
                .map(|(id, why)| format!("- {id}: {why}"))
                .collect();
            parts.push(format!("{OUTSIDE}\n{}", outside.join("\n")));
        }
        if !self.reverted.is_empty() {
            parts.push(format!("{REVERTED} {}.", self.reverted.join(", ")));
        }
        if !self.kept_out.is_empty() {
            parts.push(format!(
                "Kept out: {}. {KEPT_OUT}",
                self.kept_out.join(", ")
            ));
        }
        if let Some(error) = &self.unread {
            parts.push(format!(
                "PolyWright couldn't read the builders' panels: {error}"
            ));
        }
        if let Some(error) = &self.unfenced {
            result.notes.push(format!("{UNFENCED}{error}"));
        }
        let notes = designed
            .map(|designed| designed.notes)
            .or(planned.map(|planned| planned.notes));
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
