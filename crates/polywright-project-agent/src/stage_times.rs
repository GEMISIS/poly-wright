//! How long each stage of a finished run took, logged on its own task,
//! and two small path helpers the task's landing and the panels' versions
//! share.

use std::path::Path;
use std::sync::Arc;

use polywright_backend::StageTime;
use polywright_core::TaskId;
use polywright_core::landing::FileChange;
use polywright_core::panel::{self, PanelStorage};

use crate::service::Service;

impl Service {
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
