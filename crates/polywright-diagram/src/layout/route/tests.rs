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
fn each_shape_s_side_has_its_own_outline() {
    let top_down = Direction::TopDown;
    let at = |shape, direction, bottom| side(shape, rect(), direction, bottom);
    assert_eq!(at(Shape::Box, top_down, true), Side::Flat(50.0 - CORNER));
    assert_eq!(at(Shape::Cylinder, top_down, false), Side::Flat(34.0));
    assert_eq!(at(Shape::Diamond, top_down, true), Side::Pointed);
    assert_eq!(at(Shape::Circle, top_down, true), Side::Round(50.0, 20.0));
    assert_eq!(at(Shape::Stadium, top_down, true), Side::Flat(30.0));
    assert_eq!(
        at(Shape::Stadium, Direction::LeftRight, true),
        Side::Round(50.0, 50.0)
    );
    // A flag's notch is on its left: a turned diagram's top side, or the
    // bottom side when it flows right to left.
    assert_eq!(at(Shape::Flag, Direction::LeftRight, false), Side::Notch);
    assert_eq!(at(Shape::Flag, Direction::RightLeft, true), Side::Notch);
    assert_eq!(
        at(Shape::Flag, Direction::LeftRight, true),
        Side::Flat(34.0)
    );
    assert_eq!(at(Shape::Flag, top_down, false), Side::Flat(34.0));
    let narrow = Rect {
        min: Point::new(0.0, 0.0),
        max: Point::new(20.0, 40.0),
    };
    assert_eq!(side(Shape::Box, narrow, top_down, true), Side::Flat(0.0));
    assert_eq!(
        side(Shape::Stadium, narrow, top_down, true),
        Side::Flat(0.0)
    );
}

#[test]
fn edges_meet_each_outline_on_it() {
    let at = |side, dx, bottom| side_point(side, rect(), dx, bottom);
    assert_eq!(at(Side::Flat(34.0), 10.0, true), Point::new(60.0, 40.0));
    assert_eq!(at(Side::Flat(34.0), -10.0, false), Point::new(40.0, 0.0));
    assert_eq!(at(Side::Pointed, 25.0, true), Point::new(75.0, 30.0));
    assert_eq!(at(Side::Pointed, 80.0, false), Point::new(130.0, 20.0));
    let circle = at(Side::Round(50.0, 20.0), 30.0, true);
    assert!((circle.y - (20.0 + 20.0 * 0.8)).abs() < 0.01, "{circle:?}");
    assert_eq!(
        at(Side::Round(50.0, 20.0), 0.0, false),
        Point::new(50.0, 0.0)
    );
    assert_eq!(at(Side::Round(50.0, 50.0), 200.0, true).y, 40.0 - 50.0);
    assert_eq!(at(Side::Notch, 0.0, false), Point::new(50.0, FLAG_NOTCH));
    assert_eq!(at(Side::Notch, 25.0, true).y, 40.0 - FLAG_NOTCH / 2.0);
    assert_eq!(at(Side::Notch, 90.0, true).y, 40.0);
}

#[test]
fn edges_on_a_tip_stay_near_it_and_on_a_flat_side_spread_apart() {
    // Each shape, and whether the edges coming in and going out stay near
    // a tip: a flag's notch is only on its left.
    for (shape, direction, near) in [
        ("{Decision}", "TD", [true, true]),
        ("((Circle))", "TD", [true, true]),
        ("([Stadium])", "LR", [true, true]),
        (">Flag]", "LR", [true, false]),
        ("[A wide enough box]", "TD", [false, false]),
    ] {
        let source = format!("flowchart {direction}\n  a & b & c --> x{shape}\n  x --> d & e & f");
        let chart = parse(&source).unwrap();
        let placed = crate::layout(&chart, &|item| match item {
            crate::Measure::Node(_) => Size::new(160.0, 60.0),
            crate::Measure::EdgeLabel(_) | crate::Measure::Title(_) => Size::default(),
        });
        let x = chart.node("x").unwrap();
        let center = placed.nodes[x].center();
        let across = |point: Point| {
            if direction == "TD" {
                point.x - center.x
            } else {
                point.y - center.y
            }
        };
        for (incoming, near) in [true, false].into_iter().zip(near) {
            let ends: Vec<f32> = chart
                .edges
                .iter()
                .zip(&placed.edges)
                .filter(|(edge, _)| (edge.to == x) == incoming)
                .map(|(_, route)| {
                    let points = &route.points;
                    across(if incoming {
                        points[points.len() - 1]
                    } else {
                        points[0]
                    })
                })
                .collect();
            let widest = ends.iter().fold(0.0_f32, |most, dx| most.max(dx.abs()));
            if near {
                assert!(widest <= 160.0 / 2.0 * TIP + 0.01, "{shape}: {ends:?}");
            } else {
                assert!(widest > 160.0 / 2.0 * TIP + 1.0, "{shape}: {ends:?}");
            }
        }
    }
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
