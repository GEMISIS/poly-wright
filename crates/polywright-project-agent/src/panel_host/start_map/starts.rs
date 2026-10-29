//! A map not made yet starts from its spec, on the user's press.

use std::sync::Arc;

use panel_spec::slice::{Actor, ModelSlice, Mutation};
use polywright_core::item::ItemRecord;
use serde_json::{Value, json};

use super::tests::{apply, fields, ponds_edge};
use crate::tests::support::Unit;

/// A level `id` with `fields` and no map, linked to the pond's tile set
/// when `linked`.
fn bare_level(unit: &Unit, id: &str, fields_of: Value, linked: bool) {
    apply(
        unit,
        Mutation::CreateItem {
            kind: "level".to_owned(),
            id: Some(id.to_owned()),
            fields: fields(fields_of),
        },
    );
    if linked {
        apply(
            unit,
            Mutation::AddLink {
                from: format!("level/{id}"),
                link: "tileset".to_owned(),
                to: "tileset/pondside".to_owned(),
            },
        );
    }
}

/// What the level `id`'s slice says its map starts from.
fn start_of(unit: &Unit, id: &str) -> Option<Value> {
    let mut item = panel_spec::slice::SliceItem::new("level", id);
    item.key = format!("level/{id}");
    let slice = unit.service.with_starts(ModelSlice::Item { item });
    serde_json::to_value(slice).unwrap()["item"]["starts"]
        .get("layout")
        .cloned()
}

#[test]
fn a_level_with_no_map_starts_empty_at_its_spec_size_on_its_tile_set() {
    let unit = ponds_edge();
    bare_level(&unit, "two", json!({"title": "Two"}), true);
    assert_eq!(
        start_of(&unit, "two"),
        Some(json!({"width": 3, "height": 2, "tileset": "pondside",
                    "grid": [[null, null, null], [null, null, null]], "entities": []}))
    );
    // Its own size is its spec's.
    bare_level(&unit, "wide", json!({"title": "Wide", "width": 5}), false);
    let wide = start_of(&unit, "wide").unwrap();
    assert_eq!(
        (wide["width"].clone(), wide["tileset"].clone()),
        (json!(5), json!(""))
    );
    // A level with its map has nothing to start.
    assert_eq!(start_of(&unit, "ponds-edge"), None);
}

#[test]
fn only_an_items_slice_of_a_known_kind_says_what_it_starts_from() {
    let unit = ponds_edge();
    let other = ModelSlice::Value { value: json!(1) };
    assert_eq!(unit.service.with_starts(other.clone()), other);
    let mut ghost = panel_spec::slice::SliceItem::new("ghost", "x");
    ghost.key = "ghost/x".to_owned();
    let slice = ModelSlice::Item { item: ghost };
    assert_eq!(unit.service.with_starts(slice.clone()), slice);
    let unsaved = panel_spec::slice::SliceItem::new("level", "unsaved");
    let slice = ModelSlice::Item { item: unsaved };
    assert_eq!(unit.service.with_starts(slice.clone()), slice);
}

#[test]
fn a_map_started_from_the_panel_is_the_users_logged_and_undone() {
    // A project on disk: the file is the store's to write and take away.
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    std::fs::create_dir_all(root.join(polywright_core::MARKER_DIR)).unwrap();
    let state: Arc<dyn polywright_core::store::StateStore> =
        Arc::new(polywright_core::store::FsStateStore::new(&root));
    let backend = polywright_core::item::projected::WithCore::new(
        state,
        leviath_core::mime::MimeRegistry::builtin(),
    );
    let store = polywright_context::Store::new(Arc::new(backend));
    assert!(unit.service.panels.store.set(store).is_ok());
    let unit = super::tests::ponds_edge_in(unit);
    bare_level(&unit, "two", json!({"title": "Two"}), true);
    let start = start_of(&unit, "two").unwrap();
    let service = Arc::clone(&unit.service);
    let press = Mutation::StartPart {
        item: "level/two".to_owned(),
        slot: "layout".to_owned(),
        value: start.clone(),
    };
    service.submit("levels", "map", "ctl.tile_paint", vec![press]);
    let level = record(&unit, "level/two");
    let part = level
        .parts
        .iter()
        .find(|part| part.slot == "layout")
        .unwrap();
    let file = service.project.root.join(part.path.as_str());
    let written: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(written, start);
    let entries = service.model().log().entries().unwrap();
    let last = entries.last().unwrap();
    assert_eq!(last.actor(), &Actor::User);
    service
        .model()
        .undo(last.seq(), Actor::User, false)
        .unwrap();
    assert!(!file.exists());
    assert!(record(&unit, "level/two").parts.is_empty());
}

/// The record of `key`.
fn record(unit: &Unit, key: &str) -> ItemRecord {
    super::tests::record(unit, key)
}
