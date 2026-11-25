//! A project agent's verdict on its own work, in fields.
//!
//! An agent's graph often checks what it made (a verify stage that looks at
//! the sprite sheet, listens to the track), and a run that ends is complete
//! to Leviath whatever its check found. So every project agent's report
//! stage is held to [`CheckedReport`]'s schema ([`hold`]), on its design and
//! again on each dispatch: Leviath validates each submission, and refuses
//! one without a `pass` or `fail` verdict back to the model inside the
//! stage. PolyWright reads the field and nothing else ([`read`]): a fail
//! fails the task with what the check found, and a report with no verdict
//! fails it too ([`failure`]). A run that ends by handing back the files
//! its media stage made is judged by what lands, not by a verdict.

use polywright_core::report::{CheckedReport, TaskReport, VERDICT_SCOPE};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use serde_json::{Value, json};

use crate::service::Service;

/// The format a report stage's answer is in.
pub(crate) const VERDICT_FORMAT: &str = "json";

/// What a report stage is told about its fields. It starts with
/// [`polywright_core::report::WHOLE_IN_CONTENT`], word for word.
pub(crate) const VERDICT_RULE: &str = "Submit one JSON object, written whole as the text of \
    submit_output's `content`, never as separate arguments; the example shows its shape. \
    `verdict` is what the \
    run's checks came to: `pass` when what the task asked for was made and every check of it \
    passed, `fail` when a check of it failed or something it asked for was not made; \
    PolyWright reads it, and a fail fails the task. `findings` lists what the checks found \
    wrong; `report` is the report, in the sections below; `beyond_focus` lists each file \
    changed outside the focus and why.";

/// The rule report stages were held to before [`VERDICT_RULE`] said "a
/// check of it": a stage saved under it is moved on to the rule, never
/// given a second one ([`held_instructions`]).
const OLDER_RULE: &str = "Submit one JSON object, written whole as the text of \
    submit_output's `content`, never as separate arguments; the example shows its shape. \
    `verdict` is what the run's checks came to: `pass` when what the task asked for was made \
    and every check of it passed, `fail` when a check failed or something it asked for was not \
    made; PolyWright reads it, and a fail fails the task. `findings` lists what the checks found \
    wrong; `report` is the report, in the sections below; `beyond_focus` lists each file \
    changed outside the focus and why.";

/// The scope report stages were held to before [`VERDICT_SCOPE`] let a take
/// that holds its contract pass with its misses listed: a stage saved under
/// it is moved on to the scope, never given a second one
/// ([`held_instructions`]).
const OLDER_SCOPE: &str = "The verdict judges the part the task asked for, against the \
    request and the part's stated contract; a part that breaks either fails. Three things never \
    fail it by themselves: a link the item does not have (make the part without it and say so \
    in the report); something outside the task's focus, such as code that does not read the \
    part's format yet or another item's state (say it in the report, never as a finding); and a \
    check that could not be run (say it was not run).";

/// What a task comes to when its report gives no verdict.
pub(crate) const NO_VERDICT: &str = "The agent's report gave no verdict on its own work, so \
    PolyWright can't tell whether it did the job.";

/// A report stage's instructions `said`, led by [`VERDICT_RULE`] and then
/// [`VERDICT_SCOPE`], what the verdict judges: a stage held before the
/// scope was said (led by the rule alone, or by [`OLDER_RULE`]) gets the
/// rule and the scope in its place, never a second rule.
fn held_instructions(said: &str) -> String {
    let lead = format!("{VERDICT_RULE} {VERDICT_SCOPE}");
    match said.trim() {
        "" => lead,
        said if said.starts_with(&lead) => said.to_string(),
        said => {
            let rest = said.strip_prefix(VERDICT_RULE);
            let rest = rest.or_else(|| said.strip_prefix(OLDER_RULE));
            let rest = rest.unwrap_or(said).trim_start();
            let rest = rest.strip_prefix(OLDER_SCOPE).unwrap_or(rest).trim_start();
            match rest.is_empty() {
                true => lead,
                false => format!("{lead} {rest}"),
            }
        }
    }
}

