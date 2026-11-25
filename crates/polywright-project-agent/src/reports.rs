//! A finished task's answer, read into its fields.
//!
//! The agents whose answers PolyWright acts on answer in fields their
//! output stage's schema holds them to, so nothing is read out of prose:
//! the coder with a [`CodeReport`] (what it changed beyond its focus, what
//! blocked it, each check), a project agent with a
//! [`polywright_core::report::CheckedReport`] ([`crate::self_check`]).
//! The fields become the task's [`TaskReport`] and the summary its words.

use polywright_core::report::{CodeReport, TaskReport};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};

use crate::live_view::CODER;
use crate::service::Service;

impl Service {
    /// Read `record`'s answer in `result` into its fields, by its agent.
    /// A run that ended in `status` cancelled has no report to read: it was
    /// stopped before its summary.
    pub(crate) fn read_report(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) {
        // A plan of an item's values answers with them, never a report.
        if self.read_plan(record, status, result) || *status == TaskStatus::Cancelled {
            return;
        }
        if record.specialist == CODER || crate::run::codes(record) {
            return read_code(result);
        }
        // A block answers in the same fields ([`crate::run::reports`]).
        if crate::run::reports(record) || self.project_specialist(&record.specialist).is_some() {
            crate::self_check::read(result);
        }
    }
}

/// Read the coder's answer in `result`: a [`CodeReport`] becomes the task's
/// report, and its words the summary. An answer that is not one (the run
/// ended before its summary) is left as it is.
fn read_code(result: &mut TaskResult) {
    match CodeReport::parse(&result.summary) {
        Ok(report) => {
            result.summary = report.said();
            result.report = Some(TaskReport::Code(Box::new(report)));
        }
        Err(error) => {
            tracing::warn!(%error, "the coder's answer has no report fields");
        }
    }
}

#[cfg(test)]
mod tests;
