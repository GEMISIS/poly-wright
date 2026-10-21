//! A run's files, landed as the project's items.
//!
//! When a task whose agent produces kinds succeeds ([`ItemPlan`]), each file
//! its run handed back whose type a produced kind's slot takes becomes a
//! part of an item of that kind: the item the dispatch named as its target,
//! or one new item of the kind, named after the task. The file's bytes are
//! fetched from the backend and written into the task's workspace as a
//! normal project file, where the kind keeps its files
//! ([`Layout::path_for`]; a kind with no layout keeps them in a folder named
//! after it), and they replace the item's earlier files in that slot. A file
//! the run added somewhere else in the workspace moves there. The item's
//! record is written beside it, `.polywright/items/<kind>/<id>.toml`, saying
//! which agent made it, in which task, from which items and on what
//! request. All of it lands with the task's other changes, through the same
//! workspace, so History can undo it.
//!
//! A model picks its own format (Meta's image model answers WebP), so a
//! picture whose slot keeps none of its format is redrawn as PNG or JPEG
//! when the slot takes one of those ([`STILL_FORMATS`]).
//!
//! An item that would break its kind ([`ItemRecord::problems`]) is not
//! recorded: its files still land, and the task's result says why its
//! record did not.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use leviath_core::mime::{Blob, MimeRegistry, MimeType};
use polywright_backend::RunFile;
use polywright_core::item::{ItemKey, ItemRecord, PartRef, Provenance};
use polywright_core::kind::{DEFAULT_LAYOUT_FILE, KindCatalog, KindId, KindRef, Layout};
use polywright_core::landing::{FileChange, Workspace};
use polywright_core::store::{FsStateStore, ItemStore};
use polywright_core::task::{ItemPlan, RunOutput, TaskRecord, TaskResult, TaskStatus};
use polywright_core::{ItemId, files};

use crate::service::Service;

/// The extension of a file whose type names none.
pub(crate) const NO_EXTENSION: &str = "bin";

/// The most numbered ids tried for a new item before giving up.
pub(crate) const MAX_TRIES: usize = 100;

/// What landing one task's outputs works with.
struct Landing<'a> {
    /// The task.
    record: &'a TaskRecord,
    /// Its run.
    run: &'a str,
    /// Its plan.
    plan: &'a ItemPlan,
    /// Its workspace.
    workspace: &'a Workspace,
    /// The records in its workspace.
    store: FsStateStore,
    /// The files it added.
    added: Vec<String>,
    /// The project's kinds.
    catalog: KindCatalog,
    /// The project's mime registry.
    registry: MimeRegistry,
}

impl Service {
    /// Land the files `record`'s run handed back as the items its plan
    /// says, in its workspace, before the workspace's changes are read.
    /// Nothing happens unless the task succeeded with a plan, a run and a
    /// workspace. Anything that goes wrong is a note on `result`.
    pub(crate) fn keep_outputs(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) {
        let plan = record
            .landing
            .as_ref()
            .and_then(|landing| landing.items.as_ref());
        let workspace = self.lander.find(&record.id);
        let (Some(plan), Some(run), Some(workspace), TaskStatus::Succeeded) =
            (plan, &record.run_id, &workspace, status)
        else {
            return;
        };
        let (catalog, registry) = match self.kinds() {
            Ok(kinds) => kinds,
            Err(problem) => return result.notes.push(problem),
        };
        let added = match self.lander.changes(workspace) {
            Ok(changes) => added(&changes),
            Err(error) => {
                let problem = format!("PolyWright couldn't read what the task added: {error}");
                return result.notes.push(problem);
            }
        };
        let landing = Landing {
            record,
            run,
            plan,
            workspace,
            store: FsStateStore::new(&workspace.dir),
            added,
            catalog,
            registry,
        };
        let outputs = result.outputs.clone();
        self.land_outputs(&landing, &outputs, &mut result.notes);
    }

