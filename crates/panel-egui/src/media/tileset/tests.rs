use panel_spec::contract::Contract;
use panel_spec::slice::{PartStatus, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::contracts::{SET, SHEET, incomplete, spec, tile_set};
use crate::tests::item;

fn sized(size: [u32; 2]) -> impl Fn(&str, &str) -> Option<[u32; 2]> {
    move |item, slot| (item == SET && slot == SHEET).then_some(size)
}

#[test]
fn a_sheet_exactly_its_specs_grid_is_cut_by_it() {
    let sheet = Sheet::of(&tile_set(), &sized([128, 16])).unwrap().unwrap();
    assert_eq!(sheet.picture, Picture::Cut);
    assert_eq!(sheet.item, SET);
    assert_eq!(sheet.slot, SHEET);
    assert_eq!(sheet.id(), "pond");
    assert_eq!(sheet.names()[7], "flower");
    assert_eq!(sheet.problem(), None);
    let first = sheet.uv(0).unwrap();
    assert_eq!(first.min, pos2(CELL_INSET / 128.0, CELL_INSET / 16.0));
    assert_eq!(sheet.uv(8), None);
}

#[test]
fn a_sheet_of_any_other_size_is_not_cut() {
    // Live run 14's: a 4646 x 468 picture for its 128 x 16 grid.
    let sheet = Sheet::of(&tile_set(), &sized([4646, 468]))
        .unwrap()
        .unwrap();
    let Picture::NotItsGrid(errors) = &sheet.picture else {
        panic!("{:?}", sheet.picture)
    };
    assert!(errors[0].expected.contains("128x16"));
    assert_eq!(sheet.problem(), errors.first());
    assert_eq!(sheet.uv(0), None);
    // Its size not known yet, it waits; not made, it says so.
    let waiting = Sheet::of(&tile_set(), &|_, _| None).unwrap().unwrap();
    assert_eq!(waiting.picture, Picture::Unknown);
    assert_eq!(waiting.uv(0), None);
    let mut unmade = tile_set();
    unmade.parts[0].status = PartStatus::Missing;
    let sheet = Sheet::of(&unmade, &sized([128, 16])).unwrap().unwrap();
    assert_eq!(sheet.picture, Picture::NotMade);
}

#[test]
fn a_set_with_no_sheet_or_an_incomplete_spec_has_none() {
    let mut plain = tile_set();
    plain.specs.clear();
    assert!(Sheet::of(&plain, &sized([128, 16])).is_none());
    let mut partial = tile_set();
    partial
        .specs
        .insert(SHEET.into(), incomplete(Contract::TileSheet, "tiles"));
    let errors = Sheet::of(&partial, &sized([128, 16])).unwrap().unwrap_err();
    assert_eq!(errors[0].pointer, "/tiles");
    let mut odd = tile_set();
    odd.specs.insert(
        SHEET.into(),
        spec(Contract::TileSheet, json!({"tile_size": 0})),
    );
    let errors = Sheet::of(&odd, &sized([128, 16])).unwrap().unwrap_err();
    assert_eq!(errors[0].actual, "one it can't read");
}

#[test]
fn a_gallery_shows_a_cut_sheets_tiles_else_the_slots_pictures() {
    let tiles = tiles_of(&tile_set(), SHEET, &sized([128, 16]));
    assert_eq!(tiles.len(), 8);
    assert_eq!(tiles[6].name.as_deref(), Some("leaf"));
    assert_eq!(tiles[6].slot, SHEET);
    // Not its grid: the one picture, whole.
    let tiles = tiles_of(&tile_set(), SHEET, &sized([4646, 468]));
    assert_eq!(tiles.len(), 1);
    assert_eq!(tiles[0].uv, whole());
    assert_eq!(tiles[0].name, None);
    // Another slot, or an item with no sheet: each of its pictures.
    let mut frames = item("tileset", "loose", json!({}));
    for n in 1..=3 {
        let path = format!("art/{n}.png");
        frames
            .parts
            .push(SlicePart::made("tiles", &path, "image/png"));
    }
    let tiles = tiles_of(&frames, "tiles", &|_, _| None);
    let slots: Vec<&str> = tiles.iter().map(|tile| tile.slot.as_str()).collect();
    assert_eq!(slots, ["tiles", "tiles#2", "tiles#3"]);
    assert!(tiles_of(&tile_set(), "other", &sized([128, 16])).is_empty());
}
