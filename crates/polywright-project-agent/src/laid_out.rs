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
//! A file written elsewhere whose name clearly names one item's empty slot
//! (`data/forest-tilemap.json`, the `forest` level's `tilemap`) is that
//! slot's too, when it names no other and no other file names it
//! ([`loose_matches`]). The file lands with the task's other changes; the item's record is
//! staged over the item as the workspace had it, and placed through the
//! store once they landed ([`crate::place`]). A file anywhere else, or one
//! the item already holds, is left alone; no item is made.
//!
//! A task's code binds its items' values the same way
//! ([`polywright_context::bound`]): a JSON object it writes at an item's
//! values file path becomes that item's values part, and a constant it
//! marks `polywright: <item>.<field>` is bound to that field.
//!
//! Only the run's own items take a file: ones in its workspace (as it was
//! given them, or as it made them), and, for a run with a desk, only the
//! ones its scope lets it change. Each is guarded by the version the run
//! was given, so a change the user made meanwhile is merged, not lost.

use std::collections::BTreeSet;

use panel_spec::path::ProjectPath;
use polywright_context::bound;
use polywright_context::stage::StagedRun;
use polywright_context::{Actor, Origin};
use polywright_core::clock::Timestamp;
use polywright_core::item::{ItemKey, ItemRecord, PartRef, detect_mime};
use polywright_core::kind::KindCatalog;
use polywright_core::landing::FileChange;
use polywright_core::store::{FsStateStore, ItemStore};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};

use crate::service::Service;

