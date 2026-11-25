//! What a hooked-up agent's run handed back: the artifacts its blueprint
//! declares, each for the piece its hookup names ([`crate::run`]).
//!
//! Any other agent's files are found by what its run's answer and regions
//! hold, and placed by their type and name. A hooked-up agent's are
//! declared: its blueprint says which files a run hands back and under
//! which names, and its hookup says which piece each lands on. So for such
//! a task the run's own listing is read ([`Backend::run_outputs`], which
//! answers for the segment the run is in, so a continued run gives what it
//! made last), only the artifacts the hookup lands are kept as its
//! outputs, and each goes to its piece whatever the run called it
//! ([`slots`]). From there it is the same landing as any piece's: fetched
//! by name, fitted, cut out, held to its contract.
//!
//! Leviath also writes each artifact into the run's working directory,
//! which is the task's copy of the project. What lands is fetched from the
//! run, so a copy the run added there is removed first: it never lands as
//! a file of its own beside the piece.
//!
//! [`Backend::run_outputs`]: polywright_backend::Backend::run_outputs

use std::path::Path;

use panel_spec::path::ProjectPath;
use polywright_backend::RunArtifact;
use polywright_core::hookup::ANSWER;
use polywright_core::kind::{KindRef, PartSlot};
use polywright_core::task::{RunOutput, TaskRecord, TaskResult, TaskStatus};

use super::{Landing, answered};
use crate::service::Service;

/// Remove from the task's copy at `copy` each of `artifacts` its run wrote
/// there that the project at `project` has no file for: a file the run
/// added. One the project has is the run's change to it, and stays.
pub(crate) fn clear_copies(copy: &Path, project: &Path, artifacts: &[RunArtifact]) {
    let inside = artifacts
        .iter()
        .filter_map(|artifact| ProjectPath::new(&artifact.path).ok());
    for path in inside.filter(|path| !project.join(path.as_str()).exists()) {
        // Gone already is as good as removed.
        let _ = std::fs::remove_file(copy.join(path.as_str()));
    }
}

/// The slot `landing`'s hookup lands `output` on, by the name its run
/// handed it back under; `None` for a task of any other agent, whose files
/// are placed by type and name.
pub(super) fn slots<'a>(
    landing: &'a Landing<'_>,
    output: &RunOutput,
) -> Option<Vec<(&'a KindRef, &'a PartSlot)>> {
    let kept = landing.record.landing.as_ref();
    let hooked = kept.and_then(|kept| kept.hookup.as_ref())?;
    let piece = hooked.outputs.get(&output.name);
    let produced = landing.plan.produces.iter();
    let named = produced.filter(|kind| kind.slot.as_ref() == piece);
    let found = named.flat_map(|kind| {
        let slots = kind.slots(&landing.catalog).into_iter();
        slots.map(move |slot| (kind, slot))
    });
    Some(found.collect())
}

impl Service {
    /// For a hooked-up agent's task that succeeded, make `result`'s
    /// outputs the artifacts its hookup lands, as its run lists them now,
    /// and clear the copies Leviath wrote of them into its workspace. A
    /// declared artifact the run did not hand back, and a listing that
    /// can't be read, is a note. Any other task's result is left as it is.
    pub(super) fn hooked_outputs(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) {
        let landing = record.landing.as_ref();
        let hooked = landing.and_then(|landing| landing.hookup.as_ref());
        let (Some(hooked), Some(run), TaskStatus::Succeeded) = (hooked, &record.run_id, status)
        else {
            return;
        };
        // An agent for the whole project lands on no piece: what it changed
        // lands as the coder's changes do, and its answer is its report.
        if hooked.outputs.is_empty() {
            return result.outputs.clear();
        }
        result.outputs.clear();
        // A piece written as the answer is the answer ([`super::answered`]).
        let workspace = self.lander.find(&record.id);
        let answer = hooked.outputs.get(ANSWER);
        let plan = landing.and_then(|landing| landing.items.as_ref());
        let target = plan.and_then(|plan| plan.target.as_ref());
        if let (Some(piece), Some(workspace), Some(target)) = (answer, &workspace, target) {
            let slot = self.kinds().ok();
            let slot = slot
                .as_ref()
                .and_then(|(catalog, _)| catalog.slot(target.kind.as_str(), piece).cloned());
            let staged = slot.ok_or_else(|| format!("{target} has no piece `{piece}` any more."));
            let staged = staged
                .and_then(|slot| answered::stage(&workspace.dir, (ANSWER, &slot), &result.summary));
            match staged {
                Ok(output) => result.outputs.push(output),
                Err(problem) => result.notes.push(problem),
            }
        }
        // Nothing more lands when the answer was all of it.
        if hooked.outputs.keys().all(|name| name == ANSWER) {
            return;
        }
        let read = self.backend.run_outputs(run.clone());
        let handed = match self.runtime.block_on(read) {
            Ok(handed) => handed,
            Err(error) => {
                let problem = format!("PolyWright couldn't read what the run handed back: {error}");
                return result.notes.push(problem);
            }
        };
        workspace.iter().for_each(|workspace| {
            clear_copies(&workspace.dir, &self.project.root, &handed.artifacts);
        });
        // A set block's files are its workers' ([`crate::run::sets`]).
        let workers = crate::run::sets::workers(&hooked.blueprint);
        if let (Some(workers), Some(workspace), Some(plan)) = (workers, &workspace, plan) {
            let task = (workspace.dir.as_path(), plan, hooked);
            return self.set_outputs(task, (run, &handed), workers, &mut result.notes);
        }
        let files = hooked.outputs.iter().filter(|(name, _)| *name != ANSWER);
        for (name, piece) in files {
            let Some(file) = handed.artifact(name) else {
                result.notes.push(format!(
                    "The run handed back no file named `{name}`, which is what fills the \
                     {piece} piece."
                ));
                continue;
            };
            result.outputs.push(RunOutput {
                name: file.name.clone(),
                path: file.path.clone(),
                mime: file.mime_type.clone(),
                sha256: file.sha256.clone(),
                size: file.size,
                part: false,
            });
        }
    }
}

#[cfg(test)]
mod tests;
