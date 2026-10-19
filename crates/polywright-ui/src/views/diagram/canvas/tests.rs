//! The canvas's arithmetic: how tall it is, fitting, zooming around a
//! point and centering.

use eframe::egui::{Pos2, Rect, pos2, vec2};
use polywright_diagram::{Point, Rect as Box2, Size};

use super::*;

fn canvas() -> Rect {
    Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 400.0))
}

#[test]
fn a_canvas_is_as_tall_as_its_diagram_fitted_to_its_width_within_limits() {
    // 400 wide fits at 100%: 300 tall plus margins.
    assert_eq!(
        height(Size::new(400.0, 300.0), 1000.0, 2000.0, 20.0, 100.0),
        340.0
    );
    // 2000 wide fits at 48%.
    assert_eq!(
        height(Size::new(2000.0, 500.0), 1000.0, 2000.0, 20.0, 100.0),
        280.0
    );
    // Never shorter than the least, nor taller than the room there is.
    assert_eq!(
        height(Size::new(400.0, 10.0), 1000.0, 2000.0, 20.0, 100.0),
        100.0
    );
    assert_eq!(
        height(Size::new(400.0, 900.0), 1000.0, 500.0, 20.0, 100.0),
        500.0
    );
    assert_eq!(
        height(Size::new(400.0, 900.0), 1000.0, 50.0, 20.0, 100.0),
        100.0
    );
    assert_eq!(height(Size::default(), 1000.0, 500.0, 20.0, 100.0), 100.0);
}

#[test]
fn fitting_centers_the_diagram_and_never_enlarges_it() {
    let small = fit(canvas(), Size::new(200.0, 100.0), 20.0);
    assert_eq!(small.zoom, 1.0);
    assert_eq!(small.pan, vec2(300.0, 150.0));
    let tall = fit(canvas(), Size::new(400.0, 720.0), 20.0);
    assert_eq!(tall.zoom, 0.5);
    assert_eq!(tall.pan, vec2(300.0, 20.0));
    let huge = fit(canvas(), Size::new(100_000.0, 10.0), 20.0);
    assert_eq!(huge.zoom, MIN_ZOOM);
    let empty = fit(canvas(), Size::default(), 20.0);
    assert_eq!(empty.zoom, 1.0);
}

#[test]
fn zooming_keeps_the_point_under_the_pointer_still() {
    let view = View {
        zoom: 1.0,
        pan: vec2(10.0, 20.0),
    };
    let at = pos2(500.0, 250.0);
    let under = |view: View| {
        let transform = Transform::new(canvas(), view);
        let point = (at - transform.pos(Point::new(0.0, 0.0))) / view.zoom;
        Pos2::new(point.x, point.y)
    };
    let zoomed = zoom_at(view, canvas(), at, 2.0);
    assert_eq!(zoomed.zoom, 2.0);
    assert!((under(zoomed) - under(view)).length() < 0.001);
    assert_eq!(zoom_at(view, canvas(), at, 99.0).zoom, MAX_ZOOM);
    assert_eq!(zoom_at(view, canvas(), at, 0.0).zoom, MIN_ZOOM);
}

#[test]
fn centering_puts_a_box_in_the_middle() {
    let view = View {
        zoom: 2.0,
        pan: vec2(0.0, 0.0),
    };
    let target = Box2 {
        min: Point::new(90.0, 40.0),
        max: Point::new(110.0, 60.0),
    };
    let centered = center_on(view, canvas(), target);
    let transform = Transform::new(canvas(), centered);
    assert_eq!(transform.rect(target).center(), canvas().center());
    assert_eq!(transform.view(), centered);
}
