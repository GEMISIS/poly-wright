//! A plan's steps as they start and end: the next one starts when the
//! step before has landed, and a step that fails, is stopped or can't
//! start drops the rest, with a report that says what ran, what did not
//! and why.
//!
//! A task of the running step ends in one of three ways
//! ([`Service::step_outcome`]): it landed, so its step may be done; files
//! of it conflicted and are being settled, so its landing is waited for
//! ([`Service::chain_task_landed`]); anything else, and the plan stops
//! ([`Service::chain_stopped`]). A task that hands its work on (a plan of
//! an item's values to the task it stood in for, a task started again
//! because its models were gone, a part sent for repair) takes its place
//! in the step along ([`Service::chain_follows`]), so the step lands when
//! the work does.
//!
//! The report is posted in the plan's conversation as a notice, and the
//! Project Agent is told it as news of a failed task is
//! ([`crate::task_news`]): in the same message as the failed task's own
//! news, in a turn that starts nothing. A step the user stopped is said in
//! the notice alone. There is no retry button: what is still wanted is
//! asked for again.
//!
//! Reopening the project takes the plans back
//! ([`Service::restore_chains`]): a step's tasks still running are followed
//! like any task's and move the plan on when they end, as a plan of an
//! item's values goes on after a restart; a plan whose tasks have no
//! record any more is let go. Each plan's conversation is read back with
//! it, so a step that starts then has where to post its card.

use std::sync::Arc;

use polywright_backend::tools::DispatchArgs;
use polywright_core::TaskId;
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};

use super::{Chain, Marked, StepState, StepTask, UNREAD};
use crate::context::clipped;
use crate::conversation::Conversation;
use crate::land::COULD_NOT_LAND;
use crate::service::Service;
use crate::task_news::Failure;
use crate::turn::conversation;

/// The most of a task's failure a plan's report quotes, in bytes; the
/// task's card and task_status give it whole.
pub(crate) const WHY_BYTES: usize = 300;

/// What a plan's report says of a task the user stopped.
pub(crate) const STOPPED: &str = "it was stopped";

/// What a plan's report says of a plan of an item's values that ended
/// without starting what it stood in for.
pub(crate) const UNPLANNED: &str = "planning the values its item lacked stopped";

/// What a plan's report says of a task whose part breaks its contract and
/// is repaired no more.
pub(crate) const UNREPAIRED: &str =
    "what it made breaks its contract, and repairing it has stopped";

/// How a plan's report ends.
pub(crate) const NO_MORE: &str =
    "Nothing more of this plan starts by itself. Ask again for what is still wanted.";

/// What starting a step came to.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Started {
    /// What each dispatch said, a line each.
    pub(crate) lines: Vec<String>,
    /// Whether every dispatch of it started a task.
    pub(crate) whole: bool,
}

/// How a task of a plan's running step ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// What it made is in the project.
    Landed,
    /// It succeeded, and files of it are being settled.
    Settling,
    /// It did not land, and why.
    Ended(String),
}

/// Why a plan stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cause {
    /// The task of its running step ended without landing, and why.
    Ended(TaskId, String),
    /// Its running step could not start: what each dispatch said.
    NotStarted(Vec<String>),
}

