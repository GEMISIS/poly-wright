//! Specialist tasks: their records, the input they wait for, their diffs,
//! what landed (History), and the actions the user has asked for.

use std::collections::{BTreeMap, BTreeSet};

use polywright_audio::Cue;
use polywright_core::TaskId;
use polywright_core::decision::Door;
use polywright_core::landing::LandRecord;
use polywright_core::progress::Doing;
use polywright_core::task::TaskRecord;
use polywright_core::{AnswerChoice, MessageDelivery, TaskStatus};

use super::task_agents::TaskAgents;
use crate::detail::AgentView;
use crate::diff::{self, DiffLine};

/// A specialist's request for the user, such as a tool approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NeedsInput {
    /// The backend's id for the request.
    pub(crate) interaction: String,
    /// What it asks.
    pub(crate) prompt: String,
    /// How reversible saying yes is.
    pub(crate) door: Door,
    /// The answers it offers, by word, in the backend's order, such as
    /// `allow-stage` for the rest of this step.
    pub(crate) options: Vec<AnswerChoice>,
}

impl NeedsInput {
    /// Whether it offers the answer with word `id`.
    pub(crate) fn offers(&self, id: &str) -> bool {
        self.options.iter().any(|option| option.id == id)
    }
}

/// A panel designer task's panels as they are built.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PanelsProgress {
    /// How many panels it planned; 0 when that is not known.
    pub(crate) planned: usize,
    /// How many are built.
    pub(crate) built: usize,
    /// How many could not be built or used.
    pub(crate) failed: usize,
    /// The panels in the project so far, as their id and title.
    pub(crate) landed: Vec<(String, String)>,
    /// Whether the user asked for them in this session.
    pub(crate) asked: bool,
}

impl PanelsProgress {
    /// How many planned panels are still to come.
    pub(crate) fn left(&self) -> usize {
        self.planned.saturating_sub(self.built + self.failed)
    }

    /// "2 of 4 panels left", while some are.
    pub(crate) fn countdown(&self) -> Option<String> {
        let left = self.left();
        (left > 0).then(|| format!("{left} of {} panels left", self.planned))
    }
}

/// Where a message to a running task is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MessageState {
    /// Sent, and not answered yet.
    Sending,
    /// The worker says what became of it.
    Done(MessageDelivery),
    /// It could not be sent: the refusal beside it says why.
    NotSent,
}

/// A message the user or the Project Agent sent to a running task, such as
/// "use port 3000 instead".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SentMessage {
    /// What it said.
    pub(crate) text: String,
    /// Where it is.
    pub(crate) state: MessageState,
}

/// What the user asked to do with a finished task's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskAction {
    /// Undo its landing.
    Undo,
    /// Land what it did, after all.
    Land,
    /// Settle one of its conflicts.
    Resolve,
}

/// Where a task's diff is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DiffState {
    /// Asked for.
    Loading,
    /// Read, and split into lines.
    Loaded(Vec<DiffLine>),
    /// It could not be read, for this reason.
    Failed(String),
}

