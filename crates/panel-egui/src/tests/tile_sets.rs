//! A tile set's tiles painted one by one, shaped like live run 11's
//! project: a `tileset` item whose `tiles` part keeps one 16 x 16 file
//! per tile (no `tile_sheet@1` sheet: each file is a card of its own, by
//! its number). Its Sprites & Tiles panel showed
//! the tiles in a gallery with nothing to open a clicked tile in; the
//! tileset-editor preset puts a canvas beside the gallery that paints the
//! tile picked there.

use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{Mutation, SlicePart};
use serde_json::json;

use super::media_panels::drag;
use super::*;

/// How many tiles run 11's set had.
const TILES: usize = 8;

/// The set's key.
const SET: &str = "tileset/pondside-tiles";

/// Run 11's tile set: eight tiles, each a file of its own.
fn pondside() -> SliceItem {
    let mut set = item(
        "tileset",
        "pondside-tiles",
        json!({"name": "Pondside Tiles"}),
    );
    for n in 1..=TILES {
        let path = format!("art/tiles/pondside-tiles-tiles-{n}.png");
        set.parts.push(SlicePart::made("tiles", &path, "image/png"));
    }
    set
}

/// A host with the set, each tile's picture there and 16 x 16, by its
/// address: the first tile is the slot's own (`tiles`), the rest `tiles#n`.
fn host() -> FakeHost {
    let mut host = FakeHost::default();
    let set = pondside();
    for (n, address) in set.addresses().into_iter().enumerate() {
        let address = format!("{SET}@{address}");
        host.images
            .insert(address.clone(), egui::TextureId::Managed(n as u64 + 1));
        host.sizes.insert(address, [16, 16]);
    }
    host.items.insert(set.key.clone(), set);
    host
}

/// A tile set editor on the project's tile sets: pick a tile in the
/// gallery, paint it on the canvas, edit the set's fields.
const EDITOR: &str = "panel_id: tiles
title: Tiles
layout:
  split:
    direction: horizontal
    ratio: 0.32
    a: tiles
    b: { split: { direction: vertical, ratio: 0.72, a: canvas, b: fields } }
selections:
  tileset: { kind: tileset, default: first }
components:
  - slot: tiles
    component: view.gallery
    bind: { items: [tileset] }
    props: { asset: tiles }
    controllers: [{ pack: ctl.select, into: tileset }]
  - slot: canvas
    component: view.image_canvas
    bind: { item: $tileset, asset: tiles }
    controllers: [ctl.pixel_edit, ctl.navigate]
  - slot: fields
    component: view.field_grid
    bind: { item: $tileset }
    controllers: [ctl.field_edit]
";

/// [`EDITOR`] on the project's tile sets.
fn editor() -> Harness<'static, Bench> {
    panel_harness(view_of(EDITOR, None), host(), egui::vec2(1000.0, 700.0))
}

/// The canvas showing the tile file `n`.
fn canvas(harness: &Harness<'static, Bench>, n: usize) -> egui::Rect {
    let label = format!("Pondside Tiles (pondside-tiles-tiles-{n}.png)");
    harness.get_by_role_and_label(Role::Image, &label).rect()
}

/// A short stroke across the middle of the canvas showing tile file `n`.
fn stroke(harness: &mut Harness<'static, Bench>, n: usize) {
    let from = canvas(harness, n).center() - egui::vec2(20.0, 0.0);
    drag(harness, from, from + egui::vec2(40.0, 10.0));
}

/// Every change the frames so far asked for, each from the pixel pack.
fn changes(harness: &mut Harness<'static, Bench>) -> Vec<Mutation> {
    let taken = harness.state_mut().taken();
    assert!(taken.errors.is_empty(), "{:?}", taken.errors);
    for submission in &taken.submissions {
        assert_eq!(submission.pack, "ctl.pixel_edit");
    }
    taken.mutations().into_iter().cloned().collect()
}

/// Apply `mutations` as the store would, and let the panel catch up.
fn apply(harness: &mut Harness<'static, Bench>, mutations: &[Mutation]) {
    let bench = harness.state_mut();
    for mutation in mutations {
        bench.host.apply(mutation);
    }
    bench.view.refresh();
    harness.run_ok();
}

#[test]
fn a_tile_picked_in_the_gallery_is_the_one_its_canvas_paints() {
    let mut harness = editor();
    harness
        .get_by_role_and_label(Role::Button, "Pondside Tiles 6")
        .click();
    harness.run_ok();
    changes(&mut harness);
    // One stroke on the picked tile is one change, to that tile's file.
    stroke(&mut harness, 6);
    let first = changes(&mut harness);
    let [Mutation::AddEditLayer { item, slot, layer }] = first.as_slice() else {
        panic!("one new layer: {first:?}");
    };
    assert_eq!((item.as_str(), slot.as_str()), (SET, "tiles#6"));
    assert_eq!(layer.payload["ops"].as_array().map(Vec::len), Some(1));
    // The next stroke on it adds to the same layer of the same file.
    apply(&mut harness, &first);
    assert!(harness.query_by_label("Your strokes").is_some());
    stroke(&mut harness, 6);
    let second = changes(&mut harness);
    let [
        Mutation::UpdateLayer {
            slot,
            layer,
            payload,
            ..
        },
    ] = second.as_slice()
    else {
        panic!("one update: {second:?}");
    };
    assert_eq!((slot.as_str(), layer.as_str()), ("tiles#6", "user-1"));
    assert_eq!(payload["ops"].as_array().map(Vec::len), Some(2));
}

#[test]
fn a_stroke_on_another_tile_starts_that_tiles_own_layer() {
    let mut harness = editor();
    // The first tile, the slot's own file, is on the canvas until another
    // is picked.
    stroke(&mut harness, 1);
    let first = changes(&mut harness);
    assert!(
        matches!(first.as_slice(), [Mutation::AddEditLayer { slot, .. }] if slot == "tiles"),
        "{first:?}"
    );
    // Before the store has caught up, another tile is picked and painted:
    // its stroke is its own, never added to the first tile's layer.
    harness
        .get_by_role_and_label(Role::Button, "Pondside Tiles 2")
        .click();
    harness.run_ok();
    stroke(&mut harness, 2);
    let second = changes(&mut harness);
    let [Mutation::AddEditLayer { slot, layer, .. }] = second.as_slice() else {
        panic!("a new layer on the second tile: {second:?}");
    };
    assert_eq!(slot, "tiles#2");
    assert_eq!(layer.payload["ops"].as_array().map(Vec::len), Some(1));
}
