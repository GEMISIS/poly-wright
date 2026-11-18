use egui::Vec2;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pipeui_graph::Flowchart;
use serde_json::Value;

use super::*;
use crate::tests::ui_harness;
use crate::theme::Theme;
use crate::view::{ViewNeeds, ViewResponse};
use crate::views::flow::{SHOW_ALL, chart_view, draw, laid, save_view};

/// A chart of `count` nodes in a row.
fn row(count: usize) -> Flowchart {
    let nodes: Vec<String> = (0..count).map(|at| format!("N{at}")).collect();
    pipeui_graph::parse(&format!("flowchart LR\n  {}", nodes.join(" --> "))).expect("a chart")
}

/// The names of [`wide`]'s nodes.
fn wide_names() -> Vec<String> {
    ["Start".to_owned(), "N0".to_owned()]
        .into_iter()
        .chain((1..=30).map(|at| format!("N{at}")))
        .chain((0..30).map(|at| format!("L{at}")))
        .collect()
}

/// A chart too wide both ways and several windows tall: `Start` at its top
/// left over a column `N1`… of thirty, and a root `N0` beside it over
/// thirty leaves `L0`….
fn wide() -> Flowchart {
    let chain: Vec<String> = std::iter::once("Start".to_owned())
        .chain((1..=30).map(|at| format!("N{at}")))
        .collect();
    let fan: String = (0..30).map(|at| format!("\n  N0 --> L{at}")).collect();
    let source = format!("flowchart TD\n  {}{fan}", chain.join(" --> "));
    pipeui_graph::parse(&source).expect("a chart")
}

/// What a frame of drawing a chart leaves: the view's state, its
/// responses, the least height it said, its canvas's top and height, and
/// the width it had.
#[derive(Default)]
struct Drawn {
    state: Value,
    responses: Vec<ViewResponse>,
    said: f32,
    canvas: (f32, f32),
    width: f32,
}

/// A harness drawing `chart` in a `window`, filling a pane of it when
/// `fill`, with navigation when `navigate`.
fn harness(
    chart: Flowchart,
    window: Vec2,
    (fill, navigate): (bool, bool),
) -> Harness<'static, Drawn> {
    ui_harness(Drawn::default(), window, move |ui, drawn: &mut Drawn| {
        let theme = Theme::default();
        let needs = ViewNeeds {
            navigate,
            ..ViewNeeds::default()
        };
        let id = egui::Id::unique("plan");
        let cx = ViewCx {
            theme: &theme,
            host: &crate::tests::FakeHost::brand(),
            id,
            needs: &needs,
            selected: &[],
            empty_hint: "",
            region: None,
            playback: Default::default(),
            linked: None,
            fill,
            alone: fill,
            screen: None,
            kind: None,
        };
        let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
        drawn.width = ui.available_width();
        let top = ui.cursor().top();
        let response = draw(ui, &cx, &chart, &keys, &mut drawn.state);
        drawn.canvas = (top, ui.min_rect().bottom() - top);
        drawn.responses.push(response);
        drawn.said = crate::view::least_height(ui, id).unwrap_or_default();
    })
}

/// The rect of the node `title`.
fn node(harness: &Harness<'static, Drawn>, title: &str) -> egui::Rect {
    harness.get_by_role_and_label(Role::Button, title).rect()
}

/// The size of `chart`'s layout the author's way and turned, at scale 1.
fn sizes(chart: &Flowchart) -> (Vec2, Vec2) {
    let chart = chart.clone();
    let harness = ui_harness(
        (Vec2::ZERO, Vec2::ZERO),
        vec2(400.0, 300.0),
        move |ui, sizes| {
            let theme = Theme::default();
            let laid = laid::laid(ui, &theme, &chart, egui::Id::unique("sizes"));
            *sizes = (size_of(&laid.author), size_of(laid.other(ui, &theme)));
        },
    );
    *harness.state()
}

#[test]
fn a_filling_canvas_turns_at_the_boundary_of_its_width_both_ways() {
    let floor = scale::floor(&Theme::default());
    let (across, _) = sizes(&row(6));
    let room = harness(row(6), vec2(1000.0, 700.0), (true, false))
        .state()
        .width;
    // Whole across while it is no wider than the room and the margin it
    // may run into.
    let wide = across.x * floor + MARGIN - 0.5 + (1000.0 - room);
    let turned = |width: f32| {
        let harness = harness(row(6), vec2(width, 700.0), (true, false));
        node(&harness, "N1").top() > node(&harness, "N0").bottom()
    };
    assert!(!turned(wide + 1.0));
    assert!(turned(wide - 1.0));
}

#[test]
fn every_canvas_asks_for_the_whole_chart_with_no_cap() {
    // Turned in a narrow pane, at full size, and taller than the window:
    // it asks for all of the turned layout, past the window, and hides
    // nothing.
    let (_, down) = sizes(&row(40));
    for fill in [true, false] {
        let harness = harness(row(40), vec2(300.0, 500.0), (fill, false));
        let said = harness.state().said;
        assert!(said > 500.0, "{said}");
        assert!(
            (said - (down.y + 2.0 * MARGIN)).abs() < 1.0,
            "{said} {down:?}"
        );
        assert!(harness.query_by_label(SHOW_ALL).is_none());
    }
    // A small one asks for the least a canvas has.
    let harness = harness(row(2), vec2(300.0, 500.0), (true, false));
    assert_eq!(harness.state().said, MIN_HEIGHT);
}

/// Show all of [`wide`] in a page or a pane of `window`, with or without
/// navigation, and check the chart keeps its top, shows whole in a canvas
/// that follows it, and stays so a frame later.
fn show_all(window: Vec2, (fill, navigate): (bool, bool)) {
    let mut harness = harness(wide(), window, (fill, navigate));
    let top = node(&harness, "Start").top();
    harness.get_by_label(SHOW_ALL).click();
    harness.run_ok();
    if navigate {
        // The controller keeps the view the view asked for.
        let asked = harness
            .state()
            .responses
            .iter()
            .rev()
            .find_map(|response| response.view)
            .expect("a view is asked for");
        save_view(&mut harness.state_mut().state, asked.0, asked.1);
        harness.run_ok();
    }
    let (canvas_top, height) = harness.state().canvas;
    let bottom = canvas_top + height;
    // Its first node's top is where it was at rest.
    let now = node(&harness, "Start").top();
    assert!((now - top).abs() < 0.5, "{top} {now}");
    // Every node is inside the canvas, and the canvas ends a margin under
    // the lowest: as tall as the chart drawn, its margins and its band.
    let rects: Vec<egui::Rect> = wide_names()
        .iter()
        .map(|name| node(&harness, name))
        .collect();
    assert!(
        rects
            .iter()
            .all(|rect| rect.top() >= canvas_top && rect.bottom() <= bottom)
    );
    let lowest = rects
        .iter()
        .map(|rect| rect.bottom())
        .fold(f32::MIN, f32::max);
    assert!((bottom - lowest - MARGIN).abs() < 1.0, "{bottom} {lowest}");
    assert!(harness.query_by_label(SHOW_ALL).is_none());
    // Drawn again with nothing changed: the same zoom, the same height.
    let before = (chart_view(&harness.state().state), height);
    harness.run_ok();
    let after = (chart_view(&harness.state().state), harness.state().canvas.1);
    assert_eq!(before, after);
}

#[test]
fn shown_whole_a_chart_keeps_its_top_and_the_canvas_follows_it() {
    let window = vec2(800.0, 300.0);
    for fill in [false, true] {
        for navigate in [false, true] {
            show_all(window, (fill, navigate));
        }
    }
}