    /// Land each of `outputs` a produced kind takes, then record the items
    /// they made.
    fn land_outputs(&self, landing: &Landing<'_>, outputs: &[RunOutput], notes: &mut Vec<String>) {
        let mut keys: BTreeMap<KindId, ItemKey> = BTreeMap::new();
        let mut made: BTreeMap<ItemKey, ItemRecord> = BTreeMap::new();
        let mut filled: BTreeSet<(ItemKey, String)> = BTreeSet::new();
        for output in outputs {
            let Some((kind, slot, mime)) = place(landing, output) else {
                continue;
            };
            let key = keys
                .entry(kind.kind.clone())
                .or_insert_with(|| item_key(landing, &kind.kind))
                .clone();
            if !made.contains_key(&key) {
                match landing.store.load_item(&key) {
                    Ok(found) => {
                        let item = found
                            .unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone()));
                        made.insert(key.clone(), item);
                    }
                    Err(error) => {
                        notes.push(format!("PolyWright couldn't read {key}: {error}"));
                        continue;
                    }
                }
            }
            let item = made.get_mut(&key).expect("just made");
            let first = !filled.contains(&(key.clone(), slot.clone()));
            let n = match first {
                true => 1,
                false => item.parts.iter().filter(|part| part.slot == slot).count() + 1,
            };
            match self.land_output(landing, output, &key, &slot, n, mime) {
                Ok(part) => {
                    if first {
                        item.parts.retain(|kept| kept.slot != slot);
                        filled.insert((key.clone(), slot.clone()));
                    }
                    item.parts.push(part);
                }
                Err(problem) => notes.push(format!("\"{}\" wasn't kept: {problem}", output.name)),
            }
        }
        for (key, item) in made {
            record(landing, key, item, notes);
        }
    }

    /// Fetch `output`'s bytes and write them where `key`'s kind keeps the
    /// `n`th file of `slot`, moving a file the run added elsewhere; the
    /// part it makes.
    fn land_output(
        &self,
        landing: &Landing<'_>,
        output: &RunOutput,
        key: &ItemKey,
        slot: &str,
        n: usize,
        mime: MimeType,
    ) -> Result<PartRef, String> {
        let info = landing.registry.info(&mime);
        let ext = info.extensions.first().map_or(NO_EXTENSION, String::as_str);
        let layout = landing
            .catalog
            .get(key.kind.as_str())
            .and_then(|kind| kind.layout.clone())
            .unwrap_or_else(|| Layout {
                folder: key.kind.to_string(),
                file: DEFAULT_LAYOUT_FILE.to_string(),
            });
        let path = layout.path_for(&key.id.0, slot, n, ext)?;
        let file = RunFile::Artifact(output.name.clone());
        let fetched = self.backend.run_file(landing.run.to_string(), file);
        let mut bytes = self
            .runtime
            .block_on(fetched)
            .map_err(|error| format!("PolyWright couldn't fetch it: {error}"))?;
        let made = MimeType::parse(&output.mime).ok();
        if made.as_ref().map(MimeType::as_str) != Some(mime.as_str()) {
            bytes = redraw(&bytes, &mime)?;
        }
        let dir = &landing.workspace.dir;
        files::write_atomic(&dir.join(path.as_str()), &bytes)
            .map_err(|error| format!("PolyWright couldn't write {path}: {error}"))?;
        let moved = output.path != path.as_str() && landing.added.contains(&output.path);
        if moved && let Err(error) = std::fs::remove_file(dir.join(&output.path)) {
            return Err(format!("PolyWright couldn't move {}: {error}", output.path));
        }
        let blob = Blob::new(mime, bytes);
        Ok(PartRef::describe(slot, path, &blob, &landing.registry))
    }
}

/// The picture formats a picture is redrawn in when the slot its kind keeps
/// it in takes none of its own, best first.
pub(crate) const STILL_FORMATS: [&str; 2] = ["image/png", "image/jpeg"];

