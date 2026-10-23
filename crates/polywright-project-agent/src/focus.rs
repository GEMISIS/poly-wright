//! Focus: what an agent's work centres on, in words, and the floor under
//! what it changes.
//!
//! - **Focus, never a fence.** A working agent's `focus` input says what its
//!   work centres on, in words about the work ("the UI, not other parts of
//!   the system"): its own focus ([`ProjectSpecialist::focus`], or one
//!   derived from its kinds for an agent saved before focus existed) and
//!   the task's ([`DispatchArgs::focus`]). With it comes the focus contract
//!   ([`focus_text`]): the work centres there, changes the task needs
//!   elsewhere are made properly and explained, and asking first follows
//!   the user's autonomy. Its `project_map` input says where things live,
//!   as orientation, never as limits ([`ORIENTATION`]).
//! - **The floor.** Whatever its focus, no agent writes in `.polywright/`
//!   (PolyWright's own state), in `.git/`, or outside the project. Before a
//!   task lands, [`Service::hold_floor`] puts back what its workspace
//!   changed there, and notes each path; the files the project's panels
//!   show are the one exception, as they are in every agent's prompt.
//!   PolyWright's own item records are written after it, so they land. A
//!   change it cannot put back, or one made through a link out of the
//!   project, holds the whole task back: nothing lands. The panel designer
//!   and the conflict resolver have fences of their own
//!   ([`crate::fence`], [`crate::resolve`]).
//! - **Out of focus is flagged, not blocked.** A finished task lists the
//!   areas its changes touch, by the project map's structure
//!   ([`areas`]), and what its report says under "Beyond the focus"
//!   ([`beyond_focus`]): its card and its report to the Project Agent show
//!   both.
//!
//! [`ProjectSpecialist::focus`]: polywright_core::specialist::ProjectSpecialist::focus
//! [`DispatchArgs::focus`]: polywright_backend::tools::DispatchArgs::focus

use std::path::Path;

use polywright_core::MARKER_DIR;
use polywright_core::decision::AutonomyLevel;
use polywright_core::project_map::ProjectMap;
use polywright_core::task::{TaskLanding, TaskRecord, TaskResult};
use serde_json::Value;

use crate::panels::PANEL_DESIGNER;
use crate::repair;
use crate::resolve::CONFLICT_RESOLVER;
use crate::service::Service;
use crate::tasks::{Launch, changed_file};

/// The input, and the region, a working agent's focus travels in.
pub(crate) const FOCUS: &str = "focus";

/// The heading of the report's section on changes outside the focus.
pub(crate) const BEYOND_FOCUS: &str = "Beyond the focus";

/// What leads the project map for an agent that works by focus.
pub(crate) const ORIENTATION: &str = "Where things live in this project, as orientation: it \
    says where to look, never what you may change.";

/// What the focus input says when neither the agent nor the task has one.
pub(crate) const NO_FOCUS: &str = "No focus was set: your work goes where the task leads.";

/// The note on what the floor put back, before the paths.
pub(crate) const FLOOR_NOTE: &str = "PolyWright put back what the task changed in its own state \
    or git's, which agents never write:";

/// Why nothing landed: the floor couldn't put back what it had to.
pub(crate) const UNFLOORED: &str = "PolyWright couldn't put back what the task changed in \
    .polywright/ or .git/, so none of its changes landed";

/// Why nothing landed: the task changed files through a link that leads
/// out of the project.
pub(crate) const ESCAPED: &str = "The task changed files through a link out of the project, so \
    none of its changes landed:";

/// What [`areas`] calls the files at the project's top level.
pub(crate) const TOP_LEVEL: &str = "(top level)";

/// Whether `graph` declares the input `name`.
pub(crate) fn takes(graph: &Value, name: &str) -> bool {
    graph["inputs"]
        .as_array()
        .is_some_and(|inputs| inputs.iter().any(|input| input["name"] == name))
}

