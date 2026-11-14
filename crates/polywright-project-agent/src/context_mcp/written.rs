//! `check_written`: whether a panel writer's answer names a panel this run
//! actually wrote.
//!
//! `write_panel_spec` writes only a clean spec, and notes each panel it
//! wrote in the run's staged folder ([`mark`]). The writer's stage hands
//! its answer (`{"submission": "<json>"}`) to this tool as its validator, so
//! an answer that says a panel is written when no write of it went through
//! is refused with what to do instead: fix the spec and write it, or say it
//! was not written (`"written": false`, with why). Live run 17's writer
//! submitted `{id, title}` after every write was refused, and its task
//! "succeeded" with no panel.
//!
//! An accepted answer's `left_out`, what its brief asked for that the panel
//! does not include, with why, is kept on the run's desk too
//! ([`left_out_of`]), so the task's result says it whatever the summary
//! stage repeats.
//!
//! The plan stage records, with `plan_main`, the one thing a panel is for
//! when the request names one (a diagram, say), as the catalog component
//! that shows it ([`mains_of`]): PolyWright holds the panel added to it.

use std::path::Path;

use panel_spec::error::{ErrorCode, PanelError};
use polywright_backend::tools::LeftOut;
use polywright_context::stage::StagedRun;
use polywright_core::kind::KindId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The folder of the staged run that notes the panels written.
const WRITTEN_DIR: &str = "written";

/// The folder of the staged run that keeps, by panel, what its writer said
/// the panel leaves out.
const LEFT_OUT_DIR: &str = "left_out";

/// The file of the staged run that holds why its plan stage planned
/// nothing ([`no_plan`]).
const NO_PLAN_FILE: &str = "no_plan.json";

/// Why a panel designer's plan stage planned no panel, as it said it with
/// `no_plan`: the kinds the request needs that the project lacks (none
/// when the panels it asks for exist already), and why in a sentence.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoPlan {
    /// The kinds the request needs that the project keeps none of, each a
    /// kind id: the model designer's to add first. Empty when there is
    /// simply nothing to add.
    pub missing_kinds: Vec<String>,
    /// Why, in a sentence.
    pub why: String,
    /// What the plan stage named as a missing kind that reads as no kind
    /// id, in its own words: the kinds are still missing, but nothing can
    /// be designed from these ([`no_plan_of`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
}

impl NoPlan {
    /// Whether it says kinds are missing, read as ids or not.
    pub fn kinds_missing(&self) -> bool {
        !self.missing_kinds.is_empty() || !self.unread.is_empty()
    }
}

/// How a missing kind is to be named.
const KIND_ID_RULE: &str = "each a short lower-case kind id that starts with a letter, of \
    letters, digits, \"-\" and \"_\" (such as \"level\" or \"tile_set\")";

/// `no_plan`: note why the run whose staged folder is `staged` plans no
/// panel, where PolyWright reads it when the task ends ([`no_plan_of`]),
/// and say to end the turn. Each missing kind is a kind id (`level`): one
/// that isn't (live run B2's `enemy (fields: name, hit points)`) is
/// refused, saying the id to give when its words make one, and that the
/// detail goes in `why`, so the plan stage calls it again.
pub(super) fn no_plan(staged: &Path, args: &Value) -> Result<Value, PanelError> {
    let said: NoPlan = serde_json::from_value(args.clone()).unwrap_or_default();
    let wrong: Vec<String> = said
        .missing_kinds
        .iter()
        .filter(|kind| KindId::new(kind).is_err())
        .map(|kind| match kind_id_of(kind) {
            Some(id) => format!("{kind:?} (say {id:?})"),
            None => format!("{kind:?}"),
        })
        .collect();
    if !wrong.is_empty() {
        let why = format!(
            "missing_kinds takes kind ids only, {KIND_ID_RULE}: {} isn't one. Put what each kind \
             holds (its fields) in why, and call no_plan again.",
            wrong.join(", ")
        );
        return Err(PanelError::new(ErrorCode::SchemaViolation, why));
    }
    let text = serde_json::to_string(&said).expect("a reason serializes");
    let kept = std::fs::create_dir_all(staged)
        .and_then(|()| std::fs::write(staged.join(NO_PLAN_FILE), text));
    if let Err(error) = kept {
        tracing::warn!(%error, "a plan's reason for planning nothing could not be kept");
    }
    Ok(
        json!({"noted": true, "next": "Write no plan: end your turn now with one sentence saying why."}),
    )
}