/// Hold each output stage of `graph` that reports (it declares none of its
/// own artifacts) to [`CheckedReport`]'s schema, its instructions starting
/// with [`VERDICT_RULE`] and [`VERDICT_SCOPE`] ([`held_instructions`]).
/// Whether anything changed.
pub(crate) fn hold(graph: &mut Value) -> bool {
    let mut changed = false;
    let schema = CheckedReport::schema();
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        let makes = stage["output"]["artifacts"]
            .as_array()
            .is_some_and(|declared| !declared.is_empty());
        if stage["mode"] != "output" || makes {
            continue;
        }
        let said = stage["output"]["instructions"].as_str().unwrap_or_default();
        let instructions = held_instructions(said);
        let held = json!({
            "format": VERDICT_FORMAT,
            "schema": schema,
            "instructions": instructions,
            "example": CheckedReport::example(),
        });
        let output = &mut stage["output"];
        if !output.is_object() {
            *output = json!({});
        }
        for (key, value) in held.as_object().into_iter().flatten() {
            if output[key] != *value {
                output[key] = value.clone();
                changed = true;
            }
        }
    }
    changed
}

/// Read a project agent's answer in `result` into its fields: a
/// [`CheckedReport`] becomes the task's report, its Markdown the summary.
/// An answer that is not one is left as it is, for [`failure`] to judge.
pub(crate) fn read(result: &mut TaskResult) {
    if let Ok(report) = CheckedReport::parse(&result.summary) {
        result.summary = report.report.clone();
        result.report = Some(TaskReport::Checked(report));
    }
}

/// What failed, by a project agent's `result`: its verdict's findings when
/// it is a fail, [`NO_VERDICT`] when its answer has no verdict and hands
/// back no files. `None` for a pass, or a run that ended by handing back
/// what its media stage made.
pub(crate) fn failure(result: &TaskResult) -> Option<String> {
    match &result.report {
        Some(TaskReport::Checked(report)) => report.failure(),
        _ if !result.artifacts.is_empty() => None,
        _ => Some(NO_VERDICT.to_string()),
    }
}

/// What leads the summary of a task whose part was kept over its agent's
/// own failing check.
pub(crate) const KEPT_TO_JUDGE: &str = "Kept for you to judge, since it landed and holds its \
    contract.";

/// A project agent's failing verdict on a part that landed holding its
/// contract (`held`) never throws the part away: the verdict becomes a
/// pass, and the summary leads with what its check found, so the user sees
/// the part and judges it. Live, a storyboard artist made a full, usable
/// picture of a frame and failed it because a wave broke beside a path
/// rather than over it; the run was paid for and the frame stayed empty.
pub(crate) fn keep_held(result: &mut TaskResult, held: bool) {
    let Some(found) = failure(result).filter(|_| held) else {
        return;
    };
    if let Some(TaskReport::Checked(report)) = &mut result.report {
        report.verdict = polywright_core::report::Verdict::Pass;
        result.summary = format!("{KEPT_TO_JUDGE}\n{found}\n\n{}", result.summary);
    }
}

impl Service {
    /// What `record`'s task comes to, its run having ended as `status`
    /// with `result`: failed when it is a project agent's whose verdict on
    /// its own work is a fail or missing ([`failure`]), or that landed none
    /// of the media its graph makes (`missing` says what), each said;
    /// `status` otherwise.
    pub(crate) fn judged(
        &self,
        record: &TaskRecord,
        status: TaskStatus,
        result: &TaskResult,
        missing: Option<String>,
    ) -> TaskStatus {
        if status != TaskStatus::Succeeded {
            return status;
        }
        // A plan of an item's values is judged by whether they were saved.
        if let Some(verdict) = self.spec_plans().verdict(&record.id) {
            return verdict.map_or(status, |message| TaskStatus::Failed { message });
        }
        let own =
            crate::run::reports(record) || self.project_specialist(&record.specialist).is_some();
        let verdict = own.then(|| failure(result)).flatten();
        // That nothing landed is said first: it is what the task came to,
        // whatever the agent's own check said of its work. Then what its
        // change may not do ([`crate::code_rules`]).
        let broken = self.code_refusals(record);
        let said: Vec<String> = missing.into_iter().chain(verdict).chain(broken).collect();
        match said.is_empty() {
            true => status,
            false => TaskStatus::Failed {
                message: said.join(" "),
            },
        }
    }
}

#[cfg(test)]
mod tests;
