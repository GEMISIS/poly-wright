//! What Leviath's frames and run records mean for a PolyWright task.
//!
//! Pure: a [`Tracker`] turns frames and re-read records into [`TaskEvent`]s,
//! leaving out repeats, and says when the run needs re-reading or has ended.
//!
//! It also follows the runs below the task's run, its specialist's
//! sub-agents, in an [`AgentBook`]: the task's tree of agents. A spawn frame
//! whose parent is the task's run, or a run already in the tree, adds a run
//! below; status, stage, tool and completion frames move the runs in it;
//! and each re-read says which of them are still going, which mends
//! anything a dropped frame or a reconnect missed. The count of those still
//! going comes from the tree, and goes out as a [`TaskEvent::SubAgents`]
//! whenever it changes, and the tool calls, stage changes and spawns of the
//! whole tree as [`TaskEvent::Actions`]. The tree itself is the watcher's
//! to send ([`Tracker::agents`]).
//!
//! Whether the run takes messages is its current stage's say, so a stage
//! change asks for a re-read, and each re-read that finds it changed sends a
//! [`TaskEvent::Messages`].

use std::collections::BTreeSet;

use polywright_backend::{Interaction, InteractionKind, TaskEvent};
use polywright_core::TaskId;
use polywright_core::progress::{sentence, tool_phrase};
use polywright_core::provider_errors::without_sent_tags;
use polywright_core::task::{RunOutput, TaskResult, TaskStatus, ToolCall};
use serde_json::Value;

use crate::agent_reads::LastTool;
use crate::agents::{AgentBook, Fetched};
use crate::askers::Askers;

use crate::ops::{Ask, AskKind, Below, Frame, RunResult, RunState, RunStatus, WaitReason};

/// The arguments a tool approval is summarised by, in order of preference.
const SUMMARY_KEYS: [&str; 5] = ["command", "cmd", "path", "url", "query"];

/// A task's status for a run in `status`.
pub fn task_status(
    status: RunStatus,
    stage: Option<&str>,
    wait: Option<&WaitReason>,
    error: Option<&str>,
) -> TaskStatus {
    let stage = stage.filter(|s| !s.is_empty()).map(str::to_string);
    match status {
        RunStatus::Starting => TaskStatus::Starting,
        RunStatus::Running | RunStatus::Unknown => TaskStatus::Running { stage },
        RunStatus::WaitingInput => match wait {
            Some(wait) if wait.needs_a_person => TaskStatus::NeedsAttention {
                reason: wait_text(wait),
            },
            _ => TaskStatus::Running { stage },
        },
        RunStatus::Paused => TaskStatus::NeedsAttention {
            reason: "Paused in Leviath; resume it there with `lev resume`.".to_string(),
        },
        RunStatus::Complete | RunStatus::CompleteInteractive => TaskStatus::Succeeded,
        RunStatus::Error => TaskStatus::Failed {
            message: error.map_or_else(
                || "Leviath reported an error".to_string(),
                without_sent_tags,
            ),
        },
        RunStatus::Cancelled => TaskStatus::Cancelled,
    }
}

/// What a parked run is waiting for, in words.
fn wait_text(wait: &WaitReason) -> String {
    if let Some(remedy) = &wait.remedy {
        return remedy.clone();
    }
    match wait.reason.as_str() {
        "TOOL_APPROVAL" => "Waiting for approval to run a tool",
        "USER_PROMPT" => "Waiting for an answer",
        "NEEDS_SETUP" => "Leviath needs setting up before this can go on",
        _ => "Waiting for a person",
    }
    .to_string()
}

/// A question, as PolyWright shows it.
pub fn interaction(ask: &Ask) -> Interaction {
    let kind = match ask.kind {
        AskKind::MultipleChoice => InteractionKind::Choice,
        AskKind::Confirm => InteractionKind::Confirm,
        AskKind::ToolApproval => InteractionKind::ToolApproval,
        AskKind::FreeText | AskKind::EditText | AskKind::Unknown => InteractionKind::FreeText,
    };
    let tool = match (&ask.tool_call, &ask.tool_name) {
        (Some(call), _) => Some(tool_summary(&call.tool_name, &call.raw_arguments)),
        (None, name) => name.clone(),
    };
    let call = ask.tool_call.as_ref().map(|call| ToolCall {
        name: call.tool_name.clone(),
        arguments: tool_arguments(&call.raw_arguments),
    });
    Interaction {
        id: ask.id.clone(),
        kind,
        prompt: ask.prompt.clone(),
        options: ask.options.clone(),
        tool,
        call,
        answer_options: ask.answer_options.clone(),
    }
}