/// The report of `chain`, stopped at its running step for `cause`: which
/// step, the steps that landed, what became of the step it stopped at, a
/// task each, and the steps that never started.
pub(crate) fn stopped_text(chain: &Chain, cause: &Cause) -> String {
    let (at, total) = (chain.at + 1, chain.steps.len());
    let step = &chain.steps[chain.at];
    let after = match total - at {
        0 => "it was the last step".to_owned(),
        1 => "the step after it was not started".to_owned(),
        more => format!("the {more} steps after it were not started"),
    };
    let (how, lead, lines) = match cause {
        Cause::Ended(ended, why) => {
            let lines = step.tasks.iter().map(|task| {
                let stands = match (&task.task == ended, task.state) {
                    (true, _) => why.as_str(),
                    (false, StepState::Landed) => "landed",
                    (false, _) => "still going, and goes on by itself",
                };
                format!("   - \u{201c}{}\u{201d}: {stands}", task.title)
            });
            ("did not land", "Did not land", lines.collect::<Vec<_>>())
        }
        Cause::NotStarted(said) => {
            let lines = said.iter().map(|line| format!("   - {line}"));
            ("could not start", "Could not start", lines.collect())
        }
    };
    let mut parts = vec![format!(
        "The plan of {total} steps stopped at step {at}, which {how}: {after}."
    )];
    let numbered = |steps: &[super::Step], from: usize| -> String {
        let lines = steps
            .iter()
            .enumerate()
            .map(|(n, step)| format!("{}. {}", from + n + 1, step.label()));
        lines.collect::<Vec<_>>().join("\n")
    };
    if chain.at > 0 {
        let landed = numbered(&chain.steps[..chain.at], 0);
        parts.push(format!("Landed:\n{landed}"));
    }
    parts.push(format!(
        "{lead}:\n{at}. {}\n{}",
        step.label(),
        lines.join("\n")
    ));
    if at < total {
        let rest = numbered(&chain.steps[at..], at);
        parts.push(format!("Not started, because step {at} {how}:\n{rest}"));
    }
    parts.push(NO_MORE.to_owned());
    parts.join("\n")
}

impl Service {
    /// Start every dispatch of `chain`'s running step, noting the task
    /// each became; each is started as the Project Agent's own dispatch
    /// is, for the plan's call, or as a press starts one.
    pub(crate) fn start_step(self: &Arc<Self>, chain: &Chain) -> Started {
        let mut whole = true;
        let mut lines = Vec::new();
        self.chains().open_step();
        for args in &chain.steps[chain.at].dispatches {
            let title = args.title.clone();
            match self.start_one(chain, args) {
                Ok((task, words)) => {
                    let plan = self.spec_plans().holds(&task);
                    let started = StepTask {
                        task,
                        title,
                        state: StepState::Running,
                        plan,
                    };
                    self.chains().started(&chain.id, started);
                    lines.push(words);
                }
                Err(problem) => {
                    whole = false;
                    lines.push(format!("\u{201c}{title}\u{201d} did not start: {problem}"));
                }
            }
        }
        self.step_opened();
        Started { lines, whole }
    }

    /// A step has noted the tasks it started: a task that ended before it
    /// was noted found no plan then, and moves its plan now.
    pub(crate) fn step_opened(self: &Arc<Self>) {
        for record in self.chains().step_open() {
            self.chain_task_ended(&record, None);
        }
    }

    /// Start `args`, a dispatch of `chain`: its task and what its start
    /// said; or why none started, a dispatch held for a model among them,
    /// since no task of it is there for the plan to wait on. A plan a
    /// panel's button started has no call ([`super::press`]).
    fn start_one(
        self: &Arc<Self>,
        chain: &Chain,
        args: &DispatchArgs,
    ) -> Result<(TaskId, String), String> {
        let Some(call) = &chain.call else {
            return self.start_pressed(chain, args);
        };
        let began = self.begin_task(&chain.conversation, call, args.clone(), None)?;
        let words = began.words(&args.title);
        match began.task() {
            Some(task) => Ok((task, words)),
            None => Err(words),
        }
    }

    /// The task `from` goes on as `to` (a plan of an item's values as
    /// what it stood in for, a task started again, a part's repair): a
    /// plan's step that waited on `from` waits on `to`.
    pub(crate) fn chain_follows(&self, from: &TaskId, to: &TaskId) {
        let plan = self.spec_plans().holds(to);
        if self.chains().follow_on(from, to, plan) {
            self.show_chains();
        }
    }

