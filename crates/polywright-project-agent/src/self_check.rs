//! A project agent's verdict on its own work.
//!
//! An agent's graph often checks what it made (a verify stage that looks at
//! the sprite sheet, listens to the track) and its report says how that
//! went. A run that ends is complete to Leviath whatever its check found, so
//! a report saying "FAIL - no verified sheet" read as a success. Every
//! project agent's output stage is told to start its answer with one
//! verdict line ([`VERDICT`]), on its design and again on each dispatch
//! ([`ask`]), and a task whose report says its own check failed fails with
//! what the agent said ([`failed`]).

use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use serde_json::{Value, json};

use crate::service::Service;

/// What every verdict line starts with.
pub(crate) const VERDICT: &str = "Verdict:";

/// The verdicts that say the agent's own check failed.
const FAILS: [&str; 2] = ["fail", "failed"];

/// What an output stage is told about its verdict line.
pub(crate) const VERDICT_RULE: &str = "Start the answer with one line, before anything else: \
    `Verdict: PASS` when what the task asked for was made and every check of it passed, or \
    `Verdict: FAIL - <what failed or is missing>` when a check failed or something it asked \
    for was not made. PolyWright reads the line: a FAIL fails the task.";

/// Tell each output stage of `graph` that writes a report (none of its own
/// artifacts) to start its answer with a verdict line, when its
/// instructions don't say so already. Whether anything changed.
pub(crate) fn ask(graph: &mut Value) -> bool {
    let mut changed = false;
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        let makes = stage["output"]["artifacts"]
            .as_array()
            .is_some_and(|declared| !declared.is_empty());
        if stage["mode"] != "output" || makes {
            continue;
        }
        let said = stage["output"]["instructions"].as_str().unwrap_or_default();
        if said.contains(VERDICT) {
            continue;
        }
        let instructions = match said.trim().is_empty() {
            true => VERDICT_RULE.to_string(),
            false => format!("{VERDICT_RULE} {}", said.trim()),
        };
        stage["output"]["instructions"] = json!(instructions);
        changed = true;
    }
    changed
}

/// What failed, when `report`'s verdict line says its own check failed:
/// its words after `FAIL`, or that its check failed when it gave none.
/// `None` for a pass, or a report with no verdict line.
pub(crate) fn failed(report: &str) -> Option<String> {
    let verdict = report.lines().find_map(|line| {
        let line = line.trim_start_matches(|c: char| "#*>-_ \t".contains(c));
        let (head, rest) = line.split_at_checked(VERDICT.len())?;
        head.eq_ignore_ascii_case(VERDICT).then_some(rest)
    })?;
    let verdict = verdict.trim_matches(|c: char| "*_` \t".contains(c));
    let end = verdict
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(verdict.len());
    let (word, why) = verdict.split_at_checked(end)?;
    if !FAILS.iter().any(|fail| word.eq_ignore_ascii_case(fail)) {
        return None;
    }
    let why = why.trim_matches(|c: char| " \t:-*_`\u{2013}\u{2014}".contains(c));
    Some(match why.is_empty() {
        true => "The agent's own check of its work failed.".to_string(),
        false => format!("The agent's own check of its work failed: {why}"),
    })
}

impl Service {
    /// What `record`'s task comes to, its run having ended as `status`
    /// with `result`: failed when it is a project agent's whose report says
    /// its own check failed, or that landed none of the media its graph
    /// makes (`missing` says what), each said; `status` otherwise.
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
        let own = self.project_specialist(&record.specialist).is_some();
        let verdict = own.then(|| failed(&result.summary)).flatten();
        // That nothing landed is said first: it is what the task came to,
        // whatever the agent's own check said of its work.
        let said: Vec<String> = missing.into_iter().chain(verdict).collect();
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
