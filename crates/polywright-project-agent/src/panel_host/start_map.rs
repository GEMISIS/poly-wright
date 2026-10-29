//! A New button's item starts like its siblings: an empty map to paint
//! and the tile set they are all built from (live run 10's New level had
//! no map, only a palette of ids 0 to 7).
//!
//! For each part of its kind laid out on a grid ([`is_grid`]) that keeps
//! JSON, the new item gets a copy of a sibling's map as a file of its
//! own: the same size, every cell the legend's empty tile, nothing the
//! sibling placed on it ([`panel_spec::placed`]: its flies, its start and
//! goal; live run 11's level 2 started with level 1's), and what named
//! the sibling (its key, its title) naming the new item. When the
//! siblings' values are bound to a values file the code reads
//! ([`VALUES_SLOT`]), the new item gets one of its own beside theirs,
//! holding the same members from its own fields, so tuning it changes its
//! file and not theirs (run 11's level 2 had none). And it links, through
//! each one-item link, what every sibling links there. All of it is the
//! user's, from their press, and undone like any edit.
//!
//! An item whose grid part is not made yet says, in its slice, what that
//! part starts from ([`Service::with_starts`]): a sibling's map emptied,
//! else an empty map of the size its fields, else the slice plan, plan
//! ([`said_size`]), else [`UNPLANNED_SIZE`]. Its map view offers to start
//! it by hand, at that size or another the user picks; the start is one
//! `StartPart` change, theirs, logged and undone like any other.

use panel_spec::path::ProjectPath;
use panel_spec::placed;
use panel_spec::slice::{Actor, ModelSlice, Mutation, Origin};
use panel_spec::tiles::{EMPTY_CELL, EMPTY_NAMES};
use polywright_backend::tools::SlicePlanned;
use polywright_context::Envelope;
use polywright_context::bound::{self, VALUES_SLOT};
use polywright_core::files::write_atomic;
use polywright_core::item::{ItemKey, ItemRecord};
use serde_json::{Value, json};

use crate::data_parts::{GRID_MEMBERS, is_grid, is_json};
use crate::layouts::planned_size;
use crate::service::Service;

/// The members a map keeps its legend in, at its top or under `meta`.
const LEGEND_MEMBERS: [&str; 2] = ["legend", "tile_legend"];

