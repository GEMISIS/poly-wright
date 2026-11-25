//! A panel designer task: one run of the panel designer's graph, under one
//! task card.
//!
//! The Project Agent, setting a project up, the gap review and updating the
//! panels dispatch the panel designer like any specialist. Its run is given
//! a desk ([`Service::designer_desk`]): the existing panels it may change
//! and how many new ones it may write, which the context tools hold its
//! writers to (the scope lock). Each writer writes its spec into the run's
//! copy of the project with `write_panel_spec`, then asks for a look at it
//! When the run ends, its panels are read back from
//! its copy, checked again and its copy fenced ([`crate::panels`]): they
//! land with the task, like any task's work.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use polywright_backend::StageTime;
use polywright_context::stage::{Placement, RunDesk};
use polywright_core::TaskId;
use polywright_core::landing::FileChange;
use polywright_core::panel::{self, PanelStorage};
use serde_json::Value;

use crate::context_mcp::Access;
use crate::fence::{Scope, new_panels_in};
use crate::panels::PANEL_DESIGNER;
use crate::service::{Service, State};

/// A panel designer task while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanelTask {
    /// Where its panels are kept.
    pub(crate) storage: PanelStorage,
    /// What it may change.
    pub(crate) scope: Scope,
}

impl Service {
    /// Track a panel designer task that just started.
    pub(crate) fn track_designer(&self, state: &mut State, task: &TaskId, specialist: &str) {
        if specialist != PANEL_DESIGNER {
            return;
        }
        let Some(record) = state.tasks.get(task).map(|live| &live.record) else {
            return;
        };
        let known = PanelTask {
            storage: self.panel_storage(),
            scope: self.scope_of(record),
        };
        state.panel_tasks.insert(task.clone(), known);
    }

    /// Give panel designer task `task`, working in `copy`, its desk: the
    /// existing panels its scope names and the new ones its task names,
    /// and how many more new ones it may write; and declare the context
    /// tools on `graph`. Nothing for another task.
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
            panels_in_place: known.scope.in_place,
            local_panels: known.storage == PanelStorage::Local,
            workspace: Some(copy.to_path_buf()),
            ..RunDesk::default()
        };
        if let Err(error) = self.open_desk(&desk, graph, Access::Design) {
            tracing::warn!(%error, task = %task.0, "a panel designer's desk could not be written");
        }
    }

    /// Track panel designer task `task` again, picked up after a restart.
    /// Nothing for another task.
    pub(crate) fn resume_designer(&self, task: &TaskId) {
        let mut state = self.state();
        let record = state.tasks.get(task).map(|live| live.record.clone());
        let Some(record) = record.filter(|record| record.specialist == PANEL_DESIGNER) else {
            return;
        };
        let known = PanelTask {
            storage: self.panel_storage(),
            scope: self.scope_of(&record),
        };
        state.panel_tasks.insert(task.clone(), known);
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
