//! A graph outside a panel: drawn from its source, remade when the source
//! changes, and what its nodes open.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use pipeui_core::host::AssetReader;

use super::*;

/// A flowchart whose API node links to a project file.
const LINKED: &str = "flowchart LR\n  api[API] --> db[(DB)]\n  click api \"src/api.ts\"";

/// What a test graph draws, and what it opened.
struct Bench {
    source: String,
    opened: Vec<OpenRequest>,
}

#[test]
fn a_node_s_link_opens_its_file() {
    let bench = Bench {
        source: LINKED.to_owned(),
        opened: Vec::new(),
    };
    let mut harness = crate::tests::themed(
        |ui, bench: &mut Bench| {
            let key = Id::unique("polywright-graph-test");
            let opened = show(ui, key, &bench.source.clone(), Path::new("/p"));
            bench.opened.extend(opened);
        },
        bench,
    );
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "Node API")
        .click();
    harness.run();
    harness.get_by_label("Open").click();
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
    assert!(harness.query_by_label("Node Only").is_some(), "remade");
}

#[test]
fn the_gallery_s_preview_draws_a_graph() {
    let mut harness = crate::tests::themed(|ui, _: &mut ()| preview(ui, LINKED), ());
    harness.run();
    assert!(harness.query_by_label("Node DB").is_some());
    assert_eq!(NoAssets.read("preview", "a.js").ok().flatten(), None);
}

#[test]
fn the_gallery_s_preview_draws_a_tree() {
    let tree = json!({"kind": "tree", "root": "app", "source": {"files": [
        {"path": "src/main.rs"}, {"path": "README.md"}
    ]}});
    let mut harness = crate::tests::themed(move |ui, _: &mut ()| element_preview(ui, &tree), ());
    harness.run();
    for label in ["app", "src", "README.md"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn a_graph_already_being_drawn_waits_a_frame() {
    let key = Id::unique("polywright-graph-busy");
    let mut harness = crate::tests::themed(
        move |ui, opened: &mut Option<usize>| {
            let kept: Kept = ui.data_mut(|data| data.get_temp_mut_or_default::<Kept>(key).clone());
            let _held = kept.try_lock().expect("free");
            *opened = Some(show(ui, key, LINKED, Path::new("/p")).len());
        },
        None,
    );
    harness.run_steps(1);
    assert_eq!(*harness.state(), Some(0));
    assert!(harness.query_by_label("Node API").is_none(), "not drawn");
}

/// One 2×1 frame for surface `s1`.
struct OneFrame(Vec<u8>);

impl FrameHost for OneFrame {
    fn frame(&mut self, surface: &str) -> Option<pipeui_egui::Frame<'_>> {
        let image = pipeui_egui::CpuImage {
            rgba: &self.0,
            stride: 8,
            base: 0,
            damage: &[],
        };
        let frame = pipeui_egui::Frame {
            size: [2, 1],
            version: 1,
            dropped: 0,
            image: pipeui_egui::FrameImage::Cpu(image),
        };
        (surface == "s1").then_some(frame)
    }
}

#[test]
fn the_gallery_s_preview_draws_a_live_live_view() {
    let src = json!({
        "surface": "s1", "panel": "preview", "producer": "game", "profile": "file",
        "width": 2, "height": 1, "scale": 1.0, "format": "rgba8", "generation": 1,
        "status": "live", "title": "Spinner"
    });
    let element = json!({"kind": "live_view", "height": 200, "placeholder": "Press Run"});
    let mut harness = crate::tests::themed(
        move |ui, frames: &mut OneFrame| live_view_preview(ui, &element, &src, frames),
        OneFrame(vec![255; 8]),
    );
    harness.run();
    assert!(harness.query_by_label("Spinner: Live").is_some());
    assert!(
        harness.query_by_label("Press Run").is_none(),
        "the frame shows"
    );
}

/// A panel built to run off the side of a narrow page, with the table's
/// rows to feed it.
fn hostile() -> (Value, Value) {
    let buttons: Vec<Value> = (1..=20)
        .map(|at| json!({"kind": "button", "label": format!("Action {at}")}))
        .collect();
    let labels: Vec<String> = (1..=12).map(|at| format!("Tab number {at}")).collect();
    let pages: Vec<Value> = labels
        .iter()
        .map(|label| json!({"kind": "text", "text": label}))
        .collect();
    let long = "A label long enough to wrap across several lines on a narrow panel";
    let schema = json!({"type": "object", "properties": {
        "watch": {"type": "boolean", "title": format!("{long}: watch")},
        "workers": {"type": "integer", "title": format!("{long}: workers")},
        "region": {"enum": ["us", "eu"], "title": format!("{long}: region")}
    }});
    let doc = json!({"pipeui": 1, "id": "preview", "title": "Preview",
        "schemas": {"cfg": schema}, "ui": {
    "kind": "column", "children": [
        {"kind": "row", "children": buttons},
        {"kind": "tabs", "labels": labels, "children": pages},
        {"kind": "table", "id": "wide"},
        {"kind": "form", "id": "f", "schema": "cfg"},
        {"kind": "code", "text": "let wide = 1; ".repeat(36)}
    ]}});
    let row: serde_json::Map<String, Value> = (1..=15)
        .map(|at| {
            (
                format!("column_{at:02}"),
                json!(format!("a long value for {at}")),
            )
        })
        .collect();
    (doc, json!([row]))
}

#[test]
fn a_hostile_panel_fits_a_narrow_page() {
    let (doc, rows) = hostile();
    let mut harness = crate::tests::themed(
        move |ui, _: &mut ()| {
            let rect = eframe::egui::Rect::from_min_size(
                ui.min_rect().min,
                eframe::egui::vec2(360.0, 2000.0),
            );
            ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(rect), |ui| {
                panel_preview(ui, &doc, &[("wide", "value", rows.clone())]);
            });
        },
        (),
    );
    harness.run();
    let edge = harness.get_by_label("Action 1").rect().left() + 360.5;
    // Only the table and the code, which scroll inside themselves, reach
    // past the edge; the tabs scroll inside their strip.
    let past = egui_kittest::kittest::By::new().predicate(move |node| {
        node.bounding_box()
            .is_some_and(|rect| rect.x1 as f32 > edge)
    });
    for node in harness.query_all(past) {
        let node = egui_kittest::kittest::NodeT::accesskit_node(&node);
        let name = node.label().or_else(|| node.value()).unwrap_or_default();
        let inside = name.is_empty()
            || name.contains("wide = 1;")
            || name.starts_with("column_")
            || name.starts_with("a long value")
            || name == "Tabs"
            || name.starts_with("Tab number");
        assert!(inside, "`{name}` reaches past the edge");
    }
    for label in ["Action 20", long_toggle()] {
        let rect = harness.get_by_label(label).rect();
        assert!(rect.right() <= edge, "{label}: {rect:?}");
    }
}

/// The form's switch, named by its long label.
fn long_toggle() -> &'static str {
    "A label long enough to wrap across several lines on a narrow panel: watch"
}