impl Service {
    /// Start the item `key`, just made by a New button on a panel
    /// (`origin`), like its siblings: an empty map of each grid part,
    /// and the one-item links they all share.
    pub(super) fn start_like_siblings(&self, key: &str, origin: &Origin) {
        let model = self.model();
        let parsed = ItemKey::parse(key).ok();
        let def = parsed
            .as_ref()
            .zip(model.catalog().ok())
            .and_then(|(parsed, catalog)| catalog.get(parsed.kind.as_str()).cloned());
        let record = parsed
            .as_ref()
            .and_then(|parsed| model.backend().load_item(parsed).ok().flatten());
        let (Some(def), Some(record)) = (def, record) else {
            return;
        };
        let siblings: Vec<ItemRecord> = model
            .backend()
            .load_items(&record.kind)
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.tombstone.is_none() && item.key() != record.key())
            .collect();
        let apply = |mutation| {
            let envelope = Envelope::new(mutation, Actor::User, origin.clone());
            model.apply(envelope).is_ok()
        };
        let grids = def
            .parts
            .iter()
            .filter(|slot| is_grid(slot) && is_json(&slot.accepts));
        for slot in grids {
            let copied = siblings
                .iter()
                .find_map(|sibling| self.sibling_map(sibling, &slot.name, &record));
            let path = def
                .layout
                .as_ref()
                .and_then(|layout| layout.path_for(&record.id.0, &slot.name, 1, "json").ok());
            if let (Some(doc), Some(path)) = (copied, path) {
                self.write_part(&record, &slot.name, &path, &doc, &apply);
            }
        }
        let values = siblings
            .iter()
            .find_map(|sibling| self.sibling_values(sibling, &record));
        if let Some((path, doc)) = values {
            self.write_part(&record, VALUES_SLOT, &path, &doc, &apply);
        }
        let links = def.refs.iter().filter(|link| !link.many);
        for (link, to) in links.filter_map(|link| Some((link, shared_link(&siblings, &link.name)?)))
        {
            apply(Mutation::AddLink {
                from: key.to_owned(),
                link: link.name.clone(),
                to,
            });
        }
    }

    /// `sibling`'s map in `slot`, read from its file and emptied for
    /// `record` ([`emptied`]); none when it has none that reads as one.
    fn sibling_map(&self, sibling: &ItemRecord, slot: &str, record: &ItemRecord) -> Option<Value> {
        let part = sibling.parts.iter().find(|part| part.slot == slot)?;
        let bytes = std::fs::read(self.project.root.join(part.path.as_str())).ok()?;
        let doc = serde_json::from_slice(&bytes).ok()?;
        emptied(doc, sibling, record)
    }

    /// `record`'s values file, from `sibling`'s ([`VALUES_SLOT`]): where it
    /// goes (where `sibling`'s is, named for `record`) and what it holds
    /// (each of its members `record` has a field for, from that field).
    /// None when `sibling` has no values file that is a JSON object, or
    /// `record` has none of its fields.
    fn sibling_values(
        &self,
        sibling: &ItemRecord,
        record: &ItemRecord,
    ) -> Option<(ProjectPath, Value)> {
        let part = sibling.parts.iter().find(|part| part.slot == VALUES_SLOT)?;
        let bytes = std::fs::read(self.project.root.join(part.path.as_str())).ok()?;
        let members = bound::values_of(&bytes).ok()?;
        let own: serde_json::Map<String, Value> = members
            .keys()
            .filter_map(|name| Some((name.clone(), record.fields.get(name)?.clone())))
            .collect();
        let kind = record.kind.as_str();
        let was = bound::values_path(kind, &sibling.id.0);
        let path = match part.path.as_str() {
            at if at == was => bound::values_path(kind, &record.id.0),
            at => at.replacen(&sibling.id.0, &record.id.0, 1),
        };
        let path = ProjectPath::new(&path)
            .ok()
            .filter(|path| *path != part.path)?;
        (!own.is_empty()).then_some((path, Value::Object(own)))
    }

    /// Write `doc` at `path` as `record`'s part in `slot` and point the
    /// slot at it with `apply`; nothing when the file is there already,
    /// and the file taken away again when the slot can't be set.
    fn write_part(
        &self,
        record: &ItemRecord,
        slot: &str,
        path: &ProjectPath,
        doc: &Value,
        apply: &dyn Fn(Mutation) -> bool,
    ) {
        let full = self.project.root.join(path.as_str());
        let text = serde_json::to_vec_pretty(doc).unwrap_or_default();
        let written = !full.exists() && write_atomic(&full, &text).is_ok();
        let set = written
            && apply(Mutation::SetAsset {
                item: record.key().to_string(),
                slot: slot.to_owned(),
                path: path.to_string(),
            });
        if written && !set {
            let _ = std::fs::remove_file(&full);
        }
    }
}

/// How big a map started by hand is when nothing plans its size:
/// `[width, height]` in cells.
pub(crate) const UNPLANNED_SIZE: [u64; 2] = [32, 18];