impl Service {
    /// Attach each file `record`'s task wrote at an item's layout path to
    /// that item, in its workspace, before the workspace's changes are
    /// read. Nothing happens unless the task succeeded; anything that goes
    /// wrong is a note on `result`, as is a data file it wrote that copies
    /// an item's field ([`crate::copies`]).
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
        let staged = StagedRun::new(&self.project.root, &record.id.0);
        let items = match crate::place::overlaid(self.store.as_ref(), &store, &staged) {
            Ok(items) => items,
            Err(error) => {
                let problem = format!("PolyWright couldn't read the items: {error}");
                return result.notes.push(problem);
            }
        };
        let own: BTreeSet<ItemKey> = store
            .load_all_items()
            .unwrap_or_default()
            .into_iter()
            .chain(staged.records().unwrap_or_default())
            .map(|item| item.key())
            .collect();
        let scope = staged.desk().ok().flatten().map(|desk| desk.scope);
        let mine = |item: &ItemRecord| {
            let key = item.key();
            let kind = item.kind.to_string();
            let allowed = scope.as_ref().is_none_or(|scope| {
                scope.mutate_items.contains(&key.to_string())
                    || scope.mutate_kinds.contains(&kind)
                    || (scope.create_kinds.contains(&kind)
                        && self.store.load_item(&key).ok().flatten().is_none())
            });
            own.contains(&key) && allowed
        };
        let mine: Vec<ItemRecord> = items.into_iter().filter(|item| mine(item)).collect();
        let loose = loose_matches(&catalog, &mine, &written);
        for mut item in mine {
            let Some(kind) = catalog.get(item.kind.as_str()) else {
                continue;
            };
            let mut attached = false;
            for slot in &kind.parts {
                for path in &written {
                    let Some((_, ext)) = path.rsplit_once('.') else {
                        continue;
                    };
                    let expected = kind
                        .layout
                        .as_ref()
                        .map(|layout| layout.path_for(&item.id.0, &slot.name, 1, ext));
                    let laid = expected
                        .and_then(Result::ok)
                        .is_some_and(|expected| expected.as_str() == path);
                    let named = loose.contains(&(item.key(), slot.name.clone(), path.clone()));
                    let held = item.parts.iter().any(|part| part.path.as_str() == path);
                    if !(laid || named) || held {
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
            attached |= bind_values(&workspace.dir, &written, &mut item, &registry);
            if !attached {
                continue;
            }
            item.updated = Some(Timestamp::now());
            let key = item.key();
            // Placed through the store once the task's files landed, over
            // the item as the run was given it.
            let fed = store.load_item(&key).ok().flatten();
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
        // With the files placed, each data file it wrote that copies an
        // item's field is said ([`crate::copies`]).
        let items = crate::place::overlaid(self.store.as_ref(), &store, &staged);
        let items = items.unwrap_or_default();
        let copied = crate::copies::copies(&workspace.dir, &written, &items);
        result.notes.extend(copied);
    }
}

/// Bind `item`'s values to what the task wrote under `dir` (`written`):
/// a JSON object at its values file's path
/// ([`bound::values_path`]) becomes its values part, and each constant
/// a written file marks for one of its fields ([`bound::markers`]) is
/// bound to it. Whether anything was bound.
fn bind_values(
    dir: &std::path::Path,
    written: &[String],
    item: &mut ItemRecord,
    registry: &leviath_core::mime::MimeRegistry,
) -> bool {
    let key = item.key().to_string();
    let values = bound::values_path(item.kind.as_str(), &item.id.0);
    let mut bound_any = false;
    let own = format!("{}/", polywright_context::MARKER_DIR);
    for path in written.iter().filter(|path| !path.starts_with(&own)) {
        let (Ok(at), Ok(bytes)) = (ProjectPath::new(path), std::fs::read(dir.join(path))) else {
            continue;
        };
        let held = item.parts.iter().any(|part| part.path.as_str() == path);
        if *path == values && !held && bound::values_of(&bytes).is_ok() {
            item.parts.retain(|part| part.slot != bound::VALUES_SLOT);
            item.parts.push(PartRef::detect(
                bound::VALUES_SLOT,
                at.clone(),
                bytes.clone(),
                registry,
            ));
            bound_any = true;
        }
        let text = String::from_utf8_lossy(&bytes);
        for marker in bound::markers(&text).into_iter().filter(|m| m.item == key) {
            let binding = bound::ConstantBinding {
                field: marker.field,
                path: at.clone(),
                name: marker.name,
            };
            if !item.constants.contains(&binding) {
                item.constants.retain(|old| old.field != binding.field);
                item.constants.push(binding);
                bound_any = true;
            }
        }
    }
    bound_any
}

/// The written files (`written`) whose names clearly name one of `items`'
/// empty slots, each as (item, slot, file): its name (less its extension,
/// in any case) holds the item's id and the slot's name, it names no other
/// item's empty slot, and no other file names that one. A file at no
/// item's layout path that is the only one for its slot.
fn loose_matches(
    catalog: &KindCatalog,
    items: &[ItemRecord],
    written: &[String],
) -> BTreeSet<(ItemKey, String, String)> {
    let mut found: Vec<(ItemKey, String, String)> = Vec::new();
    for path in written {
        let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
        let stem = name
            .rsplit_once('.')
            .map_or(name.as_str(), |(stem, _)| stem);
        for item in items {
            let parts = catalog
                .get(item.kind.as_str())
                .map(|kind| kind.parts.as_slice());
            for slot in parts.unwrap_or_default() {
                let empty = !item.parts.iter().any(|part| part.slot == slot.name);
                let id = item.id.0.to_lowercase();
                if empty && stem.contains(&id) && stem.contains(&slot.name.to_lowercase()) {
                    found.push((item.key(), slot.name.clone(), path.clone()));
                }
            }
        }
    }
    let once = |pick: &dyn Fn(&(ItemKey, String, String)) -> String,
                of: &(ItemKey, String, String)| {
        found.iter().filter(|other| pick(other) == pick(of)).count() == 1
    };
    found
        .iter()
        .filter(|of| once(&|m| m.2.clone(), of) && once(&|m| format!("{}#{}", m.0, m.1), of))
        .cloned()
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
