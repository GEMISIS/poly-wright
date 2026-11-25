//! The media panels end to end against the fake host: the Brand Assets
//! panel with its image canvas (select a row, drag a region, ask the
//! agent, paint, save), a tile map painted, and an animation played.

use std::sync::Arc;

use egui::{Pos2, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::raster::Raster;
use panel_spec::slice::{
    LayerInfo, LayerKind, Mutation, MutationKind, PartStatus, Region, SlicePart, WorkingInfo,
};
use panel_spec::{Actor, EditPolicy};
use serde_json::json;

use super::*;
use crate::media::{NO_PICTURE, SpriteSheet};
use crate::packs::{describe, whole};

const HONOLULU: &str = "brand_asset/honolulu";

/// The plan's Brand Assets panel, with the image canvas and its packs.
pub(crate) const BRAND_MEDIA: &str = r#"
panel_id: brand-assets
title: "Brand Assets"
layout: { template: browser, list: assets, detail: [preview, details] }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
  region: { of: preview, shape: rect }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title, type] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers:
      - ctl.navigate
      - ctl.pixel_edit
      - { pack: ctl.select_region, into: region }
      - { pack: ctl.invoke, agent: brand-asset-maker, slice: $region,
          prompt: "Change {{item.title}}{{#selection.region}} in the selected area{{/selection.region}}", label: "Generate content" }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

/// The brand host with Honolulu's picture: 200 x 100, white.
pub(crate) fn media_host() -> FakeHost {
    let mut host = FakeHost::brand();
    host.images
        .insert(HONOLULU.into(), egui::TextureId::Managed(0));
    host.sizes.insert(HONOLULU.into(), [200, 100]);
    let mut white = Raster::new(200, 100);
    white.pixels.fill([255, 255, 255, 255]);
    host.rasters.insert(HONOLULU.into(), Arc::new(white));
    host
}

fn media_harness(host: FakeHost) -> Harness<'static, Bench> {
    panel_harness(view_of(BRAND_MEDIA, None), host, egui::vec2(1000.0, 1400.0))
}

/// The canvas's picture node, by the label it gives.
fn canvas_rect(harness: &Harness<'static, Bench>) -> egui::Rect {
    harness
        .get_by_role_and_label(Role::Image, "Honolulu shoreline reference (honolulu.png)")
        .rect()
}

/// Drag the primary button from `from` to `to` in steps.
pub(crate) fn drag<S>(harness: &mut Harness<'static, S>, from: Pos2, to: Pos2) {
    harness.hover_at(from);
    harness.run_ok();
    harness.drag_at(from);
    harness.run_ok();
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_ok();
    }
    harness.drop_at(to);
    harness.run_ok();
}

fn pick_tool(harness: &mut Harness<'static, Bench>, tool: &str) {
    harness.get_by_label(tool).click();
    harness.run_ok();
}

fn region(harness: &Harness<'static, Bench>) -> Option<Region> {
    harness.state().view.view_state().region("region").cloned()
}