impl Service {
    /// `slice`, with, on an item's, the content each of its grid parts not
    /// made yet starts from ([`SliceItem::starts`]), so its map view can
    /// offer to start one by hand: live run 13's level had no map, only a
    /// palette, and the only way to one was the paid "Lay out tile map".
    pub(crate) fn with_starts(&self, slice: ModelSlice) -> ModelSlice {
        let ModelSlice::Item { mut item } = slice else {
            return slice;
        };
        let model = self.model();
        let def = model
            .catalog()
            .ok()
            .and_then(|catalog| catalog.get(&item.kind).cloned());
        let record = ItemKey::parse(&item.key)
            .ok()
            .and_then(|key| model.backend().load_item(&key).ok().flatten());
        let (Some(def), Some(record)) = (def, record) else {
            return ModelSlice::Item { item };
        };
        let unmade: Vec<&str> = def
            .parts
            .iter()
            .filter(|slot| is_grid(slot) && is_json(&slot.accepts))
            .filter(|slot| item.part(&slot.name).is_none())
            .filter(|slot| !record.parts.iter().any(|part| part.slot == slot.name))
            .map(|slot| slot.name.as_str())
            .collect();
        for slot in unmade {
            item.starts
                .insert(slot.to_owned(), self.start_of(&record, slot));
        }
        ModelSlice::Item { item }
    }

    /// The empty map `record`'s grid part `slot` starts from: a live
    /// sibling's, emptied ([`emptied`]: its size and form, so the code
    /// that reads them reads it), else, of the size its item's fields plan
    /// ([`planned_size`]), else the slice plan's piece for it says
    /// ("60 by 22 grid"), else [`UNPLANNED_SIZE`], every cell
    /// [`EMPTY_CELL`] (the tile maps' one contract).
    fn start_of(&self, record: &ItemRecord, slot: &str) -> Value {
        let siblings = self
            .model()
            .backend()
            .load_items(&record.kind)
            .unwrap_or_default();
        let copied = siblings
            .iter()
            .filter(|item| item.tombstone.is_none() && item.key() != record.key())
            .find_map(|sibling| self.sibling_map(sibling, slot, record));
        if let Some(doc) = copied {
            return doc;
        }
        let planned = planned_size(&record.fields);
        let said = self.sliced_size(&record.key().to_string(), slot);
        let [width, height] = [
            planned.width.map(|want| want.most),
            planned.height.map(|want| want.most),
        ];
        let [width, height] = match (width, height, said) {
            (Some(width), Some(height), _) => [width, height],
            (width, height, Some([w, h])) => [width.unwrap_or(w), height.unwrap_or(h)],
            (width, height, None) => [
                width.unwrap_or(UNPLANNED_SIZE[0]),
                height.unwrap_or(UNPLANNED_SIZE[1]),
            ],
        };
        let row = vec![EMPTY_CELL; width as usize];
        json!({"width": width, "height": height, "cells": vec![row; height as usize]})
    }

    /// The size the slice plan's piece making `key`'s part `slot` says (the
    /// setup's record as it goes, else as it was kept),
    /// `[width, height]` ([`said_size`]).
    fn sliced_size(&self, key: &str, slot: &str) -> Option<[u64; 2]> {
        // Kept on disk once setup ended; in memory while it goes.
        let record = self.creation_record();
        let record = record.or_else(|| self.store.load_creation().ok().flatten())?;
        let plan = record.slice?;
        let plan: SlicePlanned = serde_json::from_value(plan).ok()?;
        plan.media
            .iter()
            .filter(|piece| piece.item == key && piece.slot.trim() == slot)
            .find_map(|piece| said_size(&piece.what))
    }
}

/// The size `text` says a grid is, `[width, height]`: two numbers with
/// `by` or `x` between them ("60 by 22 grid", "40x20 tiles"), wide then
/// high; `None` when it says none.
pub(crate) fn said_size(text: &str) -> Option<[u64; 2]> {
    let lower = text.to_lowercase().replace(['×', 'x'], " x ");
    let words: Vec<&str> = lower.split_whitespace().collect();
    let number = |word: &str| word.parse::<u64>().ok().filter(|n| (1..=1000).contains(n));
    words.windows(3).find_map(|three| match three {
        [width, "by" | "x", height] => Some([number(width)?, number(height)?]),
        _ => None,
    })
}

