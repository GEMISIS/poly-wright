use egui::accesskit::Role;
use egui::{Color32, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;

use super::*;
use crate::tests::ui_harness;

#[test]
fn a_corner_bends_the_edge_in_by_as_much_as_its_round_needs() {
    // At the very end of the edge the outline is a whole radius in; a
    // radius along it, and past, it is the straight edge.
    assert!((corner(8.0, 0.0) - 8.0).abs() < 1e-5);
    assert_eq!(corner(8.0, 8.0), 0.0);
    assert_eq!(corner(8.0, 30.0), 0.0);
    let half = corner(8.0, 4.0);
    assert!(half > 0.0 && half < 4.0, "{half}");
    // A square corner bends nothing.
    assert_eq!(corner(0.0, 0.0), 0.0);
}

#[test]
fn a_gradient_runs_from_the_edge_inward_and_follows_each_corner() {
    let colors = (Color32::from_rgb(20, 30, 40), Color32::TRANSPARENT);
    let mesh = strip(
        (pos2(100.0, 0.0), Vec2::Y, -Vec2::X),
        (200.0, 28.0),
        (8.0, 8.0),
        colors,
    );
    let stops = stops(200.0, (8.0, 8.0));
    assert_eq!(mesh.vertices.len(), 2 * stops.len());
    assert_eq!(mesh.indices.len(), 6 * (stops.len() - 1));
    // Each pair: the edge in the first colour, the inner side in the other.
    for pair in mesh.vertices.chunks(2) {
        assert_eq!((pair[0].color, pair[1].color), colors);
        assert!((pair[0].pos.x - pair[1].pos.x - 28.0).abs() < 1e-4);
    }
    // The ends sit a radius in, where the rounded corner meets the edge;
    // the middle on the edge itself.
    assert_eq!(mesh.vertices[0].pos, pos2(92.0, 0.0));
    let last = mesh.vertices[mesh.vertices.len() - 2].pos;
    assert!((last - pos2(92.0, 200.0)).length() < 1e-4, "{last:?}");
    assert!(
        mesh.vertices
            .iter()
            .step_by(2)
            .any(|vertex| vertex.pos.x == 100.0)
    );
    // A square start (under a band) and a round end.
    let square = strip(
        (pos2(100.0, 0.0), Vec2::Y, -Vec2::X),
        (200.0, 28.0),
        (0.0, 8.0),
        colors,
    );
    assert_eq!(square.vertices[0].pos, pos2(100.0, 0.0));
    let end = square.vertices[square.vertices.len() - 2].pos;
    assert!((end - pos2(92.0, 200.0)).length() < 1e-4, "{end:?}");
    // An edge shorter than its two corners rounds by half of it.
    let short = strip(
        (pos2(0.0, 0.0), Vec2::X, Vec2::Y),
        (10.0, 4.0),
        (8.0, 8.0),
        colors,
    );
    assert!((short.vertices[0].pos.y - 5.0).abs() < 1e-4);
}

#[test]
fn the_shade_is_darker_on_a_dark_canvas_and_shows_on_a_light_one() {
    let dark = Veil::over(Color32::from_rgb(0x16, 0x16, 0x1a));
    let light = Veil::over(Color32::from_rgb(0xed, 0xf1, 0xf0));
    assert!(dark.shade.a() > light.shade.a());
    assert!(light.shade.a() > 0);
    assert_eq!(dark.fill, Color32::from_rgb(0x16, 0x16, 0x1a));
}

#[test]
fn a_fade_and_a_shade_are_drawn_on_each_hidden_edge_and_none_on_the_others() {
    let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 60.0));
    let veil = Veil::over(Color32::WHITE);
    assert!(fades(area, (8.0, 8.0), veil, Hidden::default()).is_empty());
    let right = Hidden {
        right: true,
        ..Hidden::default()
    };
    // The right edge's: along it, from x = 300 inward; the fill's reaches
    // FADE in, the shade's SHADE.
    let two = fades(area, (8.0, 8.0), veil, right);
    assert_eq!(two.len(), 2);
    let (fill, shade) = (&two[0].vertices, &two[1].vertices);
    assert!(fill.iter().step_by(2).all(|vertex| vertex.pos.x > 290.0));
    assert!((fill[2].pos.x - fill[3].pos.x - FADE).abs() < 1e-4);
    assert!((shade[2].pos.x - shade[3].pos.x - SHADE).abs() < 1e-4);
    assert_eq!((fill[0].color, shade[0].color), (veil.fill, veil.shade));
    let all = Hidden {
        left: true,
        right: true,
        top: true,
        bottom: true,
    };
    let eight = fades(area, (0.0, 8.0), veil, all);
    assert_eq!(eight.len(), 8);
    // The bottom's fill reaches up a third of the area's 60 points; the
    // top's starts square, under a band.
    let bottom = &eight[6].vertices;
    assert!((bottom[16].pos.y - bottom[17].pos.y - 20.0).abs() < 1e-4);
    assert_eq!(eight[4].vertices[0].pos, pos2(0.0, 0.0));
}

