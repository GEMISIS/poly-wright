//! Where each panel button's work stands, told to the panel as
//! [`PanelEvent::Actions`]: the whole set for a panel, keyed by
//! [`ActionKey`] (the command, or the agent with its items and slot), sent
//! whenever one changes and when the panel opens.
//!
//! - **Command runs** ([`Actions::set_run`]): waiting for approval is
//!   [`ActionState::Waiting`], going [`ActionState::Running`], and how it
//!   ended is kept per key in memory: [`ActionState::Done`],
//!   [`ActionState::Failed`] with why (timed out, its exit code, the last
//!   line it said on its error stream), or [`ActionState::Stopped`] when
//!   the user stopped it or denied its approval.
//! - **Agent calls** ([`Call`]): what each button started is kept on this
//!   machine in `.polywright/local/panel-calls.json` (the newest
//!   [`MAX_CALLS`]), so the states come back after a restart: a task still
//!   running is [`ActionState::Running`] (or [`ActionState::Waiting`] while
//!   it waits on the user), and one that ended, even while PolyWright was
//!   closed, says how, for [`RECENT_MS`] after it ended.
//!
//! Task news comes through [`Service::panels_observe`], which only notes
//! it in memory; writing the file and telling the panel happen on the
//! host's jobs, in order, never on the thread that emitted.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use panel_spec::{Action, ActionKey, ActionState};
use polywright_core::files::write_atomic;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{Event, PanelEvent};
use polywright_core::{MARKER_DIR, TaskId};
use serde::{Deserialize, Serialize};

use super::jobs::Lane;
use super::lock;
use crate::service::Service;

/// The file, relative to `.polywright/`.
pub(crate) const CALLS_FILE: &str = "local/panel-calls.json";

/// The most agent calls the file keeps: the newest.
pub(crate) const MAX_CALLS: usize = 64;

/// How long an agent call that ended is still told, in milliseconds.
pub(crate) const RECENT_MS: u64 = 60 * 60 * 1000;

/// Now, in milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// One agent call a panel's button started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Call {
    /// The task it started.
    pub(crate) task: String,
    /// The panel whose button it was.
    pub(crate) panel: String,
    /// The button's work.
    pub(crate) key: ActionKey,
    /// The task's title.
    pub(crate) title: String,
    /// Where it stands, as last heard.
    pub(crate) state: ActionState,
    /// When it came to stand there.
    pub(crate) since_ms: u64,
}

/// Where a task in `status` leaves its button.
pub(crate) fn task_state(status: &TaskStatus) -> ActionState {
    status.action_state()
}

/// A command run's state, with the run it is.
#[derive(Debug, Clone)]
struct RunEntry {
    /// The run.
    run: u64,
    /// Its state.
    action: Action,
}

/// The project's buttons' states.
pub(crate) struct Actions {
    /// The calls' file.
    file: PathBuf,
    /// The agent calls, oldest first, once read from the file.
    calls: Mutex<Option<Vec<Call>>>,
    /// Each command run's state, by panel and command item.
    runs: Mutex<BTreeMap<(String, String), RunEntry>>,
    /// What each panel was last sent.
    sent: Mutex<BTreeMap<String, Vec<Action>>>,
    /// Where the file is written and the panels told, in order.
    lane: Arc<Lane>,
}

impl std::fmt::Debug for Actions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Actions").field("file", &self.file).finish()
    }
}

