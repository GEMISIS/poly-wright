//! Smoothing and trimming routes.

use eframe::egui::pos2;

use super::*;

#[test]
fn emphasis_follows_selection_then_hover() {
    assert_eq!(Emphasis::of(true, true), Emphasis::Selected);
    assert_eq!(Emphasis::of(false, true), Emphasis::Hover);
    assert_eq!(Emphasis::of(false, false), Emphasis::Quiet);
}

#[test]
fn a_smoothed_route_keeps_its_ends_and_runs_straight_into_them() {
    let points = [
        pos2(0.0, 0.0),
        pos2(0.0, 10.0),
        pos2(50.0, 60.0),
        pos2(100.0, 110.0),
        pos2(100.0, 120.0),
    ];
    let line = basis(&points);
    assert_eq!(line[0], points[0]);
    assert_eq!(line[line.len() - 1], points[4]);
    let last = line[line.len() - 1] - line[line.len() - 2];
    assert!(last.x.abs() < 0.001 && last.y > 0.0, "{last:?}");
}

#[test]
fn a_cubic_passes_its_ends() {
    let curve = cubic(
        pos2(0.0, 0.0),
        pos2(0.0, 100.0),
        pos2(100.0, 100.0),
        pos2(100.0, 0.0),
    );
    assert_eq!(curve[0], pos2(0.0, 0.0));
    assert_eq!(curve[curve.len() - 1], pos2(100.0, 0.0));
    assert!(curve.len() > 10);
    assert_eq!(
        cubic(
            pos2(0.0, 0.0),
            pos2(0.0, 0.0),
            pos2(0.0, 0.0),
            pos2(0.0, 0.0)
        )
        .len(),
        3
    );
}

#[test]
fn trimming_walks_back_along_the_line() {
    let line = [pos2(0.0, 0.0), pos2(0.0, 10.0), pos2(0.0, 12.0)];
    assert_eq!(
        trim_end(&line, 1.0),
        [pos2(0.0, 0.0), pos2(0.0, 10.0), pos2(0.0, 11.0)]
    );
    assert_eq!(trim_end(&line, 5.0), [pos2(0.0, 0.0), pos2(0.0, 7.0)]);
    assert_eq!(trim_end(&line, 50.0), [pos2(0.0, 0.0)]);
}
