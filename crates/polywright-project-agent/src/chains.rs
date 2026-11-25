//! A plan of dispatches in order: one approval starts the first step, and
//! each later step starts by itself when the one before has landed.
//!
//! "Generate the tile set, then lay out the level" used to make the tile
//! set and tell the user to ask again. Now `dispatch_specialist` takes the
//! later steps in `then` ([`polywright_backend::tools::DispatchCall`]):
//! every dispatch of every step is checked before anything starts
//! ([`Service::dispatch_chain`]), the user is asked once for the whole plan
//! where their settings ask before a dispatch ([`chain_question`]), and
//! their yes is the gesture every step runs on. Nothing starts a plan from
//! a load or a refresh; one approved carries on across a restart, as a
//! plan of an item's values does ([`crate::spec_first`]).
//!
//! The plan is kept in [`CHAINS_FILE`] from before its first task starts
//! until its last step lands or it stops ([`ended`]). A step is one
//! dispatch, or the same dispatch once for each of several items; it has
//! landed when every task of it has. The steps still waiting are no task
//! records: the shell lists them from [`Service::show_chains`].
//!
//! ```mermaid
//! flowchart LR
//!   call["dispatch_specialist with then"] --> check["every step checked"]
//!   check -->|one can't run| refuse["refused: nothing starts"]
//!   check --> ask["asked once, where a dispatch is asked about"]
//!   ask -->|no| nothing["nothing starts"]
//!   ask -->|yes| first["step 1 starts"]
//!   first -->|landed| next["the next step is checked again and starts"]
//!   next -->|landed, none left| done["the plan is done"]
//!   first -->|failed, stopped, not landed| stop["the rest is dropped and said"]
//!   next -->|can't start| stop
//! ```

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use panel_spec::ActionKey;
use polywright_backend::tools::{DispatchArgs, DispatchCall, MAX_STEPS};
use polywright_core::chain::{ChainStepState, ChainStepView, ChainView};
use polywright_core::task::TaskRecord;
use polywright_core::worker::Event;
use polywright_core::{ConversationId, QuestionId, TaskId};
use serde::{Deserialize, Serialize};

use crate::conversation::Purpose;
use crate::ledger::Ledger;
use crate::panel_host::lock;
use crate::policy;
use crate::prereqs::{Made, made_by};
use crate::service::Service;
use crate::tasks::{each, task_label};

pub(crate) mod ended;
pub(crate) mod press;
mod question;

pub(crate) use question::chain_question;

/// Where the plans under way are kept, relative to `.polywright/`.
pub(crate) const CHAINS_FILE: &str = "local/chains.json";

/// What a call with more steps than a plan takes is told.
pub(crate) const TOO_MANY: &str = "A plan takes at most four steps: this dispatch and three in \
    `then`. Dispatch the first four, and the rest once they have landed.";

/// What a plan with the media editor as a step is told.
pub(crate) const NO_EDITOR: &str = "The media editor changes one file from a request of its \
    own, so it can't be a step of a plan: dispatch it by itself.";

/// What the user is told when the plans kept can't be read back.
pub(crate) const UNREAD: &str = "The plans of tasks that were under way couldn't be read back, \
    so their waiting steps won't start. Ask the Project Agent for anything you still want.";

/// Where one task of a step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StepState {
    /// It runs, or a task it handed on to does.
    Running,
    /// It succeeded, and files of it that conflicted are being settled.
    Settling,
    /// What it made is in the project.
    Landed,
}

/// One task a step started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StepTask {
    /// The task: the one started, or the one it handed on to (a plan of
    /// an item's values to what it stood in for, a task started again, a
    /// part sent for repair).
    pub(crate) task: TaskId,
    /// Its title, as it was dispatched.
    pub(crate) title: String,
    /// Where it stands.
    pub(crate) state: StepState,
    /// Whether the task is a plan of an item's values: its own end is
    /// never the step's landing ([`crate::spec_first`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) plan: bool,
}

/// One step: the dispatches it starts together, and the tasks they became.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Step {
    /// What it starts, as it was approved.
    pub(crate) dispatches: Vec<DispatchArgs>,
    /// The tasks started, once it has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) tasks: Vec<StepTask>,
}

impl Step {
    /// The step starting `dispatches`.
    pub(crate) fn new(dispatches: Vec<DispatchArgs>) -> Self {
        Self {
            dispatches,
            tasks: Vec::new(),
        }
    }

    /// It in a line: its agent and title, and how many more it starts.
    pub(crate) fn label(&self) -> String {
        label(&self.dispatches)
    }

    /// Whether every task it started has landed.
    fn landed(&self) -> bool {
        self.tasks
            .iter()
            .all(|task| task.state == StepState::Landed)
    }
}