#[test]
fn the_media_brand_spec_is_valid() {
    let spec = parse_panel(BRAND_MEDIA).unwrap();
    let errors = panel_spec::validate(&spec, &Catalog::builtin(), &brand_model());
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn the_canvas_shows_the_selected_items_picture_and_its_size() {
    let mut harness = media_harness(media_host());
    canvas_rect(&harness);
    assert!(harness.query_by_label("200 x 100 px").is_some());
    assert!(harness.query_by_label(ZOOM_LABELS[0]).is_some());
    harness
        .get_by_role_and_label(Role::Button, "Primary logo")
        .click();
    harness.run_ok();
    // The logo has no picture: the canvas says so.
    assert!(harness.query_all_by_label(NO_PICTURE).next().is_some());
    assert!(
        harness
            .query_by_label(crate::packs::pixel::NO_PICTURE)
            .is_some()
    );
}

/// The zoom row's buttons.
const ZOOM_LABELS: [&str; 3] = ["Zoom out", "Zoom in", "Fit"];

#[test]
fn dragging_on_the_canvas_selects_a_region_and_the_agent_gets_it() {
    let mut harness = media_harness(media_host());
    assert!(harness.query_by_label(whole(None)).is_some());
    pick_tool(&mut harness, "Select");
    let rect = canvas_rect(&harness);
    drag(
        &mut harness,
        rect.center() - egui::vec2(40.0, 20.0),
        rect.center() + egui::vec2(40.0, 20.0),
    );
    let picked = region(&harness).expect("a region was selected");
    let Region::Rect { w, h, .. } = picked else {
        panic!("a rectangle: {picked:?}");
    };
    assert!(w >= 1.0 && h >= 1.0);
    assert!(harness.query_by_label(&describe(&picked)).is_some());
    // Generate content renders its prompt from the item and the region,
    // and carries both, in one click.
    harness
        .get_by_role_and_label(Role::Button, "Generate content")
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    let ask = taken.invokes.last().expect("the agent was asked");
    assert_eq!(ask.agent, "brand-asset-maker");
    assert_eq!(ask.items, [HONOLULU]);
    assert_eq!(ask.region, Some(picked));
    assert_eq!(
        ask.prompt,
        "Change Honolulu shoreline reference in the selected area"
    );
    assert!(ask.template.starts_with("Change {{item.title}}"));
    // Selecting is never a mutation.
    assert!(taken.submissions.is_empty());
    // Clear selection clears it, and says the whole image applies.
    harness.get_by_label(crate::packs::region::CLEAR).click();
    harness.run_ok();
    assert!(region(&harness).is_none());
    assert!(harness.query_by_label(whole(None)).is_some());
}

#[test]
fn choosing_another_asset_clears_the_region() {
    let mut harness = media_harness(media_host());
    pick_tool(&mut harness, "Select");
    let rect = canvas_rect(&harness);
    drag(
        &mut harness,
        rect.center(),
        rect.center() + egui::vec2(50.0, 30.0),
    );
    assert!(region(&harness).is_some());
    harness
        .get_by_role_and_label(Role::Button, "App icon")
        .click();
    harness.run_ok();
    assert!(region(&harness).is_none());
}

#[test]
fn a_stroke_adds_the_users_layer_then_updates_it_and_save_commits() {
    let mut harness = media_harness(media_host());
    let rect = canvas_rect(&harness);
    // Pencil is the tool in hand to begin with.
    drag(
        &mut harness,
        rect.center(),
        rect.center() + egui::vec2(30.0, 0.0),
    );
    let taken = harness.state_mut().taken();
    let kinds: Vec<MutationKind> = taken.mutations().iter().map(|m| m.kind()).collect();
    assert_eq!(kinds, [MutationKind::AddEditLayer]);
    assert_eq!(taken.submissions[0].pack, "ctl.pixel_edit");
    // The store applies it; the next stroke updates the same layer.
    let state = harness.state_mut();
    for mutation in taken.mutations() {
        state.host.apply(mutation);
    }
    state.view.refresh();
    harness.run_ok();
    assert!(harness.query_by_label("Unsaved edits: 1 layer").is_some());
    assert!(harness.query_by_label("Your strokes").is_some());
    let rect = canvas_rect(&harness);
    drag(
        &mut harness,
        rect.center(),
        rect.center() + egui::vec2(0.0, 20.0),
    );
    let taken = harness.state_mut().taken();
    let [Mutation::UpdateLayer { layer, payload, .. }] = taken.mutations().as_slice() else {
        panic!("one update: {:?}", taken.mutations());
    };
    assert_eq!(layer, "user-1");
    assert_eq!(payload["ops"].as_array().map(Vec::len), Some(2));
    // Every mutation that left was in the pack's whitelist.
    assert!(taken.errors.is_empty());
    let state = harness.state_mut();
    for mutation in taken.mutations() {
        state.host.apply(mutation);
    }
    state.view.refresh();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::Button, crate::packs::pixel::SAVE)
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert_eq!(
        taken.mutations(),
        [&Mutation::CommitAsset {
            item: HONOLULU.into(),
            slot: "content".into()
        }]
    );
}

