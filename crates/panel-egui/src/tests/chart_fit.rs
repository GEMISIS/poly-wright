//! A diagram whose chart opens with part of it out of view is measured
//! like every other cut ([`crate::cutoff::cut_off`]): how much of its width
//! doesn't show, and what the writer can do. It blocks while the whole
//! panel's width would show it, and is accepted as it is when not even
//! that would. A chart the user moved is not cut.

use super::*;
use egui_kittest::kittest::Queryable;

use crate::cutoff::{Cut, cut_off};

/// The windows the owner looks at panels in.
const WINDOWS: [egui::Vec2; 2] = [egui::vec2(1280.0, 800.0), egui::vec2(900.0, 580.0)];

/// A chart top-down from a root to `leaves` leaves and down a chain of as
/// many steps, each with a name long enough to take a card's room: as wide
/// as its leaves laid out its author's way, and as its chain turned, so
/// turning it shows no more of it. It has `2 * leaves + 1` nodes.
fn fan(leaves: usize) -> String {
    let fan: String = (0..leaves)
        .map(|at| format!("\n  root[Code map] --> m{at}[Module number {at}]"))
        .collect();
    let chain: String = (0..leaves)
        .map(|at| match at {
            0 => "\n  root --> s0[Step number 0]".to_owned(),
            at => format!(
                "\n  s{}[Step number {}] --> s{at}[Step number {at}]",
                at - 1,
                at - 1
            ),
        })
        .collect();
    format!("flowchart TD{fan}{chain}")
}

/// A note holding `chart`.
fn host(chart: &str) -> FakeHost {
    let mut host = FakeHost::brand();
    let note = item("note", "map", json!({"title": "Code map", "body": chart}));
    host.items.insert(note.key.clone(), note);
    host
}

/// A panel with the diagram taking `ratio` of its width beside a list of
/// brand assets.
fn beside(ratio: f32) -> String {
    format!(
        "panel_id: arch\ntitle: \"Architecture\"\nlayout: {{ split: {{ direction: horizontal, \
         ratio: {ratio}, a: flow, b: list }} }}\ncomponents:\n  - slot: flow\n    component: \
         view.diagram\n    bind: {{ field: [note/map, /body] }}\n  - slot: list\n    component: \
         view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title, type] }}\n"
    )
}

/// The same panel with the diagram in its own full-width row, the list
/// under it.
fn own_row() -> String {
    beside(0.5).replace("direction: horizontal", "direction: vertical")
}

/// The panel `yaml` with its layout inside a tab (its only one).
fn in_tab(yaml: &str) -> String {
    let (head, rest) = yaml.split_once("layout: ").unwrap();
    let (layout, tail) = rest.split_once("\ncomponents:").unwrap();
    format!("{head}layout: {{ tabs: [{{ title: Map, content: {layout} }}] }}\ncomponents:{tail}")
}

/// What the last frame of `yaml`, saved as `saved`, cut off with `chart`
/// in a window of `size`.
fn cuts(yaml: &str, saved: Option<ViewState>, chart: &str, size: egui::Vec2) -> Vec<Cut> {
    let harness = panel_harness(view_of(yaml, saved), host(chart), size);
    cut_off(&harness.ctx)
}

#[test]
fn a_wide_chart_in_a_narrow_pane_is_cut_and_says_by_how_much() {
    let found = cuts(&beside(0.62), None, &fan(5), WINDOWS[1]);
    assert_eq!(found.len(), 1, "{found:?}");
    let cut = &found[0];
    assert_eq!(
        (cut.panel.as_str(), cut.component.as_str()),
        ("arch", "flow")
    );
    assert_eq!(cut.part.as_deref(), Some(crate::views::flow::CHART));
    assert!(cut.blocks, "{}", cut.words());
    assert!(cut.by > 1.0, "{}", cut.by);
    let words = cut.words();
    assert!(
        words.starts_with("The chart in ") && words.contains("% of its width doesn't show across"),
        "{words}"
    );
    assert!(words.contains("of its 11 nodes out of view"), "{words}");
    assert!(words.contains("its pane gives it"), "{words}");
    let fix = cut.fix.as_deref().expect("what to do");
    assert!(fix.contains("its own full-width row"), "{fix}");
}

#[test]
fn the_same_chart_in_its_own_row_is_whole() {
    for size in WINDOWS {
        assert_eq!(
            cuts(&own_row(), None, &fan(5), size),
            Vec::new(),
            "{size:?}"
        );
    }
}

