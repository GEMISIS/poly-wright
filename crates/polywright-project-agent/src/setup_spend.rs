//! What setting a project up costs, shown on its card: each step's tasks'
//! summed cost, and the whole so far.
//!
//! In the live run of 2026-11-10 setting up cost $13.50, $4.90 of it the
//! live view client's coder, and the card said nothing of either. So each
//! task setting up starts is kept in its record with the step it counts
//! toward ([`CreationRecord::spent`]), its cost is taken from its own
//! record when it ends, and the UI is sent the sums
//! ([`Event::SetupSpent`]) each time they change. The record keeps them,
//! so reopening the project reads back the same numbers without walking
//! every task the project has.
//!
//! The tasks counted: the model designer, each agent creator (tries again
//! included), the scaffolder, the job deriver, the panel designer and its
//! gap round, and the live view client's coder. Not counted: the Project
//! Creator's and the Project Agent's own turns, which are no tasks, a
//! limit scout looking up a media model's clip length, and a panel
//! designer or job deriver started once setting up is over.
//!
//! The live view client's coder is also a step of its own
//! ([`CreationStep::LiveView`]): running while it runs, done or failed
//! when it ends. "Is set up" does not wait for it.

use polywright_core::TaskId;
use polywright_core::creation::{
    CreationRecord, JOBS_TASK, LIVE_VIEW_TASK, MODEL_TASK, PANELS_TASK, SCAFFOLD_TASK,
};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, Event, StepState};

use crate::record::part_of;
use crate::service::Service;
use crate::tasks::{After, Caller};

/// The LiveView step's failure, before what ended it.
pub(crate) const LIVE_VIEW_FAILED: &str = "The live view's client wasn't added. Ask the Project \
    Agent to add it when you're ready.";

/// The step a task of setting up playing `part` counts toward, as
/// `record` stands when it starts: the panel designer's run after the gap
/// review sent it back counts toward the gap review.
pub(crate) fn spend_step(part: &str, record: &CreationRecord) -> Option<CreationStep> {
    match part {
        SCAFFOLD_TASK => Some(CreationStep::Scaffold),
        MODEL_TASK => Some(CreationStep::DesignModel),
        JOBS_TASK => Some(CreationStep::Jobs),
        PANELS_TASK if record.gap_rounds > 0 => Some(CreationStep::GapReview),
        PANELS_TASK => Some(CreationStep::Panels),
        LIVE_VIEW_TASK => Some(CreationStep::LiveView),
        _ => None,
    }
}

/// The step `task`, started by `caller`, counts toward while `record` is
/// as it is: none once setting up is over, but for an agent tried again
/// or the live view client, which are still its own.
fn counted(
    caller: Option<&Caller>,
    part: Option<&str>,
    record: &CreationRecord,
) -> Option<CreationStep> {
    let step = match caller.map(|caller| &caller.after) {
        Some(After::Starting(_)) => Some(CreationStep::Agents),
        _ => spend_step(part?, record),
    }?;
    let own = matches!(step, CreationStep::Agents | CreationStep::LiveView);
    (!record.finished || own).then_some(step)
}

/// How the live view client's coder ended, as its step says it.
pub(crate) fn live_view_state(task: &TaskRecord) -> (StepState, Option<String>) {
    match &task.status {
        TaskStatus::Succeeded => (StepState::Done, None),
        status => (
            StepState::Failed(LIVE_VIEW_FAILED.to_string()),
            Some(crate::context::status_label(status)),
        ),
    }
}

impl Service {
    /// Note that `task`, of `specialist`, started for `caller`: the part
    /// it plays in setting up, and the step its cost counts toward.
    pub(crate) fn record_task(&self, caller: Option<&Caller>, specialist: &str, task: &TaskId) {
        let part = part_of(caller, specialist);
        let starting = matches!(caller.map(|caller| &caller.after), Some(After::Starting(_)));
        // Most tasks play no part: the record is not saved for them.
        if part.is_none() && !starting {
            return;
        }
        let mut spent = false;
        self.change_record(&mut |record| {
            if let Some(part) = part {
                record.tasks.insert(part.to_string(), task.clone());
            }
            if let Some(step) = counted(caller, part, record) {
                record.task_started(task, step);
                spent = true;
            }
        });
        if spent {
            self.say_spent();
        }
    }

    /// `task` ended: when it is one of setting up's, take what it cost,
    /// and end the live view's step when it is the live view client's.
    pub(crate) fn setup_task_spent(&self, task: &TaskRecord) {
        let micros = task.result.as_ref().and_then(|result| result.cost_micros);
        let mut ended = false;
        self.change_record(&mut |record| ended = record.task_ended(&task.id, micros));
        if !ended {
            return;
        }
        let live_view = self.with_record(|record| record.task(LIVE_VIEW_TASK) == Some(&task.id));
        if live_view == Some(true) {
            let (state, detail) = live_view_state(task);
            self.progress(CreationStep::LiveView, state, detail);
        }
        self.say_spent();
    }

    /// Tell the UI what setting up has cost so far.
    pub(crate) fn say_spent(&self) {
        if let Some(spend) = self.with_record(CreationRecord::spend) {
            self.emit(Event::SetupSpent(spend));
        }
    }

    /// Take what each task of setting up that ended while PolyWright was
    /// away cost into `record`, and end the live view's step when its
    /// coder was one of them. Whether anything changed.
    pub(crate) fn spent_while_away(&self, record: &mut CreationRecord) -> bool {
        let open: Vec<String> = record
            .spent
            .iter()
            .filter(|(_, spend)| !spend.ended)
            .map(|(id, _)| id.clone())
            .collect();
        if open.is_empty() {
            return false;
        }
        let ended = self
            .store
            .load_tasks()
            .unwrap_or_default()
            .into_iter()
            .filter(|task| task.status.is_terminal() && open.contains(&task.id.0));
        let mut changed = false;
        for task in ended {
            let micros = task.result.as_ref().and_then(|result| result.cost_micros);
            changed |= record.task_ended(&task.id, micros);
            if record.task(LIVE_VIEW_TASK) == Some(&task.id) {
                let (state, detail) = live_view_state(&task);
                let news = polywright_core::worker::CreationProgress::new(
                    CreationStep::LiveView,
                    state,
                    detail,
                );
                record.progressed(news);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests;
