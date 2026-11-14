use egui::vec2;

use super::*;

#[test]
fn the_floor_is_the_caption_over_the_body_of_the_theme() {
    let theme = Theme::default();
    assert!((floor(&theme) - theme.caption_size / theme.body_size).abs() < 1e-6);
    let odd = Theme {
        caption_size: 1.0,
        body_size: 100.0,
        ..Theme::default()
    };
    assert!((floor(&odd) - 0.1).abs() < 1e-6);
}

#[test]
fn a_chart_is_fitted_across_and_never_past_the_floor_or_one() {
    // Wider than the room: fitted across.
    assert!((fitted(0.5, 400.0, 300.0) - 0.75).abs() < 1e-6);
    // Narrower: not scaled up.
    assert_eq!(fitted(0.5, 400.0, 4000.0), 1.0);
    // Needing less than the floor: the floor.
    assert_eq!(fitted(0.8, 400.0, 40.0), 0.8);
    // An empty chart or a room with nothing in it is no trouble.
    assert_eq!(fitted(0.8, 0.0, -5.0), 0.8);
    assert_eq!(fitted(0.8, 0.0, 10.0), 1.0);
}

#[test]
fn what_is_spare_is_split_and_an_overflow_has_none() {
    assert_eq!(spare(vec2(100.0, 50.0), vec2(60.0, 30.0)), vec2(20.0, 10.0));
    // Past the room on an axis it starts at that axis's beginning.
    assert_eq!(spare(vec2(100.0, 50.0), vec2(60.0, 80.0)), vec2(20.0, 0.0));
}

#[test]
fn a_chart_zoomed_out_keeps_its_top_where_it_is_at_rest() {
    let room = vec2(100.0, 200.0);
    // At rest, 80 tall in a room 200 tall: centred, its top 60 down.
    assert_eq!(place(room, vec2(60.0, 80.0), 80.0), vec2(20.0, 60.0));
    // Zoomed out to 40 tall: still centred across, its top where it was.
    assert_eq!(place(room, vec2(30.0, 40.0), 80.0), vec2(35.0, 60.0));
    // In a room that follows it (no taller than at rest): at the top.
    assert_eq!(
        place(vec2(100.0, 40.0), vec2(30.0, 40.0), 80.0),
        vec2(35.0, 0.0)
    );
    // Zoomed in past the room: from its top-left.
    assert_eq!(place(room, vec2(300.0, 400.0), 80.0), vec2(0.0, 0.0));
}

#[test]
fn a_pan_keeps_the_chart_in_view_on_each_axis() {
    let room = vec2(100.0, 100.0);
    // Overflowing across: from the far edge to the start; fitting down:
    // not moved.
    let drawn = vec2(300.0, 60.0);
    assert_eq!(clamp_pan(vec2(50.0, 50.0), room, drawn), vec2(0.0, 0.0));
    let pan = clamp_pan(vec2(-900.0, -50.0), room, drawn);
    assert_eq!(pan, vec2(-200.0, 0.0));
    assert_eq!(clamp_pan(vec2(-30.0, 5.0), room, drawn), vec2(-30.0, 0.0));
    // A chart that fits is where it is centred, whatever the pan was.
    let fits = vec2(60.0, 80.0);
    assert_eq!(clamp_pan(vec2(90.0, -90.0), room, fits), vec2(0.0, 0.0));
}

#[test]
fn zooming_out_stops_where_the_whole_chart_shows_across() {
    assert!((whole(400.0, 100.0) - 0.25).abs() < 1e-6);
    assert_eq!(whole(50.0, 100.0), 1.0);
    assert_eq!(whole(0.0, -3.0), 0.0);
}

#[test]
fn a_font_size_is_taken_down_to_a_quarter_point_and_never_up() {
    assert_eq!(sized(13.0, 1.0), 13.0);
    assert_eq!(sized(13.0, 0.9), 11.5);
    assert_eq!(sized(11.0, 0.93), 10.0);
    for scale in [0.31, 0.57, 0.8461, 1.0, 1.37] {
        assert!(sized(13.0, scale) <= 13.0 * scale);
        assert!(sized(13.0, scale) > 13.0 * scale - 0.25);
    }
}

#[test]
fn a_zoom_keeps_the_point_under_the_anchor_where_it_is() {
    let room = vec2(200.0, 200.0);
    let chart = vec2(100.0, 100.0);
    let anchor = vec2(150.0, 100.0);
    let (from, to) = (1.0, 2.0);
    let pan = zoomed_pan((vec2(0.0, 0.0), anchor), room, (chart, 100.0), (from, to));
    let at = |scale: f32, pan| place(room, chart * scale, 100.0) + pan;
    let under = |scale: f32, pan| (anchor - at(scale, pan)) / scale;
    assert!((under(from, vec2(0.0, 0.0)) - under(to, pan)).length() < 1e-4);
}

