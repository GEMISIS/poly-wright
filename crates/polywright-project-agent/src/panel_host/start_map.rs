//! A New button's item starts like its siblings, and a map starts from its
//! spec.
//!
//! When a panel's New button makes an item, it links, through each
//! one-item link, what every sibling links there (the tile set they are
//! all built from); its values file starts beside theirs, holding the same
//! members from its own fields, so tuning it changes its file and not
//! theirs (run 11's level 2 had none); and each of its `tile_map@1` parts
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
use polywright_core::kind::{KindCatalog, KindDef};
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
        let values = siblings
            .iter()
            .find_map(|sibling| self.sibling_values(sibling, &record));
        if let Some((path, doc)) = values {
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
            let made = item.part(slot).is_some() || record.parts.iter().any(|p| p.slot == slot);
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
