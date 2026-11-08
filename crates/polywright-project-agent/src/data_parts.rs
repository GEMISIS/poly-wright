//! Data parts: the JSON an item keeps as one of its parts, such as a
//! level's tile map or its values file, holds to its part's contract
//! ([`panel_spec::contract`]), and nothing else.
//!
//! A JSON part is checked by its contract and the item's spec, never by
//! guesses at its members ([`files::check_json`]): a `tile_map@1` is read as the
//! one shape the contract says, its size the spec's and its cells tiles of
//! the tile set it links to (that set's own spec); a `values@1` holds only
//! the item's fields, each as its schema takes it. A problem is a
//! [`ContractError`] (where, what was expected, what was there, how to fix
//! it), said after the part: `level/pond-hop's tilemap at /grid/3/7:
//! expected null or one of the tile set's tiles ...`.
//!
//! The check runs where a data part is made and where it is reviewed:
//!
//! - **The slice plan** ([`Service::real_data`]): a part the slice planner
//!   wrote that breaks its contract is never saved; it becomes a piece for
//!   the agent that makes that part, or, with none, a part the slice's code
//!   writes ([`crate::slice_build::Service::laid_out_parts`]).
//! - **save_item** ([`crate::item_tools`]): such a text part is refused,
//!   with each problem.
//! - **The gap review** ([`crate::gaps`]): a part that breaks its contract
//!   is a gap, every part of every contract in one pass, media measured
//!   ([`problems_of`], [`Service::layout_gaps`]).
//! - **The setup's summary** ([`crate::setup_summary`]): each of the
//!   slice's data parts, with its result.
//!
//! Whoever writes a JSON part is told its contract and spec as one JSON
//! object ([`Service::part_context`]): the spec, the file's schema and,
//! for a map, its tile set's tiles by name, in order.

use std::collections::BTreeSet;
use std::path::Path;

use panel_spec::contract::{self, Contract, ContractError, FileFacts};
use polywright_backend::tools::{SaveItemArgs, SliceMedia, SlicePlanned};
use polywright_context::measure;
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::kind::animation::files as animation;
use polywright_core::kind::contracts::files;
use polywright_core::kind::{KindCatalog, KindRef};
use serde_json::Value;

use crate::service::Service;

/// What a piece that writes a data part is held to.
pub(crate) const EVERY_CELL: &str = "it holds to its contract exactly, as the task gives \
    it: every field the contract's file schema requires, nothing it doesn't take, \
    and every value as the spec says (a map's size, each cell a tile of its tile set or null)";

/// What a slice's piece that makes a data part is told, instead of the
/// cheap-media hint: data is small already, so it is made whole.
pub(crate) const WHOLE_DATA: &str = "This is the project's first working slice: keep it \
    small, but write the part whole, exactly as its contract and spec say (given with the \
    task, and by describe_part), never only its size.";

/// Whether a part taking `accepts` keeps JSON.
pub(crate) fn is_json(accepts: &[String]) -> bool {
    accepts
        .iter()
        .any(|mime| mime == "application/json" || mime.ends_with("+json"))
}

/// The problems of `record`'s parts (those of `only`, or every slot) as
/// its files are at `root`: one pass over every part holding each to its
/// contract with the one check ([`files::check_file`]), so a picture of
/// the wrong size, a sheet that isn't its grid, a sound or clip of the
/// wrong length, a map naming a tile its set lacks, a values file with a
/// field its kind lacks, and an index missing a state or a frame are each
/// a line, said after the part. A sprite's pictures are placed by its
/// index: the sheet it names is held to the grid and gives the index its
/// size, and the key pose and frame files beside it are the index's to
/// place. A part whose file can't be read is not checked: the gap review
/// says when a part has no file.
pub(crate) fn problems_of(
    root: &Path,
    catalog: &KindCatalog,
    record: &ItemRecord,
    only: Option<&str>,
    load: files::Lookup<'_>,
) -> Vec<String> {
    let key = record.key();
    findings_of(root, catalog, record, only, load)
        .iter()
        .map(|(slot, errors)| said(&format!("{key}'s {slot}"), errors))
        .collect()
}

