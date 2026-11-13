//! Drawing a flowchart in its canvas: one scale for everything, a floor
//! under it, the canvas taking the room it is given, and moving what does
//! not fit.

use egui::{Role, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pipeui_graph::{Node, Shape};
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, ui_harness, view_harness};
use crate::view::ViewNeeds;
use crate::views::diagram::Diagram;

/// A chart of `count` nodes in a row, `N0` to `N{count - 1}`.
fn row(count: usize) -> String {
    let nodes: Vec<String> = (0..count).map(|at| format!("N{at}")).collect();
    format!("flowchart LR\n  {}", nodes.join(" --> "))
}

/// A chart of `count` nodes in a column.
fn column(count: usize) -> String {
    row(count).replacen("LR", "TD", 1)
}

/// A bench drawing the Mermaid `source`.
fn bench(source: &str) -> ViewBench {
    ViewBench::new(panel_spec::slice::ModelSlice::Value {
        value: json!(source),
    })
}

/// The theme's floor.
fn floor() -> f32 {
    scale::floor(&Theme::default())
}

/// The rect of the node titled `title`.
fn node(harness: &Harness<'static, ViewBench>, title: &str) -> egui::Rect {
    harness.get_by_role_and_label(Role::Button, title).rect()
}

/// Drag from the middle of the node `title` by `by`, and let it settle.
fn drag(harness: &mut Harness<'static, ViewBench>, title: &str, by: Vec2) {
    let from = node(harness, title).center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    harness.hover_at(from + by / 2.0);
    harness.run_ok();
    harness.hover_at(from + by);
    harness.run_ok();
    harness.drop_at(from + by);
    harness.run_ok();
}

/// Turn the wheel by `delta` over the pointer.
fn wheel(harness: &mut Harness<'static, ViewBench>, delta: Vec2) {
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
}

/// Where the pan in a bench's state is.
fn panned(harness: &Harness<'static, ViewBench>) -> [f64; 2] {
    let pan = &harness.state().state["pan"];
    [
        pan[0].as_f64().unwrap_or(0.0),
        pan[1].as_f64().unwrap_or(0.0),
    ]
}

#[test]
fn a_chart_that_fits_is_shown_whole_centred_and_not_scaled_up() {
    let harness = view_harness(
        Diagram,
        bench("flowchart TD\nA[First] --> B[Second]"),
        vec2(800.0, 600.0),
    );
    let first = node(&harness, "First");
    assert!((first.width() - NODE.0).abs() < 1.0, "{first:?}");
    assert!((first.center().x - 400.0).abs() < 20.0, "{first:?}");
}

#[test]
fn a_chart_never_shrinks_past_the_floor_and_starts_at_its_top_left() {
    let harness = view_harness(Diagram, bench(&row(14)), vec2(800.0, 600.0));
    let first = node(&harness, "N0");
    assert!(first.width() >= NODE.0 * floor() - 0.5, "{first:?}");
    assert!(first.left() < 40.0, "{first:?}");
    // A tall one starts at the top, centred across.
    let mut tall = bench(&column(14));
    tall.fill = true;
    let harness = view_harness(Diagram, tall, vec2(800.0, 400.0));
    let first = node(&harness, "N0");
    assert!(first.top() < 40.0, "{first:?}");
    assert!((first.center().x - 400.0).abs() < 20.0, "{first:?}");
    // The rest is out of view, to be moved to.
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "N13")
            .is_none()
    );
    assert!(harness.query_by_label(FIT).is_none());
}

#[test]
fn a_chart_moves_by_dragging_without_a_controller_and_fit_brings_it_back() {
    let mut harness = view_harness(Diagram, bench(&row(14)), vec2(800.0, 600.0));
    drag(&mut harness, "N0", vec2(-300.0, 0.0));
    let [x, y] = panned(&harness);
    assert!(x < -100.0 && y == 0.0, "{x} {y}");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "N0")
            .is_none()
    );
    harness.get_by_label(FIT).click();
    harness.run_ok();
    assert_eq!(panned(&harness), [0.0, 0.0]);
    assert!(harness.query_by_label(FIT).is_none());
    node(&harness, "N0");
}

