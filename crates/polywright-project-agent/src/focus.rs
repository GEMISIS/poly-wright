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

/// The most characters a focus keeps, on one line.
pub(crate) const FOCUS_CAP: usize = 300;

/// What a report's "Beyond the focus" says when nothing went beyond it.
const NOTHING_BEYOND: [&str; 6] = ["nothing", "none", "n/a", "na", "no changes", "-"];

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

/// `focus` on one line and at most [`FOCUS_CAP`] characters, when it says
/// anything: a focus is a phrase about the work, not a document.
fn said(focus: Option<&str>) -> Option<String> {
    focus.and_then(one_line)
}

/// `text` with its whitespace collapsed to single spaces, cut to
/// [`FOCUS_CAP`] characters with "..." when longer; `None` when blank.
pub(crate) fn one_line(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    Some(match line.char_indices().nth(FOCUS_CAP) {
        Some((cut, _)) => format!("{}...", line.get(..cut).unwrap_or_default().trim_end()),
        None => line,
    })
}

/// Whether the floor holds the task `record`: every task but the panel
/// designer's and the conflict resolver's, which have fences of their own.
pub(crate) fn floored(record: &TaskRecord) -> bool {
    record.resolves.is_none()
        && record.specialist != PANEL_DESIGNER
        && record.specialist != CONFLICT_RESOLVER
}

/// Words a sentence never ends on, though a full stop follows them.
const ABBREVIATIONS: [&str; 9] = ["e.g", "i.e", "etc", "vs", "cf", "approx", "dr", "mr", "no"];

/// The first sentence of `text`, without its full stop: it ends at a ". "
/// before a capital letter or a digit, unless the word before is an
/// abbreviation ("e.g. Rust") or a single letter ("J. Smith").
pub(crate) fn first_sentence(text: &str) -> &str {
    let text = text.trim();
    let mut from = 0;
    while let Some(at) = text.get(from..).and_then(|rest| rest.find(". ")) {
        let end = from + at;
        let head = text.get(..end).unwrap_or_default();
        let word = head.rsplit([' ', '(']).next().unwrap_or_default();
        let next = text.get(end + 2..).and_then(|rest| rest.chars().next());
        let starts = next.is_some_and(|next| next.is_uppercase() || next.is_ascii_digit());
        let abbreviated = word.chars().count() == 1
            || ABBREVIATIONS.contains(&word.to_ascii_lowercase().as_str());
        if starts && !abbreviated {
            return head;
        }
        from = end + 2;
    }
    text.trim_end_matches('.')
}

/// The parts of `path`, each as the file system reads it: Windows drops a
/// name's trailing dots and spaces, so `.polywright.` is `.polywright`
/// there. Doing so everywhere only ever floors more.
fn plain_parts(path: &str) -> Vec<&str> {
    path.split('/')
        .map(|part| part.trim_end_matches(['.', ' ']))
        .collect()
}

/// Whether a name looks like a Windows 8.3 short name: a `~` then a digit,
/// as in `POLYWR~1`.
pub(crate) fn short_name(part: &str) -> bool {
    part.as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'~' && pair[1].is_ascii_digit())
}

/// `path` under `dir` with its existing part in long form, as the file
/// system names it (on Windows, a short name becomes its long name); what
/// doesn't exist yet stays as written. `None` when it can't be resolved.
pub(crate) fn long_form(dir: &Path, path: &str) -> Option<String> {
    let root = dir.canonicalize().ok()?;
    let parts: Vec<&str> = path.split('/').collect();
    // The longest start of the path that exists, resolved; `0` is `dir`.
    let (kept, real) = (0..=parts.len())
        .rev()
        .find_map(|n| {
            let real = dir.join(parts[..n].join("/")).canonicalize().ok()?;
            Some((n, real))
        })
        .unwrap_or((0, root.clone()));
    let inside = real.strip_prefix(&root).ok()?;
    let mut long: Vec<String> = inside
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    long.extend(parts[kept..].iter().map(|part| (*part).to_owned()));
    Some(long.join("/"))
}

/// [`below_floor`], where a short name is first resolved to its long name
/// (`windows` only; elsewhere a `~1` is just a name). A short name that
/// can't be resolved is under the floor: it fails closed.
pub(crate) fn below_floor_in(dir: &Path, path: &str, windows: bool) -> bool {
    if below_floor(path) {
        return true;
    }
    if !windows || !path.split('/').any(short_name) {
        return false;
    }
    long_form(dir, path).is_none_or(|long| below_floor(&long))
}

/// Whether `path`, relative to the project root, is under the floor: in
/// `.polywright/` or in a `.git` folder, in any letter case.
pub(crate) fn below_floor(path: &str) -> bool {
    let parts = plain_parts(path);
    parts
        .first()
        .is_some_and(|first| first.eq_ignore_ascii_case(MARKER_DIR))
        || parts.iter().any(|part| part.eq_ignore_ascii_case(".git"))
}

