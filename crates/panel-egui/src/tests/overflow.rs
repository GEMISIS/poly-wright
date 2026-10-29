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

/// Live run 9's Pixel Art shape: a list beside a card on top, the fields
/// under them.
const TOP_AND_BOTTOM: &str = r#"
panel_id: brand-assets
title: "Brand Assets"
layout:
  split:
    direction: vertical
    ratio: 0.5
    a: { split: { direction: horizontal, ratio: 0.3, a: assets, b: preview } }
    b: details
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.item_card
    bind: { item: $asset }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

#[test]
fn a_vertical_split_shares_the_room_so_its_bottom_half_is_on_screen() {
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let harness = panel_harness(view_of(TOP_AND_BOTTOM, None), FakeHost::brand(), size);
        let row = harness
            .get_by_role_and_label(egui::Role::Button, "Primary logo")
            .rect();
        let title = harness
            .get_text_input("Honolulu shoreline reference")
            .rect();
        assert!(title.top() > row.bottom(), "{title:?} under {row:?}");
        assert!(
            title.bottom() <= size.y,
            "at {size:?} the fields start below the fold: {title:?}"
        );
        // The top half takes about its share, not the whole window.
        assert!(
            title.top() > size.y * 0.35 && title.top() < size.y * 0.7,
            "at {size:?} the bottom half starts at {}",
            title.top()
        );
    }
}

#[test]
fn a_vertical_split_in_a_short_room_stacks() {
    let harness = panel_harness(
        view_of(TOP_AND_BOTTOM, None),
        FakeHost::brand(),
        egui::vec2(1200.0, 300.0),
    );
    let row = harness
        .get_by_role_and_label(egui::Role::Button, "Primary logo")
        .rect();
    let title = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    assert!(title.top() > row.bottom(), "{title:?} under {row:?}");
}

/// The cards drawn (the raised, outlined frames), top to bottom.
fn cards(harness: &Harness<'static, Bench>) -> Vec<egui::Rect> {
    let raised = crate::theme::Theme::default().raised;
    let mut found: Vec<egui::Rect> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) if rect.fill == raised => Some(rect.rect),
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.top().total_cmp(&b.top()));
    found
}

#[test]
fn a_lone_card_in_a_pane_runs_to_the_bottom_of_the_room() {
    for (yaml, size) in [
        (BRAND, egui::vec2(1000.0, 800.0)),
        (TOP_AND_BOTTOM, egui::vec2(1200.0, 800.0)),
    ] {
        let harness = panel_harness(view_of(yaml, None), FakeHost::brand(), size);
        // The list (left) in the brand panel; the fields under the list
        // and the card in the other.
        let lowest = cards(&harness)
            .iter()
            .filter(|card| card.left() < 10.0)
            .map(|card| card.bottom())
            .fold(0.0_f32, f32::max);
        assert!(
            lowest > size.y - 14.0,
            "at {size:?} the lowest card on the left ends at {lowest}: {:?}",
            cards(&harness)
        );
    }
}
