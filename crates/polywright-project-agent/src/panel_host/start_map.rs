//! A New button's item starts like its siblings: an empty map to paint
//! and the tile set they are all built from (live run 10's New level had
//! no map, only a palette of ids 0 to 7).
//!
//! For each part of its kind laid out on a grid ([`is_grid`]) that keeps
//! JSON, the new item gets a copy of a sibling's map as a file of its
//! own: the same size, every cell the legend's empty tile, the sibling's
//! own placed things (lists of objects: its flies) left out, and what
//! named the sibling (its key, its title) naming the new item. And it
//! links, through each one-item link, what every sibling links there.
//! All of it is the user's, from their press, and undone like any edit.

use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_context::Envelope;
use polywright_core::files::write_atomic;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::{KindDef, PartSlot};
use serde_json::Value;

use crate::data_parts::{GRID_MEMBERS, is_grid, is_json};
use crate::service::Service;

/// What a legend calls the tile that is no tile.
const EMPTY_NAMES: [&str; 5] = ["empty", "none", "air", "blank", "nothing"];
/// The members a map keeps its legend in, at its top or under `meta`.
const LEGEND_MEMBERS: [&str; 2] = ["legend", "tile_legend"];

impl Service {
    /// Start the item `key`, just made by a New button on a panel
    /// (`origin`), like its siblings: an empty map of each grid part,
    /// and the one-item links they all share.
    pub(super) fn start_like_siblings(&self, key: &str, origin: &Origin) {
        let model = self.model();
        let (Ok(parsed), Ok(catalog)) = (ItemKey::parse(key), model.catalog()) else {
            return;
        };
        let Some(def) = catalog.get(parsed.kind.as_str()).cloned() else {
            return;
        };
        let Ok(Some(record)) = model.backend().load_item(&parsed) else {
            return;
        };
        let siblings: Vec<ItemRecord> = model
            .backend()
            .load_items(&parsed.kind)
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.tombstone.is_none() && item.key() != parsed)
            .collect();
        let apply = |mutation| {
            let envelope = Envelope::new(mutation, Actor::User, origin.clone());
            model.apply(envelope).is_ok()
        };
        for slot in def
            .parts
            .iter()
            .filter(|slot| is_grid(slot) && is_json(&slot.accepts))
        {
            self.start_map(&def, slot, &record, &siblings, &apply);
        }
        for link in def.refs.iter().filter(|link| !link.many) {
            let mut shared = siblings.iter().map(|item| {
                let mut to = item.refs.iter().filter(|r| r.name == link.name);
                match (to.next(), to.next()) {
                    (Some(one), None) => Some(format!("{}/{}", one.kind, one.id.0)),
                    _ => None,
                }
            });
            let first = shared.next().flatten();
            if let Some(to) = first.filter(|to| shared.all(|other| other.as_ref() == Some(to))) {
                apply(Mutation::AddLink {
                    from: key.to_owned(),
                    link: link.name.clone(),
                    to,
                });
            }
        }
    }

    /// Give `record` an empty copy of a sibling's map in `slot`, in a file
    /// of its own where `def` keeps its files; nothing when it has one,
    /// no sibling has one to copy, or the file is there already.
    fn start_map(
        &self,
        def: &KindDef,
        slot: &PartSlot,
        record: &ItemRecord,
        siblings: &[ItemRecord],
        apply: &dyn Fn(Mutation) -> bool,
    ) {
        if record.parts.iter().any(|part| part.slot == slot.name) {
            return;
        }
        let root = &self.project.root;
        let copied = siblings.iter().find_map(|sibling| {
            let part = sibling.parts.iter().find(|part| part.slot == slot.name)?;
            let bytes = std::fs::read(root.join(part.path.as_str())).ok()?;
            let doc: Value = serde_json::from_slice(&bytes).ok()?;
            emptied(doc, sibling, record)
        });
        let (Some(doc), Some(layout)) = (copied, def.layout.as_ref()) else {
            return;
        };
        let Ok(path) = layout.path_for(&record.id.0, &slot.name, 1, "json") else {
            return;
        };
        let full = root.join(path.as_str());
        let text = serde_json::to_vec_pretty(&doc).unwrap_or_default();
        if full.exists() || write_atomic(&full, &text).is_err() {
            return;
        }
        let set = apply(Mutation::SetAsset {
            item: record.key().to_string(),
            slot: slot.name.clone(),
            path: path.to_string(),
        });
        if !set {
            let _ = std::fs::remove_file(&full);
        }
    }
}

