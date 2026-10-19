//! Where edges meet their nodes' outlines, and loops back to a node.

use super::*;
use crate::parse;

fn rect() -> Rect {
    Rect {
        min: Point::new(0.0, 0.0),
        max: Point::new(100.0, 40.0),
    }
}

#[test]
fn edges_meet_each_shape_on_its_outline() {
    let at = |shape, dx, bottom, turned| side_point(shape, rect(), dx, bottom, turned);
    assert_eq!(at(Shape::Box, 10.0, true, false), Point::new(60.0, 40.0));
    assert_eq!(at(Shape::Box, -10.0, false, false), Point::new(40.0, 0.0));
    assert_eq!(
        at(Shape::Diamond, 25.0, true, false),
        Point::new(75.0, 30.0)
    );
    assert_eq!(
        at(Shape::Diamond, 80.0, false, false),
        Point::new(130.0, 20.0)
    );
    let circle = at(Shape::Circle, 30.0, true, false);
    assert!((circle.y - (20.0 + 20.0 * 0.8)).abs() < 0.01, "{circle:?}");
    assert_eq!(at(Shape::Circle, 0.0, false, false), Point::new(50.0, 0.0));
    // A turned stadium's round ends face the rows.
    let stadium = at(Shape::Stadium, 30.0, true, true);
    assert!(stadium.y < 40.0, "{stadium:?}");
    assert_eq!(at(Shape::Stadium, 30.0, true, false).y, 40.0);
    assert_eq!(at(Shape::Stadium, 200.0, true, true).y, 40.0 - 50.0);
}

#[test]
fn loops_reach_out_beside_their_node_with_their_labels() {
    let chart = parse("flowchart TD\n  a -->|again| a\n  a --> a\n  a --> b").unwrap();
    let labels = [Some(Size::new(40.0, 20.0)), None, None];
    let nodes = [rect(), rect()];
    let looped = loops(&chart, &nodes, &labels);
    let (first, label) = looped[0].clone().expect("a loop");
    assert_eq!(first.len(), 4);
    assert_eq!(first[0].x, 100.0);
    assert!(first[1].x > first[0].x);
    let label = label.expect("a label");
    assert_eq!(label.min.x, 100.0 + LOOP + LOOP_LABEL_GAP);
    let (second, none) = looped[1].clone().expect("a second loop");
    assert!(second[1].x > first[1].x);
    assert_eq!(none, None);
    assert_eq!(looped[2], None);
    let room = loop_room(&chart, 0, &labels);
    assert_eq!(room, LOOP + 40.0 + 2.0 * LOOP_LABEL_GAP);
    assert_eq!(loop_room(&chart, 1, &labels), 0.0);
}
