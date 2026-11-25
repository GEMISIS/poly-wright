//! Setting a project up across a restart.
//!
//! Each step of setting a project up is recorded as it goes
//! ([`crate::record`]). When the window closes or PolyWright stops
//! mid-setup, the specialists carry on in Leviath; the next time the project
//! opens, the first pick-up of the tasks left running ([`crate::restart`])
//! picks setting up back up too:
//!
//! 1. Before the tasks: the record is read back, the conversations it went
//!    through are reopened, and the UI is told ([`Event::CreationResumed`]),
//!    so it shows the progress rather than the project.
//! 2. The tasks: a scaffolder still running is followed again in its place
//!    in the interview, so its end lands it and ends the interview as it
//!    would have; the panel designer is followed for its conversation's
//!    generation.
//! 3. Then what comes next: a scaffolder that ended while PolyWright was
//!    away is finished now; the panels start if they had not; and when every
//!    step is over, setting up says so.
//!
//! Nothing that finished runs again.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_core::conversation::{CreatorMode, NoticeTone};
use polywright_core::creation::{CreationRecord, PANELS_TASK, SCAFFOLD_TASK};
use polywright_core::task::TaskRecord;
use polywright_core::worker::{CreationStep, Event, StepState};
use polywright_core::{ConversationId, TaskId};

use crate::conversation::Conversation;
use crate::creator::SET_UP;
use crate::generate::{Designer, Generation, NO_PANELS_MADE, Progress};
use crate::service::Service;
use crate::setup_agents::saved_notice;
use crate::tasks::{After, Caller};
use crate::turn::conversation;

/// The Scaffold step's failure when PolyWright stopped before the
/// scaffolder started.
pub(crate) const SCAFFOLD_STOPPED: &str = "PolyWright closed before the project's starting \
    setup began. Ask the Project Agent to set it up when you're ready.";

impl Service {
    /// Read the record of setting the project up and, when it was under
    /// way, reopen the conversations it went through and tell the UI.
    /// Returns the record then. A setup that is over but left agents it
    /// could not make is read back too, so its card shows them with Try
    /// again (the final notice told the user to press it), and nothing of
    /// it carries on: `None`.
    pub(crate) fn resume_creation(&self) -> Option<CreationRecord> {
        // One over whose live view client's coder still runs is read back
        // too, so its card shows it until it ends.
        let kept = |record: &CreationRecord| {
            record.under_way()
                || (record.finished && !record.failed_agents().is_empty())
                || record.live_view_open()
        };
        let mut record = match self.store.load_creation() {
            Ok(record) => record?,
            Err(error) => {
                self.warn(format!(
                    "Couldn't read how setting this project up went ({error}), so it isn't \
                     picked up again."
                ));
                return None;
            }
        };
        if self.spent_while_away(&mut record)
            && let Err(error) = self.store.save_creation(&record)
        {
            self.store_failed(&error);
        }
        if !kept(&record) {
            return None;
        }
        tracing::info!(project = %self.project.name, "picking setting up back up");
        // One begun through its jobs is carried on without them.
        record.jobs_first = record.jobs_first && self.legacy_panels();
        self.begin_record(record);
        self.agents_left_designing();
        let record = self.creation_record().unwrap_or_default();
        {
            let mut state = self.state();
            for id in [Some(&record.interview), record.agent.as_ref()]
                .into_iter()
                .flatten()
            {
                let records = self.store.load_transcript(id).unwrap_or_default();
                state
                    .conversations
                    .insert(id.clone(), Conversation::reopened(records));
            }
            let open = record
                .agent
                .clone()
                .unwrap_or_else(|| record.interview.clone());
            state.current = Some(open);
            if record.agent.is_none() {
                state.starting_panels.clone_from(&record.panels_request);
            }
        }
        // Opening the project is no gesture: from here a step that had
        // not started waits for the user to continue
        // ([`crate::setup_pause`]).
        if !record.finished {
            self.arm_pause();
        }
        self.emit(Event::CreationResumed {
            mode: record.mode,
            steps: record.steps.clone(),
            finished: record.finished,
            spend: record.spend(),
        });
        (!record.finished).then_some(record)
    }

    /// The call the task `task` answers when it is the scaffolder of a
    /// project still being set up: the interview's proposal.
    pub(crate) fn resumed_caller(&self, task: &TaskId) -> Option<Caller> {
        let record = self.creation_record()?;
        let scaffolding =
            record.task(SCAFFOLD_TASK) == Some(task) && !record.settled(CreationStep::Scaffold);
        scaffolding.then(|| Caller {
            conversation: record.interview.clone(),
            call: record.call.clone(),
            after: After::Scaffold(record.name.clone()),
        })
    }

