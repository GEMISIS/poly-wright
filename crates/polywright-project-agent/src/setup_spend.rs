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
//! gap round, and the live view client's coder, each with the calls
//! PolyWright made for it itself (a panel designer's looks:
//! [`Service::task_costs`]), kept apart from the run's on the step, so a
//! look that ends after its task did replaces the calls' part and never
//! what the run cost. What was priced and whether some part was not are
//! kept apart too, so one unpriced look makes the step a floor and never
//! erases the run's known cost. A task whose run was launched and said
//! nothing of its cost is unknown; one that never launched a run cost
//! nothing. The setup conversation's model calls count too, as a line
//! of their own ([`polywright_core::creation::SetupSpend::turns`],
//! [`crate::own_calls`]): the Project Creator's interview, and the Project
//! Agent's calls while setting up runs. Not counted: a limit scout looking
//! up a media model's clip length, a panel designer or job deriver started
//! once setting up is over, and the Project Agent's calls after it.
//!
//! The live view client's coder is also a step of its own
//! ([`CreationStep::LiveView`]): running while it runs, done or failed
//! when it ends. Done means its files are in the project, as the
//! scaffold's step says it: a coder that succeeded but whose files did not
//! land, or went to the conflict resolver, has not added the client. "Is
//! set up" does not wait for it.

use std::collections::BTreeMap;

use polywright_core::TaskId;
use polywright_core::agents::Spend;
use polywright_core::creation::{
    CreationRecord, JOBS_TASK, LIVE_VIEW_TASK, MODEL_TASK, PANELS_TASK, SCAFFOLD_TASK,
};
use polywright_core::spend::CallFor;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, Event, StepState};

use crate::record::part_of;
use crate::service::Service;
use crate::tasks::{After, Caller};

/// The LiveView step's failure, before what ended it.
pub(crate) const LIVE_VIEW_FAILED: &str = "The live view's client wasn't added. Ask the Project \
    Agent to add it when you're ready.";

/// The LiveView step's failure when reopening the project finds no
/// record of its coder.
pub(crate) const LIVE_VIEW_LOST: &str = "PolyWright lost track of the live view's client while \
    it was closed. Ask the Project Agent to add it when you're ready.";

/// The LiveView step's failure when reopening the project can't read the
/// task records, so nothing can follow its coder to its end.
pub(crate) const LIVE_VIEW_UNREAD: &str = "PolyWright couldn't read its task records to tell how \
    the live view's client ended. Ask the Project Agent to add it when you're ready.";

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

/// How the live view client's coder ended, as its step says it: done
/// only once it succeeded and its files landed.
pub(crate) fn live_view_state(task: &TaskRecord) -> (StepState, Option<String>) {
    let failed = StepState::Failed(LIVE_VIEW_FAILED.to_string());
    match &task.status {
        TaskStatus::Succeeded => match crate::land::landing_outcome(task) {
            Ok(()) => (StepState::Done, None),
            Err(why) => (failed, Some(why)),
        },
        status => (failed, Some(crate::context::status_label(status))),
    }
}

/// What the run of a task the store no longer has cost: not known.
const LOST_RUN: Spend = Spend {
    priced_micros: 0,
    unpriced: true,
    read: true,
};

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
    /// Any other task's end leaves the record, and its file, alone.
    pub(crate) fn setup_task_spent(&self, task: &TaskRecord) {
        let open = self.with_record(|record| {
            let spend = record.spent.get(&task.id.0);
            spend.is_some_and(|spend| !spend.ended)
        });
        if open != Some(true) {
            return;
        }
        // Taken under the record's lock: a look of the task's counted on
        // the ledger meanwhile is in this cost, or recosts it after.
        self.change_record(&mut |record| {
            let (run, calls) = self.task_costs(task);
            record.task_ended(&task.id, &run, calls);
        });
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

    /// Take into `record` what each task of setting up that ended while
    /// PolyWright was away cost, and end the live view's step when its
    /// coder ended or is lost. A task the store no longer has is ended with
    /// its cost unknown, and a live view whose coder has no record fails,
    /// so a reopen never walks the tasks for them again, and never keeps a
    /// set-up project's record open for good. Whether anything changed. A
    /// store whose tasks can't be read takes no cost, but fails an open
    /// live view's step ([`LIVE_VIEW_UNREAD`]): the pick-up of the tasks
    /// left running reads the same store, so nothing would follow its coder
    /// and the step would read running all session, on the card and in
    /// `polywright chat`. Its cost stays open, so a later reopen that can
    /// read the store takes it, and a coder still running says how it ended
    /// when it does.
    pub(crate) fn spent_while_away(&self, record: &mut CreationRecord) -> bool {
        let open: Vec<String> = record
            .spent
            .iter()
            .filter(|(_, spend)| !spend.ended)
            .map(|(id, _)| id.clone())
            .collect();
        // A held one has no coder yet: it waits for the user to continue.
        let live_view = record.live_view_open() && !record.live_view_held();
        if open.is_empty() && !live_view {
            return false;
        }
        let Ok(tasks) = self.store.load_tasks() else {
            if live_view {
                let unread = StepState::Failed(LIVE_VIEW_UNREAD.to_string());
                record.progressed(CreationProgress::new(CreationStep::LiveView, unread, None));
            }
            return live_view;
        };
        let tasks: BTreeMap<String, TaskRecord> = tasks
            .into_iter()
            .map(|task| (task.id.0.clone(), task))
            .collect();
        let mut changed = false;
        for id in open {
            match tasks.get(&id) {
                Some(task) if !task.status.is_terminal() => {}
                Some(task) => {
                    let (run, calls) = self.task_costs(task);
                    changed |= record.task_ended(&task.id, &run, calls);
                }
                // Gone from the store: what its run cost is not known.
                None => {
                    let task = TaskId(id);
                    let calls = self.calls_of(&CallFor::Task(task.clone()));
                    changed |= record.task_ended(&task, &LOST_RUN, calls);
                }
            }
        }
        if !live_view {
            return changed;
        }
        let coder = record.task(LIVE_VIEW_TASK).and_then(|id| tasks.get(&id.0));
        let (state, detail) = match coder {
            Some(task) if !task.status.is_terminal() => return changed,
            Some(task) => live_view_state(task),
            None => (StepState::Failed(LIVE_VIEW_LOST.to_string()), None),
        };
        record.progressed(CreationProgress::new(CreationStep::LiveView, state, detail));
        true
    }
}

#[cfg(test)]
mod tests;
