use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::super::chart_plot::{compact, full, scale, summary, whole_step};
use super::*;
use crate::tests::{ViewBench, item, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(480.0, 360.0)
}

/// Three days of a test run, the second with no failures counted and the
/// third with no passes.
fn days() -> Vec<SliceItem> {
    vec![
        item("k", "mon", json!({"day": "Mon", "pass": 10, "fail": 3})),
        item("k", "tue", json!({"day": "Tue", "pass": 20})),
        item("k", "wed", json!({"day": "Wed", "fail": 5})),
    ]
}

/// A chart of `items` with `props`.
fn chart(items: Vec<SliceItem>, props: serde_json::Value) -> ViewBench {
    ViewBench::new(ModelSlice::Collection { items }).props(props)
}

/// Findings, each with the year it was made and the effect it found,
/// made out of order.
fn findings() -> Vec<SliceItem> {
    vec![
        item(
            "finding",
            "c",
            json!({"claim": "C", "year": 2023, "effect": 0.4}),
        ),
        item(
            "finding",
            "a",
            json!({"claim": "A", "year": 2019, "effect": 0.1}),
        ),
        item(
            "finding",
            "b",
            json!({"claim": "B", "year": 2020, "effect": 0.3}),
        ),
    ]
}

fn click_at(harness: &mut egui_kittest::Harness<'static, ViewBench>, pos: egui::Pos2) {
    harness.hover_at(pos);
    harness.run_ok();
    harness.drag_at(pos);
    harness.drop_at(pos);
    harness.run_ok();
}