/// The text of a tool call's `arguments` as they are, nothing cut and its
/// line breaks kept: the one argument [`SUMMARY_KEYS`] prefers, or all of
/// them as JSON.
pub fn tool_arguments(arguments: &Value) -> String {
    let named = arguments
        .as_object()
        .and_then(|map| SUMMARY_KEYS.iter().find_map(|key| map.get(*key)?.as_str()));
    match (named, arguments) {
        (Some(detail), _) => detail.to_string(),
        (None, Value::Null) => String::new(),
        (None, Value::String(text)) => text.clone(),
        (None, other) => other.to_string(),
    }
}

/// A tool call in one line, such as `bash: npm install left-pad`.
pub fn tool_summary(tool: &str, arguments: &Value) -> String {
    let detail = tool_arguments(arguments);
    let detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    match detail.is_empty() {
        true => tool.to_string(),
        false => cap(&format!("{tool}: {detail}"), 200),
    }
}

/// The tools that only read the project, for which a path that isn't there
/// is an answer rather than a failure.
const READS: [&str; 4] = ["read_file", "read_files", "list_dir", "search_files"];

/// What the OS says of a path that isn't there, on each platform.
const NOT_THERE: [&str; 4] = [
    "No such file or directory",
    "(os error 2)",
    "(os error 3)",
    "cannot find the",
];

/// The path a reading `tool` looked for and found missing, as `summary`
/// (its result) names it in quotes, or "a path it looked for" when it
/// names none; `None` when the tool doesn't only read, or failed another
/// way. An agent looking for what may not exist yet (a fresh project's
/// panels folder) is exploring, not failing.
fn missing(tool: &str, summary: &str) -> Option<String> {
    let reads = READS.contains(&tool.trim().to_ascii_lowercase().as_str());
    if !reads || !NOT_THERE.iter().any(|said| summary.contains(said)) {
        return None;
    }
    let quoted = summary
        .split(['\'', '"', '`'])
        .nth(1)
        .filter(|path| !path.trim().is_empty());
    Some(quoted.unwrap_or("a path it looked for").to_string())
}

/// `text`, cut to `max` characters with `...` when it is longer.
pub fn cap(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", text.get(..end).unwrap_or(text)),
        None => text.to_string(),
    }
}

/// What a finished run produced. The changed files are left for PolyWright
/// to read from git. Its outputs are the files its answer handed back, then
/// each part its media stages made that the answer did not name: a report
/// stage's answer is text, and what the model before it made is still the
/// run's to hand back.
pub fn task_result(result: &RunResult) -> TaskResult {
    let summary = match (&result.final_output, &result.error) {
        (Some(output), _) => output.content.clone(),
        (None, Some(error)) => without_sent_tags(error),
        (None, None) => String::new(),
    };
    TaskResult {
        summary,
        changed_files: Vec::new(),
        notes: Vec::new(),
        artifacts: result
            .artifacts
            .results
            .iter()
            .map(|artifact| artifact.path.clone())
            .collect(),
        outputs: result
            .artifacts
            .results
            .iter()
            .map(|artifact| RunOutput {
                name: artifact.name.clone(),
                path: artifact.path.clone(),
                mime: artifact.mime_type.clone(),
                sha256: artifact.sha256.clone(),
                size: artifact.size,
                part: false,
            })
            .chain(made(result))
            .collect(),
        cost_micros: spent(result),
        priced_micros: priced(result),
        areas: Vec::new(),
        report: None,
    }
}

/// What `result`'s run cost, with every run below it (a fan-out's workers,
/// a specialist's sub-agents), in millionths of a dollar: its tree's
/// cost, or its own when the answer has no tree; `None` when some call
/// went unpriced.
fn spent(result: &RunResult) -> Option<u64> {
    tree_cost(result).cost_usd.as_deref().and_then(cost_micros)
}