/// The produced kind, its slot and the type `output` is kept as, when one
/// of the kinds `landing`'s plan produces takes it: as it is, or for a
/// picture, redrawn in one of [`STILL_FORMATS`]. A model picks its own
/// format (Meta's image model answers WebP), and a kind may keep only PNG.
fn place<'a>(
    landing: &'a Landing<'_>,
    output: &RunOutput,
) -> Option<(&'a KindRef, String, MimeType)> {
    let mime = MimeType::parse(&output.mime).ok()?;
    let fits = |mime: &MimeType| {
        landing.plan.produces.iter().find_map(|kind| {
            kind.slot_for(&landing.catalog, mime)
                .map(|slot| (kind, slot.name.clone(), mime.clone()))
        })
    };
    let redrawn = || {
        STILL_FORMATS
            .iter()
            .filter_map(|still| MimeType::parse(still).ok())
            .find_map(|still| fits(&still))
    };
    fits(&mime).or_else(|| (mime.kind() == "image").then(redrawn).flatten())
}

/// `bytes`, a picture, redrawn as `to` (one of [`STILL_FORMATS`]).
pub(crate) fn redraw(bytes: &[u8], to: &MimeType) -> Result<Vec<u8>, String> {
    let failed = |error: image::ImageError| format!("PolyWright couldn't make it {to}: {error}");
    let picture = image::load_from_memory(bytes).map_err(failed)?;
    let (picture, format) = match to.as_str() {
        "image/jpeg" => (
            image::DynamicImage::ImageRgb8(picture.to_rgb8()),
            image::ImageFormat::Jpeg,
        ),
        _ => (picture, image::ImageFormat::Png),
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let written = picture.write_to(&mut out, format);
    written.map(|()| out.into_inner()).map_err(failed)
}

/// The item `landing`'s outputs of `kind` fill: the plan's target when it
/// is of that kind, otherwise a new one named after the task, numbered
/// when the name is taken.
fn item_key(landing: &Landing<'_>, kind: &KindId) -> ItemKey {
    if let Some(target) = landing
        .plan
        .target
        .as_ref()
        .filter(|target| target.kind == *kind)
    {
        return target.clone();
    }
    let base = slug(&landing.record.title);
    let free = |key: &ItemKey| matches!(landing.store.load_item(key), Ok(None));
    let named = |n: usize| ItemKey {
        kind: kind.clone(),
        id: ItemId(match n {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        }),
    };
    (1..=MAX_TRIES)
        .map(named)
        .find(free)
        .unwrap_or_else(|| ItemKey {
            kind: kind.clone(),
            id: ItemId::generate(),
        })
}

/// Record `item` in `landing`'s workspace, with its provenance, unless it
/// breaks its kind; what went wrong is a note.
fn record(landing: &Landing<'_>, key: ItemKey, mut item: ItemRecord, notes: &mut Vec<String>) {
    let plan = landing.plan;
    item.provenance = Some(Provenance {
        agent: Some(plan.agent.clone()),
        task: Some(landing.record.id.clone()),
        from: plan.from.clone(),
        prompt: Some(plan.prompt.clone()),
    });
    let now = Utc::now();
    item.created.get_or_insert(now);
    item.updated = Some(now);
    let problems = item.problems(&landing.catalog);
    if !problems.is_empty() {
        let problems = problems.join("; ");
        return notes.push(format!(
            "{key} wasn't recorded as an item, though its files landed: {problems}."
        ));
    }
    if let Err(error) = landing.store.save_item(&item) {
        notes.push(format!("PolyWright couldn't record {key}: {error}"));
    }
}

/// The paths of the files `changes` added.
fn added(changes: &[FileChange]) -> Vec<String> {
    changes
        .iter()
        .filter_map(|change| match change {
            FileChange::Added(path) => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// `title` as an item id: lowercase ASCII letters and digits, with `-`
/// between words, at most 48 characters; `item` when nothing is left.
pub(crate) fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut id = String::new();
    for word in words {
        if id.len() + word.len() + 1 > 48 {
            break;
        }
        if !id.is_empty() {
            id.push('-');
        }
        id.push_str(&word);
    }
    match id.is_empty() {
        true => "item".to_string(),
        false => id,
    }
}

#[cfg(test)]
mod tests;