#[test]
fn a_chart_cut_beside_a_list_is_whole_in_its_own_row_whenever_it_blocks() {
    // What a blocking cut asks for always works: the measure's "the whole
    // panel would show it" is the width a full-width row gives. Every
    // window width from 600 to 1300 points, 4 points apart, crosses the
    // edge of the panel's width for some of these charts.
    // In a tab too: its content is laid out at the panel's width.
    for wrap in [|yaml: String| yaml, |yaml: String| in_tab(&yaml)] {
        let mut blocked = 0;
        for width in (600..=1300).step_by(4) {
            let size = egui::vec2(width as f32, 600.0);
            for leaves in [3, 4, 5, 6, 7] {
                let chart = fan(leaves);
                let blocking = cuts(&wrap(beside(0.62)), None, &chart, size)
                    .iter()
                    .any(|cut| cut.blocks);
                if blocking {
                    blocked += 1;
                    assert_eq!(
                        cuts(&wrap(own_row()), None, &chart, size),
                        Vec::new(),
                        "{leaves} leaves at {size:?}"
                    );
                }
            }
        }
        assert!(blocked > 50, "{blocked}");
    }
}

#[test]
fn a_diagram_beside_a_list_with_width_to_spare_takes_what_its_chart_needs() {
    // Its share alone (30%) is far less than its chart needs; the list
    // beside it has width to spare, and gives it.
    let harness = panel_harness(view_of(&beside(0.3), None), host(&fan(5)), WINDOWS[0]);
    assert_eq!(cut_off(&harness.ctx), Vec::new());
    // The list keeps its columns.
    for column in ["Title", "Type"] {
        harness.get_by_label(column);
    }
}

#[test]
fn where_both_need_more_than_there_is_each_keeps_its_share_and_the_cut_blocks() {
    // A table of every column beside the chart in a small window: neither
    // has width to spare.
    let wide = beside(0.5).replace(
        "columns: [title, type]",
        "columns: [title, type, rights_notes, tags, weight]",
    );
    let found = cuts(&wide, None, &fan(3), egui::vec2(700.0, 600.0));
    let chart: Vec<&Cut> = found
        .iter()
        .filter(|cut| cut.part.as_deref() == Some(crate::views::flow::CHART))
        .collect();
    assert_eq!(chart.len(), 1, "{found:?}");
    assert!(chart[0].blocks, "{}", chart[0].words());
    // About half the panel, less the gap: its share.
    let words = chart[0].words();
    let (_, gives) = words.split_once("its pane gives it ").unwrap();
    let gives: f32 = gives.trim_end_matches('.').parse().unwrap();
    assert!((250.0..=340.0).contains(&gives), "{words}");
}

#[test]
fn a_diagram_s_need_settles_within_the_frames_a_look_draws() {
    // The width it says depends on its chart alone, so the split sizes once
    // and stays (the camera gives a layout 24 frames to settle).
    for (yaml, size) in [
        (beside(0.3), WINDOWS[0]),
        (beside(0.62), WINDOWS[1]),
        (own_row(), WINDOWS[1]),
    ] {
        let mut harness = Harness::builder()
            .with_size(size)
            .with_max_steps(24)
            .build_ui_state(
                |ui, bench: &mut Bench| {
                    bench.view.show(ui, &bench.host);
                },
                Bench {
                    view: view_of(&yaml, None),
                    host: host(&fan(5)),
                    frames: Vec::new(),
                },
            );
        assert!(harness.run_ok().is_some(), "{yaml} at {size:?}");
        assert!(crate::cutoff::settled(&harness.ctx));
    }
}

#[test]
fn a_saved_pan_the_clamp_brings_to_nothing_is_at_rest_and_measured() {
    // A pan up and down on a chart its canvas is as tall as: drawn at rest,
    // cut, with no "Back", so measured.
    let mut saved = ViewState::default();
    saved
        .components
        .insert("flow".to_owned(), json!({"pan": [0.0, -40.0], "zoom": 1.0}));
    let found = cuts(&beside(0.62), Some(saved), &fan(5), WINDOWS[1]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].blocks);
}

#[test]
fn a_moved_chart_is_not_cut() {
    let mut saved = ViewState::default();
    saved
        .components
        .insert("flow".to_owned(), json!({"pan": [-40.0, 0.0], "zoom": 1.0}));
    assert_eq!(
        cuts(&beside(0.62), Some(saved), &fan(5), WINDOWS[1]),
        Vec::new()
    );
}

#[test]
fn a_chart_wider_than_the_whole_panel_is_accepted_as_it_is() {
    let found = cuts(&beside(0.62), None, &fan(40), WINDOWS[1]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(!found[0].blocks);
    assert_eq!(found[0].fix, None);
    let words = found[0].words();
    assert!(words.contains("more than the whole panel's"), "{words}");
    assert!(words.contains("it is accepted as it is"), "{words}");
    // In its own row it is still too wide, and still accepted.
    let alone = cuts(&own_row(), None, &fan(40), WINDOWS[1]);
    assert!(alone.iter().all(|cut| !cut.blocks), "{alone:?}");
}
