//! Shared test fixtures: a model with the kinds the plan's examples use,
//! and the examples themselves.

use crate::model::{EditPolicy, KindInfo, MemoryModel};
use crate::shape::Shape;

/// The plan's sprite-editor example.
pub const SPRITE_EDITOR: &str = r#"
panel_id: sprite-editor
title: "Hero sprite"
layout: { template: editor, main: canvas, side: frames, bottom: fields }
bindings:
  sprite: &sprite { item: "game.sprite/hero" }
components:
  - slot: canvas
    component: view.image_canvas
    bind: { <<: *sprite, asset: frames }
    controllers: [ctl.pixel_edit, ctl.navigate]
  - slot: frames
    component: view.sprite_sheet
    bind: { linked: ["game.sprite/hero", frames] }
    controllers: [ctl.sprite_frames, ctl.transport]
  - slot: fields
    component: view.field_grid
    bind: *sprite
    controllers: [ctl.field_edit]
"#;

/// The plan's Brand Assets example.
pub const BRAND_ASSETS: &str = r#"
panel_id: brand-assets
title: "Brand Assets"
layout: { template: browser, list: assets, detail: [preview, details] }
selections:
  asset:  { kind: brand_asset, cardinality: one, default: first }
  region: { of: preview, shape: rect }          # optional, empty = whole image
header:
  - component: view.agent_status                # "Brand Asset Maker: ready"
    bind: { item: "agent/brand-asset-maker" }
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]   # New Brand Asset
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title, type, rights_notes, part_status:content] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers: [ctl.navigate, { pack: ctl.select_region, into: region },
                  { pack: ctl.invoke, agent: brand-asset-maker, slice: $region,
                    hint: "What to change in the selected area" }]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

/// A model with every kind the examples and bundles use.
pub fn model() -> MemoryModel {
    let text = || Shape::Text;
    MemoryModel::new()
        .with_kind(
            "game.sprite",
            KindInfo::new(Shape::record([
                ("name", text()),
                ("fps", Shape::Number),
                (
                    "size",
                    Shape::record([("w", Shape::Number), ("h", Shape::Number)]),
                ),
            ]))
            .part("frames", "image/png")
            .part("layout", "application/json")
            .link("frames", Some("game.frame")),
        )
        .with_kind(
            "game.frame",
            KindInfo::new(Shape::record([("index", Shape::Number)])).part("image", "image/png"),
        )
        .with_kind(
            "brand_asset",
            KindInfo::new(Shape::record([
                ("title", text()),
                ("type", Shape::Enum(vec!["photo".into(), "logo".into()])),
                ("rights_notes", text()),
            ]))
            .part("content", "image/*")
            .link("related", None),
        )
        .with_kind("agent", KindInfo::new(Shape::record([("name", text())])))
        .with_kind(
            "task",
            KindInfo::new(Shape::record([
                ("title", text()),
                ("status", text()),
                ("points", Shape::Number),
            ])),
        )
        .with_kind(
            "level",
            KindInfo::new(Shape::record([("name", text())])).link("tiles", Some("tile")),
        )
        .with_kind(
            "tile",
            KindInfo::new(Shape::any_record()).part("image", "image/png"),
        )
        .with_kind(
            "clip_track",
            KindInfo::new(Shape::record([("name", text())])).link("clips", Some("clip")),
        )
        .with_kind(
            "clip",
            KindInfo::new(Shape::any_record()).part("audio", "audio/wav"),
        )
        .with_kind("command", KindInfo::new(Shape::record([("run", text())])))
        .with_kind(
            "report",
            KindInfo::new(Shape::record([("summary", Shape::Document)]))
                .part("chart", "image/png")
                .policy(EditPolicy::Derived),
        )
        .with_kind(
            "archive",
            KindInfo::new(Shape::any_record()).policy(EditPolicy::Locked),
        )
        .with_kind(
            "doc",
            KindInfo::new(Shape::record([
                ("body", Shape::Document),
                ("tags", Shape::collection(Shape::Text)),
            ]))
            .part("text", "text/markdown"),
        )
        .with_item("game.sprite/hero")
        .with_item("brand_asset/honolulu-shoreline-reference")
        .with_item("agent/brand-asset-maker")
        .with_item("level/level-1")
        .with_item("clip_track/main")
        .with_item("command/test")
        .with_item("report/weekly")
        .with_item("archive/old")
        .with_item("doc/readme")
        .with_item("ghost/x")
}