/// What `result`'s priced calls cost, with every run below it, in
/// millionths of a dollar: kept so a run some of whose calls went unpriced
/// still says what the rest cost.
fn priced(result: &RunResult) -> u64 {
    let priced = tree_cost(result).cost_priced_usd.as_deref();
    priced.and_then(cost_micros).unwrap_or(0)
}

/// The cost of `result`'s tree, or its own when the answer has no tree.
fn tree_cost(result: &RunResult) -> &crate::ops::Cost {
    result.tree.as_ref().map_or(&result.cost, |tree| &tree.cost)
}

/// The parts `result`'s media stages made that its answer did not hand
/// back, each once, named as its context names it (else by its hash).
fn made(result: &RunResult) -> impl Iterator<Item = RunOutput> + '_ {
    let mut seen: BTreeSet<&str> = result
        .artifacts
        .results
        .iter()
        .filter_map(|artifact| artifact.sha256.as_deref())
        .collect();
    let parts = result.made.results.iter();
    let new = parts.filter(move |part| seen.insert(part.sha256.as_str()));
    new.map(|part| {
        let name = part.name.clone().unwrap_or_else(|| part.sha256.clone());
        RunOutput {
            path: name.clone(),
            name,
            mime: part.mime_type.clone(),
            sha256: Some(part.sha256.clone()),
            size: part.size,
            part: true,
        }
    })
}

/// Millionths of a dollar from a decimal string such as `0.25`.
pub fn cost_micros(usd: &str) -> Option<u64> {
    let dollars: f64 = usd.trim().parse().ok()?;
    (dollars.is_finite() && dollars >= 0.0).then(|| (dollars * 1_000_000.0).round() as u64)
}

/// What to do after a frame or a re-read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Keep listening.
    Continue,
    /// Something may have been missed: read the run again.
    Reread,
    /// It ended: read its result and finish.
    Complete,
}

/// The run a frame is about, for the frames that are about one.
fn frame_run(frame: &Frame) -> Option<&str> {
    match frame {
        Frame::RunSpawnedEvent { run_id, .. }
        | Frame::RunStatusChangedEvent { run_id, .. }
        | Frame::StageTransitionedEvent { run_id, .. }
        | Frame::ToolCallStartedEvent { run_id, .. }
        | Frame::ToolCallFinishedEvent { run_id, .. }
        | Frame::InteractionOpenedEvent { run_id, .. }
        | Frame::InteractionSettledEvent { run_id, .. }
        | Frame::RunCompletedEvent { run_id, .. } => Some(run_id),
        _ => None,
    }
}

/// What a moving task says while its event stream is lost and its run is
/// only read on a timer.
pub const STREAM_LOST: &str = "Lost the event stream; still checking every few seconds";

/// One task's run, as PolyWright has reported it so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracker {
    task: TaskId,
    run_id: String,
    last: Option<TaskStatus>,
    asked: BTreeSet<String>,
    stream_lost: bool,
    /// The stage a frame of the task's run named since its last read:
    /// Leviath sends a frame before its step reaches the run's file, so the
    /// read just after a stage change can still name the stage before it,
    /// and would report it again ("plan, discover, plan"). It stands in for
    /// that one read's stage; any later read, and any read after a
    /// reconnect, is newer and wins.
    framed: Option<String>,
    /// The task's run and every run known to be below it.
    book: AgentBook,
    /// The sub-agent count reported last.
    reported: u32,
    /// Whether the run took messages when last read; `None` until it says.
    accepts: Option<bool>,
    /// The argument names of the task's own run's last `submit_output`
    /// call, until its result says whether it was refused.
    submitted: Vec<String>,
    /// The run below the task's that asked each open question its
    /// sub-agents asked: an answer goes to that run.
    askers: Askers,
    /// The reported questions since settled, each reported once.
    closed: BTreeSet<String>,
}

/// The tool whose refusals are reported.
const SUBMIT: &str = "submit_output";

