//! A New button's item starts like its siblings, and a map starts from its
//! spec.
//!
//! When a panel's New button makes an item, it links, through each
//! one-item link, what every sibling links there (the tile set they are
//! all built from); its values file starts from its kind's fields (each
//! number and switch, at the item's value, else the field's default) at
//! the kind's values path, never copied from a sibling's, so tuning it
//! changes its file and not theirs (run 11's level 2 had none); and each of its `tile_map@1` parts
//! starts as the empty map its spec says ([`MapSpec::empty`]: its width and
//! height, every cell `null`, nothing placed, drawn from the tile set it
//! now links), never a copy of a sibling's emptied by guesses at its
//! members. All of it is the user's, from their press, and undone like any
//! edit.
//!
//! An item whose map part is not made yet says, in its slice, the map it
//! starts from ([`Service::with_starts`]), when its spec is complete; its
//! map view offers to start it by hand. The start is one `StartPart`
//! change, theirs, logged and undone like any other. An item whose spec
//! isn't complete offers none: its view says what the spec lacks.

use panel_spec::contract::{Contract, tile_map::MapSpec};
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, ModelSlice, Mutation, Origin};
use polywright_context::Envelope;
use polywright_context::bound::{self, VALUES_SLOT};
use polywright_core::files::write_atomic;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::{KindCatalog, KindDef, spec_field};
use serde_json::Value;

use crate::service::Service;

impl Service {
    /// Start the item `key`, just made by a New button on a panel
    /// (`origin`), like its siblings: the one-item links they all share,
    /// its values file, and each of its maps empty at its spec's size.
    pub(super) fn start_like_siblings(&self, key: &str, origin: &Origin) {
        let model = self.model();
        let parsed = ItemKey::parse(key).ok();
        let catalog = model.catalog().ok();
        let def = parsed
            .as_ref()
            .zip(catalog.as_ref())
            .and_then(|(parsed, catalog)| catalog.get(parsed.kind.as_str()).cloned());
        let record = parsed
            .as_ref()
            .and_then(|parsed| model.backend().load_item(parsed).ok().flatten());
        let (Some(def), Some(record), Some(catalog)) = (def, record, catalog) else {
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
        let links = def.refs.iter().filter(|link| !link.many);
        for (link, to) in links.filter_map(|link| Some((link, shared_link(&siblings, &link.name)?)))
        {
            apply(Mutation::AddLink {
                from: key.to_owned(),
                link: link.name.clone(),
                to,
            });
        }
        // The project binds its values through files when its siblings do.
        let bound_by_file = siblings
            .iter()
            .any(|sibling| sibling.parts.iter().any(|part| part.slot == VALUES_SLOT));
        if let Some((path, doc)) = kind_values(&def, &record).filter(|_| bound_by_file) {
            self.write_part(&record, VALUES_SLOT, &path, &doc, &apply);
        }
        // The links are there now, so a map knows its tile set.
        let record = model
            .backend()
            .load_item(&record.key())
            .ok()
            .flatten()
            .unwrap_or(record);
        for slot in maps(&def) {
            let path = def
                .layout
                .as_ref()
                .and_then(|layout| layout.path_for(&record.id.0, slot, 1, "json").ok());
            let start = self.start_of(&catalog, &record, slot);
            if let (Some(doc), Some(path)) = (start, path) {
                self.write_part(&record, slot, &path, &doc, &apply);
            }
        }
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

    /// `slice`, with, on an item's, the map each of its `tile_map@1` parts
    /// not made yet starts from ([`SliceItem::starts`]), so its map view
    /// can offer to start one by hand: live run 13's level had no map, only
    /// a palette, and the only way to one was the paid "Lay out tile map".
    ///
    /// [`SliceItem::starts`]: panel_spec::slice::SliceItem::starts
    pub(crate) fn with_starts(&self, slice: ModelSlice) -> ModelSlice {
        let ModelSlice::Item { mut item } = slice else {
            return slice;
        };
        let model = self.model();
        let catalog = model.catalog().unwrap_or_default();
        let def = catalog.get(&item.kind).cloned();
        let record = ItemKey::parse(&item.key)
            .ok()
            .and_then(|key| model.backend().load_item(&key).ok().flatten());
        let (Some(def), Some(record)) = (def, record) else {
            return ModelSlice::Item { item };
        };
        for slot in maps(&def) {
            // Whether the slot holds any file: its first is as good as any.
            let made =
                item.first_part(slot).is_some() || record.parts.iter().any(|p| p.slot == slot);
            if let Some(start) = self.start_of(&catalog, &record, slot).filter(|_| !made) {
                item.starts.insert(slot.to_owned(), start);
            }
        }
        ModelSlice::Item { item }
    }

    /// The empty map `record`'s part `slot` starts from: its spec's size,
    /// drawn from the tile set it links (its id, `""` when it links none).
    /// `None` when its spec isn't complete.
    fn start_of(&self, catalog: &KindCatalog, record: &ItemRecord, slot: &str) -> Option<Value> {
        let map: MapSpec = catalog
            .part_spec(record.kind.as_str(), slot, &record.fields)
            .and_then(Result::ok)
            .and_then(|spec| spec.map())?;
        let tileset = record
            .refs
            .iter()
            .find(|link| link.name == map.tileset)
            .map_or_else(String::new, |link| link.id.0.clone());
        Some(map.empty(&tileset))
    }
}

/// The slots of `def` that hold a tile map.
fn maps(def: &KindDef) -> Vec<&str> {
    def.parts
        .iter()
        .filter(|slot| slot.holds(Contract::TileMap))
        .map(|slot| slot.name.as_str())
        .collect()
}

/// `record`'s values file, from its kind `def`'s fields: at the kind's
/// values path ([`bound::values_path`]), holding each field a panel tunes
/// (a number or a switch, by its schema's type, not a part's spec
/// parameter such as a map's width, which its file holds) at the item's
/// value, else the field's default. None when the kind has no such field
/// with a value.
fn kind_values(def: &KindDef, record: &ItemRecord) -> Option<(ProjectPath, Value)> {
    let fields = def.fields.as_ref()?["properties"].as_object()?;
    let spec_fields: Vec<String> = def
        .parts
        .iter()
        .filter_map(|slot| slot.contract.map(|c| (slot, c.contract.spec_schema())))
        .flat_map(|(slot, schema)| {
            let params: Vec<String> = schema["properties"]
                .as_object()
                .map(|params| params.keys().cloned().collect())
                .unwrap_or_default();
            params
                .into_iter()
                .map(|param| spec_field(def, &slot.name, &param))
                .collect::<Vec<_>>()
        })
        .collect();
    let tuned = |schema: &Value| {
        let kind = schema["type"].as_str().unwrap_or_default();
        matches!(kind, "number" | "integer" | "boolean")
    };
    let members: serde_json::Map<String, Value> = fields
        .iter()
        .filter(|(name, schema)| tuned(schema) && !spec_fields.contains(name))
        .filter_map(|(name, schema)| {
            let value = record.fields.get(name).or_else(|| schema.get("default"))?;
            Some((name.clone(), value.clone()))
        })
        .collect();
    if members.is_empty() {
        return None;
    }
    let path = bound::values_path(record.kind.as_str(), &record.id.0);
    ProjectPath::new(&path)
        .ok()
        .map(|path| (path, Value::Object(members)))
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

#[cfg(test)]
mod tests;

#[cfg(test)]
mod starts;