/// The dispatches of one step in a line.
pub(crate) fn label(dispatches: &[DispatchArgs]) -> String {
    let first = &dispatches[0];
    let line = task_label(&first.specialist, &first.title);
    match dispatches.len() - 1 {
        0 => line,
        more => format!("{line}, and {more} more"),
    }
}

/// A plan the user is asked about, or that is about to start: its steps,
/// each the dispatches it starts together, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChainPlan {
    /// The steps, in order.
    pub(crate) steps: Vec<Vec<DispatchArgs>>,
}

/// The panel button a plan was pressed from: its last step is the press's
/// own dispatch, started as the press starts it ([`press`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Press {
    /// The panel.
    pub(crate) panel: String,
    /// The button's work, which stays claimed while the plan runs.
    pub(crate) key: ActionKey,
    /// The inputs the press gives its own dispatch.
    pub(crate) context: Vec<(String, String)>,
}

/// A plan under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Chain {
    /// Its id.
    pub(crate) id: String,
    /// The conversation it was approved in, where its tasks' cards go.
    pub(crate) conversation: ConversationId,
    /// The Project Agent's call that asked for it, which each step's
    /// tasks are started for; none for a plan a panel's button started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) call: Option<String>,
    /// The panel button it was pressed from, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) press: Option<Press>,
    /// Its steps, in order.
    pub(crate) steps: Vec<Step>,
    /// The step running now.
    pub(crate) at: usize,
}

impl Chain {
    /// It as the shell shows it.
    fn view(&self) -> ChainView {
        let steps = self.steps.iter().enumerate().map(|(n, step)| {
            let state = match n.cmp(&self.at) {
                std::cmp::Ordering::Less => ChainStepState::Landed,
                std::cmp::Ordering::Equal => ChainStepState::Running,
                std::cmp::Ordering::Greater => ChainStepState::Queued,
            };
            ChainStepView {
                label: step.label(),
                state,
            }
        });
        ChainView {
            id: self.id.clone(),
            conversation: self.conversation.clone(),
            steps: steps.collect(),
        }
    }

    /// Whether its running step holds `task` at `state`.
    fn holds(&self, task: &TaskId, state: StepState) -> bool {
        let mut tasks = self.steps[self.at].tasks.iter();
        tasks.any(|held| held.task == *task && held.state == state)
    }

    /// The task of its running step that is `task`, standing at `state`.
    fn task_mut(&mut self, task: &TaskId, state: StepState) -> Option<&mut StepTask> {
        let mut tasks = self.steps[self.at].tasks.iter_mut();
        tasks.find(|held| held.task == *task && held.state == state)
    }
}

/// What marking a task of a plan came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Marked {
    /// Its step still has tasks to land.
    Waiting,
    /// Its step landed, and the next one is the running step now.
    Next,
    /// Its step landed and was the last: the plan is done, and let go.
    Done,
}

/// The task ends seen while a step was starting. A task is noted on its
/// step only once its start returns, and may have ended by then (one the
/// backend refused ends at once, on its own thread): its end, which found
/// no plan, is kept here for the step to look at once it has noted its
/// tasks ([`Service::step_opened`]).
#[derive(Debug, Default)]
struct Opening {
    /// How many steps are starting now.
    steps: usize,
    /// The ends that found no plan meanwhile, as they stood.
    missed: Vec<TaskRecord>,
}

/// The plans under way, kept in [`CHAINS_FILE`], and the plans a panel
/// button's press asked the user about, in memory: a question left
/// unanswered at a close starts nothing.
#[derive(Debug)]
pub(crate) struct Chains {
    /// The plans, by id.
    ledger: Ledger<BTreeMap<String, Chain>>,
    /// The plans asked about from a press, by their question.
    asked: Mutex<BTreeMap<QuestionId, (ChainPlan, Press)>>,
    /// The steps starting now. Locked before the ledger wherever both
    /// are, so a task's end and its noting never pass each other.
    opening: Mutex<Opening>,
}

