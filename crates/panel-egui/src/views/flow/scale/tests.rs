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
fn a_chart_is_fitted_by_the_tighter_axis_and_never_past_the_floor_or_one() {
    let chart = vec2(400.0, 800.0);
    // Wide and short: fitted by its height.
    assert!((fitted(0.5, chart, vec2(2000.0, 600.0)) - 0.75).abs() < 1e-6);
    // Narrow and tall: by its width.
    assert!((fitted(0.5, chart, vec2(300.0, 2000.0)) - 0.75).abs() < 1e-6);
    // Smaller than the room: not scaled up.
    assert_eq!(fitted(0.5, chart, vec2(4000.0, 4000.0)), 1.0);
    // Needing less than the floor: the floor.
    assert_eq!(fitted(0.8, chart, vec2(40.0, 40.0)), 0.8);
    // An empty chart or a room with nothing in it is no trouble.
    assert_eq!(fitted(0.8, vec2(0.0, 0.0), vec2(-5.0, 10.0)), 0.8);
    assert_eq!(fitted(0.8, vec2(0.0, 0.0), vec2(10.0, 10.0)), 1.0);
}

#[test]
fn what_is_spare_is_split_and_an_overflow_has_none() {
    assert_eq!(spare(vec2(100.0, 50.0), vec2(60.0, 30.0)), vec2(20.0, 10.0));
    // Past the room on an axis it starts at that axis's beginning.
    assert_eq!(spare(vec2(100.0, 50.0), vec2(60.0, 80.0)), vec2(20.0, 0.0));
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
fn zooming_out_stops_where_the_whole_chart_shows() {
    let room = vec2(100.0, 100.0);
    assert!((whole(vec2(400.0, 200.0), room) - 0.25).abs() < 1e-6);
    assert_eq!(whole(vec2(50.0, 50.0), room), 1.0);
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
    let pan = zoomed_pan((vec2(0.0, 0.0), anchor), room, chart, (from, to));
    let at = |scale: f32, pan| spare(room, chart * scale) + pan;
    let under = |scale: f32, pan| (anchor - at(scale, pan)) / scale;
    assert!((under(from, vec2(0.0, 0.0)) - under(to, pan)).length() < 1e-4);
}
