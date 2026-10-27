use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::super::chart_plot::{compact, full, scale, summary};
use super::*;
use crate::tests::{ViewBench, item, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(480.0, 360.0)
}

fn series() -> serde_json::Value {
    json!({"labels": ["Mon", "Tue", "Wed"], "series": [
        {"name": "pass", "values": [10, 20, null]},
        {"name": "fail", "values": [3, null, 5]}
    ]})
}

fn click_at(harness: &mut egui_kittest::Harness<'static, ViewBench>, pos: egui::Pos2) {
    harness.hover_at(pos);
    harness.run_ok();
    harness.drag_at(pos);
    harness.drop_at(pos);
    harness.run_ok();
}

#[test]
fn chart_kinds_parse_and_unknown_ones_are_lines() {
    assert_eq!(Kind::parse(Some("bar")), Kind::Bar);
    assert_eq!(Kind::parse(Some("area")), Kind::Area);
    assert_eq!(Kind::parse(Some("scatter")), Kind::Line);
    assert_eq!(Kind::parse(None), Kind::Line);
}

#[test]
fn a_plot_pads_its_labels_to_its_points() {
    let plot = Plot::new(
        Kind::Bar,
        &["a".to_owned()],
        vec![("s".to_owned(), vec![Some(1.0), None, Some(3.0)])],
    );
    assert_eq!(plot.labels, ["a", "2", "3"]);
    assert_eq!(summary(&plot), "Bar chart of s");
    let plot = Plot {
        kind: Kind::Area,
        ..plot
    };
    assert_eq!(summary(&plot), "Area chart of s");
    let plot = Plot {
        kind: Kind::Line,
        ..plot
    };
    assert_eq!(summary(&plot), "Line chart of s");
}

#[test]
fn axes_have_clean_ticks_and_short_numbers() {
    let (low, high, ticks) = scale(&[vec![Some(0.0), Some(10.0)]]);
    assert_eq!((low, high), (0.0, 10.0));
    assert_eq!(ticks, [0.0, 2.5, 5.0, 7.5, 10.0]);
    let (low, _, _) = scale(&[vec![Some(-5.0), Some(5.0)]]);
    assert!(low <= -5.0);
    // Nothing to plot still has a range.
    let (low, high, _) = scale(&[]);
    assert!(high > low);
    let (_, high, ticks) = scale(&[vec![Some(1.0e6)]]);
    assert!(high >= 1.0e6 && ticks.len() >= 3);
    assert_eq!(compact(1500.0), "1.5K");
    assert_eq!(compact(20_000_000.0), "20M");
    assert_eq!(compact(3_000_000_000.0), "3B");
    assert_eq!(compact(0.25), "0.25");
    assert_eq!(compact(-0.001), "0");
    assert_eq!(compact(7.0), "7");
    assert_eq!(full(1234567.891), "1,234,567.89");
    assert_eq!(full(-1234.0), "-1,234");
    assert_eq!(full(12.0), "12");
    assert_eq!(full(0.5), "0.5");
}

#[test]
fn series_come_from_a_value_or_from_items() {
    let (labels, lines) = from_value(&series()).unwrap();
    assert_eq!(labels, ["Mon", "Tue", "Wed"]);
    assert_eq!(lines[0].1, [Some(10.0), Some(20.0), None]);
    assert!(from_value(&json!({"labels": [1]})).is_none());
    // A series with no name or values is just empty.
    let (labels, lines) = from_value(&json!({"series": [{}]})).unwrap();
    assert!(labels.is_empty());
    assert_eq!(lines[0], (String::new(), Vec::new()));
    let rows = vec![
        item("k", "a", json!({"day": "Mon", "n": 1, "m": 5})),
        item("k", "b", json!({"day": "Tue", "n": 2})),
        item("k", "c", json!({"n": "x"})),
    ];
    let (labels, lines) = from_items(&rows, Some("day"), &["n".to_owned(), "m".to_owned()]);
    assert_eq!(labels, ["Mon", "Tue", ""]);
    assert_eq!(lines[0].1, [Some(1.0), Some(2.0), None]);
    assert_eq!(lines[1].1, [Some(5.0), None, None]);
    // With no field to label by, the item's name; with no numbers named,
    // the first number field there is.
    let (labels, lines) = from_items(&rows, None, &[]);
    assert_eq!(labels, ["a", "b", "c"]);
    assert_eq!(lines[0].0, "m");
    let (_, lines) = from_items(&[item("k", "z", json!({"t": "x"}))], None, &[]);
    assert!(lines.is_empty());
}

