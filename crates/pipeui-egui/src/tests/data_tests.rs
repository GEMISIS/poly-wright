//! Data elements: table, chart, log.

use egui_kittest::kittest::Queryable;
use pipeui_core::engine::Update;
use pipeui_core::payload::{Payload, Signal, StreamEnd};
use pipeui_core::wellknown::{SERIES, Series, SeriesLine};
use serde_json::json;

use super::*;
use crate::chart::{Kind, Plot, compact, full, running, scale, summary};
use crate::decode::Grid;
use crate::log::{LogBuffer, Run, Style, line_job, parse};
use crate::table::{SORT_MARKS, share, sorted};

fn chunk(node: &str, port: &str, text: &str) -> Update {
    Update::Port {
        node: node.to_owned(),
        port: port.to_owned(),
        signal: Signal::Chunk(Payload::text(text)),
    }
}

fn event(node: &str, port: &str) -> Update {
    Update::Port {
        node: node.to_owned(),
        port: port.to_owned(),
        signal: Signal::Event(Payload::json(&json!(true))),
    }
}

#[test]
fn a_table_sorts_and_picks_rows() {
    let mut harness = harness(
        json!({"kind": "table", "id": "t", "sortable": true, "columns": [
            {"key": "name", "label": "Name"}, {"key": "n", "label": "Count"}, {"key": "x", "label": "X", "align": "end"}, {"key": "y", "label": "Y", "align": "start"}
        ]}),
    );
    harness.get_by_label("No rows").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("t", "click", pointer("click", None))]
    );
    apply(
        &mut harness,
        vec![value(
            "t",
            "value",
            Payload::json(&json!([
                {"name": "beta", "n": 10, "x": 1, "y": 2}, {"name": "alpha", "n": 9}, {"name": "gamma", "n": "x"}
            ])),
        )],
    );
    harness.get_by_label("Name").click();
    harness.run_ok();
    harness.get_by_label(&format!("Name{}", SORT_MARKS[0]));
    harness
        .get_by_label(&format!("Name{}", SORT_MARKS[0]))
        .click();
    harness.run_ok();
    harness
        .get_by_label(&format!("Name{}", SORT_MARKS[1]))
        .click();
    harness.run_ok();
    harness.get_by_label("alpha").click();
    harness.run_ok();
    let hit = json!({"row": 1});
    assert_eq!(
        take(&mut harness),
        [
            ev("t", "select", pointer("select", Some(hit.clone()))),
            ev("t", "click", pointer("click", Some(hit)))
        ]
    );
    harness.get_by_label("beta").hover();
    harness.run_ok();
    assert_eq!(
        harness.state().view.ui_state().elements["t"].sort,
        Some((0, false))
    );
}

#[test]
fn a_narrow_empty_table_says_all_of_its_empty_text() {
    let said = "No entries yet: press Generate new to have the agent make the first one.";
    let view = PanelView::new(&compiled(
        json!({"kind": "table", "id": "t", "empty": said}),
    ));
    let harness = sized(view, StandaloneHost::default(), egui::vec2(200.0, 300.0));
    let shown = harness.get_by_label(said).rect();
    assert!(shown.right() <= 200.0, "{shown:?}");
    // Wrapped onto more lines, and the table grew to hold them.
    assert!(
        shown.height() > 2.0 * Theme::default().body_size,
        "{shown:?}"
    );
}

#[test]
fn a_table_reads_csv_and_table_json_and_reports_bad_data() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "table", "id": "csv", "empty": "Nothing yet", "height": 200},
        {"kind": "table", "id": "typed"},
        {"kind": "table", "id": "bad"}
    ]}));
    harness.get_by_label("Nothing yet");
    let long = "a very long cell that will never fit in the column it was given at all ".repeat(4);
    apply(
        &mut harness,
        vec![
            value(
                "csv",
                "value",
                typed("text/csv", &format!("a,b\n1,{long}\n2,y\n")),
            ),
            value(
                "typed",
                "value",
                typed(
                    pipeui_core::wellknown::TABLE,
                    r#"{"columns": [{"key": "k", "type": "number"}], "rows": [{"k": 5}]}"#,
                ),
            ),
            value("bad", "value", Payload::text("nope")),
        ],
    );
    harness.get_by_label("a table can't show text/plain");
    harness.get_by_label("5");
    harness.get_by_label(&long).hover();
    harness.run_ok();
    let rows: Vec<Value> = (0..200).map(|at| json!({"i": at})).collect();
    apply(
        &mut harness,
        vec![value("typed", "value", Payload::json(&Value::Array(rows)))],
    );
    harness.get_by_label("0");
    assert!(harness.query_by_label("199").is_none());
}