impl Chains {
    /// The plans of the project at `root`; none when the file is missing
    /// or can't be read.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            ledger: Ledger::new(root, CHAINS_FILE, "the plans of tasks in order"),
            asked: Mutex::default(),
            opening: Mutex::default(),
        }
    }

    /// Whether the file was there and couldn't be read.
    pub(crate) fn unread(&self) -> bool {
        self.ledger.unread()
    }

    /// Change what is kept with `change`, and keep it.
    fn change<T>(&self, change: impl FnOnce(&mut BTreeMap<String, Chain>) -> T) -> T {
        let mut held = self.ledger.lock();
        let changed = change(&mut held);
        self.ledger.save(&held);
        changed
    }

    /// Keep `chain`.
    pub(crate) fn put(&self, chain: Chain) {
        self.change(|held| held.insert(chain.id.clone(), chain));
    }

    /// The plan `id`.
    pub(crate) fn get(&self, id: &str) -> Option<Chain> {
        self.ledger.lock().get(id).cloned()
    }

    /// Every plan, by id.
    pub(crate) fn all(&self) -> Vec<Chain> {
        self.ledger.lock().values().cloned().collect()
    }

    /// Let the plan `id` go: it, as it stood.
    pub(crate) fn take(&self, id: &str) -> Option<Chain> {
        self.change(|held| held.remove(id))
    }

    /// The plan whose running step holds `task` at `state`.
    pub(crate) fn of_task(&self, task: &TaskId, state: StepState) -> Option<Chain> {
        let held = self.ledger.lock();
        let found = held.values().find(|chain| chain.holds(task, state));
        found.cloned()
    }

    /// The plan whose running step holds the ended `record`'s task as
    /// running. When none does and a step is starting, the end is kept for
    /// that step, which may be the one that started it.
    pub(crate) fn of_ended(&self, record: &TaskRecord) -> Option<Chain> {
        let mut opening = lock(&self.opening);
        let found = self.of_task(&record.id, StepState::Running);
        if found.is_none() && opening.steps > 0 {
            opening.missed.push(record.clone());
        }
        found
    }

    /// A step begins to start its tasks.
    pub(crate) fn open_step(&self) {
        lock(&self.opening).steps += 1;
    }

    /// A step has noted the tasks it started: the ends that found no plan
    /// meanwhile, to look at again.
    pub(crate) fn step_open(&self) -> Vec<TaskRecord> {
        let mut opening = lock(&self.opening);
        opening.steps -= 1;
        std::mem::take(&mut opening.missed)
    }

    /// Note that the running step of the plan `id` started `task`.
    pub(crate) fn started(&self, id: &str, task: StepTask) {
        let _opening = lock(&self.opening);
        self.change(|held| {
            if let Some(chain) = held.get_mut(id) {
                chain.steps[chain.at].tasks.push(task);
            }
        });
    }

    /// The task `from` of a running step goes on as `to`, a plan of an
    /// item's values or not (`plan`): whether any plan held it.
    pub(crate) fn follow_on(&self, from: &TaskId, to: &TaskId, plan: bool) -> bool {
        self.change(|held| {
            let mut moved = false;
            for chain in held.values_mut() {
                if let Some(task) = chain.task_mut(from, StepState::Running) {
                    task.task = to.clone();
                    task.plan = plan;
                    moved = true;
                }
            }
            moved
        })
    }

    /// Mark `task` of the plan `id`, standing at `from`, as `to`; when
    /// that lands its step, move the plan on. `None` when the plan doesn't
    /// hold it so.
    pub(crate) fn mark(
        &self,
        id: &str,
        task: &TaskId,
        (from, to): (StepState, StepState),
    ) -> Option<Marked> {
        self.change(|held| {
            let chain = held.get_mut(id)?;
            chain.task_mut(task, from)?.state = to;
            if !chain.steps[chain.at].landed() {
                return Some(Marked::Waiting);
            }
            chain.at += 1;
            if chain.at < chain.steps.len() {
                return Some(Marked::Next);
            }
            // Its last step landed: the plan is done.
            held.remove(id);
            Some(Marked::Done)
        })
    }

    /// Keep the plan `plan` a press of `press` asks about with `question`.
    pub(crate) fn ask(&self, question: &QuestionId, plan: ChainPlan, press: Press) {
        lock(&self.asked).insert(question.clone(), (plan, press));
    }

    /// Whether `question` asks about a press's plan.
    pub(crate) fn asks(&self, question: &QuestionId) -> bool {
        lock(&self.asked).contains_key(question)
    }

    /// Whether a question about a plan for the button `key` waits.
    pub(crate) fn asking(&self, key: &ActionKey) -> bool {
        let asked = lock(&self.asked);
        asked.values().any(|(_, press)| press.key == *key)
    }

    /// The plan `question` asked about, taken.
    pub(crate) fn answered(&self, question: &QuestionId) -> Option<(ChainPlan, Press)> {
        lock(&self.asked).remove(question)
    }
}

/// What a plan's call is told once its first step started: the steps that
/// wait, and that they start by themselves.
pub(crate) fn queued_words(steps: &[Step]) -> String {
    let lines: Vec<String> = steps
        .iter()
        .enumerate()
        .skip(1)
        .map(|(n, step)| format!("{}. {}", n + 1, step.label()))
        .collect();
    format!(
        "Queued, each starting by itself once the step before it has landed:\n{}\nWhen a step \
         fails or is stopped, the steps after it don't start, and you are told which. Never \
         dispatch a queued step yourself.",
        lines.join("\n")
    )
}