#[test]
fn a_line_chart_names_its_series_shows_a_tooltip_and_picks_a_point() {
    let rows = vec![
        item("k", "mon", json!({"day": "Mon", "pass": 10, "fail": 3})),
        item("k", "tue", json!({"day": "Tue", "pass": 20, "fail": 4})),
        item("k", "wed", json!({"day": "Wed", "pass": 5, "fail": 5})),
    ];
    let bench = ViewBench::new(ModelSlice::Collection { items: rows })
        .props(json!({"x": "day", "y": ["pass", "fail"]}));
    let mut harness = view_harness(Chart, bench, size());
    let rect = harness.get_by_label("Line chart of pass, fail").rect();
    // The legend names both series.
    assert!(harness.query_by_label("fail").is_some());
    harness.hover_at(rect.center());
    harness.run_ok();
    assert!(harness.query_by_label("pass: 20").is_some());
    click_at(&mut harness, egui::pos2(rect.center().x, rect.top() + 30.0));
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("k/tue"))
    );
}

#[test]
fn bars_and_areas_draw_and_a_click_on_a_bar_reports_its_item() {
    let rows: Vec<SliceItem> = (0..3)
        .map(|at| item("k", &format!("r{at}"), json!({"v": (at + 1) * 10})))
        .collect();
    let bench = ViewBench::new(ModelSlice::Collection {
        items: rows.clone(),
    })
    .props(json!({"kind": "bar", "y": ["v"]}));
    let mut harness = view_harness(Chart, bench, size());
    let rect = harness.get_by_label("Bar chart of v").rect();
    // The tallest bar (the last) is near the right; scan for a hit.
    for dx in (0..60).step_by(3) {
        click_at(
            &mut harness,
            egui::pos2(rect.right() - 20.0 - dx as f32, rect.bottom() - 40.0),
        );
    }
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.clicked.is_some())
    );
    let bench =
        ViewBench::new(ModelSlice::Collection { items: rows }).props(json!({"kind": "area"}));
    let harness = view_harness(Chart, bench, size());
    assert!(harness.query_by_label("Area chart of v").is_some());
}

#[test]
fn a_gap_is_skipped_in_bars_and_shown_as_a_dash_in_the_tooltip() {
    let bars = ViewBench::new(ModelSlice::Value { value: series() }).props(json!({"kind": "bar"}));
    let harness = view_harness(Chart, bars, size());
    assert!(harness.query_by_label("Bar chart of pass, fail").is_some());
    let mut harness = view_harness(
        Chart,
        ViewBench::new(ModelSlice::Value { value: series() }),
        size(),
    );
    let rect = harness.get_by_label("Line chart of pass, fail").rect();
    // The last label has no value for `pass`.
    harness.hover_at(egui::pos2(rect.right() - 20.0, rect.center().y));
    harness.run_ok();
    assert!(harness.query_by_label("pass: -").is_some());
}

#[test]
fn a_long_series_has_no_markers_and_gaps_break_the_line() {
    let values: Vec<f64> = (0..40).map(|n| f64::from(n % 7)).collect();
    let harness = view_harness(
        Chart,
        ViewBench::new(ModelSlice::Value {
            value: json!({"series": [{"name": "solo", "values": values}]}),
        }),
        size(),
    );
    assert!(harness.query_by_label("Line chart of solo").is_some());
    let harness = view_harness(
        Chart,
        ViewBench::new(ModelSlice::Value {
            value: json!({"series": [{"name": "gappy", "values": [1, null, 3, null, null, 6, -2]}]}),
        }),
        size(),
    );
    assert!(harness.query_by_label("Line chart of gappy").is_some());
}

#[test]
fn nothing_to_chart_pending_and_wrong_slices_say_so() {
    let harness = view_harness(
        Chart,
        ViewBench::new(ModelSlice::Value {
            value: json!({"labels": []}),
        }),
        size(),
    );
    assert!(harness.query_by_label(NO_SERIES).is_some());
    let harness = view_harness(
        Chart,
        ViewBench::new(ModelSlice::Value {
            value: json!({"series": []}),
        }),
        size(),
    );
    assert!(harness.query_by_label(NO_SERIES).is_some());
    let harness = view_harness(Chart, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        Chart,
        ViewBench::new(ModelSlice::Log {
            entries: Vec::new(),
        }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.chart cannot show log entries")
            .is_some()
    );
}