#[test]
fn table_arithmetic() {
    assert_eq!(share(&[10.0, 30.0], 80.0), [20.0, 60.0]);
    let crowded = share(&[20.0, 300.0, 300.0], 200.0);
    assert_eq!(crowded[0], 20.0);
    assert_eq!(crowded[1], 90.0);
    // A wide column whose share would be thinner than the narrowest keeps
    // that; the rest is shared by the others.
    let pinned = share(&[200.0, 2000.0], 300.0);
    assert_eq!(pinned[0], 56.0);
    assert!((pinned[1] - 244.0).abs() < 0.01, "{pinned:?}");
    let grid = Grid {
        columns: Vec::new(),
        rows: vec![
            vec!["10".into()],
            vec!["9".into()],
            vec!["b".into()],
            vec!["a".into()],
            vec![],
        ],
        ..Grid::default()
    };
    assert_eq!(sorted(&grid, None), [0, 1, 2, 3, 4]);
    assert_eq!(sorted(&grid, Some((0, false))), [4, 1, 0, 3, 2]);
    assert_eq!(sorted(&grid, Some((0, true))), [2, 3, 0, 1, 4]);
}

fn series_json() -> Payload {
    typed(
        SERIES,
        r#"{"labels": ["Mon", "Tue", "Wed"], "series": [{"name": "pass", "values": [10, 20, null]}, {"name": "fail", "values": [3, null, 5]}]}"#,
    )
}

#[test]
fn a_line_chart_picks_the_nearest_point() {
    let mut harness = harness(json!({"kind": "chart", "id": "c", "title": "Runs", "height": 200}));
    harness.get_by_label("Runs");
    apply(&mut harness, vec![value("c", "value", series_json())]);
    let rect = harness.get_by_label("Line chart of pass, fail").rect();
    harness.hover_at(rect.center());
    harness.run_ok();
    harness.get_by_label("pass: 20");
    click_at(&mut harness, egui::pos2(rect.center().x, rect.top() + 10.0));
    let events = take(&mut harness);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0].1, "select");
    assert_eq!(events[0].2["hit"], json!({"series": 0, "index": 1}));
    // On Mon both series have a point: the one nearer the pointer wins.
    click_at(
        &mut harness,
        egui::pos2(rect.left() + rect.width() / 6.0 + 10.0, rect.top() + 10.0),
    );
    let events = take(&mut harness);
    assert_eq!(events[0].2["hit"], json!({"series": 0, "index": 0}));
    // Left of the plot: a click with no point.
    click_at(&mut harness, egui::pos2(rect.left() + 2.0, rect.center().y));
    assert_eq!(
        take(&mut harness),
        [ev("c", "click", pointer("click", None))]
    );
}

#[test]
fn bar_and_area_charts_draw_and_stack() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "chart", "id": "bars", "type": "bar"},
        {"kind": "chart", "id": "stacked", "type": "bar", "stacked": true},
        {"kind": "chart", "id": "area", "type": "area", "stacked": true},
        {"kind": "chart", "id": "bad"},
        {"kind": "chart", "id": "one"}
    ]}));
    let long: Vec<f64> = (0..40).map(f64::from).collect();
    apply(
        &mut harness,
        vec![
            value("bars", "value", series_json()),
            value("stacked", "value", series_json()),
            value("area", "value", series_json()),
            value("bad", "value", Payload::text("x")),
            value(
                "one",
                "value",
                Payload::json(&json!({"series": [{"name": "solo", "values": long}]})),
            ),
        ],
    );
    harness.get_by_label_contains("expected named series");
    harness.get_by_label("Line chart of solo");
    harness.get_by_label("Area chart of pass, fail");
    let rect = harness
        .get_all_by_label("Bar chart of pass, fail")
        .next()
        .unwrap()
        .rect();
    // The tallest bar (pass on Tue) reaches the top tick: hit it near the
    // middle of its band, just below the top.
    let band = (rect.width() - 40.0) / 3.0;
    let mut hit = None;
    for dx in (-30..30).step_by(2) {
        click_at(
            &mut harness,
            egui::pos2(
                rect.right() - 4.0 - band * 1.5 + dx as f32,
                rect.bottom() - 40.0,
            ),
        );
        let events = take(&mut harness);
        if events.len() == 2 {
            hit = Some(events[0].2["hit"].clone());
            break;
        }
    }
    assert_eq!(hit.unwrap()["index"], json!(1));
    let stacked = harness
        .get_all_by_label("Bar chart of pass, fail")
        .nth(1)
        .unwrap()
        .rect();
    click_at(
        &mut harness,
        egui::pos2(stacked.center().x, stacked.top() + 2.0),
    );
    assert!(!take(&mut harness).is_empty());
}

