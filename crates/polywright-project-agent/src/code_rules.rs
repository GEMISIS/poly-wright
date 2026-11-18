//! What a task's change to the project's code is held to before it lands.
//!
//! Two rules a prompt alone did not keep (the first proposal built for a
//! real project broke both): the project's code never reads PolyWright's
//! own folder, and a task that was to make the code read some items'
//! values leaves each of them bound to the code. Each is read off the
//! task's working copy when its run ends. A change that breaks one fails
//! the task, saying which and what to do instead, so nothing of it lands
//! and whoever asked is told.

use std::path::Path;

use polywright_context::bound::VALUES_SLOT;
use polywright_context::stage::StagedRun;
use polywright_core::panel_proposal::NeedFirst;
use polywright_core::store::FsStateStore;
use polywright_core::task::TaskRecord;

use crate::proposals::needs::made_by;
use crate::service::Service;

/// What a change that leaves items unbound is told, after which.
pub(crate) const UNBOUND: &str = "The task was to make the code read their values, and nothing \
    binds them to it: no values file where the task said, and no constant marked for them. A \
    panel that edits them would change nothing in the code.";

impl Service {
    /// The code files `record`'s task changed in its working copy `dir`
    /// that read PolyWright's own folder and did not before, a line each.
    fn new_own_reads(&self, dir: &Path) -> Vec<String> {
        let texts = crate::tuning::code_texts(dir);
        let roots = self.roots(&texts);
        let before = crate::tuning::code_texts(&self.project.root);
        let read_before = |file: &str| {
            before
                .iter()
                .any(|(known, text)| known == file && crate::tuning::reads_own(text, &roots))
        };
        let new: Vec<(String, String)> = texts
            .into_iter()
            .filter(|(file, _)| !read_before(file))
            .collect();
        crate::tuning::own_folder_reads(&new, &roots)
    }

    /// The items the need `record`'s task makes was to bind to the code
    /// that are bound to nothing in its working copy `dir`, by key; none
    /// for a task that makes no need, or one that reads no items.
    fn unbound_reads(&self, record: &TaskRecord, dir: &Path) -> Vec<String> {
        let proposal = made_by(&record.constraints).and_then(|id| self.panels.proposals.get(&id));
        let need = proposal.and_then(|proposal| {
            let needs = proposal.brief?.needs_first;
            needs.into_iter().nth(proposal.made)
        });
        let Some(NeedFirst::Task { reads, .. }) = need else {
            return Vec::new();
        };
        let staged = StagedRun::new(&self.project.root, &record.id.0);
        let store = FsStateStore::new(dir);
        let items =
            crate::place::overlaid(self.store.as_ref(), &store, &staged).unwrap_or_default();
        let bound = |key: &String| {
            items.iter().any(|item| {
                let values = item.parts.iter().any(|part| part.slot == VALUES_SLOT);
                &item.key().to_string() == key && (values || !item.constants.is_empty())
            })
        };
        reads.into_iter().filter(|key| !bound(key)).collect()
    }

    /// Why the change `record`'s task made may not land, a sentence each:
    /// nothing for a task with no working copy.
    pub(crate) fn code_refusals(&self, record: &TaskRecord) -> Vec<String> {
        let Some(workspace) = self.lander.find(&record.id) else {
            return Vec::new();
        };
        let mut said = self.new_own_reads(&workspace.dir);
        let unbound = self.unbound_reads(record, &workspace.dir);
        if !unbound.is_empty() {
            said.push(format!(
                "{} are not bound to the code. {UNBOUND}",
                unbound.join(", ")
            ));
        }
        said
    }
}

#[cfg(test)]
mod tests;