/// The kind id `said` names, as kind ids are written: its leading words,
/// up to the first character that is neither a letter, a digit, a space,
/// `-` nor `_` (a parenthesis, a colon, a comma), lower-cased and joined by
/// `_`, without a trailing "kind". `enemy (fields: name, hit points)` is
/// `enemy`, and `Tile Set kind` is `tile_set`. `None` when that is no kind
/// id (empty, starting with a digit, not ASCII, too long).
fn kind_id_of(said: &str) -> Option<String> {
    let named = |c: char| c.is_alphanumeric() || c.is_whitespace() || c == '-' || c == '_';
    let lead = said.split(|c: char| !named(c)).next().unwrap_or_default();
    let mut words: Vec<String> = lead.split_whitespace().map(str::to_lowercase).collect();
    if words.len() > 1 && words.last().is_some_and(|word| word == "kind") {
        words.pop();
    }
    KindId::new(&words.join("_")).ok().map(String::from)
}

/// Why the panel designer run `run` of the project at `root` planned no
/// panel, when its plan stage said so: each missing kind as its id
/// (`kind_id_of`), once, whatever the plan stage wrote; what reads as no
/// id is kept as written in `unread`, so kinds named that way are still
/// missing, never nothing to add.
pub fn no_plan_of(root: &Path, run: &str) -> Option<NoPlan> {
    let path = StagedRun::new(root, run).dir().join(NO_PLAN_FILE);
    let mut said: NoPlan = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let mut ids: Vec<String> = Vec::new();
    for kind in &said.missing_kinds {
        match kind_id_of(kind) {
            Some(id) if !ids.contains(&id) => ids.push(id),
            Some(_) => {}
            None => said.unread.push(kind.trim().to_string()),
        }
    }
    said.missing_kinds = ids;
    Some(said)
}

/// Whether the panel designer run `run` of the project at `root` wrote the
/// panel `id`: a write of it went through, whatever it changed.
pub fn was_written(root: &Path, run: &str, id: &str) -> bool {
    let dir = StagedRun::new(root, run).dir().join(WRITTEN_DIR);
    is_panel_id(id) && dir.join(id).is_file()
}

/// Note that the run whose staged folder is `staged` wrote the panel `id`.
/// A note that can't be kept is only logged: the writer's answer is then
/// refused, and it writes again.
pub(super) fn mark(staged: &Path, id: &str) {
    let dir = staged.join(WRITTEN_DIR);
    let kept = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(id), ""));
    if let Err(error) = kept {
        tracing::warn!(%error, panel = id, "a written panel could not be noted");
    }
}

/// What the writers of the panel designer run `run` of the project at
/// `root` said their panels leave out of what was asked, each naming its
/// panel, in panel order. A plain line from a writer is kept as it is,
/// after its panel's id.
pub fn left_out_of(root: &Path, run: &str) -> Vec<LeftOut> {
    let dir = StagedRun::new(root, run).dir().join(LEFT_OUT_DIR);
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    files.sort();
    let mut said = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let items: Vec<LeftOut> = serde_json::from_str(&text).unwrap_or_default();
        said.extend(items);
    }
    said
}

/// What a writer of the panel `id` said it leaves out, as an entry naming
/// that panel; `None` when it names nothing.
fn named(id: &str, said: LeftOut) -> Option<LeftOut> {
    match said {
        LeftOut::Entry { what, why, .. } if !what.trim().is_empty() => Some(LeftOut::Entry {
            panel: Some(id.to_string()),
            what: what.trim().to_string(),
            why: why.trim().to_string(),
        }),
        LeftOut::Plain(text) if !text.trim().is_empty() => {
            Some(LeftOut::Plain(format!("{id}: {}", text.trim())))
        }
        _ => None,
    }
}

