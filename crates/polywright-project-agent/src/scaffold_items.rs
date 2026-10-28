//! The files the starting setup made in a kind's folder, kept as items.
//!
//! A kind keeps its files in a folder of the project, and its panels list
//! its items. The scaffolder writes files, not item records, so a map it
//! drew in the maps folder would never show in the maps panel. When the
//! scaffolder succeeds, each file it added inside a kind's folder whose
//! type one of the kind's slots takes becomes a part of an item of that
//! kind: staged with the run's outputs, and placed through the store once
//! its files landed ([`crate::place`]), so the mutation log can undo them.
//! Works for any kind: it reads only the kind's folder and slots.
//!
//! One file is one item, named after the file (without a `-<slot>` ending
//! that the default layout adds), unless that item is taken: a slot that
//! holds many gives it another part, otherwise the id is numbered. A file
//! no slot takes, one already part of an item, and one anywhere else are
//! left alone. The item's provenance says the starting setup made it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::Utc;
use leviath_core::mime::MimeRegistry;
use pipeui_core::path::ProjectPath;
use polywright_context::stage::StagedRun;
use polywright_context::{Actor, Origin};
use polywright_core::ItemId;
use polywright_core::item::{ItemKey, ItemRecord, PartRef, Provenance, detect_mime};
use polywright_core::kind::{KindCatalog, KindDef, KindRef, Layout};
use polywright_core::store::FsStateStore;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};

use crate::creator::SCAFFOLDER;
use crate::outputs::slug;
use crate::service::Service;

/// What an item the starting setup made says it was asked for.
pub(crate) const STARTING_SETUP: &str = "starting setup";

/// The most files looked at in one kind's folder.
pub(crate) const MAX_FILES: usize = 500;

/// How deep inside a kind's folder files are looked for.
pub(crate) const MAX_DEPTH: usize = 6;

impl Service {
    /// Keep the files `record`, the starting setup's task, added in its
    /// kinds' folders as items in its workspace, before the workspace's
    /// changes are read. Nothing happens unless the scaffolder succeeded.
    /// Anything that goes wrong is a note on `result`.
    pub(crate) fn keep_scaffold_items(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) {
        let workspace = self.lander.find(&record.id);
        let (Some(workspace), TaskStatus::Succeeded) = (workspace, status) else {
            return;
        };
        if record.specialist != SCAFFOLDER {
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
        let mut made = Made::default();
        match crate::place::overlaid(self.store.as_ref(), &store, &staged) {
            Ok(items) => {
                for item in items {
                    made.known
                        .extend(item.parts.iter().map(|part| part.path.to_string()));
                    made.taken.insert(item.key());
                }
            }
            Err(error) => {
                let problem = format!("PolyWright couldn't read the items: {error}");
                return result.notes.push(problem);
            }
        }
        let laid_out = catalog
            .kinds()
            .into_iter()
            .filter(|kind| !KindCatalog::is_core(kind.id.as_str()))
            .filter_map(|kind| kind.layout.as_ref().map(|layout| (kind, layout)));
        for (kind, layout) in laid_out {
            gather(&workspace.dir, kind, layout, &catalog, &registry, &mut made);
        }
        let now = Utc::now();
        for (key, mut item) in made.items {
            item.provenance = Some(Provenance {
                agent: Some(SCAFFOLDER.to_string()),
                task: Some(record.id.clone()),
                from: Vec::new(),
                prompt: Some(STARTING_SETUP.to_string()),
                ..Provenance::default()
            });
            item.created = Some(now);
            item.updated = Some(now);
            let problems = item.problems(&catalog);
            if !problems.is_empty() {
                let problems = problems.join("; ");
                result
                    .notes
                    .push(format!("{key} wasn't recorded as an item: {problems}."));
            } else if let Err(error) = staged.stage_record(
                item,
                None,
                Actor::Agent {
                    id: SCAFFOLDER.to_string(),
                    run: Some(record.id.0.clone()),
                },
                Origin::Placement {
                    run: record.id.0.clone(),
                },
            ) {
                result
                    .notes
                    .push(format!("PolyWright couldn't record {key}: {error}"));
            }
        }
    }
}

/// The items made so far, and what they and the project's own items
/// already claim.
#[derive(Default)]
struct Made {
    /// The new items.
    items: BTreeMap<ItemKey, ItemRecord>,
    /// The paths that are a part of an item.
    known: BTreeSet<String>,
    /// Every item's key, the project's and the new ones.
    taken: BTreeSet<ItemKey>,
}

/// Make items of `kind` from the files in its folder that none claims.
fn gather(
    root: &Path,
    kind: &KindDef,
    layout: &Layout,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
    made: &mut Made,
) {
    let mut paths = Vec::new();
    list(root, &layout.folder, 0, &mut paths);
    paths.sort();
    let slots = KindRef {
        kind: kind.id.clone(),
        slot: None,
    };
    for path in paths {
        let Ok(project_path) = ProjectPath::new(&path) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(root.join(&path)) else {
            continue;
        };
        let mime = detect_mime(&bytes, project_path.file_name(), registry);
        let Some(slot) = slots.slot_for(catalog, &mime) else {
            continue;
        };
        if !made.known.insert(path) {
            continue;
        }
        let part = PartRef::detect(&slot.name, project_path, bytes, registry);
        let id = item_id(&part, &slot.name);
        let key = (1usize..)
            .map(|n| match n {
                1 => id.clone(),
                n => format!("{id}-{n}"),
            })
            .map(|id| ItemKey {
                kind: kind.id.clone(),
                id: ItemId(id),
            })
            .find(|key| !made.taken.contains(key) || (slot.many && made.items.contains_key(key)))
            .expect("counting never ends, so a free id is found");
        made.taken.insert(key.clone());
        made.items
            .entry(key.clone())
            .or_insert_with(|| ItemRecord::new(key.kind.clone(), key.id.clone()))
            .parts
            .push(part);
    }
}

/// The id of the item `part`'s file is: its name without the extension and
/// without the `-<slot>` the default layout ends it with.
fn item_id(part: &PartRef, slot: &str) -> String {
    let name = part.path.file_name();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let stem = stem.strip_suffix(&format!("-{slot}")).unwrap_or(stem);
    slug(stem)
}

/// The files in `folder` of the project at `root`, and below it, as paths
/// relative to `root`: not hidden, not links, at most [`MAX_FILES`].
fn list(root: &Path, folder: &str, depth: usize, found: &mut Vec<String>) {
    let entries = std::fs::read_dir(root.join(folder))
        .into_iter()
        .flatten()
        .flatten();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type();
        let path = format!("{folder}/{name}");
        let is = |test: fn(&std::fs::FileType) -> bool| kind.as_ref().is_ok_and(test);
        if name.starts_with('.') || is(std::fs::FileType::is_symlink) || found.len() >= MAX_FILES {
            continue;
        }
        if is(std::fs::FileType::is_dir) && depth < MAX_DEPTH {
            list(root, &path, depth + 1, found);
        } else if is(std::fs::FileType::is_file) {
            found.push(path);
        }
    }
}

#[cfg(test)]
mod tests;