/// What the shell knows about tasks.
#[derive(Debug, Default)]
pub(crate) struct Tasks {
    /// Every task record, in the order the worker reported them.
    pub(crate) records: Vec<TaskRecord>,
    /// Whether the records were asked for and have not arrived.
    pub(crate) loading: bool,
    /// Requests for the user, by task.
    pub(crate) needs_input: BTreeMap<TaskId, NeedsInput>,
    /// Tasks whose request the user answered, until the worker moves on.
    pub(crate) answering: BTreeSet<TaskId>,
    /// Tasks the user asked to cancel.
    pub(crate) cancelling: BTreeSet<TaskId>,
    /// Undo, Land or a conflict's choice sent, until the record changes or
    /// a notice says why not.
    pub(crate) acting: BTreeMap<TaskId, TaskAction>,
    /// Every landed task, newest first, as the worker last listed them.
    pub(crate) history: Vec<LandRecord>,
    /// Whether the history was asked for and has not arrived.
    pub(crate) history_loading: bool,
    /// Diffs, by task.
    pub(crate) diffs: BTreeMap<TaskId, DiffState>,
    /// Why the last command about a task was refused, until the user sends
    /// another about it.
    pub(crate) refusals: BTreeMap<TaskId, String>,
    /// Whether a request the shell had not seen arrived since it last
    /// looked, so the window can come forward once for it.
    pub(crate) arrived: bool,
    /// What each running task's agent is doing now, by stage and tool.
    pub(crate) doing: BTreeMap<TaskId, Doing>,
    /// Each panel designer task's panels as they are built, by task.
    pub(crate) panels: BTreeMap<TaskId, PanelsProgress>,
    /// The messages sent to each task, oldest first.
    pub(crate) messages: BTreeMap<TaskId, Vec<SentMessage>>,
    /// Running tasks whose current step does not take messages.
    pub(crate) closed: BTreeSet<TaskId>,
    /// Each task's agents, and what their opened rows read.
    pub(crate) agents: TaskAgents,
}

impl Tasks {
    /// What the tasks the shell knows cost altogether, in millionths of a
    /// dollar; `None` until one has said.
    pub(crate) fn spent(&self) -> Option<u64> {
        let costs: Vec<u64> = self
            .records
            .iter()
            .filter_map(|record| record.result.as_ref()?.cost_micros)
            .collect();
        (!costs.is_empty()).then(|| costs.iter().sum())
    }

    /// The record of `task`, if the shell has it.
    pub(crate) fn get(&self, task: &TaskId) -> Option<&TaskRecord> {
        self.records.iter().find(|record| &record.id == task)
    }

    /// How `task`'s panels stand: returns the ids of the panels that landed
    /// since the last news.
    pub(crate) fn panels_building(
        &mut self,
        task: TaskId,
        progress: PanelsProgress,
    ) -> Vec<String> {
        let known = self.panels.get(&task);
        let before: BTreeSet<&str> = known
            .iter()
            .flat_map(|known| known.landed.iter().map(|(id, _)| id.as_str()))
            .collect();
        let new: Vec<String> = progress
            .landed
            .iter()
            .map(|(id, _)| id.clone())
            .filter(|id| !before.contains(id.as_str()))
            .collect();
        self.panels.insert(task, progress);
        new
    }

    /// Every record arrived at once.
    pub(crate) fn loaded(&mut self, records: Vec<TaskRecord>) {
        self.records = records;
        self.loading = false;
    }

    /// A record changed. Returns the cue the change deserves: Done when a
    /// task succeeds, Error when one fails.
    pub(crate) fn updated(&mut self, record: TaskRecord) -> Option<Cue> {
        let index = self.records.iter().position(|old| old.id == record.id);
        let old = index.and_then(|index| self.records.get(index));
        let cue = change_cue(old, &record);
        // Undo, Land and a conflict's choice answer by changing where the
        // task's changes stand.
        let settled = old.is_some_and(|old| {
            old.disposition != record.disposition || old.landing != record.landing
        });
        let id = record.id.clone();
        if !matches!(record.status, TaskStatus::NeedsAttention { .. }) {
            self.needs_input.remove(&id);
            self.answering.remove(&id);
        }
        if record.status.is_terminal() {
            self.cancelling.remove(&id);
            self.doing.remove(&id);
        }
        if settled {
            self.acting.remove(&id);
        }
        match index {
            Some(index) => self.records[index] = record,
            None => self.records.push(record),
        }
        cue
    }

    /// A specialist asked the user something. A request the shell had not
    /// seen is marked as arrived.
    pub(crate) fn needs(&mut self, task: TaskId, request: NeedsInput) {
        self.answering.remove(&task);
        let known = self
            .needs_input
            .get(&task)
            .is_some_and(|old| old.interaction == request.interaction);
        self.arrived |= !known;
        self.needs_input.insert(task, request);
    }