/// The focus input: the agent's focus and the task's, in words, then the
/// focus contract for an agent that reads only or changes files, asking as
/// `autonomy` says.
pub(crate) fn focus_text(
    agent: Option<&str>,
    task: Option<&str>,
    read_only: bool,
    autonomy: AutonomyLevel,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.extend(said(agent).map(|focus| format!("Your focus: {focus}")));
    lines.extend(said(task).map(|focus| format!("This task's focus: {focus}")));
    if lines.is_empty() {
        lines.push(NO_FOCUS.to_string());
    }
    lines.push(String::new());
    lines.push("How to work with it:".to_string());
    lines.push(
        "- Your work centres on the focus. It describes the work, not a fence: it never limits \
         which files you may read or change."
            .to_string(),
    );
    lines.push(
        "- The project map says where things live. Use it, the folder tree and your read tools \
         to find what the task needs, wherever it is."
            .to_string(),
    );
    if read_only {
        lines.push(
            "- Follow the question where it leads, and say where your answer goes beyond the \
             focus."
                .to_string(),
        );
        return lines.join("\n");
    }
    lines.push(
        "- When the task needs changes elsewhere, make them, and make them properly: fix the \
         problem where it is, never with a workaround inside the focus."
            .to_string(),
    );
    lines.push(
        match autonomy {
            AutonomyLevel::GuideMe => {
                "- Guide me: before changing anything outside the focus, ask the user, saying \
                 what and why."
            }
            AutonomyLevel::Balanced => {
                "- Balanced: before a large change outside the focus (a new module, a changed \
                 interface or behaviour, or many files), ask the user, saying what and why. \
                 Make small ones, and report them."
            }
            AutonomyLevel::Autonomous => {
                "- Autonomous: make the changes outside the focus that the task needs without \
                 asking, and report each one."
            }
        }
        .to_string(),
    );
    lines.push(format!(
        "- End your report with a \"{BEYOND_FOCUS}\" section: what you changed outside the \
         focus and why, one line each, or \"Nothing.\""
    ));
    lines.push(
        "- Never write in .polywright/ or .git/, or outside the project folder: PolyWright puts \
         any such change back before your work lands."
            .to_string(),
    );
    lines.join("\n")
}

/// `focus` trimmed, when it says anything.
fn said(focus: Option<&str>) -> Option<&str> {
    focus.map(str::trim).filter(|focus| !focus.is_empty())
}

/// Whether the floor holds the task `record`: every task but the panel
/// designer's and the conflict resolver's, which have fences of their own.
pub(crate) fn floored(record: &TaskRecord) -> bool {
    record.resolves.is_none()
        && record.specialist != PANEL_DESIGNER
        && record.specialist != CONFLICT_RESOLVER
}

/// Whether `path`, relative to the project root, is under the floor: in
/// `.polywright/` or in a `.git` folder, in any letter case.
pub(crate) fn below_floor(path: &str) -> bool {
    let mut parts = path.split('/');
    let first = parts.next().unwrap_or_default();
    first.eq_ignore_ascii_case(MARKER_DIR)
        || path
            .split('/')
            .any(|part| part.eq_ignore_ascii_case(".git"))
}

/// Whether `path` leads out of the folder `dir`: it is not a plain relative
/// path, or a folder on its way is a symbolic link.
pub(crate) fn escapes(dir: &Path, path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return true;
    }
    let folders = parts.split_last().map_or(&[][..], |(_, folders)| folders);
    let mut at = dir.to_path_buf();
    folders.iter().any(|folder| {
        at.push(folder);
        at.symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
    })
}

/// The areas `paths` fall in, each once, in order: the project map's area
/// that holds a path, with the folder under it when it is deeper (so two
/// crates are two areas), or its top folder when the map has no area for
/// it; [`TOP_LEVEL`] for a file at the root.
pub(crate) fn areas(paths: &[&str], map: &ProjectMap) -> Vec<String> {
    let mut areas: Vec<String> = Vec::new();
    for path in paths {
        let area = area_of(path, map);
        if !areas.contains(&area) {
            areas.push(area);
        }
    }
    areas
}

/// The area `path` falls in, as [`areas`] says.
fn area_of(path: &str, map: &ProjectMap) -> String {
    let known = map
        .structure
        .iter()
        .map(|area| area.path.trim_end_matches('/'))
        .filter_map(|area| Some((area, path.strip_prefix(area)?.strip_prefix('/')?)))
        .filter(|(area, _)| !area.is_empty() && *area != ".")
        .max_by_key(|(area, _)| area.len());
    let (area, rest) = match known.or_else(|| path.split_once('/')) {
        Some(found) => found,
        None => return TOP_LEVEL.to_string(),
    };
    match rest.split_once('/') {
        Some((folder, _)) => format!("{area}/{folder}"),
        None => area.to_string(),
    }
}

/// What a report says under "Beyond the focus": the section's text, up to
/// the next heading, or the `beyond_focus` field of an answer in JSON.
/// `None` when it has no such section, or the section is empty.
pub(crate) fn beyond_focus(summary: &str) -> Option<String> {
    let said = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
    if let Ok(Value::Object(answer)) = serde_json::from_str::<Value>(summary.trim()) {
        return ["beyond_focus", "beyond_the_focus"]
            .iter()
            .find_map(|key| answer.get(*key)?.as_str())
            .and_then(said);
    }
    let mut lines = summary.lines();
    let first = lines.by_ref().find_map(heading_rest)?;
    let mut body = vec![first];
    body.extend(lines.take_while(|line| !is_heading(line)));
    said(&body.join("\n"))
}

