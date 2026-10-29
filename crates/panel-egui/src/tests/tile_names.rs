//! Tile maps whose cells are tile names, end to end against the fake
//! host, shaped like live run 7's project: a level whose `layout` part is
//! a JSON grid of names (`"empty"` for an empty cell) with no legend,
//! linked to a tile set of six separate tiles, named either by the set's
//! `tile_names` field or by the layout's own `tile_names` member.

use egui::{Pos2, Role};
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{Mutation, SlicePart};
use serde_json::{Value, json};

use super::*;

/// Run 7's Level Editor map, without the legend prop its repair added.
const LEVELS: &str = r#"
panel_id: level-editor
title: "Level Editor"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/level-1-pond" }
    props: { part: layout, tiles_via_link: tileset }
    controllers: [ctl.tile_paint, ctl.navigate]
"#;

/// The same map, looked at only.
const CHECK: &str = r#"
panel_id: level-check
title: "Level check"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/level-1-pond" }
    props: { part: layout, tiles_via_link: tileset }
    controllers: [ctl.navigate]
"#;

/// Run 7's tile names, in tile order.
const NAMES: [&str; 6] = [
    "grass-top",
    "dirt",
    "stone-platform",
    "water",
    "leaf-decor",
    "fly",
];

/// The level: a 4 x 3 grid of names, `"empty"` empty; `listed` puts the
/// tile names in the layout, as run 7's coder did.
fn level(listed: bool) -> SliceItem {
    let mut level = item("level", "level-1-pond", json!({"title": "Level 1: Pond"}));
    let mut part = SlicePart::made(
        "layout",
        "levels/level-1-pond-layout.json",
        "application/json",
    );
    let mut layout = json!({
        "tileset": "hop-tileset",
        "tile_size": 16,
        "grid": [
            ["empty", "empty", "stone-platform", "empty"],
            ["grass-top", "grass-top", "water", "grass-top"],
            ["dirt", "dirt", "water", "dirt"]
        ]
    });
    if listed {
        let mut names: Vec<&str> = NAMES.to_vec();
        names.push("empty");
        layout["tile_names"] = json!(names);
    }
    part.value = Some(layout);
    level.parts.push(part);
    level
        .refs
        .insert("tileset".into(), vec!["tileset/hop-tileset".into()]);
    level
}

/// The tile set, six separate 16 x 16 files; `named` gives it its
/// `tile_names` field.
fn set(named: bool) -> SliceItem {
    let mut fields = json!({"title": "Hop Tileset", "tile_size": 16});
    if named {
        fields["tile_names"] = json!(NAMES);
    }
    let mut set = item("tileset", "hop-tileset", fields);
    for n in 1..=6 {
        let name = match n {
            1 => "art/tiles/hop-tileset-tiles.png".to_owned(),
            n => format!("art/tiles/hop-tileset-tiles-{n}.png"),
        };
        set.parts.push(SlicePart::made("tiles", &name, "image/png"));
    }
    set
}

/// A host with `level` and `set`, each tile's picture there.
fn host_with(level: SliceItem, set: SliceItem) -> FakeHost {
    let mut host = FakeHost::default();
    host.items.insert(level.key.clone(), level);
    for at in 0..set.parts.len() {
        let address = set.address(at).unwrap_or_default();
        host.images.insert(
            format!("{}@{address}", set.key),
            egui::TextureId::Managed(at as u64 + 1),
        );
    }
    host.items.insert(set.key.clone(), set);
    host
}

/// Both ways run 7's tiles are named: by the set, and by the layout.
fn hosts() -> [FakeHost; 2] {
    [
        host_with(level(false), set(true)),
        host_with(level(true), set(false)),
    ]
}

fn harness_of(host: FakeHost) -> Harness<'static, Bench> {
    harness_with(LEVELS, host)
}

fn harness_with(yaml: &str, host: FakeHost) -> Harness<'static, Bench> {
    panel_harness(view_of(yaml, None), host, egui::vec2(700.0, 600.0))
}

/// The screen point at the middle of cell `[row, col]` of the 4-wide map.
fn cell(harness: &Harness<'static, Bench>, [row, col]: [f32; 2]) -> Pos2 {
    let map = harness
        .get_by_role_and_label(Role::Image, "Tile map, 4 x 3 cells")
        .rect();
    let side = map.width().min(crate::media::TILE_CELL * 4.0) / 4.0;
    map.min + egui::vec2(side * (col + 0.5), side * (row + 0.5))
}

/// Press and let go at `at`, a frame apart, the way a person clicks.
fn tap(harness: &mut Harness<'static, Bench>, at: Pos2) {
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
}

/// Every change the frames so far asked for.
fn changes(harness: &mut Harness<'static, Bench>) -> Vec<Mutation> {
    let taken = harness.state_mut().taken();
    assert!(taken.errors.is_empty(), "{:?}", taken.errors);
    taken.mutations().into_iter().cloned().collect()
}

fn one_cell(path: &str, value: Value) -> Vec<Mutation> {
    vec![Mutation::SetPartValue {
        item: "level/level-1-pond".into(),
        slot: "layout".into(),
        path: path.into(),
        value,
    }]
}

#[test]
fn the_palette_is_the_six_named_tiles() {
    for host in hosts() {
        let harness = harness_of(host);
        for name in NAMES {
            assert!(
                harness
                    .query_by_role_and_label(Role::Button, &format!("Tile {name}"))
                    .is_some(),
                "no {name} in the palette"
            );
        }
        // Empty is Erase, never a tile; and there are no numbered tiles.
        assert!(harness.query_by_label("Tile empty").is_none());
        assert!(harness.query_by_label("Tile 1").is_none());
    }
}

#[test]
fn painting_a_named_tile_writes_its_name_into_exactly_that_cell() {
    for host in hosts() {
        let mut harness = harness_of(host);
        harness.get_by_label("Tile dirt").click();
        harness.run_ok();
        changes(&mut harness);
        let at = cell(&harness, [0.0, 1.0]);
        tap(&mut harness, at);
        assert_eq!(changes(&mut harness), one_cell("/grid/0/1", json!("dirt")));
    }
}

#[test]
fn erase_writes_the_empty_value_the_grid_uses() {
    for host in hosts() {
        let mut harness = harness_of(host);
        harness.get_by_label("Erase").click();
        harness.run_ok();
        let at = cell(&harness, [1.0, 0.0]);
        tap(&mut harness, at);
        assert_eq!(changes(&mut harness), one_cell("/grid/1/0", json!("empty")));
    }
}

#[test]
fn each_named_cell_draws_its_tile_and_empty_cells_draw_none() {
    for host in hosts() {
        let harness = harness_with(CHECK, host);
        let drawn = harness.state().host.asked.borrow().clone();
        // grass-top is the first tile, dirt the second, stone-platform the
        // third and water the fourth.
        for address in ["tiles", "tiles#2", "tiles#3", "tiles#4"] {
            assert!(
                drawn.contains(&format!("tileset/hop-tileset@{address}")),
                "{address} not drawn: {drawn:?}"
            );
        }
        // No cell is a leaf or a fly, and "empty" is no item's picture.
        for address in ["tileset/hop-tileset@tiles#5", "empty@content"] {
            assert!(!drawn.contains(&address.to_owned()), "{address}: {drawn:?}");
        }
    }
}