#[test]
fn the_band_holds_both_buttons_side_by_side_or_one_above_the_other() {
    let sizes = (vec2(70.0, 24.0), vec2(100.0, 24.0));
    let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 300.0));
    let ((all, back), height) = band(wide, sizes, 8.0);
    assert_eq!(all.right(), 600.0 - BAND_PAD);
    assert!(back.right() <= all.left() - 8.0 + 1e-4);
    assert_eq!(all.top(), back.top());
    assert_eq!(height, 24.0 + 2.0 * BAND_PAD);
    // Too narrow for both across: one above the other, both inside it.
    let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(150.0, 300.0));
    let ((all, back), height) = band(narrow, sizes, 8.0);
    assert!(back.top() >= all.bottom());
    for place in [all, back] {
        assert!(narrow.contains_rect(place), "{place:?}");
    }
    assert_eq!(height, 2.0 * 24.0 + 8.0 + 2.0 * BAND_PAD);
}

/// The buttons offered as `offer` at their places in a `width` wide
/// canvas: their rects by label, and what was asked, after a click on
/// `click` if any.
fn offered(
    width: f32,
    offer: (bool, bool),
    click: Option<&str>,
) -> (Vec<(String, Rect)>, Option<Asked>) {
    let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 200.0));
    let mut harness = ui_harness(None, vec2(600.0, 300.0), move |ui, asked| {
        let places = band(canvas, sizes(ui), 8.0).0;
        if let Some(clicked) = buttons(ui, places, canvas, offer) {
            *asked = Some(clicked);
        }
    });
    if let Some(label) = click {
        harness.get_by_label(label).click();
        harness.run_ok();
    }
    let rects = [SHOW_ALL, BACK]
        .into_iter()
        .filter_map(|label| {
            harness
                .query_by_role_and_label(Role::Button, label)
                .map(|node| (label.to_owned(), node.rect()))
        })
        .collect();
    let asked = *harness.state();
    (rects, asked)
}

#[test]
fn the_buttons_are_offered_as_asked_and_say_which_was_clicked() {
    assert!(offered(600.0, (false, false), None).0.is_empty());
    let (only, _) = offered(600.0, (true, false), None);
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].0, SHOW_ALL);
    let (both, _) = offered(600.0, (true, true), None);
    assert_eq!(both.len(), 2);
    let (all, back) = (both[0].1, both[1].1);
    assert!(back.right() <= all.left(), "{all:?} {back:?}");
    assert!(all.right() > 580.0 && all.top() < 20.0, "{all:?}");
    assert_eq!(
        offered(600.0, (true, true), Some(SHOW_ALL)).1,
        Some(Asked::ShowAll)
    );
    assert_eq!(
        offered(600.0, (true, true), Some(BACK)).1,
        Some(Asked::Back)
    );
}

#[test]
fn a_narrow_canvas_holds_both_buttons_inside_itself() {
    let (both, _) = offered(130.0, (true, true), None);
    assert_eq!(both.len(), 2);
    let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(130.0, 200.0));
    for (label, rect) in &both {
        assert!(canvas.contains_rect(*rect), "{label} {rect:?}");
    }
    assert!(!both[0].1.intersects(both[1].1));
}
