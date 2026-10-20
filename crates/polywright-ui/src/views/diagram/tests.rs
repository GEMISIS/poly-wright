//! A diagram driven the way a user and a screen reader drive it: nodes
//! named for what they say, details opened by click and by keyboard,
//! actions handed back, the view panned and zoomed, and a broken source
//! shown calmly.

use eframe::egui::accesskit::Role;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Ui, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::tests::{themed, themed_in};

const SOURCE: &str = r#"flowchart TD
  subgraph app [App]
    web["Web app<br/>react · vite"] -->|REST| api["API<br/>node"]
  end
  api --> db[(Postgres)]
  api -.-> worker[[Worker]]
  click api "src/api.ts" "Serves the API."
  click worker "https://example.com/worker" "Runs jobs."
"#;

/// Every shape, tone, stroke and end, for painting.
const EVERYTHING: &str = r#"flowchart LR
  a[Box] --> b(Rounded) --- c([Stadium]) -.-> d((Circle))
  d -.- e{Decision} ==> f[[Sub]] === g[(Data)] <--> h>Flag]
  h -->|again| h
  classDef warm fill:#f80
  class a warm
  style b stroke:#f00
  style c fill:#fd0
  style d fill:#0a0
  style e stroke:#00f
  style f fill:#a0f
  subgraph outer [Outer]
    subgraph inner [Inner]
      a
    end
  end
  subgraph none [Nothing]
  end
"#;

/// What the diagram under test reads and changes.
struct Bench {
    source: String,
    details: BTreeMap<String, NodeDetail>,
    state: DiagramState,
    actions: Vec<DiagramAction>,
}

fn bench_ui(ui: &mut Ui, bench: &mut Bench) {
    if let Some(action) = show(ui, "test", &bench.source, &bench.details, &mut bench.state) {
        bench.actions.push(action);
    }
}

fn bench(source: &str) -> Bench {
    let details = BTreeMap::from([(
        "web".to_string(),
        NodeDetail {
            text: Some("What people use.".to_string()),
            file: Some("web/src/main.tsx".to_string()),
            panel: Some("frontend".to_string()),
        },
    )]);
    Bench {
        source: source.to_string(),
        details,
        state: DiagramState::default(),
        actions: Vec::new(),
    }
}

fn harness(source: &str) -> Harness<'static, Bench> {
    let mut harness = themed(bench_ui, bench(source));
    harness.run();
    harness
}

/// A point on the canvas's background, clear of every node.
fn background(harness: &Harness<'_, Bench>) -> Pos2 {
    let canvas = harness.get_by_role(Role::Canvas).rect();
    canvas.min + vec2(12.0, 12.0)
}

/// The canvas's zoom, as its controls say it.
fn percent(harness: &Harness<'_, Bench>) -> String {
    harness
        .query_all_by_role(Role::Label)
        .filter_map(|node| node.accesskit_node().value())
        .find(|text| text.ends_with('%'))
        .expect("a zoom percentage")
}

fn click_at(harness: &mut Harness<'_, Bench>, at: Pos2, count: usize) {
    harness.hover_at(at);
    for _ in 0..count {
        for pressed in [true, false] {
            harness.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        harness.step();
    }
    harness.run();
}

#[test]
fn nodes_are_named_for_what_they_say() {
    let harness = harness(SOURCE);
    assert_eq!(
        harness
            .get_by_role(Role::Canvas)
            .accesskit_node()
            .label()
            .as_deref(),
        Some("Diagram, 4 nodes and 3 edges")
    );
    for name in ["Web app, react · vite", "API, node", "Postgres", "Worker"] {
        let node = harness.get_by_label(name);
        assert_eq!(node.accesskit_node().role(), Role::Button, "{name}");
    }
}

#[test]
fn clicking_a_node_opens_its_details_and_hands_back_its_actions() {
    let mut harness = harness(SOURCE);
    harness.get_by_label("Web app, react · vite").click();
    harness.run();
    assert!(harness.query_by_label("What people use.").is_some());
    assert!(harness.query_by_label("web/src/main.tsx").is_some());
    for name in [
        "Open file",
        "Open panel",
        "Ask the Project Agent about this",
    ] {
        harness.get_by_label(name).click();
        harness.run();
    }
    let question = popover::question(&polywright_diagram::parse(SOURCE).unwrap().nodes[0]);
    assert_eq!(
        harness.state().actions,
        [
            DiagramAction::OpenFile("web/src/main.tsx".to_string()),
            DiagramAction::OpenPanel("frontend".to_string()),
            DiagramAction::Ask(question),
        ]
    );
}

#[test]
fn a_click_link_supplies_the_file_and_the_tooltip_the_text() {
    let mut harness = harness(SOURCE);
    harness.get_by_label("API, node").click();
    harness.run();
    assert!(harness.query_by_label("Serves the API.").is_some());
    harness.get_by_label("Open file").click();
    harness.run();
    assert_eq!(
        harness.state().actions,
        [DiagramAction::OpenFile("src/api.ts".to_string())]
    );
    // A URL is no project file: no Open file, but its tooltip still says
    // what the node is.
    harness.key_press(Key::Escape);
    harness.run();
    harness.get_by_label("Worker").click();
    harness.run();
    assert!(harness.query_by_label("Runs jobs.").is_some());
    assert!(harness.query_by_label("Open file").is_none());
    assert!(harness.query_by_label("Open panel").is_none());
}

#[test]
fn details_close_by_button_escape_and_the_background() {
    let mut harness = harness(SOURCE);
    let opened = |harness: &Harness<'_, Bench>| harness.query_by_label("Close details").is_some();
    harness.get_by_label("Postgres").click();
    harness.run();
    assert!(opened(&harness));
    harness.get_by_label("Close details").click();
    harness.run();
    assert!(!opened(&harness));
    harness.get_by_label("Postgres").click();
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!opened(&harness));
    harness.get_by_label("Postgres").click();
    harness.run();
    let at = background(&harness);
    click_at(&mut harness, at, 1);
    assert!(!opened(&harness));
    assert_eq!(harness.state().state.selected, None);
}