/// `doc`, `sibling`'s map, emptied for `record`: every cell its legend's
/// empty tile (else the top left cell's value), its lists of placed
/// things empty, and what names `sibling` naming `record`. `None` when it
/// has no rows of cells.
fn emptied(mut doc: Value, sibling: &ItemRecord, record: &ItemRecord) -> Option<Value> {
    let member = GRID_MEMBERS
        .iter()
        .find(|name| doc.get(**name).is_some_and(Value::is_array))
        .map(|name| (*name).to_owned());
    let empty = empty_value(&doc, member.as_deref())?;
    let rows = match &member {
        Some(name) => doc.get_mut(name),
        None => Some(&mut doc),
    }?
    .as_array_mut()?;
    for row in rows.iter_mut() {
        match row {
            Value::Array(cells) => cells.iter_mut().for_each(|cell| *cell = empty.clone()),
            Value::String(text) => {
                let blank = empty.as_str().unwrap_or(" ").chars().next().unwrap_or(' ');
                *text = std::iter::repeat_n(blank, text.chars().count()).collect();
            }
            _ => {}
        }
    }
    let names = |item: &ItemRecord| {
        let title = ["title", "name"]
            .iter()
            .find_map(|field| item.fields.get(*field).cloned());
        (Value::from(item.key().to_string()), title)
    };
    let (was, was_title) = names(sibling);
    let (now, now_title) = names(record);
    if let Some(members) = doc.as_object_mut() {
        for (name, value) in members.iter_mut() {
            let placed = value
                .as_array()
                .is_some_and(|list| !list.is_empty() && list.iter().all(Value::is_object));
            if placed && Some(name.as_str()) != member.as_deref() {
                *value = Value::Array(Vec::new());
            }
        }
    }
    rename(
        &mut doc,
        (&was, was_title.as_ref()),
        (&now, now_title.as_ref()),
    );
    if let Some(meta) = doc.get_mut("meta") {
        rename(meta, (&was, was_title.as_ref()), (&now, now_title.as_ref()));
    }
    Some(doc)
}

/// In `of`'s members, what is `was` (the sibling's key, its title) made
/// `now`'s.
fn rename(of: &mut Value, was: (&Value, Option<&Value>), now: (&Value, Option<&Value>)) {
    let Some(members) = of.as_object_mut() else {
        return;
    };
    for value in members.values_mut() {
        if value == was.0 {
            *value = now.0.clone();
        } else if let (Some(title), Some(new)) = (was.1, now.1)
            && value == title
        {
            *value = new.clone();
        }
    }
}

/// The value of the tile that is no tile in `doc` (its rows in `member`,
/// else the whole of it): the legend's entry called empty, as a number
/// when the cells are numbers; else the top left cell's value.
fn empty_value(doc: &Value, member: Option<&str>) -> Option<Value> {
    let rows = match member {
        Some(name) => doc.get(name),
        None => Some(doc),
    }?
    .as_array()?;
    let first = rows.first().and_then(|row| match row {
        Value::Array(cells) => cells.first().cloned(),
        Value::String(text) => text.chars().next().map(|c| Value::from(c.to_string())),
        _ => None,
    })?;
    let legend = LEGEND_MEMBERS.iter().find_map(|name| {
        doc.get(*name)
            .or_else(|| doc.get("meta").and_then(|meta| meta.get(*name)))
            .and_then(Value::as_object)
    });
    let named_empty = legend.and_then(|legend| {
        legend.iter().find_map(|(id, entry)| {
            let name = entry
                .as_str()
                .or_else(|| entry.get("name").and_then(Value::as_str))?;
            EMPTY_NAMES
                .contains(&name.to_ascii_lowercase().as_str())
                .then(|| id.clone())
        })
    });
    Some(match named_empty {
        Some(id) if first.is_number() => id.parse::<i64>().map_or(Value::from(id), Value::from),
        Some(id) => Value::from(id),
        None => first,
    })
}

#[cfg(test)]
mod tests;