#[test]
fn a_chart_cannot_be_dragged_out_of_its_canvas() {
    let mut harness = view_harness(Diagram, bench(&row(14)), vec2(800.0, 600.0));
    // Right of its start there is nothing; it stays.
    drag(&mut harness, "N0", vec2(100.0, 0.0));
    assert_eq!(panned(&harness)[0], 0.0);
    // Far past its end it stops with the last node in view.
    let at = egui::pos2(700.0, 60.0);
    for _ in 0..8 {
        harness.hover_at(at);
        harness.drag_at(at);
        harness.run_ok();
        harness.hover_at(at + vec2(-600.0, 0.0));
        harness.run_ok();
        harness.drop_at(at + vec2(-600.0, 0.0));
        harness.run_ok();
    }
    let last = node(&harness, "N13");
    assert!(last.right() <= 800.0, "{last:?}");
}

#[test]
fn scrolling_moves_a_chart_that_overflows_and_leaves_one_that_fits() {
    let mut harness = view_harness(Diagram, bench(&row(14)), vec2(800.0, 600.0));
    let at = node(&harness, "N0").center();
    harness.hover_at(at);
    harness.run_ok();
    wheel(&mut harness, vec2(-80.0, 0.0));
    harness.run_ok();
    assert!(panned(&harness)[0] < -20.0, "{:?}", panned(&harness));
    // Scrolling back past its start goes no further than its start.
    let at = node(&harness, "N1").center();
    harness.hover_at(at);
    wheel(&mut harness, vec2(900.0, 0.0));
    harness.run_ok();
    assert_eq!(panned(&harness)[0], 0.0);

    let mut fits = view_harness(
        Diagram,
        bench("flowchart TD\nA[First] --> B[Second]"),
        vec2(800.0, 600.0),
    );
    let at = node(&fits, "First").center();
    fits.hover_at(at);
    wheel(&mut fits, vec2(0.0, -80.0));
    fits.run_ok();
    assert!(fits.state().state.is_null());
}

#[test]
fn a_controller_gets_the_pan_and_the_fit_instead_of_the_state() {
    let mut moved = bench(&row(14));
    moved.needs = ViewNeeds {
        navigate: true,
        ..ViewNeeds::default()
    };
    moved.state = json!({"pan": [-300.0, 0.0], "zoom": 1.0});
    let mut harness = view_harness(Diagram, moved, vec2(800.0, 600.0));
    drag(&mut harness, "N3", vec2(-40.0, 0.0));
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|response| response.pan.is_some())
    );
    // The view left the state to the controller.
    assert_eq!(harness.state().state["pan"], json!([-300.0, 0.0]));
    harness.get_by_label(FIT).click();
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|response| response.fit)
    );
}

#[test]
fn a_pinch_zooms_about_the_pointer_within_its_bounds() {
    let mut zoomed = bench(&row(14));
    zoomed.needs = ViewNeeds {
        navigate: true,
        ..ViewNeeds::default()
    };
    let mut harness = view_harness(Diagram, zoomed, vec2(800.0, 600.0));
    let at = node(&harness, "N1").center();
    harness.hover_at(at);
    harness.run_ok();
    harness.event(egui::Event::Zoom(1.5));
    harness.run_ok();
    let factor = harness
        .state()
        .responses
        .iter()
        .find_map(|response| response.zoom)
        .expect("a zoom is reported");
    assert!((factor - 1.5).abs() < 1e-3, "{factor}");
    // The pan moves with it, to keep what is under the pointer there.
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|response| response.pan.is_some())
    );
    // Past the bound it is the bound's factor that is asked for.
    let mut far = bench(&row(14));
    far.needs.navigate = true;
    far.state = json!({"zoom": 3.9});
    let mut harness = view_harness(Diagram, far, vec2(800.0, 600.0));
    let at = node(&harness, "N0").center();
    harness.hover_at(at);
    harness.run_ok();
    harness.event(egui::Event::Zoom(2.0));
    harness.run_ok();
    let factor = harness
        .state()
        .responses
        .iter()
        .find_map(|response| response.zoom)
        .expect("a zoom is reported");
    assert!((3.9 * factor - ZOOM.1).abs() < 1e-2, "{factor}");
}