impl Tracker {
    /// A tracker for `task`, running as `run_id`.
    pub fn new(task: TaskId, run_id: String) -> Self {
        Self {
            task,
            book: AgentBook::new(&run_id),
            run_id,
            last: None,
            asked: BTreeSet::new(),
            stream_lost: false,
            framed: None,
            reported: 0,
            accepts: None,
            submitted: Vec::new(),
            askers: Askers::default(),
            closed: BTreeSet::new(),
        }
    }

    /// The run below the task's that asked each open question, shared:
    /// what the backend answers by.
    pub fn askers(&self) -> Askers {
        self.askers.clone()
    }

    /// A subscription opened again: frames may have been missed, so the
    /// next read's stage is newer than any frame's.
    pub fn reconnected(&mut self) {
        self.framed = None;
    }

    /// The task.
    pub fn task(&self) -> &TaskId {
        &self.task
    }

    /// The run's id.
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Say whether the event stream is lost. While it is, a run that is
    /// starting or running reads as needing attention ([`STREAM_LOST`]); a
    /// run parked on a person keeps its own reason.
    pub fn set_stream_lost(&mut self, lost: bool) {
        self.stream_lost = lost;
        if lost {
            self.framed = None;
        }
    }

    /// Report `status`, unless it is the one reported last.
    pub fn status(&mut self, status: TaskStatus, out: &mut Vec<TaskEvent>) {
        if self.last.as_ref() == Some(&status) {
            return;
        }
        self.last = Some(status.clone());
        out.push(TaskEvent::Status {
            task: self.task.clone(),
            status,
        });
    }

    /// Report `ask`, unless it was reported already.
    fn ask(&mut self, ask: &Ask, out: &mut Vec<TaskEvent>) {
        if self.asked.insert(ask.id.clone()) {
            out.push(TaskEvent::NeedsInput {
                task: self.task.clone(),
                interaction: interaction(ask),
            });
        }
    }

    /// Report `ask`, asked by `run` below the task's run, unless it was
    /// reported already: as the task's own, so it never waits unseen, its
    /// prompt naming the sub-agent that asked, and its run noted so the
    /// answer reaches it.
    fn sub_ask(&mut self, run: &str, ask: &Ask, out: &mut Vec<TaskEvent>) {
        if self.closed.contains(&ask.id) {
            return;
        }
        let who = self.book.label(run).unwrap_or(run).to_string();
        self.askers.insert(&ask.id, run);
        let prompt = format!("Sub-agent {who} asks: {}", ask.prompt);
        self.ask(
            &Ask {
                prompt,
                ..ask.clone()
            },
            out,
        );
    }

    /// Report that question `id` is settled, if it was reported.
    fn settled(&mut self, id: &str, out: &mut Vec<TaskEvent>) {
        if self.asked.contains(id) && self.closed.insert(id.to_string()) {
            self.askers.remove(id);
            out.push(TaskEvent::InputSettled {
                task: self.task.clone(),
                interaction: id.to_string(),
            });
        }
    }

    /// Report an activity.
    fn activity(&self, detail: String, out: &mut Vec<TaskEvent>) {
        out.push(TaskEvent::Activity {
            task: self.task.clone(),
            detail,
        });
    }

    /// Report `count` actions.
    fn acted(&self, count: u32, out: &mut Vec<TaskEvent>) {
        out.push(TaskEvent::Actions {
            task: self.task.clone(),
            count,
        });
    }

    /// The task's tree of agents.
    pub fn agents(&mut self) -> &mut AgentBook {
        &mut self.book
    }

    /// Take in the tools the task's runs called last, as their journals
    /// said after frames were lost. One the task's own run is in still is
    /// what the task is doing, and is reported as its tool.
    pub fn last_tools(&mut self, found: &[LastTool], out: &mut Vec<TaskEvent>) {
        let unknown = self.book.toolless();
        for last in found {
            self.book.last_tool(&last.run, &last.tool);
            if unknown.contains(&last.run) && last.running && last.run == self.run_id {
                out.push(TaskEvent::Tool {
                    task: self.task.clone(),
                    tool: last.tool.clone(),
                });
            }
        }
    }