/// Keep what the writer of the panel `id` said it leaves out (`answer`'s
/// `left_out`), on the desk at `staged`. Nothing is kept when it said
/// nothing; a note that can't be kept is only logged.
fn keep_left_out(staged: &Path, id: &str, answer: &Value) {
    let said: Vec<LeftOut> = serde_json::from_value(answer["left_out"].clone()).unwrap_or_default();
    let said: Vec<LeftOut> = said.into_iter().filter_map(|one| named(id, one)).collect();
    if said.is_empty() {
        return;
    }
    let dir = staged.join(LEFT_OUT_DIR);
    let text = serde_json::to_string(&said).expect("entries serialize");
    let kept = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(id), text));
    if let Err(error) = kept {
        tracing::warn!(%error, panel = id, "what a panel leaves out could not be kept");
    }
}

/// The verdict on a writer's answer `args["submission"]`, for the run whose
/// staged folder is `staged`: `{"ok": true}`, or `{"ok": false, "reason"}`.
/// An accepted answer's `left_out` is kept ([`left_out_of`]).
pub(super) fn check_written(staged: &Path, args: &Value) -> Value {
    let text = args["submission"].as_str().unwrap_or_default();
    let answer: Value = serde_json::from_str(text).unwrap_or_default();
    let Some(id) = answer["id"].as_str().filter(|id| is_panel_id(id)) else {
        return refused("the answer is one JSON object with the panel's id and title".into());
    };
    let why = answer["why"].as_str().unwrap_or_default().trim();
    match (
        answer["written"] == false,
        staged.join(WRITTEN_DIR).join(id).is_file(),
    ) {
        (true, _) if why.is_empty() => refused(format!(
            "say why the panel {id} was not written: add \"why\", the errors left, in a sentence"
        )),
        (true, _) | (false, true) => {
            keep_left_out(staged, id, &answer);
            json!({"ok": true})
        }
        (false, false) => refused(format!(
            "the panel {id} was not written in this run: items__write_panel_spec never answered \
             \"written\": true for it. Make the edits its errors suggest and write it again; if \
             it still can't be written, submit {}",
            polywright_agents::NOT_WRITTEN_ANSWER
        )),
    }
}

/// The folder of the staged run that keeps, by panel, what its plan stage
/// recorded the request is for ([`plan_main`]).
const MAIN_DIR: &str = "main";

/// What a panel designer's plan stage recorded that a panel is for: the
/// one thing the request named (a diagram, a map, a chart), as the
/// catalog component that shows it. A panel added without it is not
/// delivered, whatever else it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedMain {
    /// The catalog component that shows it, such as `view.diagram`.
    pub component: String,
    /// What it is, as the request names it.
    pub what: String,
    /// The page of the project it shows, when the component shows one of
    /// the project's files (`view.web`); a record made before there was
    /// one has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
}

/// The page of the project a main shows: none for a component that shows
/// none, otherwise `entry` (trimmed: it is the planner's argument, and the
/// record is what the writer is then told to write), which must be a file in
/// the run's copy or the project ([`crate::run_docs::page_problem`]). A panel
/// writer writes a panel and its documents, never a page, so a page neither
/// has is refused, with the catalog's built-in views that show
/// graphs, diagrams, charts and tables to plan instead.
fn main_page(
    run: &super::Run,
    catalog: &panel_spec::catalog::Catalog,
    component: &str,
    entry: Option<String>,
) -> Result<Option<String>, PanelError> {
    if catalog.components[component].project_files().is_empty() {
        return Ok(None);
    }
    let instead = || {
        crate::run_docs::page_advice(
            catalog,
            "Plan the built-in component that shows this",
            "when only a page of the project's own will do, record no main, plan what the \
             built-in parts can show, and say in the answer that a coding task must build the \
             page first",
        )
    };
    let entry = entry
        .map(|entry| entry.trim().to_owned())
        .unwrap_or_default();
    let refuse = |message: String| {
        Err(PanelError::new(ErrorCode::SchemaViolation, message).actual(entry.clone()))
    };
    if entry.is_empty() {
        return refuse(format!(
            "{component} shows a page of the project: name it as \"entry\", a file the project \
             has. {}",
            instead()
        ));
    }
    let project = run.store.root();
    let places: Vec<&Path> = run
        .desk
        .workspace
        .as_deref()
        .into_iter()
        .chain(project.as_deref())
        .collect();
    match crate::run_docs::page_problem(&entry, &places) {
        Some(problem @ crate::run_docs::PageProblem::Missing(_)) => {
            refuse(format!("{}. {}", problem.words(), instead()))
        }
        Some(problem) => refuse(problem.words()),
        None => Ok(Some(entry)),
    }
}