/// When `line` is the "Beyond the focus" heading, what follows it on the
/// line: "## Beyond the focus", "**Beyond the focus:** text" and "Beyond
/// the focus: text" all are, in any letter case.
fn heading_rest(line: &str) -> Option<&str> {
    let bare = line.trim().trim_start_matches('#').trim_start();
    let bare = bare.trim_start_matches(['*', '_']);
    let (head, rest) = bare.split_at_checked(BEYOND_FOCUS.len())?;
    let ends = rest.is_empty() || rest.starts_with(['*', '_', ':', ' ']);
    (head.eq_ignore_ascii_case(BEYOND_FOCUS) && ends)
        .then(|| rest.trim_start_matches(['*', '_', ':']).trim())
}

/// Whether `line` starts another section: a Markdown heading, a line in
/// bold alone, or a short label ending in a colon, such as "Caveats:".
fn is_heading(line: &str) -> bool {
    let line = line.trim();
    let bold = line.len() > 4 && line.starts_with("**") && line.ends_with("**");
    let label = line.ends_with(':')
        && !line.starts_with(['-', '*', '+'])
        && line.split_whitespace().count() <= 4;
    line.starts_with('#') || bold || label
}

impl Service {
    /// Give a graph that takes a `focus` input its focus: the agent's own
    /// (or, for an agent saved before focus existed, one in words from its
    /// kinds), the task's, and the focus contract.
    pub(crate) fn focus_input(&self, launch: &mut Launch) {
        if !takes(&launch.definition.graph, FOCUS) {
            return;
        }
        let agent = self
            .project_specialist(&launch.args.specialist)
            .and_then(|specialist| {
                specialist.focus.clone().or_else(|| {
                    let (catalog, _) = self.kinds().ok()?;
                    repair::derived_focus(&specialist, &catalog)
                })
            });
        let text = focus_text(
            agent.as_deref(),
            launch.args.focus.as_deref(),
            launch.definition.read_only,
            self.preferences().autonomy,
        );
        launch.context.push((FOCUS.to_string(), text));
    }

    /// Hold `record`'s workspace to the floor before it lands: put back
    /// every change in `.polywright/` or `.git/` (bar the files panels
    /// show), noting them in `result`. When one can't be put back, or a
    /// change leads out of the project, nothing lands, and `record`'s
    /// landing says why.
    pub(crate) fn hold_floor(&self, record: &mut TaskRecord, result: &mut TaskResult) {
        if !floored(record) {
            return;
        }
        let Some(workspace) = self.lander.find(&record.id) else {
            return;
        };
        // When what changed can't be listed, the result says so, and the
        // landing that follows can't list it either.
        let Ok(changes) = self.lander.changes(&workspace) else {
            return;
        };
        let paths: Vec<String> = changes
            .iter()
            .map(|change| changed_file(change).path)
            .collect();
        let escaped: Vec<&str> = paths
            .iter()
            .map(String::as_str)
            .filter(|path| escapes(&workspace.dir, path))
            .collect();
        if !escaped.is_empty() {
            let why = format!("{ESCAPED} {}.", escaped.join(", "));
            return hold_back(record, result, why);
        }
        let shown = self.maintained_files();
        let back: Vec<String> = paths
            .into_iter()
            .filter(|path| below_floor(path) && !shown.contains_key(path))
            .collect();
        if back.is_empty() {
            return;
        }
        match self.lander.revert(&workspace, &back) {
            Ok(()) => result
                .notes
                .push(format!("{FLOOR_NOTE} {}.", back.join(", "))),
            Err(error) => hold_back(record, result, format!("{UNFLOORED}: {error}")),
        }
    }

    /// Mark `result`, of the task `record`, with the areas its changed
    /// files touch.
    pub(crate) fn mark_areas(&self, record: &TaskRecord, result: &mut TaskResult) {
        if !floored(record) || result.changed_files.is_empty() {
            return;
        }
        let paths: Vec<&str> = result
            .changed_files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        result.areas = areas(&paths, &self.project_map());
    }
}

/// Mark `result`, of the task `record`, with what its report says it
/// changed beyond its focus, read from the agent's own words.
pub(crate) fn read_beyond(record: &TaskRecord, result: &mut TaskResult) {
    if floored(record) {
        result.beyond_focus = beyond_focus(&result.summary);
    }
}

/// Hold everything `record` changed back from landing, for `why`, which
/// its result notes.
fn hold_back(record: &mut TaskRecord, result: &mut TaskResult, why: String) {
    result.notes.push(why.clone());
    record
        .landing
        .get_or_insert_with(TaskLanding::default)
        .unfenced = Some(why);
}

#[cfg(test)]
mod tests;
