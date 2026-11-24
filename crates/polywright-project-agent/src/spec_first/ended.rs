//! A plan task's end: what it stood in for starts, it is sent again, or
//! whoever asked hears why the part wasn't made.
//!
//! A plan whose answer was saved starts the dispatch it stood in for, as
//! it was asked, with the call that asked it: the same press, now with the
//! item's values, so this is no unattended work. An answer that broke the
//! schema or the contract is sent back once, the plan told exactly what
//! was wrong in the repairs' own shape ([`crate::mend::RepairDiff`]); a
//! second that breaks it, an answer that couldn't be saved, a plan that
//! ended without one, or a dispatch that can't start ends in a detailed
//! report to whoever asked ([`report_text`]), posted where the Project
//! Agent takes it up, never a retry button. A plan the user stopped starts
//! nothing.
//!
//! A panel's button follows on from its plan to the task it stood in for
//! ([`Service::carry_on`]): it shows the work going until the part is
//! made, and a second press meanwhile starts nothing.
//!
//! ```mermaid
//! flowchart LR
//!   ended["plan task ends"] -->|stopped| nothing["nothing more"]
//!   ended -->|saved| next["the dispatch, as asked"]
//!   ended -->|refused, first answer| again["the plan again, told what was wrong"]
//!   ended -->|refused again, unsaved, no answer| report["report to whoever asked"]
//!   next -->|can't start| report
//!   again -->|can't start| report
//! ```

use std::sync::Arc;

use polywright_core::TaskId;
use polywright_core::task::{TaskRecord, TaskStatus};

use super::graph::words;
use super::{MAX_PLANS, Outcome, Pending};
use crate::designing::Ready;
use crate::service::Service;
use crate::tasks::{Caller, Launch};

/// How the report the Project Agent is given a turn on begins.
pub(crate) const REPORT_LEAD: &str =
    "[PolyWright] An item's part wasn't made: planning the values its spec lacked stopped.";

/// The report whoever asked for `pending`'s part hears when its plan
/// `record` ends without starting it: what happened (`why` the next step
/// couldn't start, when it couldn't), what was asked, each answer's
/// problems, and what to do now: values saved and a part blocked say so,
/// and name the block; values never saved are the item's to fill.
pub(crate) fn report_text(record: &TaskRecord, pending: &Pending, why: Option<&str>) -> String {
    let (item, slot) = (&pending.item, &pending.slot);
    let values = words(&pending.params);
    let fill = format!(
        "Nothing more is sent for it. Fill {item}'s {values} on the item (a panel's fields, or \
         ask the Project Agent to), then ask for its {slot} again."
    );
    let (happened, now) = match (why, &pending.outcome) {
        (Some(why), Some(Outcome::Saved(_))) => (
            format!("they were saved on the item, but making its {slot} couldn't start: {why}"),
            format!(
                "The planned {values} are kept on the item. Once that is resolved, ask for its \
                 {slot} again: nothing is planned again."
            ),
        ),
        (Some(why), _) => (format!("what came next couldn't start: {why}"), fill),
        (None, Some(Outcome::Unsaved(why))) => {
            (format!("its answer couldn't be saved: {why}"), fill)
        }
        (None, Some(Outcome::Refused(_))) => (
            format!(
                "{} answers broke the spec, so planning stopped",
                pending.failures.len()
            ),
            fill,
        ),
        _ => (
            format!(
                "the plan ended without an answer ({})",
                crate::context::status_label(&record.status)
            ),
            fill,
        ),
    };
    let mut parts = vec![format!(
        "{item}'s {slot} wasn't made: {} was to plan the item's {values} first, and {happened}.",
        pending.args.specialist
    )];
    parts.push(format!("What was asked:\n{}", pending.args.task.trim()));
    for (n, failure) in pending.failures.iter().enumerate() {
        let what = match n {
            0 => format!("The first answer ({}) broke:", failure.task.0),
            n => format!("Answer {} ({}) broke:", n + 1, failure.task.0),
        };
        let lines: Vec<String> = failure
            .diffs
            .iter()
            .map(|diff| {
                format!(
                    "- {}: expected {}, found {}. {}",
                    diff.check, diff.expected, diff.found, diff.repair_hint
                )
            })
            .collect();
        parts.push(format!("{what}\n{}", lines.join("\n")));
    }
    parts.push(now);
    parts.join("\n\n")
}