    /// `record` ended, its changes landed or not and its repair or what it
    /// stood in for started: when it is a task of a plan's running step,
    /// the plan moves on or stops. `news` is the failed task's own news
    /// for the Project Agent, when it is owed some: a plan that stopped
    /// says so in the same message, and by itself when no news is owed
    /// and the user did not stop the task themselves.
    pub(crate) fn chain_task_ended(
        self: &Arc<Self>,
        record: &TaskRecord,
        news: Option<Failure>,
    ) -> Option<Failure> {
        let told = self.chain_moved(record, StepState::Running);
        match (told, news) {
            (Some(told), Some(news)) => Some(Failure {
                part: format!("{}\n\n{}", news.part, told.part),
                ..news
            }),
            (Some(told), None) => {
                if record.status != TaskStatus::Cancelled {
                    self.tell_failure(Some(told));
                }
                None
            }
            (None, news) => news,
        }
    }

    /// `record`'s landing, which waited on files being settled, is over:
    /// when a plan's step waited on it, the plan moves on or stops.
    pub(crate) fn chain_task_landed(self: &Arc<Self>, record: &TaskRecord) {
        let told = self.chain_moved(record, StepState::Settling);
        self.tell_failure(told);
    }

    /// Move the plan whose running step holds `record`'s task at `from`:
    /// landed, its step may be done and the next one start; settling, it
    /// waits; otherwise the plan stops, and what the Project Agent is told
    /// of that is returned.
    fn chain_moved(self: &Arc<Self>, record: &TaskRecord, from: StepState) -> Option<Failure> {
        let chain = match from {
            StepState::Running => self.chains().of_ended(record)?,
            _ => self.chains().of_task(&record.id, from)?,
        };
        let held = chain.steps[chain.at]
            .tasks
            .iter()
            .find(|task| task.task == record.id);
        let plan = held.is_some_and(|task| task.plan);
        let to = match self.step_outcome(record, plan) {
            Outcome::Landed => StepState::Landed,
            Outcome::Settling => StepState::Settling,
            Outcome::Ended(why) => {
                return self.chain_stopped(&chain, &Cause::Ended(record.id.clone(), why));
            }
        };
        let marked = self.chains().mark(&chain.id, &record.id, (from, to));
        self.show_chains();
        if marked == Some(Marked::Next) {
            // Starting a task makes its copy of the project: not on the
            // thread that ends this one, whose card comes first.
            let id = chain.id.clone();
            self.spawn(Box::new(move |service| service.next_step(&id)));
        }
        None
    }

    /// How `record`, a task of a plan's running step (a `plan` of an
    /// item's values or not), ended.
    fn step_outcome(&self, record: &TaskRecord, plan: bool) -> Outcome {
        let why = match (&record.status, record.disposition) {
            (TaskStatus::Cancelled, _) => STOPPED.to_owned(),
            (TaskStatus::Failed { message }, _) => {
                let first = message.lines().next().unwrap_or_default();
                format!("it failed: {}", clipped(first, WHY_BYTES))
            }
            // A plan that ended without handing on started nothing.
            _ if plan => UNPLANNED.to_owned(),
            (_, TaskDisposition::Landed) if self.repairs().gave_up(&record.id) => {
                UNREPAIRED.to_owned()
            }
            (_, TaskDisposition::Landed) => return Outcome::Landed,
            (_, TaskDisposition::Resolving | TaskDisposition::NeedsYou) => {
                return Outcome::Settling;
            }
            _ => {
                let landing = record.landing.as_ref();
                let problem = landing.and_then(|landing| landing.problem.clone());
                let problem = problem.unwrap_or_else(|| COULD_NOT_LAND.to_owned());
                format!("what it made did not land: {problem}")
            }
        };
        Outcome::Ended(why)
    }