impl Actions {
    /// The states of the project at `root`'s buttons: none yet.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            file: root.join(MARKER_DIR).join(CALLS_FILE),
            calls: Mutex::new(None),
            runs: Mutex::default(),
            sent: Mutex::default(),
            lane: Lane::new("telling the buttons' states", 1),
        }
    }

    /// The calls in the file; none when it is missing or broken.
    fn read(&self) -> Vec<Call> {
        std::fs::read(&self.file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Write `calls` to the file; a failure only costs the states after
    /// a restart.
    fn write(&self, calls: &[Call]) {
        // Strings and plain enums always serialize.
        let mut text = serde_json::to_string_pretty(calls).unwrap_or_default();
        text.push('\n');
        super::logged(
            "keeping the buttons' agent calls",
            write_atomic(&self.file, text.as_bytes()),
        );
    }

    /// Note `run` of `command` on `panel`, titled `title`, in `state`,
    /// having `said` what happened ([`Action::said`]; empty while it goes).
    fn set_run(
        &self,
        panel: &str,
        command: &str,
        run: u64,
        title: &str,
        state: ActionState,
        said: &str,
    ) {
        let action = Action {
            key: ActionKey::command(command),
            state,
            title: title.to_owned(),
            since_ms: now_ms(),
            said: said.to_owned(),
        };
        lock(&self.runs).insert(
            (panel.to_owned(), command.to_owned()),
            RunEntry { run, action },
        );
    }

    /// The run `command` of `panel` is, when its state is known.
    fn run_of(&self, panel: &str, command: &str) -> Option<u64> {
        let runs = lock(&self.runs);
        let entry = runs.get(&(panel.to_owned(), command.to_owned()))?;
        entry.action.state.is_live().then_some(entry.run)
    }

    /// The live task `panel`'s button keyed `key` started, if any.
    fn task_of(&self, panel: &str, key: &ActionKey) -> Option<TaskId> {
        let calls = lock(&self.calls);
        calls
            .iter()
            .flatten()
            .rev()
            .find(|call| call.panel == panel && call.key == *key)
            .filter(|call| call.state.is_live())
            .map(|call| TaskId(call.task.clone()))
    }

    /// Every action of `panel` now, sorted by key: its command runs, and
    /// the newest agent call of each key that is live or ended lately.
    fn of(&self, panel: &str, now: u64) -> Vec<Action> {
        let mut by_key: BTreeMap<ActionKey, Action> = BTreeMap::new();
        for ((owner, _), entry) in lock(&self.runs).iter() {
            if owner == panel {
                by_key.insert(entry.action.key.clone(), entry.action.clone());
            }
        }
        let calls = lock(&self.calls);
        for call in calls.iter().flatten().filter(|call| call.panel == panel) {
            let recent = now.saturating_sub(call.since_ms) <= RECENT_MS;
            if call.state.is_live() || recent {
                let action = Action {
                    key: call.key.clone(),
                    state: call.state.clone(),
                    title: call.title.clone(),
                    since_ms: call.since_ms,
                    said: String::new(),
                };
                by_key.insert(call.key.clone(), action);
            } else {
                by_key.remove(&call.key);
            }
        }
        by_key.into_values().collect()
    }

    /// The call whose task is `from` goes on as `to`, the task its plan
    /// ([`crate::spec_first`]) stood in for: going again, in memory, as
    /// [`Actions::task_changed`] notes it. The panel whose call it is,
    /// when a button started it.
    pub(crate) fn follow_on(&self, from: &TaskId, to: &TaskId) -> Option<String> {
        let mut calls = lock(&self.calls);
        let call = calls
            .iter_mut()
            .flatten()
            .find(|call| call.task == from.0)?;
        call.task = to.0.clone();
        call.state = ActionState::Running;
        call.since_ms = now_ms();
        Some(call.panel.clone())
    }

    /// Note what `record` says of a call a button started, in memory: the
    /// panel whose call it is, when its state changed.
    fn task_changed(&self, record: &TaskRecord) -> Option<String> {
        let mut calls = lock(&self.calls);
        let call = calls
            .iter_mut()
            .flatten()
            .find(|call| call.task == record.id.0)?;
        let state = task_state(&record.status);
        if call.state == state {
            return None;
        }
        call.state = state;
        call.since_ms = now_ms();
        Some(call.panel.clone())
    }
}

impl Service {
    /// Read the buttons' agent calls kept on this machine, once, and bring
    /// each that was still going up to date with its task's record: one
    /// that ended while PolyWright was closed says how, from now.
    pub(crate) fn load_calls(&self) {
        let actions = &self.panels.actions;
        let mut read = actions.read();
        let mut changed = false;
        for call in read.iter_mut().filter(|call| call.state.is_live()) {
            let status = self
                .task_record(&TaskId(call.task.clone()))
                .map(|record| record.status);
            // A task with no record is gone: nothing knows how it ended.
            let state = status.as_ref().map_or_else(
                || ActionState::Failed {
                    reason: "Its task is gone.".to_owned(),
                },
                task_state,
            );
            if state != call.state {
                call.state = state;
                call.since_ms = now_ms();
                changed = true;
            }
        }
        let mut calls = lock(&actions.calls);
        if calls.is_some() {
            return;
        }
        if changed {
            actions.write(&read);
        }
        let mut panels: Vec<String> = read.iter().map(|call| call.panel.clone()).collect();
        panels.sort();
        panels.dedup();
        *calls = Some(read);
        drop(calls);
        for panel in panels {
            self.emit_actions(&panel);
        }
    }

    /// `panel`'s button keyed by `ask` started `task`, titled `title`:
    /// keep it, and tell the panel.
    pub(crate) fn call_started(&self, panel: &str, key: ActionKey, task: &TaskId, title: &str) {
        let actions = &self.panels.actions;
        let snapshot = {
            let mut calls = lock(&actions.calls);
            let calls = calls.get_or_insert_with(|| actions.read());
            calls.push(Call {
                task: task.0.clone(),
                panel: panel.to_owned(),
                key,
                title: title.to_owned(),
                state: ActionState::Running,
                since_ms: now_ms(),
            });
            let over = calls.len().saturating_sub(MAX_CALLS);
            calls.drain(..over);
            calls.clone()
        };
        actions.write(&snapshot);
        self.emit_actions(panel);
    }

    /// The run `run` of the `command` item `command` on `panel`, titled
    /// `title`, came to `state`: tell the panel.
    pub(crate) fn run_changed(
        &self,
        panel: &str,
        command: &str,
        run: u64,
        title: &str,
        state: ActionState,
    ) {
        self.run_ended(panel, command, run, title, state, "");
    }

    /// [`Service::run_changed`], for a run that ended having `said` what
    /// happened in a line ([`Action::said`]), which its Run button shows
    /// beside it.
    pub(crate) fn run_ended(
        &self,
        panel: &str,
        command: &str,
        run: u64,
        title: &str,
        state: ActionState,
        said: &str,
    ) {
        self.panels
            .actions
            .set_run(panel, command, run, title, state, said);
        self.emit_actions(panel);
    }

    /// Tell `panel` where its buttons' work stands, when that differs
    /// from what it was last told (and always the first time).
    pub(crate) fn emit_actions(&self, panel: &str) {
        let actions = self.panels.actions.of(panel, now_ms());
        {
            let mut sent = lock(&self.panels.actions.sent);
            if sent.get(panel) == Some(&actions) {
                return;
            }
            sent.insert(panel.to_owned(), actions.clone());
        }
        self.emit(Event::Panel(PanelEvent::Actions {
            panel: panel.to_owned(),
            actions,
        }));
    }

    /// A task's record changed (an event the UI is told): when it is a
    /// call a button started, note it now and, on the host's jobs, keep it
    /// and tell its panel. Never blocks the thread that emitted.
    pub(crate) fn actions_observe(&self, event: &Event) {
        let Event::TaskUpdated(record) = event else {
            return;
        };
        let actions = &self.panels.actions;
        if let Some(panel) = actions.task_changed(record) {
            self.keep_calls(panel);
        }
    }

    /// On the host's jobs, keep the buttons' agent calls and tell `panel`
    /// where its buttons stand: never on the thread that noted the change.
    pub(crate) fn keep_calls(&self, panel: String) {
        let actions = &self.panels.actions;
        let Some(weak) = self.panels.service.get().cloned() else {
            return;
        };
        let lane = Arc::clone(&actions.lane);
        lane.run(&self.panels.jobs, move || {
            super::with_service(&weak, |service| {
                let calls = lock(&service.panels.actions.calls).clone();
                service.panels.actions.write(&calls.unwrap_or_default());
                service.emit_actions(&panel);
            });
        });
    }

    /// The user pressed Stop beside the button of `panel` keyed `key`:
    /// stop its run (waiting or going), or the task it started.
    pub(crate) fn stop_action(self: &Arc<Self>, panel: &str, key: &ActionKey) {
        match &key.target {
            panel_spec::ActionTarget::Command(command) => {
                if let Some(run) = self.panels.actions.run_of(panel, command) {
                    self.cancel_run(panel, run);
                }
            }
            panel_spec::ActionTarget::Agent(_) => {
                if let Some(task) = self.panels.actions.task_of(panel, key) {
                    let subject = polywright_core::worker::Subject::View(panel.to_owned());
                    self.stop_task(&task, subject);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