impl Service {
    /// `record` ended: when it is a plan task, start what it stood in for,
    /// send it again, or report, as the module docs say.
    /// A plan started again because its models were gone ends quietly:
    /// the plan that took it on goes on. The plan is let go only once what
    /// follows has started (or been reported), so a panel button's press
    /// stays claimed across the hand-off.
    pub(crate) fn plan_ended(self: &Arc<Self>, record: &mut TaskRecord) {
        let plans = self.spec_plans();
        let Some((pending, caller)) = plans.take(&record.id) else {
            return;
        };
        match (&record.status, &pending.outcome) {
            (TaskStatus::Cancelled, _) | (_, Some(Outcome::Restarted)) => {}
            (_, Some(Outcome::Saved(_))) => self.follow_on(record, pending, caller),
            (_, Some(Outcome::Refused(_))) if pending.plans.len() < MAX_PLANS => {
                self.plan_again(record, pending, caller);
            }
            _ => self.report_plan(record, &pending, None),
        }
        plans.done(&record.id);
    }

    /// Start the dispatch `pending` stood in for, now that the item has
    /// its values, for `caller`; never planned again on this start.
    fn follow_on(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        pending: Pending,
        caller: Option<Caller>,
    ) {
        let plans = self.spec_plans();
        let key = pending.key();
        plans.following(&key, true);
        let started = self.start_planned(&pending, caller);
        plans.following(&key, false);
        self.started_after(record, &pending, started);
    }

    /// Send `pending`'s plan again, for `caller`: the task that takes it
    /// carries on its plans and what the last answer broke, never how the
    /// last one came out ([`super::Plans::retry`]).
    fn plan_again(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        pending: Pending,
        caller: Option<Caller>,
    ) {
        let plans = self.spec_plans();
        let key = pending.key();
        plans.retry(pending.clone());
        let started = self.start_planned(&pending, caller);
        // Not taken when the dispatch started without a plan (the item's
        // values were filled meanwhile) or didn't start.
        let _ = plans.take_retry(&key);
        self.started_after(record, &pending, started);
    }

    /// What `started` came to, after the plan `record`: its panel button
    /// follows on, or whoever asked hears why nothing started.
    fn started_after(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        pending: &Pending,
        started: Result<TaskId, String>,
    ) {
        match started {
            Ok(task) => self.carry_on(&record.id, &task),
            Err(why) => self.report_plan(record, pending, Some(why)),
        }
    }

    /// Start `pending`'s dispatch, as it was asked, for `caller`.
    fn start_planned(
        self: &Arc<Self>,
        pending: &Pending,
        caller: Option<Caller>,
    ) -> Result<TaskId, String> {
        let agent = &pending.args.specialist;
        let ready = match self.project_specialist(agent) {
            Some(specialist) => self.ready(&specialist),
            None => Err(format!("there is no agent {agent:?} any more")),
        };
        let definition = match ready? {
            Ready::Run(definition) => *definition,
            Ready::Hold(_) => return Err("it waits for a model that can make it".to_owned()),
        };
        self.launch_task(Launch {
            args: pending.args.clone(),
            definition,
            conversation: pending.conversation.clone(),
            caller,
            scout: None,
            context: pending.context.clone(),
            allow: pending.allow.clone(),
            filing: false,
            resolving: None,
        })
    }

    /// The panel button whose press ran the task `from` (a plan, or a
    /// task started again) follows on to `to`: kept, and its panel told,
    /// on the host's jobs.
    pub(crate) fn carry_on(&self, from: &TaskId, to: &TaskId) {
        self.panels.going.follow_on(from, to);
        if let Some(panel) = self.panels.actions.follow_on(from, to) {
            self.keep_calls(panel);
        }
        // And a plan in order whose step it is waits on `to`.
        self.chain_follows(from, to);
    }

    /// Planning `pending`'s part stopped, the plan `record` its last (`why`
    /// what came next couldn't start, when it couldn't): its card says so,
    /// and whoever asked hears in detail, in the conversation it was asked
    /// in, where the Project Agent takes it up; with none open, the user
    /// hears.
    pub(super) fn report_plan(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        pending: &Pending,
        why: Option<String>,
    ) {
        let text = report_text(record, pending, why.as_deref());
        let first = text.lines().next().unwrap_or_default().to_owned();
        let result = record.result.get_or_insert_with(Default::default);
        result.notes.push(first.clone());
        self.save_and_show(record);
        if !self.post_report(&pending.conversation, REPORT_LEAD, &text) {
            self.warn(first);
        }
    }
}