#[test]
fn layers_toggle_and_remove_and_discard_drops_the_copy() {
    let mut host = media_host();
    host.items.get_mut(HONOLULU).unwrap().parts[0].working = Some(WorkingInfo {
        base_sha256: None,
        layers: vec![LayerInfo {
            id: "agent-1".into(),
            kind: LayerKind::Image,
            actor: Actor::Agent {
                id: "brand-asset-maker".into(),
                run: None,
            },
            visible: true,
            payload: json!({"x": 0, "y": 0}),
        }],
        stale: false,
    });
    let mut patch = Raster::new(10, 10);
    patch.pixels.fill([255, 0, 0, 255]);
    host.layer_rasters.insert("agent-1".into(), Arc::new(patch));
    let mut harness = media_harness(host);
    harness.get_by_label("Brand asset maker picture").click();
    harness.run_ok();
    harness.get_by_label("Remove").click();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::Button, crate::packs::pixel::DISCARD)
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    let kinds: Vec<MutationKind> = taken.mutations().iter().map(|m| m.kind()).collect();
    assert_eq!(
        kinds,
        [
            MutationKind::SetLayerVisibility,
            MutationKind::RemoveLayer,
            MutationKind::DiscardWorkingCopy
        ]
    );
}

#[test]
fn a_derived_item_shows_the_tools_off_with_the_reason() {
    let mut host = media_host();
    host.items.get_mut(HONOLULU).unwrap().policy = EditPolicy::Derived;
    let mut harness = media_harness(host);
    let why = "Brand asset is derived: change what it is made from instead";
    assert!(harness.query_by_label(why).is_some());
    let pencil = harness.get_by_label("Pencil");
    assert!(pencil.accesskit_node().is_disabled());
    // A stroke does nothing.
    let rect = canvas_rect(&harness);
    drag(
        &mut harness,
        rect.center(),
        rect.center() + egui::vec2(30.0, 0.0),
    );
    assert!(harness.state_mut().taken().submissions.is_empty());
}

#[test]
fn a_stale_working_copy_is_badged_and_cannot_be_saved() {
    let mut host = media_host();
    let part = &mut host.items.get_mut(HONOLULU).unwrap().parts[0];
    part.status = PartStatus::Stale;
    part.working = Some(WorkingInfo {
        base_sha256: Some("old".into()),
        layers: vec![LayerInfo {
            id: "user-1".into(),
            kind: LayerKind::Strokes,
            actor: Actor::User,
            visible: true,
            payload: json!({"ops": [{"op": "set", "points": [[1, 1]], "color": "#ff0000"}]}),
        }],
        stale: true,
    });
    let mut harness = media_harness(host);
    assert!(harness.query_by_label(crate::media::STALE).is_some());
    assert!(harness.query_by_label(crate::packs::pixel::STALE).is_some());
    let save = harness.get_by_role_and_label(Role::Button, crate::packs::pixel::SAVE);
    assert!(save.accesskit_node().is_disabled());
    // The decision card: move the edits onto the new version, or keep them
    // as a variant (or discard them).
    harness
        .get_by_role_and_label(Role::Button, crate::packs::pixel::REBASE)
        .click();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::Button, crate::packs::pixel::FORK)
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    let kinds: Vec<MutationKind> = taken.mutations().iter().map(|m| m.kind()).collect();
    assert_eq!(
        kinds,
        [
            MutationKind::RebaseWorkingCopy,
            MutationKind::ForkWorkingCopy
        ]
    );
}

#[test]
fn edits_over_a_picture_out_of_date_for_what_its_item_asks_save_as_any() {
    let mut host = media_host();
    let item = host.items.get_mut(HONOLULU).unwrap();
    let slot = item.parts[0].slot.clone();
    let mut spec = super::contracts::spec(
        panel_spec::contract::Contract::Image,
        json!({"width": 64, "height": 64}),
    );
    spec.unmet = vec![panel_spec::contract::ContractError::new(
        "",
        "64x64 pixels",
        "32x32",
    )];
    item.specs.insert(slot, spec);
    let part = &mut item.parts[0];
    part.status = PartStatus::Stale;
    part.working = Some(WorkingInfo {
        base_sha256: Some("now".into()),
        layers: vec![LayerInfo {
            id: "user-1".into(),
            kind: LayerKind::Strokes,
            actor: Actor::User,
            visible: true,
            payload: json!({"ops": [{"op": "set", "points": [[1, 1]], "color": "#ff0000"}]}),
        }],
        stale: false,
    });
    let harness = media_harness(host);
    // Nothing changed under the edits: no badge or card says it did, and
    // they save.
    assert!(harness.query_by_label(crate::media::STALE).is_none());
    assert!(harness.query_by_label(crate::packs::pixel::STALE).is_none());
    let save = harness.get_by_role_and_label(Role::Button, crate::packs::pixel::SAVE);
    assert!(!save.accesskit_node().is_disabled());
    let rebase = harness.query_by_role_and_label(Role::Button, crate::packs::pixel::REBASE);
    assert!(rebase.is_none());
}