/// The keys of the items clicked, in the order they were.
fn clicked(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<String> {
    let responses = &harness.state().responses;
    responses.iter().filter_map(|r| r.clicked.clone()).collect()
}

#[test]
fn chart_kinds_parse_and_unknown_ones_are_lines() {
    assert_eq!(Kind::parse(Some("bar")), Kind::Bar);
    assert_eq!(Kind::parse(Some("area")), Kind::Area);
    assert_eq!(Kind::parse(Some("scatter")), Kind::Scatter);
    assert_eq!(Kind::parse(Some("pie")), Kind::Line);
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
    for (kind, said) in [
        (Kind::Area, "Area chart of s"),
        (Kind::Line, "Line chart of s"),
        (Kind::Scatter, "Scatter chart of s"),
    ] {
        let plot = Plot {
            kind,
            ..plot.clone()
        };
        assert_eq!(summary(&plot), said);
    }
    // Places along the x axis are kept only when there is one a point.
    assert_eq!(plot.clone().along(Some(vec![1.0, 2.0])).xs, None);
    let placed = plot.clone().along(Some(vec![1.0, 2.0, 4.0]));
    assert_eq!(placed.xs, Some(vec![1.0, 2.0, 4.0]));
    assert_eq!(plot.along(None).xs, None);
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
    // Whole numbers step by whole numbers: years by 1, 2, 5 or 10.
    assert_eq!(whole_step(0.25), 1.0);
    assert_eq!(whole_step(1.5), 2.0);
    assert_eq!(whole_step(2.25), 5.0);
    assert_eq!(whole_step(7.0), 10.0);
    assert_eq!(whole_step(30.0), 50.0);
}

#[test]
fn series_come_from_the_items_number_fields() {
    let rows = vec![
        item("k", "a", json!({"day": "Mon", "n": 1, "m": 5})),
        item("k", "b", json!({"day": "Tue", "n": 2})),
        item("k", "c", json!({"n": "x"})),
    ];
    let charted = from_items(&rows, Some("day"), &["n".to_owned(), "m".to_owned()]);
    assert_eq!(charted.labels, ["Mon", "Tue", ""]);
    assert_eq!(charted.series[0].1, [Some(1.0), Some(2.0), None]);
    assert_eq!(charted.series[1].1, [Some(5.0), None, None]);
    assert_eq!(
        charted.keys,
        ["k/a", "k/b", "k/c"].map(|key| Some(key.to_owned()))
    );
    // Days are no numbers: the points are nowhere along a numbered axis.
    assert_eq!(charted.xs, None);
    assert!(charted.has_numbers());
    // With no field to label by, the item's name; with no numbers named,
    // the first number field there is.
    let charted = from_items(&rows, None, &[]);
    assert_eq!(charted.labels, ["a", "b", "c"]);
    assert_eq!(charted.series[0].0, "m");
    let none = from_items(&[item("k", "z", json!({"t": "x"}))], None, &[]);
    assert!(none.series.is_empty() && !none.has_numbers());
    // A field named that no item holds a number in is a series of gaps.
    let gaps = from_items(&rows, None, &["day".to_owned()]);
    assert_eq!(gaps.series[0].1, [None, None, None]);
    assert!(!gaps.has_numbers());
    assert_eq!(from_items(&[], Some("day"), &[]), Charted::default());
}

#[test]
fn items_whose_x_is_a_number_are_plotted_in_its_order() {
    let charted = from_items(&findings(), Some("year"), &["effect".to_owned()]);
    assert_eq!(charted.labels, ["2019", "2020", "2023"]);
    assert_eq!(charted.series[0].1, [Some(0.1), Some(0.3), Some(0.4)]);
    assert_eq!(charted.xs, Some(vec![2019.0, 2020.0, 2023.0]));
    assert_eq!(
        charted.keys,
        ["finding/a", "finding/b", "finding/c"].map(|key| Some(key.to_owned()))
    );
    // One item with no year, and they stay as they came.
    let mut loose = findings();
    loose[1].fields.remove("year");
    let charted = from_items(&loose, Some("year"), &["effect".to_owned()]);
    assert_eq!(charted.labels, ["2023", "", "2020"]);
    assert_eq!(charted.xs, None);
}

#[test]
fn an_old_series_step_s_points_are_one_series() {
    let mut made = item(
        "series",
        "one",
        json!({"x": "year", "y": "effect",
               "points": [[2019, 0.1], [2020.5, 0.3], ["bad", 1], [2021], [2022, "no"], 7]}),
    );
    // A kind's own `points` are its own business.
    assert_eq!(from_points(&made), None);
    made.derived = true;
    let charted = from_points(&made).unwrap();
    assert_eq!(charted.labels, ["2019", "2020.5"]);
    assert_eq!(
        charted.series,
        [("effect".to_owned(), vec![Some(0.1), Some(0.3)])]
    );
    assert_eq!(charted.keys, [None, None]);
    assert_eq!(charted.xs, Some(vec![2019.0, 2020.5]));
    made.fields.remove("y");
    assert_eq!(from_points(&made).unwrap().series[0].0, "");
    made.fields.remove("points");
    assert_eq!(from_points(&made), None);
    // Drawn, and a click on it is of no item.
    made.fields
        .insert("points".into(), json!([[1, 2], [2, 4], [3, 3]]));
    made.fields.insert("y".into(), json!("effect"));
    let mut harness = view_harness(Chart, chart(vec![made], json!({})), size());
    let rect = harness.get_by_label("Line chart of effect").rect();
    click_at(&mut harness, rect.center());
    assert!(clicked(&harness).is_empty());
}

#[test]
fn a_line_chart_names_its_series_shows_a_tooltip_and_picks_a_point() {
    let rows = vec![
        item("k", "mon", json!({"day": "Mon", "pass": 10, "fail": 3})),
        item("k", "tue", json!({"day": "Tue", "pass": 20, "fail": 4})),
        item("k", "wed", json!({"day": "Wed", "pass": 5, "fail": 5})),
    ];
    let bench = chart(rows, json!({"x": "day", "y": ["pass", "fail"]}));
    let mut harness = view_harness(Chart, bench, size());
    let rect = harness.get_by_label("Line chart of pass, fail").rect();
    // The legend names both series.
    assert!(harness.query_by_label("fail").is_some());
    harness.hover_at(rect.center());
    harness.run_ok();
    assert!(harness.query_by_label("pass: 20").is_some());
    click_at(&mut harness, egui::pos2(rect.center().x, rect.top() + 30.0));
    assert_eq!(clicked(&harness), ["k/tue"]);
}

#[test]
fn bars_and_areas_draw_and_a_click_on_a_bar_reports_its_item() {
    let rows: Vec<SliceItem> = (0..3)
        .map(|at| item("k", &format!("r{at}"), json!({"v": (at + 1) * 10})))
        .collect();
    let bench = chart(rows.clone(), json!({"kind": "bar", "y": ["v"]}));
    let mut harness = view_harness(Chart, bench, size());
    let rect = harness.get_by_label("Bar chart of v").rect();
    // The tallest bar (the last) is near the right; scan for a hit.
    for dx in (0..60).step_by(3) {
        click_at(
            &mut harness,
            egui::pos2(rect.right() - 20.0 - dx as f32, rect.bottom() - 40.0),
        );
    }
    assert!(!clicked(&harness).is_empty());
    let harness = view_harness(Chart, chart(rows, json!({"kind": "area"})), size());
    assert!(harness.query_by_label("Area chart of v").is_some());
}

#[test]
fn a_gap_is_skipped_in_bars_and_shown_as_a_dash_in_the_tooltip() {
    let props = |kind: &str| json!({"kind": kind, "x": "day", "y": ["pass", "fail"]});
    let harness = view_harness(Chart, chart(days(), props("bar")), size());
    assert!(harness.query_by_label("Bar chart of pass, fail").is_some());
    let mut harness = view_harness(Chart, chart(days(), props("line")), size());
    let rect = harness.get_by_label("Line chart of pass, fail").rect();
    // The last label has no value for `pass`.
    harness.hover_at(egui::pos2(rect.right() - 20.0, rect.center().y));
    harness.run_ok();
    assert!(harness.query_by_label("pass: -").is_some());
}

#[test]
fn a_long_series_has_no_markers_and_gaps_break_the_line() {
    let long: Vec<SliceItem> = (0..40)
        .map(|n| item("k", &format!("r{n}"), json!({"solo": n % 7})))
        .collect();
    let harness = view_harness(Chart, chart(long, json!({})), size());
    assert!(harness.query_by_label("Line chart of solo").is_some());
    let gappy: Vec<SliceItem> = [Some(1), None, Some(3), None, None, Some(6), Some(-2)]
        .into_iter()
        .enumerate()
        .map(|(n, value)| item("k", &format!("r{n}"), json!({"gappy": value})))
        .collect();
    let harness = view_harness(Chart, chart(gappy, json!({"y": ["gappy"]})), size());
    assert!(harness.query_by_label("Line chart of gappy").is_some());
}

#[test]
fn a_scatter_chart_places_each_mark_at_its_number_along_the_axis() {
    let props = json!({"kind": "scatter", "x": "year", "y": ["effect"]});
    let mut harness = view_harness(Chart, chart(findings(), props), size());
    let rect = harness.get_by_label("Scatter chart of effect").rect();
    // 2019 and 2020 are at the left, 2023 alone at the right: the middle
    // of the plot is nearer 2020 than 2023, where bands would put 2020.
    let at = |share: f32| egui::pos2(rect.left() + rect.width() * share, rect.center().y);
    click_at(&mut harness, at(0.12));
    click_at(&mut harness, at(0.62));
    click_at(&mut harness, at(0.97));
    assert_eq!(clicked(&harness), ["finding/a", "finding/b", "finding/c"]);
    harness.hover_at(at(0.97));
    harness.run_ok();
    assert!(harness.query_by_label("effect: 0.4").is_some());

    // Marks that are all at one place, or at no number, have a band each.
    let mut same = findings();
    for one in &mut same {
        one.fields.insert("year".into(), json!(2020));
    }
    let props = json!({"kind": "scatter", "x": "year", "y": ["effect"]});
    let mut harness = view_harness(Chart, chart(same, props), size());
    let rect = harness.get_by_label("Scatter chart of effect").rect();
    click_at(
        &mut harness,
        egui::pos2(rect.right() - 20.0, rect.center().y),
    );
    assert_eq!(clicked(&harness).len(), 1);
    let props = json!({"kind": "scatter", "x": "claim", "y": ["effect"]});
    let harness = view_harness(Chart, chart(findings(), props), size());
    assert!(harness.query_by_label("Scatter chart of effect").is_some());
    // Marks at numbers that are not whole.
    let mut halves = findings();
    halves[0].fields.insert("year".into(), json!(2020.5));
    let props = json!({"kind": "scatter", "x": "year", "y": ["effect"]});
    let harness = view_harness(Chart, chart(halves, props), size());
    assert!(harness.query_by_label("Scatter chart of effect").is_some());
    // A line over the same years is in their order too, a band a year.
    let props = json!({"x": "year", "y": ["effect"]});
    let mut harness = view_harness(Chart, chart(findings(), props), size());
    let rect = harness.get_by_label("Line chart of effect").rect();
    click_at(
        &mut harness,
        egui::pos2(rect.right() - 20.0, rect.center().y),
    );
    assert_eq!(clicked(&harness), ["finding/c"]);
}

#[test]
fn nothing_to_chart_says_what_is_missing() {
    assert_eq!(
        nothing("finding", &["effect".to_owned()]),
        "Nothing to chart yet: no finding has an effect"
    );
    assert_eq!(
        nothing("test_run", &["passes".to_owned(), "error_rate".to_owned()]),
        "Nothing to chart yet: no test run has a passes or an error rate"
    );
    assert_eq!(
        nothing("note", &[]),
        "Nothing to chart yet: no note has a number"
    );
    // No items: what the list says of that.
    let harness = view_harness(Chart, chart(Vec::new(), json!({})), size());
    assert!(harness.query_by_label("Nothing here").is_some());
    // Items, and none with the number: by the kind the binding names,
    // else the items' own.
    let mut unmeasured = findings();
    for one in &mut unmeasured {
        one.fields.remove("effect");
    }
    let props = json!({"x": "year", "y": ["effect"]});
    let harness = view_harness(Chart, chart(unmeasured.clone(), props.clone()), size());
    let said = "Nothing to chart yet: no finding has an effect";
    assert!(harness.query_by_label(said).is_some());
    let mut bench = chart(unmeasured, props);
    bench.kind = Some("result".to_owned());
    let harness = view_harness(Chart, bench, size());
    let said = "Nothing to chart yet: no result has an effect";
    assert!(harness.query_by_label(said).is_some());
}

#[test]
fn pending_and_wrong_slices_say_so() {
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
    // The value shape nothing ever made is no longer read.
    let value = json!({"labels": ["a"], "series": [{"name": "s", "values": [1]}]});
    let harness = view_harness(Chart, ViewBench::new(ModelSlice::Value { value }), size());
    assert!(
        harness
            .query_by_label_contains("view.chart cannot show")
            .is_some()
    );
    assert_eq!(Chart.id(), "view.chart");
}

#[test]
fn a_file_of_rows_is_charted_by_its_number_columns() {
    use panel_spec::slice::SlicePart;
    let of = |part: SlicePart| {
        let mut study = item("study", "prices", json!({"title": "Prices"}));
        study.parts.push(part);
        ViewBench::new(ModelSlice::Asset {
            item: study,
            slot: "data".into(),
        })
    };
    let text = |text: &str| SlicePart {
        head: Some(text.to_owned()),
        size: Some(text.len() as u64),
        ..SlicePart::made("data", "data/prices.csv", "text/csv")
    };
    let rows = "place,price,rebate\nOslo,9800,1200\nLund,8700,900\n";
    let mut harness = view_harness(Chart, of(text(rows)), size());
    let rect = harness.get_by_label("Line chart of price, rebate").rect();
    harness.hover_at(rect.center());
    harness.run_ok();
    // A row is no item: a click on it picks nothing.
    click_at(&mut harness, rect.center());
    assert!(clicked(&harness).is_empty());
    // No column of numbers, no file yet, no slot of that name.
    let harness = view_harness(Chart, of(text("a,b\nx,y\n")), size());
    assert!(harness.query_by_label(NO_COLUMNS).is_some());
    let mut missing = SlicePart::made("data", "data/prices.csv", "text/csv");
    missing.status = panel_spec::slice::PartStatus::Missing;
    let harness = view_harness(Chart, of(missing), size());
    assert!(harness.query_by_label(crate::media::NOT_MADE).is_some());
    let other = SlicePart::made("notes", "notes.csv", "text/csv");
    let harness = view_harness(Chart, of(other), size());
    assert!(harness.query_by_label(crate::media::NOT_MADE).is_some());
}
