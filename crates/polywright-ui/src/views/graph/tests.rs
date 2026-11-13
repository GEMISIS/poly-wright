//! A graph outside a panel: drawn from its source, remade when the source
//! changes, what its nodes open, and why a broken one can't be drawn.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;

use super::*;

/// A flowchart whose API node links to a project file, and whose web node
/// links outside the project.
const LINKED: &str = "flowchart LR\n  api[API] --> db[(DB)] --> web[Web]\n  \
                      click api \"./src/api.ts\"\n  click web \"https://example.com\"";

/// What a test graph draws, and what it opened.
struct Bench {
    source: String,
    opened: Vec<OpenRequest>,
}

/// A harness drawing `source`.
fn bench(source: &str) -> egui_kittest::Harness<'static, Bench> {
    let bench = Bench {
        source: source.to_owned(),
        opened: Vec::new(),
    };
    crate::tests::themed(
        |ui, bench: &mut Bench| {
            let key = Id::unique("polywright-graph-test");
            let opened = show(ui, key, &bench.source.clone());
            bench.opened.extend(opened);
        },
        bench,
    )
}

#[test]
fn a_node_s_link_opens_its_file_and_only_a_project_file() {
    let mut harness = bench(LINKED);
    harness.run();
    for unlinked in ["DB", "Web"] {
        harness
            .get_by_role_and_label(Role::Button, unlinked)
            .click();
        harness.run();
    }
    assert!(harness.state().opened.is_empty());
    harness.get_by_role_and_label(Role::Button, "API").click();
    harness.run();
    let opened = &harness.state().opened;
    assert_eq!(opened.len(), 1, "{opened:?}");
    assert_eq!(opened[0].target, "file");
    assert_eq!(
        opened[0].path.as_ref().map(|p| p.as_str()),
        Some("src/api.ts")
    );
    harness.state_mut().source = "flowchart TD\n  only[Only]".to_owned();
    harness.run();
    assert!(harness.query_by_label("Only").is_some(), "remade");
}

#[test]
fn a_broken_source_says_why_it_cant_be_drawn() {
    let mut harness = bench("flowchart LR\n  a -->");
    harness.run();
    let said = harness.query_by_label_contains("This diagram can't be drawn");
    assert!(said.is_some());
    assert!(harness.state().opened.is_empty());
}

#[test]
fn the_gallery_s_preview_draws_a_graph() {
    let mut harness = crate::tests::themed(|ui, _: &mut ()| preview(ui, LINKED), ());
    harness.run();
    assert!(harness.query_by_label("DB").is_some());
}

#[test]
fn a_chart_too_big_for_its_canvas_keeps_where_it_was_moved_to() {
    // Too wide either way: a long chain across, and a fan of twenty that
    // is as wide turned.
    let nodes: Vec<String> = (0..14).map(|at| format!("N{at}")).collect();
    let fan: String = (0..20).map(|at| format!("\n  N0 --> L{at}")).collect();
    let source = format!("flowchart LR\n  {}{fan}", nodes.join(" --> "));
    let chart = pipeui_graph::parse(&source).unwrap();
    let mut harness = crate::tests::themed(
        move |ui, _: &mut ()| {
            show_chart(ui, Id::unique("polywright-moved-test"), &chart);
        },
        (),
    );
    harness.run();
    assert!(harness.query_by_label(flow::BACK).is_none());
    let from = harness
        .get_by_role_and_label(Role::Button, "N0")
        .rect()
        .center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run();
    // Diagonally: it is moved on whichever axis it overflows, laid out
    // either way.
    for step in [-80.0, -160.0] {
        harness.hover_at(from + eframe::egui::vec2(step, step));
        harness.run();
    }
    harness.drop_at(from + eframe::egui::vec2(-160.0, -160.0));
    harness.run();
    // Moved, and still moved on the frames after.
    assert!(harness.query_by_label(flow::BACK).is_some());
    harness.run();
    assert!(harness.query_by_label(flow::BACK).is_some());
}

#[test]
fn a_chart_reports_the_node_clicked() {
    let chart = pipeui_graph::parse("flowchart LR\n  a[Alpha] --> b[Beta]").unwrap();
    let mut harness = crate::tests::themed(
        move |ui, clicked: &mut Option<String>| {
            let key = Id::unique("polywright-chart-test");
            if let Some(id) = show_chart(ui, key, &chart) {
                *clicked = Some(id);
            }
        },
        None,
    );
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Beta").click();
    harness.run();
    assert_eq!(harness.state().as_deref(), Some("b"));
}