/// `plan_main`: replace, on the run's desk, what the plan stage recorded
/// each panel is for with the set `args` gives (empty clears it), where
/// PolyWright reads it when the task ends ([`mains_of`]). Each component
/// must be one of the catalog's, and each panel one the run may write: a
/// panel its desk names, or a new one, as many as its desk allows; a
/// component that shows a page of the project needs one the run's copy has
/// ([`main_page`]). Nothing
/// is kept unless all of them are.
pub(super) fn plan_main(run: &super::Run, args: &Value) -> Result<Value, PanelError> {
    let super::args::Mains { mains } = super::args::parse(args)?;
    let catalog = panel_spec::catalog::Catalog::builtin();
    let existing = super::panel_ids(&run.store.root().unwrap_or_default());
    let mut new = std::collections::BTreeSet::new();
    let mut kept = Vec::new();
    for super::args::Main {
        panel,
        component,
        what,
        entry,
    } in mains
    {
        let component = component.trim().to_string();
        if !catalog.components.contains_key(&component) {
            let known: Vec<&str> = catalog.components.keys().map(String::as_str).collect();
            return Err(PanelError::new(
                ErrorCode::UnknownComponent,
                format!("{component:?} is not a component of the catalog"),
            )
            .suggest(panel_spec::suggest::near(&component, &known))
            .actual(component));
        }
        let what = what.trim().to_string();
        if what.is_empty() {
            return Err(PanelError::new(
                ErrorCode::SchemaViolation,
                "what names the thing the request is for, in a few words",
            ));
        }
        super::writable(run, &panel)?;
        if !run.desk.panels.contains(&panel) && !existing.contains(&panel) {
            new.insert(panel.clone());
        }
        if new.len() > run.desk.new_panels {
            return Err(PanelError::new(
                ErrorCode::OutOfScope,
                format!(
                    "this run may create {}, and the plan names {}",
                    super::new_panels(run.desk.new_panels),
                    super::new_panels(new.len())
                ),
            )
            .actual(panel));
        }
        let entry = main_page(run, &catalog, &component, entry)?;
        kept.push((
            panel,
            PlannedMain {
                component,
                what,
                entry,
            },
        ));
    }
    let dir = run.staged.dir().join(MAIN_DIR);
    let gone = std::fs::remove_dir_all(&dir).or_else(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(error),
    });
    let written = gone
        .and_then(|()| std::fs::create_dir_all(&dir))
        .and_then(|()| {
            kept.iter().try_for_each(|(panel, main)| {
                let text = serde_json::to_string(main).expect("a main component serializes");
                std::fs::write(dir.join(panel), text)
            })
        });
    written.map_err(|error| PanelError::new(ErrorCode::MutationNotPermitted, error.to_string()))?;
    let panels: Vec<&str> = kept.iter().map(|(panel, _)| panel.as_str()).collect();
    Ok(json!({"noted": panels}))
}

/// What the plan stage of the panel designer run `run` of the project at
/// `root` recorded each panel is for, by panel id (with `plan_main`).
pub fn mains_of(root: &Path, run: &str) -> std::collections::BTreeMap<String, PlannedMain> {
    let dir = StagedRun::new(root, run).dir().join(MAIN_DIR);
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(entry.path()).ok()?;
            let main: PlannedMain = serde_json::from_str(&text).ok()?;
            is_panel_id(&id).then_some((id, main))
        })
        .collect()
}

/// Whether `id` can name a panel's file: never a path.
fn is_panel_id(id: &str) -> bool {
    polywright_core::panel::valid_panel_id(id)
}

/// A refusal, saying `reason`.
fn refused(reason: String) -> Value {
    json!({"ok": false, "reason": reason})
}

#[cfg(test)]
mod tests;