#[test]
fn what_shows_is_the_share_of_the_chart_s_width_the_canvas_holds_at_the_floor() {
    assert_eq!(shown(0.5, 200.0, 100.0), 1.0);
    assert!((shown(0.5, 400.0, 100.0) - 0.5).abs() < 1e-6);
    // An empty chart shows whole; a canvas with no room shows nothing.
    assert_eq!(shown(0.5, 0.0, 10.0), 1.0);
    assert_eq!(shown(0.5, 100.0, -4.0), 0.0);
}

#[test]
fn a_chart_is_turned_by_width_alone() {
    let floor = 0.5;
    // 1000 wide its author's way, 200 or 1200 the other.
    let (wide, narrow, wider) = (1000.0, 200.0, 1200.0);
    // The other fits: turned, at the boundary both ways.
    assert!(!turned(floor, wide, || narrow, 500.0));
    assert!(turned(floor, wide, || narrow, 499.9));
    // Neither fits across: the one that hides less, the author's on a tie.
    assert!(turned(floor, wider, || wide, 300.0));
    assert!(!turned(floor, wide, || wider, 300.0));
    assert!(!turned(floor, wide, || wide, 300.0));
    // The other way is not asked for when the author's fits.
    assert!(!turned(floor, wide, || panic!("not needed"), 600.0));
}

#[test]
fn the_largest_a_chart_shows_whole_is_held_by_its_tighter_side_and_never_above_one() {
    let room = vec2(400.0, 200.0);
    assert_eq!(largest(vec2(800.0, 100.0), room), 0.5);
    assert_eq!(largest(vec2(100.0, 800.0), room), 0.25);
    assert_eq!(largest(vec2(10.0, 10.0), room), 1.0);
    // A room with no height left counts as a point; an empty chart as one.
    assert_eq!(largest(vec2(100.0, 50.0), vec2(400.0, -20.0)), 0.02);
    assert_eq!(largest(Vec2::ZERO, room), 1.0);
}

#[test]
fn width_first_then_the_layout_that_shows_the_whole_chart_largest_in_the_share() {
    let floor = 0.5;
    // A chain of many steps: tall and narrow its author's way (top-down),
    // wide and short turned.
    let (column, row) = (vec2(100.0, 900.0), vec2(900.0, 40.0));
    let turns =
        |sizes: (Vec2, Vec2), room: Vec2| turned_to_fit(floor, sizes, room, seen(room.x, 12.0));
    // A wide, short share: turned. A narrow, tall one: kept.
    let (wide, tall) = (vec2(1000.0, 200.0), vec2(300.0, 1000.0));
    assert!(turns((column, row), wide));
    assert!(!turns((column, row), tall));
    // Drawn left to right, the other way about.
    assert!(!turns((row, column), wide));
    assert!(turns((row, column), tall));
    // Both show it at full size: the author's way is kept.
    let roomy = vec2(1000.0, 1000.0);
    assert!(!turns((column, row), roomy));
    assert!(!turns((row, column), roomy));
    // Width first: a layout that hides part across loses, however short;
    // when both hide part, the one that hides less.
    let narrow = vec2(200.0, 100.0);
    assert!(!turns((column, row), narrow));
    assert!(turns((row, column), narrow));
    let wider = vec2(2000.0, 40.0);
    assert!(turned_to_fit(floor, (wider, row), narrow, 300.0));
    assert!(!turned_to_fit(floor, (row, wider), narrow, 300.0));
    // The same sizes, the same answer, every time.
    let first = turned_to_fit(floor, (column, row), wide, 1000.0);
    assert!((0..100).all(|_| turned_to_fit(floor, (column, row), wide, 1000.0) == first));
}

#[test]
fn hiding_part_means_one_thing_for_the_choice_and_for_the_edges() {
    let (room, margin) = (vec2(100.0, 100.0), 12.0);
    for over in [0.0, 6.0, 12.4, 12.6, 20.0, 30.0] {
        let drawn = vec2(100.0 + over, 50.0);
        let whole = shown(1.0, drawn.x, seen(room.x, margin)) == 1.0;
        let cut = hidden(room, drawn, vec2(0.0, 0.0), margin).any();
        assert_eq!(whole, !cut, "{over}");
    }
}

#[test]
fn the_edges_hidden_are_exactly_the_ones_the_chart_runs_past() {
    let room = vec2(100.0, 100.0);
    let none = Hidden::default();
    // Whole in the room, or only into the margin: nothing.
    assert_eq!(hidden(room, vec2(80.0, 80.0), vec2(10.0, 10.0), 12.0), none);
    assert_eq!(
        hidden(room, vec2(120.0, 120.0), vec2(-10.0, -10.0), 12.0),
        none
    );
    assert!(!none.any());
    // Wider than the canvas, from its start: the right edge only.
    let right = hidden(room, vec2(300.0, 80.0), vec2(0.0, 10.0), 12.0);
    assert_eq!(
        right,
        Hidden {
            right: true,
            ..none
        }
    );
    assert!(right.any());
    // Moved to its end, and taller: left, top and bottom.
    let moved = hidden(room, vec2(300.0, 300.0), vec2(-200.0, -100.0), 12.0);
    assert_eq!(
        moved,
        Hidden {
            left: true,
            top: true,
            bottom: true,
            right: false
        }
    );
}