/// A level: a tile map whose `grid` field names its linked set's tiles.
const LEVEL: &str = r#"
panel_id: level
title: "Level 1"
layout: { single: map }
selections:
  cells: { of: map, shape: cell_range }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one", cells_from: grid, tiles_via_link: tiles }
    controllers: [ctl.tile_paint, ctl.navigate, { pack: ctl.select_region, into: cells }]
"#;

fn level_host() -> FakeHost {
    let mut host = FakeHost::default();
    let mut level = item(
        "level",
        "one",
        json!({"grid": [["grass-top", "dirt", null], [null, "grass-top", "dirt"]]}),
    );
    let set = super::contracts::tile_set();
    level.refs.insert("tiles".into(), vec![set.key.clone()]);
    host.items.insert(level.key.clone(), level);
    host.images
        .insert(format!("{}@sheet", set.key), egui::TextureId::Managed(0));
    host.sizes.insert(format!("{}@sheet", set.key), [128, 16]);
    host.items.insert(set.key.clone(), set);
    host
}

#[test]
fn a_map_naming_no_tile_link_has_no_set_to_draw_from() {
    // The level links its set through `tiles`, as every map once did by
    // default: with nothing naming that link, the panel resolves no set,
    // and the map says so instead of painting from a link taken on faith.
    let unnamed = LEVEL.replace(", tiles_via_link: tiles", "");
    assert_ne!(unnamed, LEVEL);
    let harness = panel_harness(
        view_of(&unnamed, None),
        level_host(),
        egui::vec2(600.0, 600.0),
    );
    assert!(
        harness
            .query_by_label_contains("No tile set is linked")
            .is_some()
    );
    assert!(harness.query_by_label("Tile dirt").is_none());
    assert!(
        harness
            .get_by_role_and_label(Role::Image, "Tile map, 3 x 2 cells")
            .accesskit_node()
            .label()
            .is_some()
    );
}

#[test]
fn painting_a_cell_sets_that_cell_to_the_tile_in_hand() {
    let mut harness = panel_harness(view_of(LEVEL, None), level_host(), egui::vec2(600.0, 600.0));
    harness
        .get_by_role_and_label(Role::Button, "Tile dirt")
        .click();
    harness.run_ok();
    let map = harness
        .get_by_role_and_label(Role::Image, "Tile map, 3 x 2 cells")
        .rect();
    // The top left cell holds grass-top; paint it with dirt.
    harness.get_by_role_and_label(Role::Image, "Tile map, 3 x 2 cells");
    let cell = map.width().min(32.0 * 3.0) / 3.0;
    let at = map.min + egui::vec2(cell / 2.0, cell / 2.0);
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert!(taken.mutations().contains(&&Mutation::SetField {
        item: "level/one".into(),
        path: "/grid/0/0".into(),
        value: json!("dirt"),
    }));
    assert!(taken.errors.is_empty());
}

#[test]
fn erase_and_select_change_what_a_press_on_the_map_does() {
    let mut harness = panel_harness(view_of(LEVEL, None), level_host(), egui::vec2(600.0, 600.0));
    harness.get_by_label("Erase").click();
    harness.run_ok();
    let map = harness
        .get_by_role_and_label(Role::Image, "Tile map, 3 x 2 cells")
        .rect();
    let at = map.min + egui::vec2(10.0, 10.0);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert!(taken.mutations().contains(&&Mutation::SetField {
        item: "level/one".into(),
        path: "/grid/0/0".into(),
        value: serde_json::Value::Null,
    }));
    // With Select, a drag picks a range of cells instead.
    harness.get_by_label("Select").click();
    harness.run_ok();
    drag(&mut harness, at, at + egui::vec2(40.0, 30.0));
    let taken = harness.state_mut().taken();
    assert!(taken.submissions.is_empty());
    let picked = harness.state().view.view_state().region("cells").cloned();
    assert!(
        matches!(
            picked,
            Some(Region::CellRange {
                row0: 0,
                col0: 0,
                ..
            })
        ),
        "{picked:?}"
    );
}