#[test]
fn the_keyboard_moves_between_nodes_and_opens_them() {
    let mut harness = harness(SOURCE);
    harness.get_by_label("Web app, react · vite").focus();
    harness.run();
    harness.key_press(Key::Tab);
    harness.run();
    assert!(harness.get_by_label("API, node").is_focused());
    harness.key_press(Key::Enter);
    harness.run();
    assert!(harness.query_by_label("Serves the API.").is_some());
}

#[test]
fn zoom_controls_step_and_fit_brings_it_back() {
    let mut harness = harness(SOURCE);
    let fitted = percent(&harness);
    harness.get_by_label("Zoom in").click();
    harness.run();
    assert_ne!(percent(&harness), fitted);
    assert!(harness.state().state.view.is_some());
    for _ in 0..12 {
        harness.get_by_label("Zoom in").click();
        harness.run();
    }
    assert_eq!(percent(&harness), "300%");
    assert!(
        harness
            .get_by_label("Zoom in")
            .accesskit_node()
            .is_disabled()
    );
    for _ in 0..20 {
        harness.get_by_label("Zoom out").click();
        harness.run();
    }
    assert_eq!(percent(&harness), "20%");
    assert!(
        harness
            .get_by_label("Zoom out")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Fit diagram").click();
    harness.run();
    assert_eq!(percent(&harness), fitted);
    assert_eq!(harness.state().state.view, None);
}

#[test]
fn pinching_zooms_dragging_pans_and_a_double_click_fits() {
    let mut harness = harness(SOURCE);
    let at = background(&harness);
    harness.hover_at(at);
    harness.event(Event::Zoom(2.0));
    harness.run();
    let zoomed = harness.state().state.view.expect("zoomed");
    harness.drag_at(at);
    harness.run();
    harness.hover_at(at + vec2(40.0, 30.0));
    harness.run();
    harness.drop_at(at + vec2(40.0, 30.0));
    harness.run();
    let panned = harness.state().state.view.expect("panned");
    assert_eq!(panned.zoom, zoomed.zoom);
    assert!(
        (panned.pan - zoomed.pan - vec2(40.0, 30.0)).length() < 0.01,
        "{panned:?}"
    );
    // Zooming with the pointer elsewhere changes nothing.
    harness.hover_at(Pos2::new(1.0, 1000.0));
    harness.event(Event::Zoom(2.0));
    harness.run();
    assert_eq!(harness.state().state.view, Some(panned));
}

#[test]
fn a_double_click_on_the_background_fits_again() {
    // The harness takes one event a frame, so frames must be short for two
    // clicks to count as one double click.
    let mut harness = Harness::builder()
        .with_size(vec2(1024.0, 768.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(64)
        .with_context_setup(|ctx| crate::theme::install(ctx, crate::theme::Appearance::Dark))
        .build_ui_state(bench_ui, bench(SOURCE));
    harness.run();
    harness.get_by_label("Zoom in").click();
    harness.run();
    assert!(harness.state().state.view.is_some());
    // Long enough after that click that the next two aren't a triple.
    harness.run_steps(30);
    let at = background(&harness);
    click_at(&mut harness, at, 2);
    assert_eq!(harness.state().state.view, None);
}

#[test]
fn a_node_reached_by_keyboard_off_screen_is_brought_into_view() {
    let mut harness = harness(SOURCE);
    for _ in 0..8 {
        harness.get_by_label("Zoom in").click();
        harness.run();
    }
    let before = harness.state().state.view.expect("zoomed");
    harness.get_by_label("Worker").focus();
    harness.run();
    let after = harness.state().state.view.expect("still zoomed");
    assert_eq!(after.zoom, before.zoom);
    assert_ne!(after.pan, before.pan);
}

#[test]
fn hovering_and_selecting_light_every_shape_in_both_themes() {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let mut harness = themed_in(theme, bench_ui, bench(EVERYTHING));
        harness.run();
        harness.get_by_label("Decision").hover();
        harness.run();
        harness.get_by_label("Flag").click();
        harness.run();
        assert!(harness.query_by_label("Close details").is_some());
        // Zoomed far out and in, the grid keeps its spacing.
        for name in ["Zoom out", "Zoom in"] {
            for _ in 0..12 {
                harness.get_by_label(name).click();
                harness.run();
            }
        }
    }
}

#[test]
fn details_open_beside_a_node_on_whichever_side_has_room() {
    let mut harness = harness("flowchart LR\n  a --> b --> c --> d --> e --> f");
    harness.get_by_role_and_label(Role::Button, "f").click();
    harness.run();
    let node = harness.get_by_role_and_label(Role::Button, "f").rect();
    let close = harness.get_by_label("Close details").rect();
    assert!(close.right() < node.left(), "{close:?} {node:?}");
}

#[test]
fn a_broken_source_says_where_and_shows_it() {
    let mut harness = harness("flowchart TD\n  a --> b\n  b --> c[(Postgres (main))]\n");
    assert!(
        harness
            .query_by_label("This diagram has an error on line 3")
            .is_some()
    );
    harness.get_by_label("Source").click();
    harness.run();
    assert!(harness.query_by_label("  3").is_some());
    assert!(
        harness
            .query_by_label("  b --> c[(Postgres (main))]")
            .is_some()
    );
    assert!(harness.query_by_role(Role::Canvas).is_none());
}

#[test]
fn an_empty_diagram_draws_an_empty_canvas() {
    let harness = harness("flowchart TD");
    assert_eq!(
        harness
            .get_by_role(Role::Canvas)
            .accesskit_node()
            .label()
            .as_deref(),
        Some("Diagram, 0 nodes and 0 edges")
    );
}

#[test]
fn the_layout_is_kept_until_the_source_or_scale_changes() {
    let mut harness = harness(SOURCE);
    harness.get_by_label("Postgres").click();
    harness.run();
    let first = harness.state().state.prepared.clone().expect("prepared");
    harness.run();
    let again = harness.state().state.prepared.clone().expect("prepared");
    assert!(Arc::ptr_eq(&first, &again));
    // A new scale lays out again, keeping what the user chose.
    harness.set_pixels_per_point(2.0);
    harness.run();
    let scaled = harness.state().state.prepared.clone().expect("prepared");
    assert!(!Arc::ptr_eq(&first, &scaled));
    assert!(harness.state().state.selected.is_some());
    // A new source starts over.
    harness.state_mut().source = format!("{SOURCE}  db --> web\n");
    harness.run();
    assert_eq!(harness.state().state.selected, None);
}

#[test]
fn the_preview_selects_a_node_by_its_id() {
    let mut harness = themed(
        |ui: &mut Ui, selected: &mut Option<&'static str>| preview(ui, SOURCE, *selected),
        Some("api"),
    );
    harness.run();
    assert!(harness.query_by_label("Serves the API.").is_some());
    harness
        .get_by_label("Ask the Project Agent about this")
        .click();
    harness.run();
    *harness.state_mut() = None;
    harness.run();
    assert!(harness.query_by_label("Serves the API.").is_some());
    let mut broken = themed(|ui: &mut Ui, _: &mut ()| preview(ui, "nope", Some("a")), ());
    broken.run();
    assert!(
        broken
            .query_by_label("This diagram has an error on line 1")
            .is_some()
    );
}

#[test]
fn the_selected_node_is_named_by_its_mermaid_id() {
    let draw = |source: &'static str| {
        move |ui: &mut Ui, state: &mut DiagramState| {
            show(ui, "d", source, &BTreeMap::new(), state);
        }
    };
    assert_eq!(
        DiagramState::default().selected_node(),
        None,
        "not laid out"
    );
    let mut broken = themed(draw("flowchart LR\n  a -->"), DiagramState::default());
    broken.run();
    broken.state_mut().selected = Some(0);
    assert_eq!(broken.state().selected_node(), None, "it doesn't parse");
    let mut fine = themed(draw(SOURCE), DiagramState::default());
    fine.run();
    assert_eq!(fine.state().selected_node(), None, "nothing selected");
    fine.get_by_label("API, node").click();
    fine.run();
    assert_eq!(fine.state().selected_node().as_deref(), Some("api"));
}
