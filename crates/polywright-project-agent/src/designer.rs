//! A panel designer task: one run of the panel designer's graph, under one
//! task card, with its writers' looks answered while it runs.
//!
//! The Project Agent, setting a project up, the gap review and updating the
//! panels dispatch the panel designer like any specialist. Its run is given
//! a desk ([`Service::designer_desk`]): the existing panels it may change
//! and how many new ones it may write, which the context tools hold its
//! writers to (the scope lock). Each writer writes its spec into the run's
//! copy of the project with `write_panel_spec`, then asks for a look at it
//! (`look_panel`), which waits on the look desk ([`crate::look_desk`]).
//! While the run goes on, PolyWright reads the desk every
//! [`Service::looks_poll_ms`] and draws and judges each panel asked about
//! ([`crate::panel_look`]). When the run ends, its panels are read back from
//! its copy, checked again and its copy fenced ([`crate::panels`]): they
//! land with the task, like any task's work.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_backend::StageTime;
use polywright_context::stage::{Placement, RunDesk};
use polywright_core::conversation::ConversationKind;
use polywright_core::landing::FileChange;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::{ConversationId, TaskId};
use serde_json::Value;

use crate::context_mcp::Access;
use crate::fence::{Scope, new_panels_in};
use crate::panels::PANEL_DESIGNER;
use crate::service::{Service, State};

/// How often a running designer's look desk is read, in milliseconds.
pub(crate) const LOOKS_EVERY_MS: u64 = 2_500;

/// A panel designer task while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanelTask {
    /// Where its panels are kept.
    pub(crate) storage: PanelStorage,
    /// What it may change.
    pub(crate) scope: Scope,
    /// The looks its writers asked for that are answered or being
    /// answered, each as its panel's id and file hash.
    pub(crate) looking: BTreeSet<String>,
}

impl Service {
    /// Track a panel designer task that just started in the conversation
    /// `owner`. One started while a new project is set up (from the
    /// creator's conversation, or for its generation, unasked) makes the
    /// starting panels.
    pub(crate) fn track_designer(
        &self,
        state: &mut State,
        task: &TaskId,
        specialist: &str,
        owner: &ConversationId,
        asked: bool,
    ) {
        if specialist != PANEL_DESIGNER {
            return;
        }
        let conversation = state.conversations.get(owner);
        let creating = conversation
            .is_some_and(|conversation| matches!(conversation.kind, ConversationKind::Creator(_)));
        let generating = conversation
            .and_then(|conversation| conversation.generation.as_ref())
            .is_some();
        if creating || (generating && !asked) {
            state.starting_task = Some(task.clone());
        }
        let Some(record) = state.tasks.get(task).map(|live| &live.record) else {
            return;
        };
        let known = PanelTask {
            storage: self.panel_storage(),
            scope: self.scope_of(record),
            looking: BTreeSet::new(),
        };
        state.panel_tasks.insert(task.clone(), known);
    }

    /// Give panel designer task `task`, working in `copy`, its desk: the
    /// existing panels its scope names and the new ones its task names,
    /// and how many more new ones it may write; declare the context tools
    /// on `graph`, and start answering its looks. Nothing for another task.
    pub(crate) fn designer_desk(self: &Arc<Self>, task: &TaskId, copy: &Path, graph: &mut Value) {
        let found = {
            let state = self.state();
            let known = state.panel_tasks.get(task).cloned();
            known.zip(state.tasks.get(task).map(|live| live.record.clone()))
        };
        let Some((known, record)) = found else {
            return;
        };
        let mut texts = vec![record.title.as_str(), record.instructions.as_str()];
        texts.extend(record.constraints.iter().map(String::as_str));
        let named: BTreeSet<String> = new_panels_in(&texts)
            .into_iter()
            .filter(|id| !known.scope.existing.contains(id))
            .collect();
        let desk = RunDesk {
            run: task.0.clone(),
            agent: PANEL_DESIGNER.to_owned(),
            placement: Placement::Review,
            panels: known.scope.panels.iter().chain(&named).cloned().collect(),
            new_panels: known.scope.new.saturating_sub(named.len()),
            local_panels: known.storage == PanelStorage::Local,
            workspace: Some(copy.to_path_buf()),
            ..RunDesk::default()
        };
        if let Err(error) = self.open_desk(&desk, graph, Access::Design) {
            return tracing::warn!(%error, task = %task.0, "a panel designer's desk could not be written");
        }
        self.poll_looks(task);
    }