/// A sprite's frames: a strip with a transport, and its animation.
const SPRITE: &str = r#"
panel_id: hero
title: "Hero"
layout: { single: strip }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { item: "sprite/hero", asset: sprite }
    controllers: [ctl.transport]
  - slot: play
    component: view.animation
    bind: { item: "sprite/hero", asset: sprite }
    controllers: [ctl.transport]
"#;

/// The hero as its contract has it: `sprite/hero`, its `sprite` slot the
/// index, the key pose and the 128 x 64 sheet (idle, four frames at the
/// spec's 8 fps; hop, two at its own 12), held to `sprite_animation@1`.
pub(crate) fn sprite_host() -> FakeHost {
    let mut host = FakeHost::default();
    let mut hero = item("sprite", "hero", json!({"name": "Hero"}));
    let mut index = SlicePart::made("sprite", "art/hero/hero.json", "application/json");
    index.value = Some(super::contracts::sprite_index());
    hero.parts.push(index);
    for file in ["art/hero/hero-key.png", "art/hero/hero.png"] {
        hero.parts
            .push(SlicePart::made("sprite", file, "image/png"));
    }
    hero.specs.insert(
        "sprite".into(),
        super::contracts::spec(
            panel_spec::contract::Contract::SpriteAnimation,
            super::contracts::sprite_spec(),
        ),
    );
    host.items.insert(hero.key.clone(), hero);
    host.images
        .insert("sprite/hero".into(), egui::TextureId::Managed(0));
    host.sizes.insert("sprite/hero".into(), [128, 64]);
    host
}

/// A sprite's frames as they were once kept: `sprite/hero` linking three
/// frame items through `frames`, each its own picture with an `order` and
/// a `duration_ms`. No view plays this shape any more.
pub(crate) fn frame_items_host() -> FakeHost {
    let mut host = FakeHost::default();
    let mut hero = item("sprite", "hero", json!({"name": "Hero"}));
    let mut keys = Vec::new();
    for at in 0..3 {
        let mut frame = item(
            "frame",
            &format!("f{at}"),
            json!({"order": at, "duration_ms": 100}),
        );
        frame.parts.push(SlicePart::made(
            "content",
            &format!("hero/{at}.png"),
            "image/png",
        ));
        keys.push(frame.key.clone());
        host.items.insert(frame.key.clone(), frame);
    }
    hero.refs.insert("frames".into(), keys);
    host.items.insert(hero.key.clone(), hero);
    host.images
        .insert("frame/f0".into(), egui::TextureId::Managed(0));
    host
}

#[test]
fn the_transport_only_changes_view_state() {
    let mut harness = panel_harness(
        view_of(SPRITE, None),
        sprite_host(),
        egui::vec2(700.0, 900.0),
    );
    assert!(
        harness
            .query_all_by_label("0:00.0 / 0:00.5")
            .next()
            .is_some()
    );
    harness
        .get_all_by_role_and_label(Role::Button, crate::packs::transport::PLAY)
        .next()
        .unwrap()
        .click();
    harness.run_ok();
    let playback = harness
        .state()
        .view
        .view_state()
        .playback
        .get("strip")
        .copied();
    assert!(playback.is_some_and(|p| p.playing), "{playback:?}");
    // Stepping pauses at the next frame.
    harness
        .get_all_by_role_and_label(Role::Button, crate::packs::transport::FORWARD)
        .next()
        .unwrap()
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert!(taken.submissions.is_empty());
    assert!(taken.state_changed);
    let playback = harness.state().view.view_state().playback["strip"];
    assert!(!playback.playing);
}

/// A strip of frame items, as sprites were once edited.
const FRAME_ITEMS: &str = r#"
panel_id: hero
title: "Hero"
layout: { single: strip }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { linked: ["sprite/hero", frames] }
    controllers: [ctl.transport]
"#;

