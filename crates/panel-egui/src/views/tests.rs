use serde_json::json;

use super::*;
use crate::registry::Registry;
use crate::tests::item;

#[test]
fn an_item_is_called_by_its_title_like_field_else_its_id() {
    assert_eq!(
        item_title(&item("k", "a", json!({"title": "Hello"}))),
        "Hello"
    );
    assert_eq!(
        item_title(&item("k", "a", json!({"name": "Named"}))),
        "Named"
    );
    // A blank title is skipped.
    assert_eq!(
        item_title(&item("k", "a", json!({"title": " ", "label": "Labelled"}))),
        "Labelled"
    );
    assert_eq!(item_title(&item("k", "the-id", json!({}))), "the-id");
    let mut keyless = item("k", "a", json!({}));
    keyless.key = "loose".into();
    assert_eq!(item_title(&keyless), "loose");
}

#[test]
fn a_list_of_files_keeps_only_the_extensions_its_prop_names() {
    // Live run 6's Godot Build listed the art and the music among the code.
    let files = vec![
        item(
            "file",
            "scripts/player.gd",
            json!({"path": "scripts/player.gd"}),
        ),
        item("file", "art/frog.png", json!({"path": "art/frog.png"})),
        item("file", "scenes/main.tscn", json!({"name": "MAIN.TSCN"})),
        item("file", "README", json!({})),
    ];
    let keys =
        |kept: Vec<SliceItem>| -> Vec<String> { kept.into_iter().map(|item| item.key).collect() };
    let none = serde_json::Map::new();
    assert_eq!(with_extensions(&files, &Props::new(&none)).len(), 4);
    let code = json!({"extensions": ["gd", ".TSCN"]});
    let code = code.as_object().unwrap();
    assert_eq!(
        keys(with_extensions(&files, &Props::new(code))),
        ["file/scripts/player.gd", "file/scenes/main.tscn"]
    );
}

#[test]
fn part_statuses_read_in_words() {
    assert_eq!(part_status_text(PartStatus::Made), "made");
    assert_eq!(part_status_text(PartStatus::Missing), "not made yet");
    assert_eq!(part_status_text(PartStatus::Pending), "being made");
    assert_eq!(part_status_text(PartStatus::Stale), "out of date");
    assert_eq!(part_status_text(PartStatus::Invalid), "breaks its contract");
}

#[test]
fn every_catalog_view_this_crate_draws_is_registered() {
    let registry = Registry::builtin();
    let catalog = panel_spec::Catalog::builtin();
    let ids = registry.view_ids();
    assert_eq!(ids.len(), 27);
    for id in ids {
        assert!(catalog.component(id).is_some(), "{id} is in the catalog");
    }
}

#[test]
fn a_crowded_table_s_first_column_leads() {
    // They fit: as share does.
    assert_eq!(share_leading(&[50.0, 50.0], 200.0, 10.0), [100.0, 100.0]);
    // One column: as share does.
    assert_eq!(share_leading(&[500.0], 200.0, 10.0), [200.0]);
    // Crowded: the first keeps its width, up to its share of the room.
    assert_eq!(
        share_leading(&[60.0, 300.0, 300.0], 200.0, 10.0),
        [60.0, 70.0, 70.0]
    );
    assert_eq!(
        share_leading(&[300.0, 300.0, 300.0], 200.0, 10.0),
        [90.0, 55.0, 55.0]
    );
}

#[test]
fn columns_share_the_room() {
    assert_eq!(share(&[], 100.0, 10.0), Vec::<f32>::new());
    assert_eq!(share(&[0.0, 0.0], 100.0, 10.0), [0.0, 0.0]);
    // They all fit: scaled up to fill.
    assert_eq!(share(&[50.0, 50.0], 200.0, 10.0), [100.0, 100.0]);
    // Too wide: the narrow keeps its width, the wide ones share the rest.
    let out = share(&[20.0, 400.0, 400.0], 300.0, 10.0);
    assert_eq!(out[0], 20.0);
    assert!((out[1] - 140.0).abs() < 0.01 && (out[2] - 140.0).abs() < 0.01);
    assert!((out.iter().sum::<f32>() - 300.0).abs() < 0.01);
    // None below the least (or an equal share when that is less).
    let out = share(&[1000.0, 1000.0, 30.0], 90.0, 50.0);
    assert!(out.iter().all(|width| *width >= 30.0 - 0.01), "{out:?}");
    assert!(out.iter().sum::<f32>() <= 90.01);
    // A wide column whose share would fall under the least is held to it.
    let out = share(&[10.0, 12.0, 1000.0], 60.0, 25.0);
    assert!(out[2] >= 25.0 - 0.01, "{out:?}");
    // One squeezed under the least is pinned to it, and the rest shared
    // again.
    let out = share(&[10.0, 100.0, 1000.0], 150.0, 40.0);
    assert_eq!(out[0], 10.0);
    assert_eq!(out[1], 40.0);
    assert!((out[2] - 100.0).abs() < 0.01, "{out:?}");
}
