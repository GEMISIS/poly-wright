use egui::{Role, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::contract::Contract;
use panel_spec::slice::{PartStatus, SliceItem, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::contracts::{POND_TILES, SET, SHEET, incomplete, sheet_spec, spec, tile_set};
use crate::tests::{FakeHost, ViewBench, item, view_harness};

type Harness = egui_kittest::Harness<'static, ViewBench>;

/// The set's sheet part, its picture `size` pixels when the host knows it.
fn bench(set: SliceItem, size: Option<[u32; 2]>) -> ViewBench {
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: set,
        slot: SHEET.into(),
    });
    bench.host = FakeHost::default();
    bench
        .host
        .images
        .insert(SET.into(), egui::TextureId::Managed(0));
    bench.host.sizes.extend(size.map(|size| (SET.into(), size)));
    bench
}

fn drawn(bench: ViewBench) -> Harness {
    view_harness(TileSet, bench, vec2(420.0, 400.0))
}

/// Whether the tile `name` is the picked one.
fn picked_tile(harness: &Harness, name: &str) -> bool {
    let tile = harness.get_by_role_and_label(Role::Button, name);
    tile.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

#[test]
fn a_cut_sheet_is_its_named_tiles_and_a_click_picks_one() {
    let mut harness = drawn(bench(tile_set(), Some([128, 16])));
    assert!(harness.query_by_label("8 tiles, 16 x 16 px each").is_some());
    // Each tile once, in the spec's order, wrapped to the room.
    let at = |name: &str| harness.get_by_role_and_label(Role::Button, name).rect();
    for pair in POND_TILES.windows(2) {
        let (before, after) = (at(pair[0]), at(pair[1]));
        assert!(
            after.left() > before.left() || after.top() > before.top(),
            "{pair:?}"
        );
        assert!(after.right() <= 420.0);
    }
    assert!(harness.query_by_label_contains("not cut").is_none());
    // The first is picked until another is.
    assert!(picked_tile(&harness, "grass-top"));
    assert!(!picked_tile(&harness, "leaf"));
    harness.get_by_role_and_label(Role::Button, "leaf").click();
    harness.run_ok();
    harness.run_ok();
    assert!(picked_tile(&harness, "leaf"));
    assert!(!picked_tile(&harness, "grass-top"));
    // The pick is the panel's: its raw sheet rings the same tile.
    assert_eq!(crate::view::picked(&harness.state().state, SET), 6);
    // It reports nothing a pack would act on.
    assert!(harness.state().responses.iter().all(ViewResponse::is_idle));
}

#[test]
fn a_sheet_not_its_specs_grid_is_not_cut_and_says_why() {
    // Live run 14's 4646 x 468 picture for a 128 x 16 grid: its tiles are
    // still named, each a swatch, and the set says its picture is not cut.
    let harness = drawn(bench(tile_set(), Some([4646, 468])));
    assert!(
        harness
            .query_by_label_contains("Its picture is not cut into its tiles")
            .is_some()
    );
    assert!(harness.query_by_label_contains("128x16").is_some());
    for name in POND_TILES {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, name)
                .is_some()
        );
    }
    // Only the sheet cut is asked for as tiles.
    assert!(harness.state().host.asked.borrow().is_empty());
    // Its size not known yet, it waits as swatches and says nothing.
    let harness = drawn(bench(tile_set(), None));
    assert!(harness.query_by_label_contains("not cut").is_none());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "flower")
            .is_some()
    );
}

#[test]
fn a_set_of_one_tile_says_one_and_a_set_of_none_says_so() {
    let mut one = tile_set();
    let tiles = json!([{"name": "moss", "shape": "fill"}]);
    one.specs.insert(
        SHEET.into(),
        spec(
            Contract::TileSheet,
            json!({"tile_size": 32, "columns": 1, "tiles": tiles}),
        ),
    );
    let harness = drawn(bench(one, Some([32, 32])));
    assert!(harness.query_by_label("1 tile, 32 x 32 px").is_some());
    assert!(picked_tile(&harness, "moss"));
    let mut none = tile_set();
    let mut empty = sheet_spec();
    empty["tiles"] = json!([]);
    none.specs
        .insert(SHEET.into(), spec(Contract::TileSheet, empty));
    let harness = drawn(bench(none, Some([128, 16])));
    assert!(harness.query_by_label(NO_TILES).is_some());
    assert_eq!(harness.query_all_by_role(Role::Button).count(), 0);
}

#[test]
fn a_sheet_not_made_empty_or_pending_says_so() {
    let mut unmade = tile_set();
    unmade.parts[0].status = PartStatus::Missing;
    let harness = drawn(bench(unmade, None));
    assert!(harness.query_by_label(NOT_MADE).is_some());
    assert_eq!(harness.query_all_by_role(Role::Button).count(), 0);
    let mut empty = bench(tile_set(), None);
    empty.slice = ModelSlice::Empty {
        hint: String::new(),
    };
    assert!(drawn(empty).query_by_label("Nothing here").is_some());
    let mut pending = bench(tile_set(), None);
    pending.slice = ModelSlice::Pending;
    assert!(drawn(pending).query_by_label("Working on it...").is_some());
}

#[test]
fn a_part_that_is_no_tile_sheet_is_invalid_with_its_problems() {
    let invalid = |bench: ViewBench, problem: &str| {
        let harness = drawn(bench);
        assert!(harness.query_by_label(INVALID_SET).is_some());
        assert!(
            harness.query_by_label_contains(problem).is_some(),
            "{problem}"
        );
        assert_eq!(harness.query_all_by_role(Role::Button).count(), 0);
    };
    // A picture held to no contract is never cut some other way.
    let mut plain = tile_set();
    plain.specs.clear();
    invalid(bench(plain, Some([128, 16])), "names no such contract");
    // A spec that isn't complete says what it lacks.
    let mut partial = tile_set();
    partial
        .specs
        .insert(SHEET.into(), incomplete(Contract::TileSheet, "tiles"));
    invalid(bench(partial, Some([128, 16])), "its tiles");
    // Another slot of the set's item is not its sheet.
    let mut other = tile_set();
    other
        .parts
        .push(SlicePart::made("cover", "art/cover.png", "image/png"));
    let mut cover = bench(other, Some([128, 16]));
    cover.slice = ModelSlice::Asset {
        item: tile_set(),
        slot: "cover".into(),
    };
    invalid(cover, "names no such contract");
    // Many items, or one item with no part bound, are no part at all.
    let mut listed = bench(tile_set(), Some([128, 16]));
    listed.slice = ModelSlice::Collection {
        items: vec![tile_set()],
    };
    invalid(listed, "names no such contract");
    let mut whole = bench(tile_set(), Some([128, 16]));
    whole.slice = ModelSlice::Item {
        item: item("tile-set", "pond", json!({})),
    };
    invalid(whole, "names no such contract");
}