    /// Track panel designer task `task` again, picked up after a restart,
    /// and go on answering its looks. Nothing for another task.
    pub(crate) fn resume_designer(self: &Arc<Self>, task: &TaskId) {
        let mut state = self.state();
        let record = state.tasks.get(task).map(|live| live.record.clone());
        let Some(record) = record.filter(|record| record.specialist == PANEL_DESIGNER) else {
            return;
        };
        let known = PanelTask {
            storage: self.panel_storage(),
            scope: self.scope_of(&record),
            looking: BTreeSet::new(),
        };
        state.panel_tasks.insert(task.clone(), known);
        drop(state);
        self.poll_looks(task);
    }

    /// Answer `task`'s looks every [`Service::looks_poll_ms`] while it
    /// runs, on the async runtime, each read on a blocking thread. One
    /// reader a task: a task whose looks are read already keeps its reader.
    pub(crate) fn poll_looks(self: &Arc<Self>, task: &TaskId) {
        if !self.state().looks_read.insert(task.clone()) {
            return;
        }
        let service = Arc::clone(self);
        let task = task.clone();
        self.runtime.spawn(async move {
            loop {
                let every = service.looks_poll_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
                if !service.keep_reading_looks(&task) {
                    break;
                }
                let reader = Arc::clone(&service);
                let read = task.clone();
                let _ = tokio::task::spawn_blocking(move || reader.answer_looks(&read)).await;
            }
        });
    }

    /// Whether panel designer task `task` still runs, so its looks are
    /// read again; once it does not, its reader is let go, under the same
    /// lock that starts one, so a task picked up meanwhile gets its own.
    fn keep_reading_looks(&self, task: &TaskId) -> bool {
        let mut state = self.state();
        let running = state.panel_tasks.contains_key(task) && state.tasks.contains_key(task);
        if !running {
            state.looks_read.remove(task);
        }
        running
    }

    /// Answer the looks `task`'s writers asked for in its copy of the
    /// project that are not answered or being answered yet.
    pub(crate) fn answer_looks(self: &Arc<Self>, task: &TaskId) {
        let found = {
            let state = self.state();
            let known = state.panel_tasks.get(task).cloned();
            known.zip(
                state
                    .tasks
                    .get(task)
                    .map(|live| live.record.workdir.clone()),
            )
        };
        let Some((known, work)) = found else {
            return;
        };
        for (id, request) in crate::look_desk::requests(&work) {
            let asked = format!("{id} {}", request.hash);
            let fresh = {
                let mut state = self.state();
                let known = state.panel_tasks.get_mut(task);
                known.is_some_and(|known| known.looking.insert(asked))
            };
            if fresh {
                self.judge_panel(&work, known.storage, &id, &request);
            }
        }
    }

    /// Log how long each stage of `task`'s run took, on its own task.
    pub(crate) fn log_stage_times(self: &Arc<Self>, task: &TaskId) {
        let run = {
            let state = self.state();
            let live = state.tasks.get(task);
            live.and_then(|live| live.record.run_id.clone())
        };
        run.into_iter().for_each(|run| {
            let task = task.0.clone();
            self.spawn(Box::new(move |service| {
                let times = service
                    .runtime
                    .block_on(service.backend.stage_times(run.clone()));
                match times {
                    Ok(times) => times.iter().for_each(|time| log_stage(&task, &run, time)),
                    Err(error) => {
                        tracing::debug!(%error, %run, "a run's stage times could not be read");
                    }
                }
            }));
        });
    }
}

/// Log how long the stage `time` of `task`'s run `run` took.
fn log_stage(task: &str, run: &str, time: &StageTime) {
    let stage = &time.stage;
    let wall_secs = time.wall_ms.map(secs);
    let model_secs = secs(time.model_ms);
    let calls = time.calls;
    tracing::info!(task, run, %stage, ?wall_secs, model_secs, calls, "a stage's time");
}

/// `ms` milliseconds, in seconds.
fn secs(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

/// The path a change is to.
pub(crate) fn changed_path(change: &FileChange) -> &str {
    match change {
        FileChange::Added(path) | FileChange::Modified(path) | FileChange::Deleted(path) => path,
    }
}

/// The panel file of the panel `id`, kept in `storage`, relative to the
/// project root.
pub(crate) fn panel_file(storage: PanelStorage, id: &str) -> String {
    let path = panel::panel_path(Path::new(""), storage, id);
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
pub(crate) mod tests;