/// [`problems_of`], with each problem as the check found it: each slot of
/// `record` (those of `only`, or every slot) whose files break their
/// contract, with its errors, in the order the parts are held (a set of
/// pictures short of a piece after them, once per slot). What the repair
/// of a part is told, exactly.
pub(crate) fn findings_of(
    root: &Path,
    catalog: &KindCatalog,
    record: &ItemRecord,
    only: Option<&str>,
    load: files::Lookup<'_>,
) -> Vec<(String, Vec<ContractError>)> {
    let kind = record.kind.as_str();
    let mut found: Vec<(String, Vec<ContractError>)> = Vec::new();
    for part in &record.parts {
        if only.is_some_and(|slot| slot != part.slot) {
            continue;
        }
        let slot = &part.slot;
        let sprite = catalog
            .slot(kind, slot)
            .is_some_and(|slot| slot.holds(Contract::SpriteAnimation));
        let picture = part.blob.mime_type.kind() == "image";
        let named = sprite
            .then(|| animation::load_index(root, record, slot))
            .flatten()
            .and_then(|(_, index)| index.sheet);
        let is_sheet = |part: &PartRef| Some(part.path.file_name()) == named.as_deref();
        if sprite && picture && !is_sheet(part) {
            continue;
        }
        let Ok(bytes) = std::fs::read(root.join(part.path.as_str())) else {
            continue;
        };
        let sheet = (sprite && !picture)
            .then(|| {
                let sheet = record.parts.iter().find(|part| is_sheet(part))?;
                let bytes = std::fs::read(root.join(sheet.path.as_str())).ok()?;
                match measure::facts(&bytes, sheet.blob.mime_type.as_str()) {
                    Ok(FileFacts::Image { width, height, .. }) => Some((width, height)),
                    _ => None,
                }
            })
            .flatten();
        let mime = part.blob.mime_type.as_str();
        let checked = files::check_file(catalog, record, slot, (&bytes, mime), sheet, load);
        if let Some(Err(errors)) = checked {
            found.push((slot.clone(), errors));
        }
    }
    // A set of pictures is held to the pieces its spec names, once: a
    // missing or extra piece is a finding of the slot (a spec problem the
    // files said already is not said again).
    let slots: BTreeSet<&str> = record.parts.iter().map(|part| part.slot.as_str()).collect();
    for slot in slots
        .into_iter()
        .filter(|slot| only.is_none_or(|only| only == *slot))
    {
        if let Some(Err(errors)) = files::check_pieces(catalog, record, slot, &[]) {
            let finding = (slot.to_owned(), errors);
            if !found.contains(&finding) {
                found.push(finding);
            }
        }
    }
    found
}