    /// Take in the task's tree as [`crate::agents::fetch`] read it.
    pub fn fetched(&mut self, fetched: &Fetched, out: &mut Vec<TaskEvent>) {
        self.book.fetched(fetched);
        self.count(out);
    }

    /// Report how many runs below the task's are going, unless that is the
    /// number reported last.
    fn count(&mut self, out: &mut Vec<TaskEvent>) {
        let running = self.book.running_below();
        if running != self.reported {
            self.reported = running;
            out.push(TaskEvent::SubAgents {
                task: self.task.clone(),
                running,
            });
        }
    }

    /// Take in a frame about `run`, which is not the task's own run: one of
    /// its sub-agents, or a run that has nothing to do with the task.
    fn descendant(&mut self, run: &str, frame: &Frame, out: &mut Vec<TaskEvent>) {
        match frame {
            Frame::RunSpawnedEvent {
                parent_id: Some(parent),
                blueprint_name,
                at,
                run: spec,
                ..
            } if self.book.contains(parent) => {
                self.book
                    .spawned(run, parent, blueprint_name, *at, spec.as_ref());
                self.count(out);
                self.acted(1, out);
            }
            _ if !self.book.contains(run) => {}
            Frame::RunStatusChangedEvent {
                status,
                stage,
                wait_reason,
                title,
                ..
            } => {
                let wait = wait_reason.as_ref();
                self.book
                    .status(run, *status, stage, wait, title.as_deref());
                if status.is_terminal() {
                    self.book.completed(run, *status, None, None);
                }
                self.count(out);
            }
            Frame::RunCompletedEvent {
                status, error, at, ..
            } => {
                self.book.completed(run, *status, error.as_deref(), *at);
                self.count(out);
            }
            Frame::StageTransitionedEvent { to, .. } => {
                self.book.stage(run, to);
                self.acted(1, out);
            }
            Frame::ToolCallStartedEvent { tool, .. } => {
                self.book.tool(run, tool);
                self.acted(1, out);
            }
            // A worker parked on a person (a tool approval, a question)
            // waits on the task's user just as the task's own run does.
            Frame::InteractionOpenedEvent {
                interaction: Some(ask),
                ..
            } => self.sub_ask(run, ask, out),
            Frame::InteractionSettledEvent { settled, .. } => {
                self.settled(&settled.id, out);
            }
            // A question this build cannot read, or a frame that says
            // nothing about the tree: a worker's status frames still move
            // its row.
            _ => {}
        }
    }

    /// Take in the runs below the task's still going, as a re-read listed
    /// them.
    fn listed(&mut self, below: &Below, out: &mut Vec<TaskEvent>) {
        self.book.listed(below);
        self.count(out);
        // A sub-agent's request no frame told of: polling, frames lost, a
        // watcher started again, a spawn frame missed.
        for run in &below.results {
            if let Some(ask) = &run.open_interaction {
                self.sub_ask(&run.id, ask, out);
            }
        }
    }