    /// What a running task's agent is doing now.
    pub(crate) fn doing_now(&mut self, task: TaskId, doing: Doing) {
        self.doing.insert(task, doing);
    }

    /// What a running task is doing, worded for `view`: what its agent does
    /// now, or else `stage`, the one its record names. A stage in words
    /// (PolyWright's own, such as "Planned: waiting for the starting setup
    /// to land") is said as it is.
    pub(crate) fn running_words(
        &self,
        task: &TaskId,
        stage: Option<&String>,
        view: AgentView,
    ) -> Option<String> {
        if let Some(said) = stage.filter(|stage| stage.contains(' ')) {
            return crate::doing::detail_words(view, Some(said), None);
        }
        let doing = self.doing.get(task).cloned().unwrap_or(Doing {
            stage: stage.cloned(),
            tool: None,
        });
        crate::doing::detail_words(view, None, Some(&doing))
    }

    /// Whether a new request arrived since the last call.
    pub(crate) fn take_arrived(&mut self) -> bool {
        std::mem::take(&mut self.arrived)
    }

    /// The landing history arrived.
    pub(crate) fn landed(&mut self, history: Vec<LandRecord>) {
        self.history = history;
        self.history_loading = false;
    }

    /// The landing record of `task`, if it landed.
    pub(crate) fn landing(&self, task: &TaskId) -> Option<&LandRecord> {
        self.history.iter().find(|record| &record.task == task)
    }

    /// The user sent `text` to `task`.
    pub(crate) fn sending(&mut self, task: &TaskId, text: &str) {
        self.messages
            .entry(task.clone())
            .or_default()
            .push(SentMessage {
                text: text.to_string(),
                state: MessageState::Sending,
            });
    }

    /// A message to `task` got an answer: the user's, sent with the same
    /// words and not answered yet, or one the Project Agent sent.
    pub(crate) fn messaged(&mut self, task: TaskId, text: String, delivery: MessageDelivery) {
        let list = self.messages.entry(task).or_default();
        let state = MessageState::Done(delivery);
        let waiting = list
            .iter_mut()
            .find(|sent| sent.text == text && sent.state == MessageState::Sending);
        match waiting {
            Some(sent) => sent.state = state,
            None => list.push(SentMessage { text, state }),
        }
    }

    /// Whether `task` takes messages now; `None` is not known, which is not
    /// a no.
    pub(crate) fn takes_messages(&mut self, task: TaskId, accepts: Option<bool>) {
        match accepts {
            Some(false) => self.closed.insert(task),
            _ => self.closed.remove(&task),
        };
    }

    /// Whether `task` may be told something: unless its step said no.
    pub(crate) fn takes(&self, task: &TaskId) -> bool {
        !self.closed.contains(task)
    }

    /// Mark `task`'s messages still being sent as not sent.
    fn unsent(&mut self, task: &TaskId) {
        let sending = self.messages.get_mut(task).into_iter().flatten();
        for sent in sending.filter(|sent| sent.state == MessageState::Sending) {
            sent.state = MessageState::NotSent;
        }
    }

    /// A diff arrived, or the reason it could not be read.
    pub(crate) fn diff(&mut self, task: TaskId, diff: Result<String, String>) {
        let state = match diff {
            Ok(text) => DiffState::Loaded(diff::parse(&text)),
            Err(message) => DiffState::Failed(message),
        };
        self.diffs.insert(task, state);
    }

    /// A command about `task` was refused. The event does not say which, so
    /// everything the task waited on is settled: an answer, a cancel,
    /// an undo, a landing or a conflict's choice, and a diff, which shows
    /// the reason in its place.
    pub(crate) fn refused(&mut self, task: TaskId, message: String) {
        self.unsent(&task);
        self.answering.remove(&task);
        self.cancelling.remove(&task);
        self.acting.remove(&task);
        self.agents.refused(&task);
        if self.diffs.get(&task) == Some(&DiffState::Loading) {
            self.diffs
                .insert(task.clone(), DiffState::Failed(message.clone()));
        }
        self.refusals.insert(task, message);
    }