#[test]
fn zooming_out_stops_where_the_whole_chart_shows() {
    let mut out = bench(&row(14));
    out.needs.navigate = true;
    let mut harness = view_harness(Diagram, out, vec2(800.0, 600.0));
    let at = node(&harness, "N1").center();
    harness.hover_at(at);
    harness.run_ok();
    harness.event(egui::Event::Zoom(0.05));
    harness.run_ok();
    let factor = harness
        .state()
        .responses
        .iter()
        .find_map(|response| response.zoom)
        .expect("a zoom is reported");
    assert!(factor > ZOOM.0 && factor < 1.0, "{factor}");
    // Drawn at that zoom, the first and the last node are both in view.
    let mut zoomed = bench(&row(14));
    zoomed.state = json!({"zoom": factor});
    let harness = view_harness(Diagram, zoomed, vec2(800.0, 600.0));
    let (first, last) = (node(&harness, "N0"), node(&harness, "N13"));
    assert!(
        first.left() >= 0.0 && last.right() <= 800.0,
        "{first:?} {last:?}"
    );
}

#[test]
fn the_state_is_written_only_by_a_gesture() {
    let stale = json!({"pan": [-9999.0, 40.0], "zoom": 1.0});
    let mut still = bench(&row(14));
    still.state = stale.clone();
    let harness = view_harness(Diagram, still, vec2(800.0, 600.0));
    assert_eq!(harness.state().state, stale);
    let mut navigated = bench(&row(14));
    navigated.needs.navigate = true;
    navigated.state = stale;
    let harness = view_harness(Diagram, navigated, vec2(800.0, 600.0));
    assert!(
        harness
            .state()
            .responses
            .iter()
            .all(|response| response.pan.is_none() && response.zoom.is_none())
    );
}

#[test]
fn a_chart_is_not_moved_on_an_axis_it_fits_and_fit_shows_only_with_something_to_bring_back() {
    let mut small = bench("flowchart TD\nA[First] --> B[Second]");
    small.state = json!({"pan": [50.0, 50.0]});
    let harness = view_harness(Diagram, small, vec2(800.0, 600.0));
    assert!((node(&harness, "First").center().x - 400.0).abs() < 20.0);
    assert!(harness.query_by_label(FIT).is_none());
    // Zoomed out, there is something to bring back.
    let mut zoomed = bench("flowchart TD\nA[First] --> B[Second]");
    zoomed.state = json!({"zoom": 0.5});
    let harness = view_harness(Diagram, zoomed, vec2(800.0, 600.0));
    assert!(harness.query_by_label(FIT).is_some());
    // A chart panned across, then given room: centred, and no "Fit".
    let mut wide = bench(&row(14));
    wide.state = json!({"pan": [-300.0, 0.0]});
    let harness = view_harness(Diagram, wide, vec2(4000.0, 600.0));
    assert!(harness.query_by_label(FIT).is_none());
    assert!(node(&harness, "N0").left() > 100.0);
}

/// What the page's scroll is left with after a wheel turn over a chart
/// that overflows across only: the sum, over the frames, of its scroll.
fn left_for_the_page(delta: Vec2) -> Vec2 {
    let chart = pipeui_graph::parse(&row(14)).expect("a chart");
    let mut harness = ui_harness(
        (serde_json::Value::Null, Vec2::ZERO),
        vec2(800.0, 600.0),
        move |ui, (state, left)| {
            let theme = Theme::default();
            let needs = ViewNeeds::default();
            let cx = ViewCx {
                theme: &theme,
                host: &crate::tests::FakeHost::brand(),
                id: egui::Id::unique("flow"),
                needs: &needs,
                selected: &[],
                empty_hint: "",
                region: None,
                playback: Default::default(),
                linked: None,
                fill: false,
                alone: false,
                kind: None,
            };
            let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
            draw(ui, &cx, &chart, &keys, state);
            *left += ui.input(|input| input.smooth_scroll_delta);
        },
    );
    harness.hover_at(egui::pos2(300.0, 60.0));
    harness.run_ok();
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    harness.run_ok();
    harness.state().1
}

#[test]
fn a_scroll_moving_the_chart_across_leaves_the_down_part_to_the_page() {
    let left = left_for_the_page(vec2(-60.0, -40.0));
    assert!(left.x.abs() < 1e-3, "{left:?}");
    assert!(left.y < -20.0, "{left:?}");
}

