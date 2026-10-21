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