    /// The refusal History shows for `task` beside its actions:
    /// none when the diff pane already says it.
    pub(crate) fn action_refusal(&self, task: &TaskId) -> Option<&str> {
        let message = self.refusals.get(task)?;
        let in_diff = matches!(
            self.diffs.get(task),
            Some(DiffState::Failed(shown)) if shown == message
        );
        (!in_diff).then_some(message.as_str())
    }

    /// A notice arrived. Undo, Land and a conflict's choice answer only by
    /// changing the record, so a notice in their place says why they could
    /// not.
    pub(crate) fn notice(&mut self) {
        self.acting.clear();
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        let tasks: Vec<TaskId> = self.messages.keys().cloned().collect();
        for task in &tasks {
            self.unsent(task);
        }
        self.loading = false;
        self.history_loading = false;
        self.answering.clear();
        self.cancelling.clear();
        self.acting.clear();
        self.diffs
            .retain(|_, state| !matches!(state, DiffState::Loading));
    }
}

/// The cue a change from `old` to `new` deserves, if any: Done when the
/// task succeeds, Error when it fails. Its landing, undoing it, and its
/// conflicts settling are silent.
pub(crate) fn change_cue(old: Option<&TaskRecord>, new: &TaskRecord) -> Option<Cue> {
    match old {
        Some(old) if old.status == new.status => None,
        _ => match new.status {
            TaskStatus::Succeeded => Some(Cue::Done),
            TaskStatus::Failed { .. } => Some(Cue::Error),
            _ => None,
        },
    }
}

/// A specialist's request as the task card shows it: what it asks, the
/// options it offers, and what Approve chooses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ask {
    /// The request in words, without its list of options.
    pub(crate) text: String,
    /// The options offered, if any.
    pub(crate) options: Vec<String>,
    /// What Approve chooses, when the request says or offers options.
    pub(crate) approve: Option<String>,
}

/// Read a specialist's request out of the prompt the worker sends.
///
/// The worker writes the options into the prompt, on a line `Options: a, b`
/// or as `- a` lines after an `Options:` line, and says what Approve does on
/// a line starting `Approve`, quoting the choice: `Approve chooses "a".`
/// Approve picks the first option when no line says otherwise. A prompt
/// without these lines is shown as it is, with a plain Approve.
pub(crate) fn ask(prompt: &str) -> Ask {
    let mut text = Vec::new();
    let mut options = Vec::new();
    let mut listing = false;
    let mut approve = None;
    for line in prompt.lines() {
        let trimmed = line.trim();
        if let Some(inline) = trimmed.strip_prefix("Options:") {
            listing = true;
            options.extend(
                inline
                    .split(',')
                    .map(str::trim)
                    .filter(|option| !option.is_empty())
                    .map(str::to_string),
            );
            continue;
        }
        match bullet(trimmed).filter(|_| listing) {
            Some(option) => {
                options.push(option.to_string());
                continue;
            }
            None => listing = false,
        }
        if approve.is_none() && trimmed.starts_with("Approve") {
            approve = quoted(trimmed);
        }
        text.push(line);
    }
    let approve = approve.or_else(|| options.first().cloned());
    Ask {
        text: text.join("\n").trim().to_string(),
        options,
        approve,
    }
}

/// The text of a `- item` or `* item` line.
fn bullet(line: &str) -> Option<&str> {
    ["- ", "* "]
        .iter()
        .find_map(|marker| line.strip_prefix(marker))
        .map(str::trim)
}

/// The first double-quoted text in `line`, if it has any.
fn quoted(line: &str) -> Option<String> {
    let mut parts = line.split('"');
    parts.next();
    let inside = parts.next()?;
    parts.next()?;
    (!inside.is_empty()).then(|| inside.to_string())
}

#[cfg(test)]
mod tests;