/// Whether `path` is a file in a panel's own folder,
/// `.polywright/panels/<id>/...` or `.polywright/local/panels/<id>/...`:
/// the one place under the floor a working agent may keep a file current,
/// when a panel shows it. Never a panel's own file, and never PolyWright's
/// configuration (its agents, kinds, items or project file).
pub(crate) fn panel_asset(path: &str) -> bool {
    let parts = plain_parts(path);
    let lower: Vec<String> = parts.iter().map(|part| part.to_ascii_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    let rest = match lower.as_slice() {
        [".polywright", "panels", rest @ ..] => rest,
        [".polywright", "local", "panels", rest @ ..] => rest,
        _ => return false,
    };
    rest.len() >= 2 && !rest.iter().any(|part| part.is_empty() || *part == ".git")
}

/// Whether `path` leads out of the folder `dir`: it is not a plain relative
/// path, or the folder it is in, once links are followed, is not inside
/// `dir`. A link that stays inside the project is fine. When `dir` itself
/// can't be resolved, everything escapes: the floor fails closed.
pub(crate) fn escapes(dir: &Path, path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return true;
    }
    let Ok(root) = dir.canonicalize() else {
        return true;
    };
    // The deepest folder on its way that exists, resolved.
    let mut at = dir.join(path);
    while !at.is_dir() && at.pop() {}
    !at.canonicalize().is_ok_and(|real| real.starts_with(&root))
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
/// the next Markdown or bold heading, or the `beyond_focus` field of an
/// answer in JSON. `None` when it has no such section, or the section is
/// empty or says nothing went beyond ("Nothing.", "None", "N/A").
pub(crate) fn beyond_focus(summary: &str) -> Option<String> {
    let found = |text: &str| {
        let text = text.trim();
        let word = text.trim_end_matches('.').trim().to_ascii_lowercase();
        let nothing = text.is_empty() || NOTHING_BEYOND.contains(&word.as_str());
        (!nothing).then(|| text.to_string())
    };
    if let Ok(Value::Object(answer)) = serde_json::from_str::<Value>(summary.trim()) {
        return ["beyond_focus", "beyond_the_focus"]
            .iter()
            .find_map(|key| answer.get(*key)?.as_str())
            .and_then(found);
    }
    let mut lines = summary.lines();
    let first = lines.by_ref().find_map(heading_rest)?;
    let mut body = vec![first];
    body.extend(lines.take_while(|line| !is_heading(line)));
    found(&body.join("\n"))
}

/// When `line` is the "Beyond the focus" heading, what follows it on the
/// line. The heading is the words alone: a Markdown heading ("## Beyond the
/// focus"), a bold label ("**Beyond the focus:** text") or a plain label
/// with its colon ("Beyond the focus: text"), in any letter case. Prose
/// that starts with the words ("Beyond the focus of this task...") is not.
fn heading_rest(line: &str) -> Option<&str> {
    let line = line.trim();
    let bare = line.trim_start_matches('#').trim_start();
    if let Some(inner) = bare.strip_prefix("**") {
        let (label, rest) = inner.split_once("**")?;
        return is_label(label).then(|| rest.trim_start_matches(':').trim());
    }
    if line.starts_with('#') {
        return is_label(bare).then_some("");
    }
    let (label, rest) = bare.split_once(':')?;
    is_label(label).then(|| rest.trim())
}

/// Whether `text` is the words "Beyond the focus", with or without a colon.
fn is_label(text: &str) -> bool {
    let text = text.trim().trim_end_matches(':').trim_end();
    text.eq_ignore_ascii_case(BEYOND_FOCUS)
}

/// Whether `line` starts another section: a Markdown heading, or a bold
/// heading ("**Caveats**", "**Caveats:**", "**Caveats:** none").
fn is_heading(line: &str) -> bool {
    let line = line.trim();
    let bold = line
        .strip_prefix("**")
        .and_then(|inner| inner.split_once("**"));
    let bold = bold.is_some_and(|(label, rest)| {
        !label.trim().is_empty() && (rest.trim().is_empty() || label.trim_end().ends_with(':'))
    });
    line.starts_with('#') || bold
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
        // Each is cut to one line by `focus_text`.
        let text = focus_text(
            agent.as_deref(),
            launch.args.focus.as_deref(),
            launch.definition.read_only,
            self.preferences().autonomy,
        );
        launch.context.push((FOCUS.to_string(), text));
    }

    /// Hold `record`'s workspace to the floor before it lands: put back
    /// every change in `.polywright/` or `.git/`, noting them in `result`;
    /// a file in a panel's own folder that a panel shows is the one change
    /// there that stays ([`panel_asset`]). Each path is put back on its own,
    /// so one that fails leaves the rest done; when any fails, or a change
    /// leads out of the project, the floor holds the task
    /// ([`TaskLanding::floor`]) and nothing lands. Checking again clears the
    /// hold once the workspace is clean.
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
        if let Some(landing) = record.landing.as_mut() {
            landing.floor = None;
        }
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
        let kept = |path: &String| panel_asset(path) && shown.contains_key(path);
        let back = paths
            .into_iter()
            .filter(|path| below_floor_in(&workspace.dir, path, cfg!(windows)) && !kept(path));
        let (mut put_back, mut stuck) = (Vec::new(), Vec::new());
        for path in back {
            match self.lander.revert(&workspace, std::slice::from_ref(&path)) {
                Ok(()) => put_back.push(path),
                Err(error) => stuck.push(format!("{path} ({error})")),
            }
        }
        if !put_back.is_empty() {
            note(result, format!("{FLOOR_NOTE} {}.", put_back.join(", ")));
        }
        if !stuck.is_empty() {
            let why = format!("{UNFLOORED}: {}.", stuck.join("; "));
            hold_back(record, result, why);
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
    note(result, why.clone());
    record
        .landing
        .get_or_insert_with(TaskLanding::default)
        .floor = Some(why);
}

/// Note `text` in `result`, once: checking the floor again says nothing new.
fn note(result: &mut TaskResult, text: String) {
    if !result.notes.contains(&text) {
        result.notes.push(text);
    }
}

#[cfg(test)]
mod tests;