/// How tall the canvas of a chart too tall for a 400 point window is on a
/// page of that window with `above` points over it, scrolled `offset`.
fn canvas_took(above: f32, offset: f32) -> f32 {
    let chart = pipeui_graph::parse(&column(30)).expect("a chart");
    let harness = ui_harness(0.0, vec2(800.0, 400.0), move |ui, took| {
        egui::ScrollArea::vertical()
            .vertical_scroll_offset(offset)
            .show(ui, |ui| {
                ui.add_space(above);
                let theme = Theme::default();
                let needs = ViewNeeds::default();
                let cx = ViewCx {
                    theme: &theme,
                    host: &crate::tests::FakeHost::brand(),
                    id: egui::Id::unique("flow"),
                    needs: &needs,
                    selected: &[],
                    empty_hint: "",
                    region: None,
                    playback: Default::default(),
                    linked: None,
                    fill: false,
                    alone: false,
                    kind: None,
                };
                let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
                let top = ui.cursor().top();
                draw(ui, &cx, &chart, &keys, &mut serde_json::Value::Null);
                *took = ui.cursor().top() - top;
            });
    });
    *harness.state()
}

#[test]
fn the_canvas_is_as_tall_wherever_the_page_is_scrolled() {
    let top = canvas_took(0.0, 0.0);
    assert!(top > MIN_HEIGHT, "{top}");
    assert_eq!(canvas_took(0.0, 150.0), top);
    // Below the fold it is as tall as at the top.
    assert_eq!(canvas_took(500.0, 0.0), top);
    assert_eq!(canvas_took(500.0, 300.0), top);
}

#[test]
fn a_tall_chart_in_a_short_pane_is_fitted_by_its_height() {
    let source = "flowchart TD\n  A[One] --> B[Two]\n  B --> C[Three]\n  C --> D[Four]";
    let width = |height: f32| {
        let mut tall = bench(source);
        tall.fill = true;
        let harness = view_harness(Diagram, tall, vec2(900.0, height));
        node(&harness, "One").width()
    };
    let (short, roomy) = (width(300.0), width(900.0));
    assert!((roomy - NODE.0).abs() < 1.0, "{roomy}");
    assert!(short < roomy - 1.0, "{short} {roomy}");
    assert!(short >= NODE.0 * floor() - 0.5, "{short}");
}

#[test]
fn the_canvas_takes_the_room_it_is_given_and_a_small_chart_sits_in_the_middle() {
    let top = |height: f32| {
        let mut small = bench("flowchart TD\nA[First] --> B[Second]");
        small.fill = true;
        let harness = view_harness(Diagram, small, vec2(800.0, height));
        node(&harness, "First").top()
    };
    let (short, roomy) = (top(300.0), top(700.0));
    assert!((roomy - short - 200.0).abs() < 4.0, "{short} {roomy}");
}

#[test]
fn the_canvas_says_the_least_height_it_needs() {
    let chart = |source: &str| {
        let chart = pipeui_graph::parse(source).expect("a chart");
        ui_harness(None, vec2(800.0, 700.0), move |ui, said| {
            let theme = Theme::default();
            let needs = ViewNeeds::default();
            let id = egui::Id::unique("flow");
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
                fill: false,
                alone: false,
                kind: None,
            };
            let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
            draw(ui, &cx, &chart, &keys, &mut serde_json::Value::Null);
            *said = crate::view::least_height(ui, id);
        })
    };
    let small = chart("flowchart TD\nA --> B");
    assert_eq!(*small.state(), Some(MIN_HEIGHT));
    let big = chart(&column(30));
    assert_eq!(*big.state(), Some(LEAST_MAX));
}

#[test]
fn a_canvas_not_alone_is_no_taller_than_what_shows_of_the_page() {
    let mut tall = bench(&column(30));
    tall.fill = false;
    let harness = view_harness(Diagram, tall, vec2(800.0, 400.0));
    let last = harness.query_by_role_and_label(Role::Button, "N29");
    assert!(last.is_none());
    assert!(node(&harness, "N0").bottom() < 400.0);
}