#[test]
fn frame_items_show_the_notice_in_a_panel() {
    // The old shape in a panel: the strip shows why it can't be played,
    // with no frame to click, and the transport has nothing to play.
    let harness = panel_harness(
        view_of(FRAME_ITEMS, None),
        frame_items_host(),
        egui::vec2(700.0, 900.0),
    );
    assert!(
        harness
            .query_by_label(crate::media::INVALID_SPRITE)
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("a list of items")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("Frame 2").is_none());
    assert!(
        harness
            .get_all_by_role_and_label(Role::Button, crate::packs::transport::PLAY)
            .next()
            .unwrap()
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn a_strip_of_frame_items_drawn_alone_reports_no_length() {
    // Two frame items of 100 ms were once a 200 ms strip: no shape of
    // frame items is read now, so there is nothing to time.
    let host = frame_items_host();
    let items = ["frame/f0", "frame/f1"]
        .iter()
        .map(|key| host.items[*key].clone())
        .collect();
    let harness = view_harness(
        SpriteSheet,
        ViewBench::new(panel_spec::slice::ModelSlice::Collection { items }),
        egui::vec2(400.0, 300.0),
    );
    assert!(
        harness
            .query_by_label(crate::media::INVALID_SPRITE)
            .is_some()
    );
    assert!(harness.state().responses.last().unwrap().timeline.is_none());
}

/// A frog's raw sheet beside its playback with state tabs.
const SPRITE_VIEWER: &str = "panel_id: frog-sprite
title: Frog
layout: { split: { direction: horizontal, ratio: 0.55, a: sheet, b: playback } }
components:
  - slot: sheet
    component: view.image_canvas
    bind: { item: hero/frog, asset: sprite }
    controllers: [ctl.navigate]
  - slot: playback
    component: view.animation
    bind: { item: hero/frog, asset: sprite }
    controllers: [ctl.transport]
";

/// [`SPRITE_VIEWER`] on a frog.
fn sprite_viewer() -> Harness<'static, Bench> {
    frog_panel(SPRITE_VIEWER, false, egui::vec2(1000.0, 700.0))
}

/// A panel `yaml` over the frog item, whose spec names one more frame of
/// hop than its index holds when `broken`.
fn frog_panel(yaml: &str, broken: bool, size: egui::Vec2) -> Harness<'static, Bench> {
    let mut frog = item("hero", "frog", json!({"title": "Frog"}));
    let mut index = SlicePart::made("sprite", "art/frog.json", "application/json");
    index.value = Some(json!({
        "frame_size": "32x32",
        "fps": 8,
        "sheet": "frog.png",
        "key": "frog-key.png",
        "states": [
            {"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0},
                                        {"x": 64, "y": 0}, {"x": 96, "y": 0}]},
            {"name": "hop", "frames": [{"x": 0, "y": 32}, {"x": 32, "y": 32}]},
        ],
    }));
    frog.parts.push(index);
    let hops = if broken { 3 } else { 2 };
    let states = json!([{"name": "idle", "frames": 4}, {"name": "hop", "frames": hops}]);
    frog.specs.insert(
        "sprite".into(),
        super::contracts::spec(
            panel_spec::contract::Contract::SpriteAnimation,
            json!({"frame_size": "32x32", "fps": 8, "states": states}),
        ),
    );
    for file in ["art/frog-key.png", "art/frog.png"] {
        frog.parts
            .push(SlicePart::made("sprite", file, "image/png"));
    }
    let mut host = FakeHost::default();
    host.items.insert(frog.key.clone(), frog);
    host.images
        .insert("hero/frog".into(), egui::TextureId::Managed(0));
    host.sizes.insert("hero/frog".into(), [128, 64]);
    panel_harness(view_of(yaml, None), host, size)
}

#[test]
fn the_sprite_viewer_rings_the_state_it_plays_from_the_start() {
    // Live run 8: on first open nothing was ringed on the sheet until a
    // state's tab was clicked.
    let harness = sprite_viewer();
    assert!(harness.query_all_by_label_contains("of 4").next().is_some());
    let shared = &harness.state().view.view_state().components;
    assert_eq!(
        shared[crate::view::SHARED_FRAMES]["hero/frog@sprite"],
        json!({"state": "idle"})
    );
}