/// What every one of `siblings` links through their one-item link
/// `link`, as `kind/id`, when they all link the same; none otherwise.
fn shared_link(siblings: &[ItemRecord], link: &str) -> Option<String> {
    let mut each = siblings.iter().map(|item| {
        let to: Vec<String> = item
            .refs
            .iter()
            .filter(|r| r.name == link)
            .map(|r| format!("{}/{}", r.kind, r.id.0))
            .collect();
        (to.len() == 1).then(|| to.concat())
    });
    let first = each.next().flatten();
    first.filter(|to| each.all(|other| other.as_ref() == Some(to)))
}

/// `doc`, `sibling`'s map, emptied for `record`: every cell its legend's
/// empty tile (else the top left cell's value), nothing placed on it
/// ([`placed::clear_placed`]), and what names `sibling` naming `record`.
/// `None` when it has no rows of cells.
fn emptied(mut doc: Value, sibling: &ItemRecord, record: &ItemRecord) -> Option<Value> {
    let member = GRID_MEMBERS
        .iter()
        .find(|name| doc.get(**name).is_some_and(Value::is_array))
        .map_or_else(String::new, |name| format!("/{name}"));
    let empty = empty_value(&doc, &member)?;
    let size = placed::size_of(&doc, &member);
    placed::clear_placed(&mut doc, &member, size);
    let blank: String = empty.as_str().unwrap_or(" ").chars().take(1).collect();
    let rows = doc.pointer_mut(&member).and_then(Value::as_array_mut);
    for row in rows.into_iter().flatten() {
        *row = match &*row {
            Value::Array(cells) => Value::Array(vec![empty.clone(); cells.len()]),
            Value::String(text) => Value::from(blank.repeat(text.chars().count())),
            other => other.clone(),
        };
    }
    let renamed = [names(sibling), names(record)];
    rename(&mut doc, &renamed);
    if let Some(meta) = doc.get_mut("meta") {
        rename(meta, &renamed);
    }
    Some(doc)
}

/// What names `item` in a map: its key, and its title (or name).
fn names(item: &ItemRecord) -> [Option<Value>; 2] {
    let title = ["title", "name"]
        .iter()
        .find_map(|field| item.fields.get(*field).cloned());
    [Some(Value::from(item.key().to_string())), title]
}

/// In `of`'s members, what names the sibling (`[was, now]`'s first: its
/// key, its title) made what names the new item.
fn rename(of: &mut Value, [was, now]: &[[Option<Value>; 2]; 2]) {
    for value in of
        .as_object_mut()
        .into_iter()
        .flat_map(|members| members.values_mut())
    {
        let at = was.iter().position(|old| old.as_ref() == Some(value));
        if let Some(new) = at.and_then(|at| now[at].clone()) {
            *value = new;
        }
    }
}

/// The value of the tile that is no tile in `doc` (its rows at the
/// pointer `rows`): the legend's entry called empty, as a number when the
/// cells are numbers; else the top left cell's value.
fn empty_value(doc: &Value, rows: &str) -> Option<Value> {
    let first = doc
        .pointer(rows)
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .and_then(|row| match row {
            Value::Array(cells) => cells.first().cloned(),
            Value::String(text) => text.chars().next().map(|c| Value::from(c.to_string())),
            _ => None,
        })?;
    let legend = LEGEND_MEMBERS.iter().find_map(|name| {
        doc.get(*name)
            .or_else(|| doc.get("meta").and_then(|meta| meta.get(*name)))
            .and_then(Value::as_object)
    });
    let named_empty = legend.into_iter().flatten().find_map(|(id, entry)| {
        let name = entry
            .as_str()
            .or_else(|| entry.get("name").and_then(Value::as_str))
            .unwrap_or_default();
        EMPTY_NAMES
            .contains(&name.to_ascii_lowercase().as_str())
            .then(|| id.clone())
    });
    let number = named_empty
        .as_deref()
        .filter(|_| first.is_number())
        .and_then(|id| id.parse::<i64>().ok());
    Some(match (number, named_empty) {
        (Some(number), _) => Value::from(number),
        (None, Some(id)) => Value::from(id),
        (None, None) => first,
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod starts;