#[test]
fn chart_arithmetic() {
    assert_eq!(Kind::parse(Some("bar")), Kind::Bar);
    assert_eq!(Kind::parse(None), Kind::Line);
    assert_eq!(
        running(&[vec![Some(1.0), None], vec![Some(2.0), Some(3.0)]]),
        [vec![Some(1.0), None], vec![Some(3.0), Some(3.0)]]
    );
    let series = Series {
        labels: vec![json!("a")],
        series: vec![
            SeriesLine {
                name: "x".into(),
                values: vec![Some(1.0), Some(2.0)],
            },
            SeriesLine {
                name: "y".into(),
                values: vec![Some(1.0), None],
            },
        ],
        x_label: None,
        y_label: None,
    };
    let plot = Plot::new(Kind::Bar, true, &series);
    assert_eq!(plot.labels, ["a", "2"]);
    assert_eq!(summary(&plot), "Bar chart of x, y");
    let (low, high, ticks) = scale(&[vec![Some(-3.0), Some(1180.0)]]);
    assert_eq!((low, high), (-500.0, 1500.0));
    assert_eq!(ticks.len(), 5);
    assert_eq!(scale(&[]).1, 1.0);
    assert_eq!(scale(&[vec![Some(7.0)]]).1, 8.0);
    assert_eq!(scale(&[vec![Some(30.0)]]).1, 30.0);
    assert_eq!(scale(&[vec![Some(0.9)]]).1, 1.0);
    for (value, short) in [
        (2.5e9, "2.5B"),
        (2e7, "20M"),
        (1500.0, "1.5K"),
        (0.25, "0.25"),
        (-0.001, "0"),
    ] {
        assert_eq!(compact(value), short);
    }
    assert_eq!(full(1234567.891), "1,234,567.89");
    assert_eq!(full(-1200.0), "-1,200");
}

#[test]
fn a_log_appends_streams_with_colors_and_clears() {
    let mut harness = super::editing::piped(
        json!({"kind": "column", "children": [
            {"kind": "log", "id": "log", "height": 160, "max_lines": 100},
            {"kind": "log", "id": "wrapped", "wrap": true, "follow": false},
            {"kind": "log", "id": "fill", "fill": true}
        ]}),
        &["wrapped.click"],
    );
    apply(
        &mut harness,
        vec![
            chunk("log", "append", "\u{1b}[31mred\u{1b}[0m plain\nsecond"),
            chunk("log", "append", " line\nthird"),
            Update::Port {
                node: "log".into(),
                port: "append".into(),
                signal: Signal::End(StreamEnd::default()),
            },
            chunk("wrapped", "append", "progress 10%\rprogress 100%\n"),
        ],
    );
    harness.get_by_label("red plain");
    harness.get_by_label("second line");
    harness.get_by_label("third");
    harness.get_by_label("progress 100%").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("wrapped", "click", pointer("click", None))]
    );
    apply(&mut harness, vec![event("log", "clear")]);
    assert!(harness.query_by_label("third").is_none());
}

#[test]
fn log_buffers_keep_a_ring_of_lines() {
    let mut log = LogBuffer::new(Some(2));
    assert!(log.is_empty());
    log.append("a\nb\nc\n");
    assert_eq!(log.len(), 2);
    assert_eq!(log.text(0), "b");
    log.apply("append", &Signal::Chunk(Payload::text("d")));
    assert_eq!(log.len(), 3);
    assert_eq!(log.text(2), "d");
    log.apply("other", &Signal::Chunk(Payload::text("e")));
    log.apply("append", &Signal::End(StreamEnd::default()));
    assert_eq!(log.text(2), "d");
    log.apply("clear", &Signal::End(StreamEnd::default()));
    assert!(log.is_empty());
    assert_eq!(
        LogBuffer::new(Some(10_000_000)),
        LogBuffer::new(Some(50_000))
    );
    assert_eq!(LogBuffer::new(None), LogBuffer::new(Some(10_000)));
}

#[test]
fn ansi_styles_parse() {
    let mut style = Style::default();
    let runs = parse(
        "\u{1b}[1;32mok\u{1b}[22m \u{1b}[91mhot\u{1b}[39m cold\u{1b}[2K\u{1b}x\u{1b}[5m!",
        &mut style,
    );
    assert_eq!(
        runs,
        [
            Run {
                text: "ok".into(),
                style: Style {
                    color: Some(2),
                    bold: true
                }
            },
            Run {
                text: " ".into(),
                style: Style {
                    color: Some(2),
                    bold: false
                }
            },
            Run {
                text: "hot".into(),
                style: Style {
                    color: Some(9),
                    bold: false
                }
            },
            Run {
                text: " coldx".into(),
                style: Style::default()
            },
            Run {
                text: "!".into(),
                style: Style::default()
            },
        ]
    );
    assert_eq!(parse("\u{1b}[31", &mut style), []);
    assert_eq!(line_job(&runs, &Theme::dark()).text, "ok hot coldx!");
}