#[test]
fn the_sprite_viewer_shares_its_picks_between_the_raw_sheet_and_its_playback() {
    let mut harness = sprite_viewer();
    // The raw sheet, never the key pose, beside the playback of idle.
    let sheet = harness
        .get_by_role_and_label(Role::Image, "Frog (frog.png)")
        .rect();
    assert!(harness.query_all_by_label_contains("of 4").next().is_some());
    // A cell of hop clicked on the sheet: the playback goes to hop.
    let at = crate::media::Viewport::new(sheet, [128, 64], [0.0, 0.0], 1.0).to_screen([40.0, 40.0]);
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    harness.run_ok();
    assert!(harness.query_all_by_label_contains("of 2").next().is_some());
    let kept = harness.state().view.view_state();
    assert!(kept.components.contains_key(crate::view::SHARED_FRAMES));
    // Its idle tab picked: the sheet's ring goes back to idle.
    harness.get_by_label("idle").click();
    harness.run_ok();
    harness.run_ok();
    assert!(harness.query_all_by_label_contains("of 4").next().is_some());
    let frames = &harness.state().view.view_state().components[crate::view::SHARED_FRAMES];
    assert_eq!(frames["hero/frog@sprite"], json!({"state": "idle"}));
}

/// Three views of one sprite: its sheet, its playback and a strip.
const THREE_VIEWS: &str = r#"
panel_id: frog
title: "Frog"
layout: { split: { direction: horizontal, ratio: 0.5, a: sheet, b: playback } }
components:
  - slot: sheet
    component: view.image_canvas
    bind: { item: "hero/frog", asset: sprite }
  - slot: playback
    component: view.animation
    bind: { item: "hero/frog", asset: sprite }
  - slot: strip
    component: view.sprite_sheet
    bind: { item: "hero/frog", asset: sprite }
"#;

#[test]
fn three_views_of_one_invalid_sprite_show_its_notice_once() {
    let harness = frog_panel(THREE_VIEWS, true, egui::vec2(1000.0, 700.0));
    assert_eq!(
        harness
            .query_all_by_label(crate::media::INVALID_SPRITE)
            .count(),
        1
    );
    let same = format!("{}: hero/frog.sprite", crate::states::SAME_AS_ABOVE);
    assert_eq!(harness.query_all_by_label(&same).count(), 2);
}

#[test]
fn a_sprite_that_holds_has_no_notice_at_all() {
    let harness = frog_panel(THREE_VIEWS, false, egui::vec2(1000.0, 700.0));
    assert!(
        harness
            .query_by_label(crate::media::INVALID_SPRITE)
            .is_none()
    );
    assert!(
        harness
            .query_all_by_label_contains(crate::states::SAME_AS_ABOVE)
            .next()
            .is_none()
    );
}

/// Frog Hero's shape: the canvas with its pinned paint controls over the
/// animation.
const EDITOR: &str = r#"
panel_id: frog
title: "Frog"
layout:
  template: editor
  main: [canvas, playback]
components:
  - slot: canvas
    component: view.image_canvas
    bind: { item: "hero/frog", asset: sprite }
    controllers: [ctl.pixel_edit, ctl.navigate]
  - slot: playback
    component: view.animation
    bind: { item: "hero/frog", asset: sprite }
    controllers: [ctl.transport]
"#;

#[test]
fn the_first_notice_is_whole_over_the_pinned_controls() {
    // Run 16: the sheet's notice was clipped to its title by the pane it
    // was in, and its pointer and fix showed nowhere in the panel.
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let harness = frog_panel(EDITOR, true, size);
        let notice = harness.get_by_label(crate::media::INVALID_SPRITE).rect();
        let pointer = harness
            .query_all_by_label_contains("expected 3 frames")
            .next()
            .expect("the pointer is said")
            .rect();
        let ask = format!("You can {}", crate::states::ASK_AGENT);
        let fix = harness.get_by_label(&ask).rect();
        let controls = harness.get_by_label("Pencil").rect();
        assert!(notice.top() < pointer.top() && pointer.bottom() < fix.top());
        // The card ends over the controls, never under them.
        assert!(
            fix.bottom() <= controls.top(),
            "{size:?}: {fix:?} {controls:?}"
        );
        let full = harness.query_all_by_label(crate::media::INVALID_SPRITE);
        assert_eq!(full.count(), 1);
    }
}
