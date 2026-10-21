//! What the editors share, and the corners their own tests don't reach:
//! history past its limit, palettes, colors, sizes, huge grids, and
//! commands with nothing to act on.

use egui::{Color32, Key, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;
use pipeui_core::engine::Update;
use pipeui_core::payload::{Payload, Signal};
use serde_json::json;

use super::pixel_tests::{json_on, press, raw, tap_in};
use super::*;
use crate::editor::sheet::{PALETTE, Sheet, hex, parse_hex};
use crate::editor::{HISTORY, History};

#[test]
fn history_forgets_the_oldest_past_its_limit() {
    let mut history = History::default();
    for n in 0..=HISTORY {
        history.record(n);
    }
    let mut now = usize::MAX;
    let mut steps = 0;
    while history.undo(&mut now) {
        steps += 1;
    }
    assert_eq!((steps, now), (HISTORY, 1));
    assert!(history.can_redo() && !history.can_undo());
}

#[test]
fn a_palette_read_from_a_picture_is_capped_and_colors_read_both_ways() {
    let mut sheet = Sheet::blank([40, 1], 1);
    for x in 0..40 {
        sheet.set(0, [x, 0], Color32::from_rgb(x as u8, 1, 2));
    }
    assert_eq!(sheet.colors().len(), PALETTE);
    // The only frame stays.
    assert_eq!(sheet.remove_frame(0), 0);
    assert_eq!(sheet.frames.len(), 1);
    let faint = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
    assert_eq!(hex(faint), "#ff000080");
    assert_eq!(parse_hex("#ff000080"), Some(faint));
    for wrong in [
        "ff0000",
        "#ff00",
        "#gg0000",
        "#00gg00",
        "#0000gg",
        "#000000gg",
    ] {
        assert_eq!(parse_hex(wrong), None, "{wrong}");
    }
}

#[test]
fn bad_sizes_fall_back_and_a_height_is_taken() {
    let harness = harness(json!({"kind": "column", "children": [
        {"kind": "pixel_canvas", "id": "a", "size": "ax3", "height": 200, "label": "A"},
        {"kind": "pixel_canvas", "id": "b", "size": "3xb", "label": "B"}
    ]}));
    assert_eq!(harness.get_by_label("A").rect().height(), 200.0);
    assert_eq!(harness.get_all_by_label_contains("32 x 32 px").count(), 2);
}

#[test]
fn a_huge_map_draws_zoomed_out_without_its_grid_or_numbers() {
    let mut harness =
        harness(json!({"kind": "tile_map", "id": "map", "size": "1024x1024", "label": "Huge"}));
    tap_in(&mut harness, "Huge", [1024, 1024], [512, 512]);
    assert!(json_on(&raw(&mut harness), "change").is_some());
    // Nothing picked: Delete does nothing.
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(json_on(&raw(&mut harness), "change").is_none());
    // An update naming only the object keeps its fields.
    harness.get_by_label("Objects").click();
    harness.run_ok();
    tap_in(&mut harness, "Huge", [1024, 1024], [10, 10]);
    raw(&mut harness);
    harness.state_mut().view.apply(vec![Update::Port {
        node: "map".into(),
        port: "object".into(),
        signal: Signal::Event(Payload::json(&json!({"id": "o1"}))),
    }]);
    harness.run_ok();
    assert!(json_on(&raw(&mut harness), "change").is_none());
}

#[test]
fn a_timeline_splits_nothing_without_a_clip_and_says_why_it_cant_read() {
    let mut harness = harness(json!({"kind": "timeline", "id": "cut", "label": "Cut"}));
    let at = harness.get_by_label("Cut").rect().left_top() + egui::vec2(10.0, 10.0);
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::S);
    assert!(json_on(&raw(&mut harness), "change").is_none());
    let mut view = PanelView::new(&compiled(json!({"kind": "timeline", "id": "t"})));
    view.apply(vec![value("t", "value", typed("application/json", "{"))]);
    let broken = bench(view, StandaloneHost::default());
    broken.get_by_label_contains("not the JSON expected");
}