/// What a plan's call is told when its first step couldn't start whole:
/// the steps after it that were dropped.
pub(crate) fn dropped_words(steps: &[Step]) -> String {
    let lines: Vec<String> = steps
        .iter()
        .enumerate()
        .skip(1)
        .map(|(n, step)| format!("{}. {}", n + 1, step.label()))
        .collect();
    format!(
        "The plan's first step did not start whole, so the steps after it were dropped and \
         will not start:\n{}",
        lines.join("\n")
    )
}

impl Service {
    /// The plans under way.
    pub(crate) fn chains(&self) -> &Chains {
        &self.panels.chains
    }

    /// Show the plans under way, whole.
    pub(crate) fn show_chains(&self) {
        let views = self.chains().all().iter().map(Chain::view).collect();
        self.emit(Event::Chains(views));
    }

    /// Show the plans under way when there are any: for a shell that
    /// loads, which has none to forget.
    pub(crate) fn show_kept_chains(&self) {
        if !self.chains().all().is_empty() {
            self.show_chains();
        }
    }

    /// dispatch_specialist with `then`: every dispatch of every step is
    /// checked first, so nothing starts when one can't; the user is asked
    /// once where a dispatch of any step would be asked about; then the
    /// first step starts and the rest wait for it.
    pub(crate) fn dispatch_chain(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        asked: DispatchCall,
    ) -> Result<Option<String>, String> {
        let DispatchCall {
            args,
            targets,
            then,
        } = asked;
        if then.len() >= MAX_STEPS {
            return Err(TOO_MANY.to_owned());
        }
        let later = then.into_iter().map(|step| (step.args, step.targets));
        let mut steps = Vec::new();
        // What the steps so far make, which a later step may be made from.
        let mut made: Vec<Made> = Vec::new();
        for (args, targets) in std::iter::once((args, targets)).chain(later) {
            if args.specialist == polywright_agents::MEDIA_EDITOR_ID {
                return Err(NO_EDITOR.to_owned());
            }
            // What marks a task as a repair is PolyWright's own.
            let args = DispatchArgs {
                repairing: None,
                ..args
            };
            let n = steps.len() + 1;
            let refused =
                |why: String| format!("Step {n} can't run, so nothing was started: {why}");
            let all = each(DispatchCall {
                args,
                targets,
                then: Vec::new(),
            })
            .map_err(refused)?;
            let mut checked = Vec::new();
            for args in all {
                checked.push(self.runnable_after(id, args, &made).map_err(refused)?);
            }
            made.extend(checked.iter().filter_map(made_by));
            steps.push(checked);
        }
        let plan = ChainPlan { steps };
        if self.asks_before(&plan) {
            let question = chain_question(&plan);
            self.pose(id, call, question, Purpose::Chain(Box::new(plan)));
            return Ok(None);
        }
        match self.begin_chain(id, Some(call), plan, None) {
            (said, false) => Ok(Some(said)),
            (said, true) => Err(said),
        }
    }

    /// Whether the user is asked before `plan` starts: when a dispatch of
    /// any step of it would be.
    pub(crate) fn asks_before(&self, plan: &ChainPlan) -> bool {
        let preferences = self.preferences();
        plan.steps
            .iter()
            .flatten()
            .any(|args| policy::ask_before_dispatch(&preferences, self.spends(&args.specialist)))
    }

    /// Start the plan the user said yes to, and tell its call.
    pub(crate) fn chain_confirmed(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        plan: ChainPlan,
    ) {
        let (said, failed) = self.begin_chain(id, Some(call), plan, None);
        self.complete(id, call, said, failed);
    }

    /// Keep `plan` as a plan under way in `id`, for the Project Agent's
    /// `call` or a panel button's `press`, and start its first step: what
    /// its call is told, and whether the plan was dropped because that
    /// step did not start whole.
    pub(crate) fn begin_chain(
        self: &Arc<Self>,
        id: &ConversationId,
        call: Option<&str>,
        plan: ChainPlan,
        press: Option<Press>,
    ) -> (String, bool) {
        let chain = Chain {
            id: TaskId::generate().0.replacen("task", "chain", 1),
            conversation: id.clone(),
            call: call.map(str::to_owned),
            press,
            steps: plan.steps.into_iter().map(Step::new).collect(),
            at: 0,
        };
        // Kept before anything starts: a close in between loses no step.
        self.chains().put(chain.clone());
        let started = self.start_step(&chain);
        let mut said = started.lines.join("\n");
        let whole = started.whole;
        if whole {
            said.push('\n');
            said.push_str(&queued_words(&chain.steps));
            self.show_chains();
        } else {
            self.drop_chain(&chain.id);
            said.push('\n');
            said.push_str(&dropped_words(&chain.steps));
        }
        (said, !whole)
    }
}

#[cfg(test)]
mod tests;