    /// Start the running step of the plan `id`, the step before it having
    /// landed: each dispatch is checked again, since the project may have
    /// changed while it waited, and a step that can't start whole stops
    /// the plan.
    pub(crate) fn next_step(self: &Arc<Self>, id: &str) {
        // Stopped meanwhile, there is nothing to start.
        let Some(chain) = self.chains().get(id) else {
            return;
        };
        let dispatches = &chain.steps[chain.at].dispatches;
        let unfit: Vec<String> = dispatches
            .iter()
            .filter_map(|args| {
                let problem = self.fit_after(args.clone(), &[]).err()?;
                Some(format!("\u{201c}{}\u{201d}: {problem}", args.title))
            })
            .collect();
        let started = match unfit.is_empty() {
            true => self.start_step(&chain),
            false => Started {
                lines: unfit,
                whole: false,
            },
        };
        if started.whole {
            return self.show_chains();
        }
        // What it did start goes on as tasks of their own.
        let chain = self.chains().get(id).unwrap_or(chain);
        let told = self.chain_stopped(&chain, &Cause::NotStarted(started.lines));
        self.tell_failure(told);
    }

    /// Let the plan `id` go, saying nothing: its call says why.
    pub(crate) fn drop_chain(&self, id: &str) {
        self.chains().take(id);
        self.show_chains();
    }

    /// `chain` stops for `cause`: it is let go, its report is posted in
    /// its conversation (or, with that one not open, shown as a warning),
    /// and what the Project Agent is told of it is returned. A plan a
    /// panel's button started frees its button, and is no news for the
    /// Project Agent, which never asked for it.
    fn chain_stopped(&self, chain: &Chain, cause: &Cause) -> Option<Failure> {
        self.chains().take(&chain.id);
        if let Some(press) = &chain.press {
            self.panels.going.release(&press.key);
        }
        self.show_chains();
        let text = stopped_text(chain, cause);
        let mut state = self.state();
        match state.conversations.contains_key(&chain.conversation) {
            true => {
                let open = conversation(&mut state, &chain.conversation);
                let notice = MessageContent::Notice {
                    text: text.clone(),
                    tone: NoticeTone::Warning,
                };
                self.post(&chain.conversation, open, Role::System, notice);
            }
            false => {
                drop(state);
                self.warn(text.clone());
            }
        }
        chain.call.as_ref().map(|_| Failure {
            home: chain.conversation.clone(),
            part: text,
        })
    }

    /// Reopening, look at each task of the plan `id`'s running step that
    /// is not followed again: one that ended while PolyWright was closing
    /// moves the plan now. Only then: a task whose end is being handled
    /// reads as ended before its changes have landed.
    pub(crate) fn settle_chain(self: &Arc<Self>, id: &str) {
        let chain = self.chains().get(id);
        let tasks = chain.iter().flat_map(|chain| &chain.steps[chain.at].tasks);
        for task in tasks.filter(|task| task.state == StepState::Running) {
            if self.state().tasks.contains_key(&task.task) {
                continue;
            }
            let record = self.task_record(&task.task);
            if let Some(record) = record.filter(|record| record.status.is_terminal()) {
                self.chain_task_ended(&record, None);
            }
        }
    }

    /// Reopening: take the plans back, once the tasks left running are
    /// followed again. A plan whose running step's tasks have no record
    /// any more is let go; one whose step never started (PolyWright closed
    /// between two steps) starts it, as approved; the rest wait on their
    /// tasks, and one whose task ended meanwhile moves on now.
    pub(crate) fn restore_chains(self: &Arc<Self>) {
        if self.chains().unread() {
            self.warn(UNREAD.to_owned());
        }
        let records = self.store.load_tasks().unwrap_or_default();
        let kept = |task: &StepTask| records.iter().any(|record| record.id == task.task);
        for chain in self.chains().all() {
            // Its conversation is read back, for its tasks' cards.
            let id = &chain.conversation;
            let saved = || self.store.load_transcript(id).unwrap_or_default();
            let mut state = self.state();
            let open = state.conversations.entry(id.clone());
            open.or_insert_with(|| Conversation::reopened(saved()));
            drop(state);
            let tasks = &chain.steps[chain.at].tasks;
            if tasks.is_empty() {
                let id = chain.id.clone();
                self.spawn(Box::new(move |service| service.next_step(&id)));
            } else if tasks.iter().all(kept) {
                self.settle_chain(&chain.id);
            } else {
                self.chains().take(&chain.id);
            }
        }
        self.show_kept_chains();
    }
}