#[test]
fn a_title_cut_only_counts_when_it_fitted_at_full_size() {
    // Cut at a scale though whole at full size: lost.
    assert_eq!(lost(true, || 100.0, (90.0, 120.0, 1.0)), Some(10.0));
    assert_eq!(lost(true, || 100.0, (99.8, 120.0, 1.0)), Some(1.0));
    // Not cut (and then not laid out at full size), or too long for any
    // card: nothing.
    assert_eq!(
        lost(false, || panic!("laid out only when cut"), (1.0, 1.0, 1.0)),
        None
    );
    assert_eq!(lost(true, || 300.0, (100.0, 120.0, 1.0)), None);
}

#[test]
fn a_lost_title_is_reported_against_the_component_that_drew_it() {
    let ctx = egui::Context::default();
    let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
        crate::cutoff::begin(ui, "flows");
        crate::cutoff::enter(ui, "form", "Sign-up");
        report_cut(ui, "N3", None);
        report_cut(ui, "N4", Some(12.0));
        crate::cutoff::leave(ui);
        // Nothing is drawing: nothing is kept, nor after the panel ends.
        report_cut(ui, "N5", Some(12.0));
        crate::cutoff::enter(ui, "form", "Sign-up");
        crate::cutoff::end(ui);
        report_cut(ui, "N6", Some(12.0));
    });
    drawn.textures_delta.clear();
    let cuts = crate::cutoff::cut_off(&ctx);
    assert_eq!(cuts.len(), 1, "{cuts:?}");
    assert_eq!(
        (cuts[0].panel.as_str(), cuts[0].component.as_str()),
        ("flows", "form")
    );
    assert_eq!(
        cuts[0].words(),
        "The title of node `N4` in Sign-up (`form`) is cut off: 12 points of it don't show."
    );
}

#[test]
fn a_chart_zoomed_under_the_floor_reports_nothing_cut() {
    let ctx = egui::Context::default();
    let chart = pipeui_graph::parse(&row(14)).expect("a chart");
    let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
        crate::cutoff::begin(ui, "flows");
        crate::cutoff::enter(ui, "form", "Sign-up");
        let theme = Theme::default();
        let needs = ViewNeeds::default();
        let cx = ViewCx {
            theme: &theme,
            host: &crate::tests::FakeHost::brand(),
            id: egui::Id::unique("flow"),
            needs: &needs,
            selected: &[],
            empty_hint: "",
            region: None,
            playback: Default::default(),
            linked: None,
            fill: false,
            alone: false,
            kind: None,
        };
        let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
        let mut state = json!({"zoom": 0.3});
        draw(ui, &cx, &chart, &keys, &mut state);
    });
    drawn.textures_delta.clear();
    assert_eq!(crate::cutoff::cut_off(&ctx), Vec::new());
}

#[test]
fn a_nodes_text_fits_its_card_at_every_scale() {
    let theme = Theme::default();
    let nodes: Vec<Node> = [
        ("A", None),
        ("Compile the project", Some("with every check on")),
        ("Ship it to everyone", None),
        // Too long for any card: cut at every scale, and not a loss.
        (
            "A title that goes on and on well past the widest card there is",
            None,
        ),
    ]
    .into_iter()
    .map(|(title, sub)| Node {
        id: title.to_owned(),
        label: sub.map_or_else(|| title.to_owned(), |sub| format!("{title}\n{sub}")),
        shape: Shape::Rounded,
        tone: None,
        subgraph: None,
        link: None,
    })
    .collect();
    let harness = ui_harness(
        Vec::new(),
        vec2(600.0, 400.0),
        move |ui, lost: &mut Vec<_>| {
            lost.clear();
            for scale in [1.0, 0.95, 0.9123, 0.777, floor(), 1.37] {
                for node in &nodes {
                    let size = measured(ui, &theme, Measure::Node(node));
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(20.0, 20.0),
                        vec2(size.width, size.height) * scale,
                    );
                    let painter = ui.painter().clone();
                    let by = node_card(ui, &painter, &theme, node, rect, (false, None, scale));
                    lost.push(by);
                }
            }
        },
    );
    assert!(
        harness.state().iter().all(Option::is_none),
        "{:?}",
        harness.state()
    );
}