    /// With the tasks left running picked up, carry setting up on from
    /// where `record` says it stopped: what ended while PolyWright was
    /// away is taken as if it ended now. No step that had not started
    /// starts from here: where one would, setting up pauses
    /// ([`crate::setup_pause`]).
    pub(crate) fn continue_creation(self: &Arc<Self>, record: &CreationRecord) {
        let ended = self.ended_tasks(record);
        if !record.settled(CreationStep::Scaffold) {
            if record.task(SCAFFOLD_TASK).is_none() {
                return self.never_scaffolded(record);
            }
            // What ran beside the scaffolder and ended while away (the
            // job deriver of a setup begun before the jobs waited for the
            // scaffold, issue #308) is taken first: it starts no run, and
            // left untaken it would be waited for once the scaffold lands.
            for (part, task) in &ended {
                if part != SCAFFOLD_TASK {
                    self.setup_part_ended(part, task);
                }
            }
            // Still running otherwise: its end carries setting up on.
            if let Some(finished) = ended.get(SCAFFOLD_TASK) {
                self.refinish(finished.clone());
            }
            return;
        }
        let Some(agent) = record.agent.clone() else {
            let notice = (saved_notice(&record.name), NoticeTone::Success);
            let result = SET_UP.to_string();
            return self.close_interview(&record.interview, &record.call, result, false, notice);
        };
        if record.jobs_first {
            return self.continue_jobs_first(record, &agent, &ended);
        }
        if record.settled(CreationStep::Panels) {
            // Every step is over: only the end was not said.
            return self.finish_creation(agent);
        }
        let designer = match (record.task(PANELS_TASK), &record.panels_request) {
            (Some(_), _) => Designer::Working(Progress::default()),
            (None, Some(request)) => Designer::Waiting(request.clone()),
            (None, None) => Designer::Ended(NO_PANELS_MADE.to_string()),
        };
        let next = {
            let mut state = self.state();
            conversation(&mut state, &agent).generation = Some(Generation { designer });
            self.decide(&mut state, &agent)
        };
        self.resume(&agent, next);
        self.start_designer(&agent);
        if let Some(finished) = ended.get(PANELS_TASK) {
            self.designer_finished(finished);
        }
    }

    /// Carry setting up through its jobs on in the Project Agent's conversation
    /// `agent`, from `record`: the panel designer is followed when it was
    /// running, or held for the jobs; each task of setting up that ended
    /// while PolyWright was away is taken as if it ended now; then what
    /// comes next starts.
    fn continue_jobs_first(
        self: &Arc<Self>,
        record: &CreationRecord,
        agent: &ConversationId,
        ended: &BTreeMap<String, TaskRecord>,
    ) {
        let designing = record.task(PANELS_TASK).is_some() && !record.settled(CreationStep::Panels);
        let designer = match designing {
            true => Designer::Working(Progress::default()),
            false => Designer::Held,
        };
        let next = {
            let mut state = self.state();
            conversation(&mut state, agent).generation = Some(Generation { designer });
            self.decide(&mut state, agent)
        };
        self.resume(agent, next);
        for (part, task) in ended {
            match part.as_str() {
                PANELS_TASK => self.designer_finished(task),
                SCAFFOLD_TASK => {}
                part => self.setup_part_ended(part, task),
            }
        }
        self.advance_setup();
    }

    /// The tasks of setting up, by their part, that ended while
    /// PolyWright was away.
    fn ended_tasks(&self, record: &CreationRecord) -> BTreeMap<String, TaskRecord> {
        let parts: BTreeMap<&TaskId, &String> =
            record.tasks.iter().map(|(part, id)| (id, part)).collect();
        self.store
            .load_tasks()
            .unwrap_or_default()
            .into_iter()
            .filter(|task| task.status.is_terminal())
            .filter_map(|task| parts.get(&task.id).map(|part| (part.to_string(), task)))
            .collect()
    }

    /// Finish the task of `record`, which ended while PolyWright was away
    /// before its end was handled: as if it ended now.
    fn refinish(self: &Arc<Self>, record: TaskRecord) {
        let (task, status, result) = (
            record.id.clone(),
            record.status.clone(),
            record.result.clone(),
        );
        self.relive(record, false);
        self.spawn(Box::new(move |service| {
            service.task_finished(&task, status, result);
        }));
    }

    /// PolyWright stopped after the configuration was saved but before the
    /// scaffolder started: say so on its step, and end the interview.
    fn never_scaffolded(self: &Arc<Self>, record: &CreationRecord) {
        self.progress(CreationStep::SaveConfig, StepState::Done, None);
        let (state, result, failed, tone) = match record.mode {
            CreatorMode::NewProject => (
                StepState::Failed(SCAFFOLD_STOPPED.to_string()),
                format!(
                    "The project is set up, but its starting setup never began: {SCAFFOLD_STOPPED}"
                ),
                true,
                NoticeTone::Warning,
            ),
            CreatorMode::ExistingProject => (
                StepState::Skipped,
                SET_UP.to_string(),
                false,
                NoticeTone::Success,
            ),
        };
        self.progress(CreationStep::Scaffold, state, None);
        let notice = (saved_notice(&record.name), tone);
        self.close_interview(&record.interview, &record.call, result, failed, notice);
    }
}
