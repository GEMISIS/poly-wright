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

use polywright_core::report::{CheckedReport, TaskReport};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};

use crate::service::Service;

/// What a task comes to when its report gives no verdict.
pub(crate) const NO_VERDICT: &str = "The agent's report gave no verdict on its own work, so \
    PolyWright can't tell whether it did the job.";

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
        let own = crate::run::reports(record);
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