/// `errors` said after the part `named` (`level/a's tilemap`), a line each.
pub(crate) fn said(named: &str, errors: &[ContractError]) -> String {
    errors
        .iter()
        .map(|error| format!("{named} {error}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `made`, what an agent produces, takes `kind`'s part `slot`:
/// that slot, or every slot of the kind.
fn makes(made: &[KindRef], (kind, slot): (&str, &str)) -> bool {
    made.iter().any(|named| {
        named.kind.as_str() == kind && named.slot.as_deref().is_none_or(|named| named == slot)
    })
}

impl Service {
    /// The item of `key`, as the store has it.
    fn lookup(&self, key: &ItemKey) -> Option<ItemRecord> {
        self.store.load_item(key).ok().flatten()
    }

    /// `bytes` as `record`'s part `slot`, checked by its contract and its
    /// spec ([`files::check_part`]); `None` when that is no JSON part.
    pub(crate) fn check_part(
        &self,
        catalog: &KindCatalog,
        record: &ItemRecord,
        slot: &str,
        bytes: &[u8],
    ) -> Option<Result<String, Vec<ContractError>>> {
        files::check_part(catalog, record, slot, bytes, &|key| self.lookup(key))
    }

    /// What whoever writes `record`'s part `slot` is told of it, as one
    /// JSON object ([`files::part_context`]); `None` when the part names no
    /// contract or its spec isn't complete.
    pub(crate) fn part_context(&self, record: &ItemRecord, slot: &str) -> Option<Value> {
        let (catalog, _) = self.kinds().ok()?;
        files::part_context(&catalog, record, slot, &|key| self.lookup(key))?.ok()
    }

    /// [`Self::part_context`] as words for a task
    /// ([`crate::slice_build::LAYOUT_SAID`], then the JSON); empty when it
    /// has none.
    pub(crate) fn layout_words(&self, item: &ItemRecord, slot: &str) -> String {
        self.part_context(item, slot)
            .map(|context| format!("{}{context}", crate::slice_build::LAYOUT_SAID))
            .unwrap_or_default()
    }

    /// The problems of `record`'s parts, read from the project
    /// ([`problems_of`]): a line each, said after the part.
    pub(crate) fn part_problems(&self, catalog: &KindCatalog, record: &ItemRecord) -> Vec<String> {
        problems_of(&self.project.root, catalog, record, None, &|key| {
            self.lookup(key)
        })
    }

    /// The gaps in the project's parts, a line each: every part of an
    /// item of its own kinds that breaks its contract.
    pub(crate) fn layout_gaps(&self) -> Vec<String> {
        let Ok((catalog, _)) = self.kinds() else {
            return Vec::new();
        };
        let own = self.seen().kinds;
        let items = self.store.load_all_items().unwrap_or_default();
        items
            .into_iter()
            .filter(|item| item.tombstone.is_none() && own.contains(&item.kind.to_string()))
            .flat_map(|item| self.part_problems(&catalog, &item))
            .collect()
    }

    /// The planned item `item` as a record, its fields as planned.
    fn planned_record(item: &SaveItemArgs) -> Option<ItemRecord> {
        let key = ItemKey::parse(&format!("{}/{}", item.kind, item.item)).ok()?;
        let mut record = ItemRecord::new(key.kind, key.id);
        record.fields = item.fields.clone();
        Some(record)
    }

    /// What `item` saves as a data part that breaks its contract, when it
    /// does: its text's slot and the problems.
    fn stub(&self, catalog: &KindCatalog, item: &SaveItemArgs) -> Option<(String, String)> {
        let text = item.text.as_ref()?;
        let record = Self::planned_record(item)?;
        let checked = self.check_part(catalog, &record, &text.slot, text.content.as_bytes())?;
        checked
            .err()
            .map(|errors| (text.slot.clone(), contract::lines(&errors)))
    }

    /// `plan` with each data part its planner wrote that breaks its
    /// contract taken off its item, so it is never saved as one: it is a
    /// piece for the agent that makes that part (saved, or still being set
    /// up), to write whole; with none, the slice's code writes it, at the
    /// path its kind keeps it ([`Self::laid_out_parts`]).
    pub(crate) fn real_data(&self, mut plan: SlicePlanned) -> SlicePlanned {
        let Ok((catalog, _)) = self.kinds() else {
            return plan;
        };
        let mut makers: Vec<(String, Vec<KindRef>)> = self
            .project_specialists()
            .into_iter()
            .map(|agent| (agent.id, agent.produces))
            .collect();
        let starting = self.state().starting_agents.clone();
        makers.extend(
            starting
                .into_values()
                .map(|agent| (agent.id, agent.produces)),
        );
        for at in 0..plan.items.len() {
            let Some((slot, problem)) = self.stub(&catalog, &plan.items[at]) else {
                continue;
            };
            let item = &mut plan.items[at];
            item.text = None;
            let key = format!("{}/{}", item.kind, item.item);
            let maker = makers
                .iter()
                .find(|(_, made)| makes(made, (&item.kind, &slot)));
            let Some((agent, _)) = maker else {
                continue;
            };
            plan.media.push(SliceMedia {
                item: key.clone(),
                slot: slot.clone(),
                agent: agent.clone(),
                what: format!(
                    "Write {key}'s {slot} whole, as its contract and spec say (the plan's draft \
                     broke it: {problem})."
                ),
                states: Vec::new(),
            });
        }
        plan
    }

    /// `plan`'s items with every data part that breaks its contract taken
    /// off, as they are saved: a plan kept from before the check never
    /// saves one.
    pub(crate) fn without_stubs(&self, items: &[SaveItemArgs]) -> Vec<SaveItemArgs> {
        let catalog = self.kinds().map(|(catalog, _)| catalog).ok();
        items
            .iter()
            .cloned()
            .map(|mut item| {
                if catalog.as_ref().and_then(|c| self.stub(c, &item)).is_some() {
                    item.text = None;
                }
                item
            })
            .collect()
    }

    /// The data parts of `plan`'s items, as the media count says the media:
    /// each that holds to its contract, with its result (`level/pond-hop
    /// tilemap (40x12 cells, 7 placed)`), and each that doesn't, with its
    /// problems; a part with no file is the gap review's to say.
    pub(crate) fn slice_data(&self, plan: &SlicePlanned) -> (Vec<String>, Vec<String>) {
        let (mut real, mut held) = (Vec::new(), Vec::new());
        let Ok((catalog, _)) = self.kinds() else {
            return (real, held);
        };
        for planned in &plan.items {
            let key = format!("{}/{}", planned.kind, planned.item);
            let record = ItemKey::parse(&key)
                .ok()
                .and_then(|key| self.store.load_item(&key).ok().flatten());
            let Some(record) = record else { continue };
            for part in &record.parts {
                let path = self.project.root.join(part.path.as_str());
                let Ok(content) = std::fs::read(path) else {
                    continue;
                };
                match self.check_part(&catalog, &record, &part.slot, &content) {
                    Some(Ok(result)) => real.push(format!("{key} {} ({result})", part.slot)),
                    Some(Err(errors)) => {
                        held.push(said(&format!("{key}'s {}", part.slot), &errors));
                    }
                    None => {}
                }
            }
        }
        (real, held)
    }

    /// Whether `kind`'s part `slot` keeps JSON data.
    pub(crate) fn data_slot(&self, kind: &str, slot: &str) -> bool {
        let catalog = self.kinds().map(|(catalog, _)| catalog).ok();
        catalog
            .as_ref()
            .and_then(|catalog| catalog.slot(kind, slot))
            .is_some_and(|part| is_json(&part.accepts))
    }
}

#[cfg(test)]
mod tests;
