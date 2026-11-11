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
//! stage repeats. So is each panel whose writer's answer was accepted as
//! written ([`reported_of`]): that writer's record is the authority on what
//! its panel leaves out.

use std::collections::BTreeSet;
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

/// The folder of the staged run that notes the panels whose writer's
/// answer was accepted as written.
const REPORTED_DIR: &str = "reported";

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
    note(staged, WRITTEN_DIR, id);
}

/// Note the panel `id` in the folder `dir` of the staged run at `staged`.
/// A note that can't be kept is only logged.
fn note(staged: &Path, dir: &str, id: &str) {
    let dir = staged.join(dir);
    let kept = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(id), ""));
    if let Err(error) = kept {
        tracing::warn!(%error, panel = id, "a panel could not be noted on the desk");
    }
}

/// The panels of the panel designer run `run` of the project at `root`
/// whose writer's answer was accepted as written. Each writer looked at its
/// own panel's spec, so what it reported left out, or that it reported
/// nothing, is what that panel leaves out. The summary stage sees only the
/// writers' answers and the plan, never a spec, so whatever it says such a
/// panel leaves out can only restate a writer: live run 6 of 2026-11-11
/// said 16 of 19 things a second time, reworded.
pub fn reported_of(root: &Path, run: &str) -> BTreeSet<String> {
    let dir = StagedRun::new(root, run).dir().join(REPORTED_DIR);
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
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
        (true, _) => {
            keep_left_out(staged, id, &answer);
            json!({"ok": true})
        }
        (false, true) => {
            keep_left_out(staged, id, &answer);
            note(staged, REPORTED_DIR, id);
            json!({"ok": true})
        }
        (false, false) => refused(format!(
            "the panel {id} was not written in this run: items__write_panel_spec never answered \
             \"written\": true for it. Make the edits its errors suggest and write it again; if \
             it still can't be written, submit {{\"id\", \"title\", \"written\": false, \"why\"}}"
        )),
    }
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
