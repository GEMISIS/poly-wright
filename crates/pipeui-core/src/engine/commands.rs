//! Commands: starting a run (params sampled and checked), `on_busy`, the
//! approval flow, output, exit, and cancelling.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use super::lifecycle::typed;
use super::{Effect, Engine, EngineMode, NodeState, RunId};
use crate::doc::{self, Command, OnBusy, Param};
use crate::host::{Approval, OutStream, PortError, ResolvedCommand};
use crate::mime::Mime;
use crate::payload::{Payload, Signal, StreamEnd};
use crate::pointer;
use crate::schema;
use crate::wellknown::{self, Exit, Run, RunState};

/// The port that starts a command.
const RUN: &str = "run";

/// The port that stops a command.
const CANCEL: &str = "cancel";

/// A command's streams, ended together.
const STREAMS: [&str; 3] = ["stdout", "stderr", "output"];

/// `filled`, the argument `template` became, unless a param made it a
/// flag: an argument that starts with `-` only because of a param's value
/// would let the value pass options the declaration never named (such as
/// `--upload-pack=...`). A negative number is still a value.
fn unflagged(template: &str, filled: String) -> Result<String, String> {
    let negative_number = filled.strip_prefix('-').is_some_and(|rest| {
        let (whole, fraction) = rest.split_once('.').unwrap_or((rest, "0"));
        [whole, fraction]
            .iter()
            .all(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
    });
    if filled.starts_with('-') && !template.starts_with('-') && !negative_number {
        return Err(format!(
            "{template:?} became {filled:?}, which starts with \"-\" and would pass an option; \
             write the option in the argument itself, such as \"--name={{param}}\""
        ));
    }
    Ok(filled)
}

/// What a command node is doing.
#[derive(Debug, Clone)]
pub(super) struct CommandState {
    /// Its declaration.
    pub(super) def: Command,
    /// The current run: awaiting approval, or running.
    pub(super) run: Option<RunId>,
    /// When the current run was approved and started.
    started_ms: Option<u64>,
    /// Whether another run waits for this one (`on_busy: queue`).
    queued: bool,
    /// When the last run ended, for the loop guard.
    pub(super) last_end: Option<u64>,
    /// Whether the current run's live view has reported its first
    /// descriptor, so values for the app go to it.
    pub(super) live: bool,
    /// When a crashed live app starts again (`restart: on_crash`).
    pub(super) restart_at: Option<u64>,
    /// When its recent crash restarts started, for the backoff and the
    /// cap.
    pub(super) restarts: Vec<u64>,
}

impl From<Command> for CommandState {
    fn from(def: Command) -> Self {
        Self {
            def,
            run: None,
            started_ms: None,
            queued: false,
            last_end: None,
            live: false,
            restart_at: None,
            restarts: Vec::new(),
        }
    }
}

impl Engine {
    /// `node`'s command state.
    pub(super) fn command(&mut self, node: &str) -> &mut CommandState {
        self.commands.get_mut(node).expect("a command node")
    }

    /// The command whose current run is `run`.
    pub(super) fn command_of(&self, run: RunId) -> Option<String> {
        self.commands
            .iter()
            .find(|(_, command)| command.run == Some(run))
            .map(|(id, _)| id.clone())
    }

    /// Signals reached a command's `run`, `cancel` or (for a live app) its
    /// other ports.
    pub(super) fn command_inputs(&mut self, node: &str, deliveries: &[(String, Signal)]) {
        self.surface_inputs(node, deliveries);
        let has = |port: &str| deliveries.iter().any(|(p, _)| p == port);
        if has(CANCEL) {
            self.cancel_command(node);
        }
        if has(RUN) {
            self.request(node);
        }
    }

    /// Run `node`, or follow its `on_busy` while it is running.
    fn request(&mut self, node: &str) {
        if self.mode == EngineMode::Preview {
            return;
        }
        let state = self.command(node);
        state.restart_at = None;
        if let Some(run) = state.run {
            match state.def.on_busy {
                OnBusy::Ignore => return,
                OnBusy::Queue => {
                    state.queued = true;
                    return;
                }
                OnBusy::Restart => {
                    state.run = None;
                    state.started_ms = None;
                    self.out.push(Effect::CancelRun { run });
                    self.end_streams(node, Some("restarted"));
                    self.end_surface(node, run);
                }
            }
        }
        self.start(node, false);
    }

    /// Sample the params and ask to run, or refuse with an issue;
    /// `approved` for a restart under an earlier run's approval.
    pub(super) fn start(&mut self, node: &str, approved: bool) {
        let def = self.command(node).def.clone();
        match self.resolve(node, &def) {
            Ok(command) => {
                self.clear_issue(node);
                let run = self.run_ids.next();
                self.command(node).run = Some(run);
                self.set_state(node, NodeState::Waiting);
                let surface = self.surface_request(node, run, &def);
                self.out.push(Effect::RequestRun {
                    run,
                    command,
                    surface,
                    approved,
                });
            }
            Err(message) => {
                self.issue(node, message.clone());
                self.set_state(node, NodeState::Failed(message.clone()));
                let run = Run {
                    state: RunState::Failed,
                    message: Some(message),
                    ..Run::default()
                };
                self.run_state(node, run);
            }
        }
    }

    /// `def` with every param sampled and substituted.
    fn resolve(&self, node: &str, def: &Command) -> Result<ResolvedCommand, String> {
        let mut values = BTreeMap::new();
        for (name, param) in &def.params {
            values.insert(name.as_str(), self.sample(name, param)?);
        }
        let fill = |template: &str| doc::interpolate(template, &|name| values.get(name).cloned());
        let mut argv = def.argv.iter();
        let program = argv.next().cloned().into_iter().map(Ok);
        let argv = program
            .chain(argv.map(|arg| fill(arg).and_then(|filled| unflagged(arg, filled))))
            .collect::<Result<_, _>>()?;
        let env = def
            .env
            .iter()
            .map(|(name, value)| Ok((name.clone(), fill(value)?)))
            .collect::<Result<_, String>>()?;
        Ok(ResolvedCommand {
            panel: self.panel(),
            node: node.to_owned(),
            title: def.title.clone().unwrap_or_else(|| node.to_owned()),
            argv,
            cwd: def.cwd.clone(),
            env,
            category: def.category.category(),
            timeout_ms: def.timeout_s.map(|s| s.saturating_mul(1000)),
            template: def.template_hash(),
        })
    }

    /// One param's value: the latest on its port, at its pointer, checked
    /// against its `pattern` and `enum`.
    fn sample(&self, name: &str, param: &Param) -> Result<String, String> {
        let refuse = |why: String| format!("the param {name:?} was refused: {why}");
        let payload = self
            .values
            .get(&param.from)
            .and_then(Signal::payload)
            .ok_or_else(|| refuse(format!("{} has no value yet", param.from)))?;
        let whole = if payload.mime.is_json() {
            payload.as_json().map_err(|e| refuse(e.to_string()))?
        } else {
            Value::String(
                payload
                    .as_text()
                    .map_err(|e| refuse(e.to_string()))?
                    .to_owned(),
            )
        };
        let at = param.pointer.as_deref().unwrap_or_default();
        let value = whole
            .pointer(at)
            .ok_or_else(|| refuse(format!("{} has nothing at {at:?}", param.from)))?;
        let text = match value {
            Value::String(text) => text.clone(),
            Value::Number(_) | Value::Bool(_) => value.to_string(),
            other => {
                let what = pointer::describe(other);
                return Err(refuse(format!("{what} is not a string, number or boolean")));
            }
        };
        if let Some(pattern) = &param.pattern {
            let anchored = schema::compile_pattern(&format!("^(?:{pattern})$")).map_err(refuse)?;
            if !anchored.is_match(&text) {
                return Err(refuse(format!("{text:?} doesn't match {pattern:?}")));
            }
        }
        if let Some(allowed) = &param.one_of
            && !allowed.contains(&text)
        {
            return Err(refuse(format!("{text:?} is not one of {allowed:?}")));
        }
        Ok(text)
    }

    /// Emit `run` on `node`'s `state` port.
    fn run_state(&mut self, node: &str, run: Run) {
        let value = serde_json::to_value(run).unwrap_or_default();
        let payload = Payload::json_as(typed(wellknown::RUN), &value);
        self.emit(node, "state", Signal::Value(payload));
    }

    /// End `node`'s streams, with `error` when the run didn't finish.
    fn end_streams(&mut self, node: &str, error: Option<&str>) {
        for port in STREAMS {
            let end = StreamEnd {
                error: error.map(str::to_owned),
            };
            self.emit(node, port, Signal::End(end));
        }
    }

    /// The runner or the user decided on `run`.
    pub(super) fn approval(&mut self, run: RunId, approval: Approval) {
        if self.host_approval(run, &approval) {
            return;
        }
        let Some(node) = self.command_of(run) else {
            return;
        };
        let id = Some(run.0);
        match approval {
            Approval::Ask => {
                self.set_state(&node, NodeState::AwaitingApproval(run));
                let state = RunState::AwaitingApproval;
                self.run_state(
                    &node,
                    Run {
                        state,
                        run: id,
                        ..Run::default()
                    },
                );
            }
            Approval::Allow => {
                let started = Some(self.now_ms);
                self.command(&node).started_ms = started;
                self.set_state(&node, NodeState::Running(run));
                let state = RunState::Running;
                let started_ms = started;
                self.run_state(
                    &node,
                    Run {
                        state,
                        run: id,
                        started_ms,
                        ..Run::default()
                    },
                );
            }
            Approval::Deny { reason } => {
                let run = Run {
                    state: RunState::Denied,
                    run: id,
                    message: Some(reason.clone()),
                    ..Run::default()
                };
                self.end_run(&node, run, NodeState::Failed(reason));
            }
        }
    }

    /// The current run of `node` is over: record it, then start a queued
    /// one.
    fn end_run(&mut self, node: &str, mut run: Run, state: NodeState) {
        let now = self.now_ms;
        let command = self.command(node);
        run.started_ms = command.started_ms.take();
        run.ended_ms = Some(now);
        let ended = command.run.take().expect("only a current run ends");
        command.last_end = Some(now);
        let queued = std::mem::take(&mut command.queued);
        self.set_state(node, state);
        self.run_state(node, run);
        self.end_surface(node, ended);
        if queued {
            self.request(node);
        }
    }

    /// Output from a run.
    pub(super) fn command_chunk(&mut self, run: RunId, stream: OutStream, data: Arc<[u8]>) {
        let Some(node) = self.command_of(run) else {
            return;
        };
        let payload = Payload::new(Mime::text_plain(), data);
        let port = match stream {
            OutStream::Stdout => "stdout",
            OutStream::Stderr => "stderr",
        };
        self.emit(&node, port, Signal::Chunk(payload.clone()));
        self.emit(&node, "output", Signal::Chunk(payload));
    }

    /// A run ended.
    pub(super) fn command_exit(&mut self, run: RunId, exit: Exit) {
        let Some(node) = self.command_of(run) else {
            return;
        };
        let (state, node_state) = if exit.cancelled {
            (RunState::Cancelled, NodeState::Idle)
        } else if exit.success {
            (RunState::Succeeded, NodeState::Ok)
        } else {
            let code = exit.code.map_or("none".to_owned(), |code| code.to_string());
            (
                RunState::Failed,
                NodeState::Failed(format!("exit code {code}")),
            )
        };
        // A timeout is the panel's own limit, not a crash.
        let crashed = !exit.cancelled && !exit.success && !exit.timed_out;
        self.end_streams(&node, exit.cancelled.then_some("cancelled"));
        let value = serde_json::to_value(&exit).unwrap_or_default();
        let payload = Payload::json_as(typed(wellknown::EXIT), &value);
        self.emit(&node, "exit", Signal::Value(payload));
        let run = Run {
            state,
            run: Some(run.0),
            exit: Some(exit),
            ..Run::default()
        };
        self.end_run(&node, run, node_state);
        if crashed {
            self.crashed(&node);
        }
    }

    /// A run never started.
    pub(super) fn run_failed(&mut self, run: RunId, error: PortError) {
        let Some(node) = self.command_of(run) else {
            return;
        };
        let message = error.message;
        self.end_streams(&node, Some(&message));
        self.issue(&node, message.clone());
        let run = Run {
            state: RunState::Failed,
            run: Some(run.0),
            message: Some(message.clone()),
            ..Run::default()
        };
        self.end_run(&node, run, NodeState::Failed(message));
    }

    /// Stop `node`'s run and forget a queued one. A run not yet approved
    /// ends now; a running one ends with its exit.
    pub(super) fn cancel_command(&mut self, node: &str) {
        let command = self.command(node);
        command.queued = false;
        command.restart_at = None;
        let Some(run) = command.run else {
            return;
        };
        let started = command.started_ms.is_some();
        self.out.push(Effect::CancelRun { run });
        if !started {
            let run = Run {
                state: RunState::Cancelled,
                run: Some(run.0),
                ..Run::default()
            };
            self.end_run(node, run, NodeState::Idle);
        }
    }
}
