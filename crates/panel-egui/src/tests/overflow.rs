//! Panels never overflow sideways: at narrow widths the layout stacks and
//! every widget stays inside the room.

use egui_kittest::kittest::{NodeT, Queryable};

use super::*;

/// The widest right edge of any accessible node, from the harness root.
fn right_edge(harness: &Harness<'static, Bench>) -> f64 {
    fn walk(node: egui_kittest::kittest::AccessKitNode<'_>, widest: &mut f64) {
        if let Some(bounds) = node.bounding_box() {
            *widest = widest.max(bounds.x1);
        }
        for child in node.children() {
            walk(child, widest);
        }
    }
    let mut widest = 0.0;
    walk(harness.root().accesskit_node(), &mut widest);
    widest
}

#[test]
fn a_narrow_panel_stacks_and_stays_inside_the_room() {
    for width in [260.0_f32, 340.0, 480.0, 700.0, 1000.0] {
        let harness = panel_harness(
            brand_view(None),
            FakeHost::brand(),
            egui::vec2(width, 700.0),
        );
        assert!(
            right_edge(&harness) <= f64::from(width) + 1.0,
            "at {width} wide, something reaches {}",
            right_edge(&harness)
        );
    }
}

#[test]
fn a_wide_panel_puts_the_list_beside_the_details() {
    let harness = panel_harness(
        brand_view(None),
        FakeHost::brand(),
        egui::vec2(1000.0, 700.0),
    );
    let row = harness
        .get_by_role_and_label(egui::Role::Button, "Primary logo")
        .rect();
    let title = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    assert!(title.left() > row.right() - 1.0, "{title:?} beside {row:?}");
}

#[test]
fn a_narrow_panel_puts_the_details_under_the_list() {
    let harness = panel_harness(
        brand_view(None),
        FakeHost::brand(),
        egui::vec2(380.0, 900.0),
    );
    let row = harness
        .get_by_role_and_label(egui::Role::Button, "Primary logo")
        .rect();
    let title = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    assert!(title.top() > row.bottom() - 1.0, "{title:?} under {row:?}");
}

/// A sprite's strip and its animation side by side, each with a transport.
const SIDE_BY_SIDE: &str = r#"
panel_id: hero
title: "Hero"
layout: { split: { direction: horizontal, a: strip, b: play } }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { linked: ["sprite/hero", frames] }
    controllers: [ctl.transport, ctl.sprite_frames]
  - slot: play
    component: view.animation
    bind: { linked: ["sprite/hero", frames] }
    controllers: [ctl.transport]
"#;

#[test]
fn transports_side_by_side_stay_inside_the_room() {
    for width in [480.0_f32, 700.0, 1000.0] {
        let harness = panel_harness(
            view_of(SIDE_BY_SIDE, None),
            media_panels::sprite_host(),
            egui::vec2(width, 900.0),
        );
        assert!(
            right_edge(&harness) <= f64::from(width) + 1.0,
            "at {width} wide, something reaches {}",
            right_edge(&harness)
        );
    }
}
