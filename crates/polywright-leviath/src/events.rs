//! What Leviath's frames and run records mean for a PolyWright task.
//!
//! Pure: a [`Tracker`] turns frames and re-read records into [`TaskEvent`]s,
//! leaving out repeats, and says when the run needs re-reading or has ended.

use std::collections::BTreeSet;

use polywright_backend::{Interaction, InteractionKind, TaskEvent};
use polywright_core::TaskId;
use polywright_core::task::{TaskResult, TaskStatus};
use serde_json::Value;

use crate::ops::{Ask, AskKind, Frame, RunResult, RunState, RunStatus, WaitReason};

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
            message: error.unwrap_or("Leviath reported an error").to_string(),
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
    Interaction {
        id: ask.id.clone(),
        kind,
        prompt: ask.prompt.clone(),
        options: ask.options.clone(),
        tool,
    }
}

/// A tool call in one line, such as `bash: npm install left-pad`.
pub fn tool_summary(tool: &str, arguments: &Value) -> String {
    let named = arguments
        .as_object()
        .and_then(|map| SUMMARY_KEYS.iter().find_map(|key| map.get(*key)?.as_str()));
    let detail = match (named, arguments) {
        (Some(detail), _) => detail.to_string(),
        (None, Value::Null) => String::new(),
        (None, Value::String(text)) => text.clone(),
        (None, other) => other.to_string(),
    };
    let detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    match detail.is_empty() {
        true => tool.to_string(),
        false => cap(&format!("{tool}: {detail}"), 200),
    }
}

/// `text`, cut to `max` characters with `...` when it is longer.
pub fn cap(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", text.get(..end).unwrap_or(text)),
        None => text.to_string(),
    }
}

/// What a finished run produced. The changed files are left for PolyWright
/// to read from git.
pub fn task_result(result: &RunResult) -> TaskResult {
    let summary = match (&result.final_output, &result.error) {
        (Some(output), _) => output.content.clone(),
        (None, Some(error)) => error.clone(),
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
        cost_micros: result.cost.cost_usd.as_deref().and_then(cost_micros),
    }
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
        Frame::RunStatusChangedEvent { run_id, .. }
        | Frame::StageTransitionedEvent { run_id, .. }
        | Frame::ToolCallStartedEvent { run_id, .. }
        | Frame::ToolCallFinishedEvent { run_id, .. }
        | Frame::InteractionOpenedEvent { run_id, .. }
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
}

impl Tracker {
    /// A tracker for `task`, running as `run_id`.
    pub fn new(task: TaskId, run_id: String) -> Self {
        Self {
            task,
            run_id,
            last: None,
            asked: BTreeSet::new(),
            stream_lost: false,
        }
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

    /// Report an activity.
    fn activity(&self, detail: String, out: &mut Vec<TaskEvent>) {
        out.push(TaskEvent::Activity {
            task: self.task.clone(),
            detail,
        });
    }

    /// Take in one frame.
    pub fn frame(&mut self, frame: &Frame, out: &mut Vec<TaskEvent>) -> Next {
        if frame_run(frame).is_some_and(|run| run != self.run_id) {
            return Next::Continue;
        }
        match frame {
            Frame::RunStatusChangedEvent {
                status,
                stage,
                wait_reason,
                ..
            } => match status.is_terminal() {
                true => Next::Complete,
                false => {
                    let status = task_status(*status, Some(stage), wait_reason.as_ref(), None);
                    self.status(status, out);
                    Next::Continue
                }
            },
            Frame::StageTransitionedEvent { to, .. } => {
                let stage = Some(to.clone()).filter(|s| !s.is_empty());
                self.status(TaskStatus::Running { stage }, out);
                Next::Continue
            }
            Frame::ToolCallStartedEvent { tool, .. } => {
                self.activity(format!("running {tool}"), out);
                Next::Continue
            }
            Frame::ToolCallFinishedEvent {
                tool, ok, summary, ..
            } => {
                if !ok {
                    self.activity(cap(&format!("{tool} failed: {summary}"), 200), out);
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
            Frame::InteractionOpenedEvent {
                interaction: None, ..
            }
            | Frame::DaemonLinkChangedEvent { .. }
            | Frame::EventsDroppedEvent { .. } => Next::Reread,
            Frame::RunCompletedEvent { .. } => Next::Complete,
            Frame::SubscriptionOpenedEvent {} | Frame::Other => Next::Continue,
        }
    }

    /// Take in the run as it was just read.
    pub fn snapshot(&mut self, run: &RunState, out: &mut Vec<TaskEvent>) -> Next {
        if run.status.is_terminal() {
            return Next::Complete;
        }
        let stage = run.current_stage.as_ref().map(|stage| stage.name.as_str());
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
        if let Some(ask) = &run.open_interaction {
            self.ask(ask, out);
        }
        Next::Continue
    }

    /// The last event: how the run ended and what it produced.
    pub fn finished(&self, result: &RunResult) -> TaskEvent {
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
