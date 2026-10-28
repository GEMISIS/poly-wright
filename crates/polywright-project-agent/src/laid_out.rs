//! A file a task wrote exactly where an item's kind keeps one of its
//! slots, attached to that item as the slot's part.
//!
//! A coder that writes `art/levels/frozen-spring-map.json`, the path the
//! level kind's layout gives the `frozen-spring` level's `map`, has made
//! that level's map, but only a run's outputs and the starting setup's
//! files ([`crate::scaffold_items`]) became parts, so the level's map stayed
//! empty. When a task succeeds, each file it added or changed whose path is
//! the one [`Layout::path_for`](polywright_core::kind::Layout::path_for)
//! gives an item already in its workspace, for a slot that takes the file's
//! type, becomes that slot's part (the slot's only one, when it keeps one).
//! The file lands with the task's other changes; the item's record is
//! staged over the item as the workspace had it, and placed through the
//! store once they landed ([`crate::place`]). A file anywhere else, or one
//! the item already holds, is left alone; no item is made.

use chrono::Utc;
use pipeui_core::path::ProjectPath;
use polywright_context::stage::StagedRun;
use polywright_context::{Actor, Origin};
use polywright_core::item::{PartRef, detect_mime};
use polywright_core::landing::FileChange;
use polywright_core::store::{FsStateStore, ItemStore};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};

use crate::service::Service;

impl Service {
    /// Attach each file `record`'s task wrote at an item's layout path to
    /// that item, in its workspace, before the workspace's changes are
    /// read. Nothing happens unless the task succeeded; anything that goes
    /// wrong is a note on `result`.
    pub(crate) fn keep_laid_out_files(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) {
        let workspace = self.lander.find(&record.id);
        let (Some(workspace), TaskStatus::Succeeded) = (workspace, status) else {
            return;
        };
        let written: Vec<String> = match self.lander.changes(&workspace) {
            Ok(changes) => changes
                .into_iter()
                .filter_map(|change| match change {
                    FileChange::Added(path) | FileChange::Modified(path) => Some(path),
                    FileChange::Deleted(_) => None,
                })
                .collect(),
            // The task's result notes it once, where its changes are read.
            Err(_) => return,
        };
        if written.is_empty() {
            return;
        }
        let (catalog, registry) = match self.kinds() {
            Ok(kinds) => kinds,
            Err(problem) => return result.notes.push(problem),
        };
        let store = FsStateStore::new(&workspace.dir);
        let Some(staged) = StagedRun::new(&self.project.root, &record.id.0) else {
            return;
        };
        let items = match crate::place::overlaid(self.store.as_ref(), &store, &staged) {
            Ok(items) => items,
            Err(error) => {
                let problem = format!("PolyWright couldn't read the items: {error}");
                return result.notes.push(problem);
            }
        };
        for mut item in items {
            let Some(kind) = catalog.get(item.kind.as_str()) else {
                continue;
            };
            let Some(layout) = &kind.layout else {
                continue;
            };
            let mut attached = false;
            for slot in &kind.parts {
                for path in &written {
                    let Some((_, ext)) = path.rsplit_once('.') else {
                        continue;
                    };
                    let expected = layout.path_for(&item.id.0, &slot.name, 1, ext);
                    let held = item.parts.iter().any(|part| part.path.as_str() == path);
                    if expected
                        .ok()
                        .is_none_or(|expected| expected.as_str() != path)
                        || held
                    {
                        continue;
                    }
                    let (Ok(at), Ok(bytes)) = (
                        ProjectPath::new(path),
                        std::fs::read(workspace.dir.join(path)),
                    ) else {
                        continue;
                    };
                    let mime = detect_mime(&bytes, at.file_name(), &registry);
                    if !mime.matches_any(&slot.accepts) {
                        continue;
                    }
                    if !slot.many {
                        item.parts.retain(|part| part.slot != slot.name);
                    }
                    item.parts
                        .push(PartRef::detect(&slot.name, at, bytes, &registry));
                    attached = true;
                }
            }
            if !attached {
                continue;
            }
            item.updated = Some(Utc::now());
            let key = item.key();
            // Placed through the store once the task's files landed.
            let fed = match self.store.load_item(&key).ok().flatten() {
                Some(project) => Some(project),
                None => store.load_item(&key).ok().flatten(),
            };
            let actor = Actor::Agent {
                id: record.specialist.clone(),
                run: Some(record.id.0.clone()),
            };
            let origin = Origin::Placement {
                run: record.id.0.clone(),
            };
            if let Err(error) = staged.stage_record(item, fed, actor, origin) {
                let problem = format!("PolyWright couldn't record {key}: {error}");
                result.notes.push(problem);
            }
        }
    }
}

#[cfg(test)]
mod tests;