    /// Take in one frame.
    pub fn frame(&mut self, frame: &Frame, out: &mut Vec<TaskEvent>) -> Next {
        if let Some(run) = frame_run(frame).filter(|run| *run != self.run_id) {
            self.descendant(run, frame, out);
            return Next::Continue;
        }
        match frame {
            Frame::RunStatusChangedEvent {
                status,
                stage,
                wait_reason,
                title,
                ..
            } => match status.is_terminal() {
                true => Next::Complete,
                false => {
                    self.framed = Some(stage.clone()).filter(|stage| !stage.is_empty());
                    let (run, wait) = (self.run_id.clone(), wait_reason.as_ref());
                    self.book
                        .status(&run, *status, stage, wait, title.as_deref());
                    let status = task_status(*status, Some(stage), wait, None);
                    self.status(status, out);
                    Next::Continue
                }
            },
            // A new stage may take messages where the last did not: read
            // the run for it.
            Frame::StageTransitionedEvent { to, .. } => {
                let run = self.run_id.clone();
                self.book.stage(&run, to);
                self.framed = Some(to.clone()).filter(|to| !to.is_empty());
                let stage = Some(to.clone()).filter(|s| !s.is_empty());
                self.status(TaskStatus::Running { stage }, out);
                self.acted(1, out);
                Next::Reread
            }
            Frame::ToolCallStartedEvent {
                tool, arguments, ..
            } => {
                let run = self.run_id.clone();
                self.book.tool(&run, tool);
                if tool == SUBMIT {
                    self.submitted = arguments
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(key, _)| key.clone())
                        .collect();
                }
                out.push(TaskEvent::Tool {
                    task: self.task.clone(),
                    tool: tool.clone(),
                });
                self.acted(1, out);
                Next::Continue
            }
            Frame::ToolCallFinishedEvent {
                tool, ok, summary, ..
            } => {
                if !ok && tool == SUBMIT {
                    out.push(TaskEvent::SubmissionRefused {
                        task: self.task.clone(),
                        keys: std::mem::take(&mut self.submitted),
                    });
                }
                if !ok {
                    let doing = sentence(tool_phrase(tool));
                    let said = match missing(tool, summary) {
                        Some(path) => format!("{doing}: {path} isn't there yet"),
                        None => format!("{doing} failed: {summary}"),
                    };
                    self.activity(cap(&said, 200), out);
                }
                Next::Continue
            }
            Frame::InteractionOpenedEvent {
                interaction: Some(ask),
                ..
            } => {
                self.ask(ask, out);
                Next::Continue
            }
            Frame::InteractionSettledEvent { settled, .. } => {
                self.settled(&settled.id, out);
                Next::Continue
            }
            Frame::InteractionOpenedEvent {
                interaction: None, ..
            } => Next::Reread,
            // Frames may have been missed: the next read says the stage.
            Frame::DaemonLinkChangedEvent { .. } | Frame::EventsDroppedEvent { .. } => {
                self.framed = None;
                Next::Reread
            }
            Frame::RunCompletedEvent { .. } => Next::Complete,
            // The task's own spawn says nothing its status frames do not.
            Frame::RunSpawnedEvent { .. }
            | Frame::SubscriptionOpenedEvent { .. }
            | Frame::Other => Next::Continue,
        }
    }

    /// Take in the run as it was just read, with the runs below it still
    /// going when the read listed them.
    pub fn snapshot(
        &mut self,
        run: &RunState,
        below: Option<&Below>,
        out: &mut Vec<TaskEvent>,
    ) -> Next {
        self.book.root_read(run);
        if run.status.is_terminal() {
            return Next::Complete;
        }
        let read = run.current_stage.as_ref().map(|stage| stage.name.as_str());
        let framed = self.framed.take();
        let stage = framed.as_deref().or(read);
        let status = task_status(
            run.status,
            stage,
            run.wait_reason.as_ref(),
            run.error.as_deref(),
        );
        let status = match (self.stream_lost, status) {
            (true, TaskStatus::Starting | TaskStatus::Running { .. }) => {
                TaskStatus::NeedsAttention {
                    reason: STREAM_LOST.to_string(),
                }
            }
            (_, status) => status,
        };
        self.status(status, out);
        if run.accepts_messages != self.accepts {
            self.accepts = run.accepts_messages;
            out.push(TaskEvent::Messages {
                task: self.task.clone(),
                accepts: run.accepts_messages,
            });
        }
        if let Some(ask) = &run.open_interaction {
            self.ask(ask, out);
        }
        if let Some(below) = below {
            self.listed(below, out);
        }
        Next::Continue
    }

    /// The last event: how the run ended and what it produced. The task's
    /// own run ends in its tree too.
    pub fn finished(&mut self, result: &RunResult) -> TaskEvent {
        let (run, error) = (self.run_id.clone(), result.error.as_deref());
        self.book.completed(&run, result.status, error, None);
        TaskEvent::Finished {
            task: self.task.clone(),
            status: task_status(result.status, None, None, result.error.as_deref()),
            result: Some(task_result(result)),
        }
    }

    /// The last event for a run Leviath no longer has.
    pub fn vanished(&self) -> TaskEvent {
        TaskEvent::Finished {
            task: self.task.clone(),
            status: TaskStatus::Failed {
                message: format!("Leviath no longer has run {}", self.run_id),
            },
            result: None,
        }
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
