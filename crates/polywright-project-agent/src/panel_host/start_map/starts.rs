//! Live run 13's Level Editor: the level's map wasn't made, the view
//! showed "Not made yet" and a palette, and the only way to a map was the
//! paid "Lay out tile map". Each grid part not made yet now says what it
//! starts from, for the user to start it by hand.

use std::sync::Arc;

use panel_spec::slice::{SliceItem, SlicePart};
use polywright_backend::tools::SliceMedia;
use polywright_core::creation::CreationRecord;

use super::tests::{apply, ponds_edge};
use super::*;
use crate::tests::support::Unit;

/// A level `level/<id>` with `fields`, no map.
fn bare_level(unit: &Unit, id: &str, fields: Value) {
    apply(
        unit,
        Mutation::CreateItem {
            kind: "level".to_owned(),
            id: Some(id.to_owned()),
            fields: fields.as_object().cloned().unwrap_or_default(),
        },
    );
}

/// What the level `level/<id>`'s slice starts its map from.
fn start_of(unit: &Unit, id: &str) -> Option<Value> {
    let item = SliceItem::new("level", id);
    let slice = unit.service.with_starts(ModelSlice::Item { item });
    let slice = serde_json::to_value(slice).unwrap();
    slice.pointer("/item/starts/layout").cloned()
}

/// `start`'s size, `[width, height]`, from its rows.
fn size_of(start: &Value) -> [usize; 2] {
    let rows = start["cells"].as_array().unwrap();
    [rows[0].as_array().unwrap().len(), rows.len()]
}

#[test]
fn a_level_with_no_map_starts_from_its_siblings_emptied() {
    let unit = ponds_edge();
    bare_level(&unit, "two", json!({"title": "Two"}));
    let start = start_of(&unit, "two").expect("a start");
    assert_eq!(start["tiles"], json!([[-1, -1, -1], [-1, -1, -1]]));
    assert_eq!(start["meta"]["level"], "level/two");
    // Pond's Edge's map is made: nothing to start.
    assert_eq!(start_of(&unit, "ponds-edge"), None);
}

#[test]
fn with_no_sibling_a_map_starts_empty_at_its_planned_size() {
    let unit = ponds_edge();
    // Pond's Edge is gone: no sibling's form to follow.
    apply(
        &unit,
        Mutation::DeleteItem {
            item: "level/ponds-edge".to_owned(),
        },
    );
    bare_level(&unit, "sized", json!({"width": 5, "height": 2}));
    let start = start_of(&unit, "sized").unwrap();
    assert_eq!(start["width"], 5);
    assert_eq!(
        start["cells"],
        json!([
            [null, null, null, null, null],
            [null, null, null, null, null]
        ])
    );
    // The slice plan's piece says its size ("60 by 22").
    unit.service.begin_record(CreationRecord {
        slice: Some(json!({"summary": "s", "media": [SliceMedia {
            item: "level/planned".to_owned(),
            slot: "layout".to_owned(),
            agent: "level-designer".to_owned(),
            what: "Level1 tile map 6 by 3 grid with every cell as tile name or empty".to_owned(),
            ..SliceMedia::default()
        }]})),
        ..CreationRecord::default()
    });
    bare_level(&unit, "planned", json!({}));
    assert_eq!(size_of(&start_of(&unit, "planned").unwrap()), [6, 3]);
    // Its own field wins over the plan for its side.
    bare_level(&unit, "wide", json!({"width": 9}));
    let wide = start_of(&unit, "wide").unwrap();
    assert_eq!(size_of(&wide), [9, UNPLANNED_SIZE[1] as usize]);
    // Nothing says: the unplanned size.
    bare_level(&unit, "unsaid", json!({}));
    let unsaid = start_of(&unit, "unsaid").unwrap();
    assert_eq!(size_of(&unsaid), UNPLANNED_SIZE.map(|side| side as usize));
}

#[test]
fn a_planned_level_takes_the_plans_size_for_a_side_its_fields_leave() {
    let unit = ponds_edge();
    apply(
        &unit,
        Mutation::DeleteItem {
            item: "level/ponds-edge".to_owned(),
        },
    );
    unit.service.begin_record(CreationRecord {
        slice: Some(
            json!({"summary": "s", "media": [{"item": "level/tall", "slot": "layout",
            "agent": "level-designer", "what": "a 7x4 map"}]}),
        ),
        ..CreationRecord::default()
    });
    bare_level(&unit, "tall", json!({"height": 5}));
    assert_eq!(size_of(&start_of(&unit, "tall").unwrap()), [7, 5]);
}

#[test]
fn only_an_items_slice_of_a_known_kind_says_what_it_starts_from() {
    let unit = ponds_edge();
    let slice = ModelSlice::Empty {
        hint: String::new(),
    };
    assert_eq!(unit.service.with_starts(slice.clone()), slice);
    for key in [("level", "missing"), ("ghost", "x")] {
        let item = SliceItem::new(key.0, key.1);
        let slice = ModelSlice::Item { item };
        assert_eq!(unit.service.with_starts(slice.clone()), slice);
    }
    // A part the slice shows made is not started again.
    bare_level(&unit, "shown", json!({}));
    let mut item = SliceItem::new("level", "shown");
    item.parts
        .push(SlicePart::made("layout", "x.json", "application/json"));
    let slice = ModelSlice::Item { item };
    assert_eq!(unit.service.with_starts(slice.clone()), slice);
}

#[test]
fn a_finished_setups_kept_plan_still_says_the_size() {
    // Live run 13: setup had ended, its record kept only on disk, and the
    // level's map started 32 x 18, not the plan's 60 by 22.
    let unit = ponds_edge();
    apply(
        &unit,
        Mutation::DeleteItem {
            item: "level/ponds-edge".to_owned(),
        },
    );
    let record = CreationRecord {
        slice: Some(
            json!({"summary": "s", "media": [{"item": "level/kept", "slot": "layout",
            "agent": "level-designer", "what": "Level1 tile map 60 by 22 grid"}]}),
        ),
        ..CreationRecord::default()
    };
    unit.service.store.save_creation(&record).unwrap();
    assert!(unit.service.creation_record().is_none());
    bare_level(&unit, "kept", json!({}));
    assert_eq!(size_of(&start_of(&unit, "kept").unwrap()), [60, 22]);
}

#[test]
fn a_size_is_said_as_wide_by_high() {
    assert_eq!(said_size("Level1 tile map 60 by 22 grid"), Some([60, 22]));
    assert_eq!(said_size("a 40x20 map"), Some([40, 20]));
    assert_eq!(said_size("40 × 20"), Some([40, 20]));
    assert_eq!(said_size("two mossy platforms, 8 flies"), None);
    assert_eq!(said_size("0 by 3"), None);
    assert_eq!(said_size("60 by many"), None);
}

#[test]
fn a_setup_with_no_plan_or_one_that_does_not_read_says_no_size() {
    let unit = ponds_edge();
    apply(
        &unit,
        Mutation::DeleteItem {
            item: "level/ponds-edge".to_owned(),
        },
    );
    bare_level(&unit, "plain", json!({}));
    for slice in [None, Some(json!({"not": "a plan"}))] {
        unit.service.begin_record(CreationRecord {
            slice,
            ..CreationRecord::default()
        });
        let start = start_of(&unit, "plain").unwrap();
        assert_eq!(size_of(&start), UNPLANNED_SIZE.map(|side| side as usize));
    }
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
    bare_level(&unit, "two", json!({"title": "Two"}));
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
