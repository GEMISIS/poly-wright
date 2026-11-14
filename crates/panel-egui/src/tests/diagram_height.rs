//! A diagram in the top pane of a split over tabs weighs the height of its
//! pane as well as its width (#359): of its author's layout and the turned
//! one it draws the one that shows the whole chart largest in its pane's
//! share of the first screen, so the tabs under it stay on that screen
//! whenever the chart can fit. A chart too big for its pane either way
//! takes the height it needs, whole, the tabs following below it and the
//! page scrolling to them.

use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;

use crate::cutoff::cut_off;

/// The windows the owner looks at panels in.
const WINDOWS: [egui::Vec2; 2] = [egui::vec2(1280.0, 800.0), egui::vec2(900.0, 580.0)];

/// A chain of `steps` steps, `Step 1` to `Step {steps}`, laid out `way`
/// (`TD` or `LR`).
fn chain(steps: usize, way: &str) -> String {
    let nodes: Vec<String> = (1..=steps).map(|at| format!("s{at}[Step {at}]")).collect();
    format!("flowchart {way}\n  {}", nodes.join(" --> "))
}

/// A note holding `chart`, with the brand assets beside it.
fn host(chart: &str) -> FakeHost {
    let mut host = FakeHost::brand();
    let note = item("note", "map", json!({"title": "Map", "body": chart}));
    host.items.insert(note.key.clone(), note);
    host
}

/// A panel with the diagram in the top pane of a vertical split at
/// `ratio`, over tabs holding a list of brand assets.
fn over_tabs(ratio: f32) -> String {
    format!(
        "panel_id: map\ntitle: \"Map\"\nlayout: {{ split: {{ direction: vertical, ratio: {ratio}, \
         a: flow, b: {{ tabs: [{{ title: Assets, content: list }}, {{ title: Notes, content: \
         list }}] }} }} }}\ncomponents:\n  - slot: flow\n    component: view.diagram\n    bind: \
         {{ field: [note/map, /body] }}\n    controllers: [ctl.navigate]\n  - slot: list\n    \
         component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: \
         [title, type] }}\n"
    )
}

/// The rect of the node titled `title`.
fn node(harness: &egui_kittest::Harness<'static, Bench>, title: &str) -> egui::Rect {
    harness.get_by_role_and_label(Role::Button, title).rect()
}

/// The rect of the tab titled `title`.
fn tab(harness: &egui_kittest::Harness<'static, Bench>, title: &str) -> egui::Rect {
    harness.get_by_role_and_label(Role::Tab, title).rect()
}

#[test]
fn a_top_down_chain_over_tabs_in_a_wide_short_pane_is_turned_and_the_tabs_stay_on_the_first_screen()
{
    // Each chain is taller than its pane's share top-down, and fits it
    // whole across, at full size or close to it.
    for (size, steps) in [(WINDOWS[0], 8), (WINDOWS[1], 6)] {
        let chart = chain(steps, "TD");
        let harness = panel_harness(view_of(&over_tabs(0.6), None), host(&chart), size);
        let (first, next) = (node(&harness, "Step 1"), node(&harness, "Step 2"));
        assert!(next.left() > first.right(), "{size:?}: {first:?} {next:?}");
        assert!((first.center().y - next.center().y).abs() < 1.0);
        let last = node(&harness, &format!("Step {steps}"));
        assert!(last.right() <= size.x, "{size:?}: {last:?}");
        let strip = tab(&harness, "Assets");
        assert!(strip.bottom() <= size.y, "{size:?}: {strip:?}");
        assert_eq!(cut_off(&harness.ctx), Vec::new(), "{size:?}");
    }
}

#[test]
fn a_chain_that_fits_its_share_whole_at_full_size_keeps_its_author_s_way() {
    // Six steps top-down fit the share a 1280 x 800 window gives the top
    // pane: both ways show it at full size, and the author's is kept.
    let harness = panel_harness(
        view_of(&over_tabs(0.6), None),
        host(&chain(6, "TD")),
        WINDOWS[0],
    );
    let (first, next) = (node(&harness, "Step 1"), node(&harness, "Step 2"));
    assert!(next.top() > first.bottom(), "{first:?} {next:?}");
    assert!(tab(&harness, "Assets").bottom() <= WINDOWS[0].y);
}

#[test]
fn a_left_to_right_chain_over_tabs_in_a_narrow_window_is_turned_when_it_fits_its_share() {
    // Too wide across a 600-point window at a readable size, and short
    // enough top-down for the share: turned, whole, the tabs on screen.
    let size = egui::vec2(600.0, 900.0);
    let harness = panel_harness(view_of(&over_tabs(0.6), None), host(&chain(5, "LR")), size);
    let (first, next) = (node(&harness, "Step 1"), node(&harness, "Step 2"));
    assert!(next.top() > first.bottom(), "{first:?} {next:?}");
    assert!(tab(&harness, "Assets").bottom() <= size.y);
    assert_eq!(cut_off(&harness.ctx), Vec::new());
}

#[test]
fn the_same_sizes_give_the_same_layout_frame_after_frame() {
    // Drawn again and again with nothing changed, the chart stays where it
    // is, the layout settled from the first frames on.
    for (size, steps) in [(WINDOWS[0], 8), (WINDOWS[1], 6), (WINDOWS[1], 40)] {
        let chart = chain(steps, "TD");
        let mut harness = panel_harness(view_of(&over_tabs(0.6), None), host(&chart), size);
        let at = |harness: &egui_kittest::Harness<'static, Bench>| {
            (node(harness, "Step 1"), node(harness, "Step 2"))
        };
        let first = at(&harness);
        for _ in 0..10 {
            harness.step();
            assert_eq!(at(&harness), first, "{size:?} {steps}");
            assert!(crate::cutoff::settled(&harness.ctx), "{size:?} {steps}");
        }
    }
}

#[test]
fn a_chart_too_big_for_its_pane_either_way_grows_it_and_the_tabs_follow_below() {
    // Forty steps: too wide for the window turned, and many windows tall
    // its author's way. It keeps its author's way, whole, at a readable
    // size, and the tabs come under its last step.
    for size in WINDOWS {
        let harness = panel_harness(view_of(&over_tabs(0.6), None), host(&chain(40, "TD")), size);
        let (first, next) = (node(&harness, "Step 1"), node(&harness, "Step 2"));
        assert!(next.top() > first.bottom(), "{size:?}: {first:?} {next:?}");
        let last = node(&harness, "Step 40");
        assert!(last.bottom() > size.y, "{size:?}: {last:?}");
        let strip = tab(&harness, "Assets");
        assert!(strip.top() > last.bottom(), "{size:?}: {strip:?} {last:?}");
        assert_eq!(cut_off(&harness.ctx), Vec::new(), "{size:?}");
    }
}

/// A panel with a list beside the diagram, in the top pane of a vertical
/// split at 0.6 over tabs: a split inside a split.
fn nested() -> String {
    over_tabs(0.6).replace(
        "a: flow,",
        "a: { split: { direction: horizontal, ratio: 0.3, a: assets, b: flow } },",
    ) + "  - slot: assets\n    component: view.table\n    bind: { items: [brand_asset] }\n    \
         props: { columns: [title] }\n"
}

/// Whether the chain's second step is drawn beside its first.
fn across(harness: &egui_kittest::Harness<'static, Bench>) -> bool {
    node(harness, "Step 2").left() > node(harness, "Step 1").right()
}

#[test]
fn a_diagram_in_a_split_inside_a_split_chooses_its_way_from_the_share_not_its_last_height() {
    // #369 review: the inner split took its room from the outer pane's
    // height, which follows what the diagram needed last frame. Drawn first
    // with a chart forty steps tall and then given seven, it chooses as one
    // drawn fresh with seven, and keeps that choice frame after frame.
    let wide = egui::vec2(1600.0, 800.0);
    for size in [WINDOWS[0], WINDOWS[1], wide] {
        let fresh = panel_harness(view_of(&nested(), None), host(&chain(7, "TD")), size);
        let mut tall = panel_harness(view_of(&nested(), None), host(&chain(40, "TD")), size);
        for _ in 0..10 {
            tall.step();
        }
        let short = item(
            "note",
            "map",
            json!({"title": "Map", "body": chain(7, "TD")}),
        );
        let state = tall.state_mut();
        state.host.items.insert(short.key.clone(), short);
        state.view.refresh();
        tall.run_ok();
        let chosen = across(&fresh);
        assert_eq!(across(&tall), chosen, "{size:?}");
        for frame in 2..=20 {
            tall.step();
            assert_eq!(across(&tall), chosen, "{size:?} frame {frame}");
        }
    }
    // In a wide window the chain is turned: its share is short.
    let fresh = panel_harness(view_of(&nested(), None), host(&chain(7, "TD")), wide);
    assert!(across(&fresh));
}

/// The diagram view, noting the share of the first screen each frame
/// tells it.
struct Told(std::sync::Arc<std::sync::Mutex<Vec<Option<f32>>>>);

impl crate::view::ViewComponent for Told {
    fn id(&self) -> &'static str {
        "view.diagram"
    }

    fn render(
        &self,
        ui: &mut egui::Ui,
        cx: &crate::view::ViewCx<'_>,
        slice: &panel_spec::slice::ModelSlice,
        props: &crate::view::Props<'_>,
        state: &mut crate::view::ComponentState,
    ) -> crate::view::ViewResponse {
        self.0.lock().unwrap().push(cx.screen);
        crate::views::Diagram.render(ui, cx, slice, props, state)
    }
}

#[test]
fn a_split_or_grid_given_no_share_passes_none_on() {
    // In a room with no end there is no first screen: a split inside a
    // split, and a grid inside a split, tell the diagram in them no share,
    // so it chooses from width alone, never from a pane sized last frame.
    let grid = over_tabs(0.6).replace(
        "a: flow,",
        "a: { grid: { rows: 1, cols: 2, cells: [assets, flow] } },",
    ) + "  - slot: assets\n    component: view.table\n    bind: { items: [brand_asset] }\n    \
         props: { columns: [title] }\n";
    for yaml in [nested(), grid] {
        let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut registry = crate::registry::Registry::builtin();
        registry.add_view(Box::new(Told(std::sync::Arc::clone(&told))));
        let mut view = view_with(&yaml, None, registry);
        view.draw_whole(Some(f32::INFINITY));
        let mut harness = panel_harness(view, host(&chain(7, "TD")), WINDOWS[0]);
        for _ in 0..5 {
            harness.step();
        }
        let told = told.lock().unwrap();
        assert!(!told.is_empty());
        assert!(told.iter().all(Option::is_none), "{yaml}: {told:?}");
    }
}

#[test]
fn drawn_whole_a_panel_lays_out_as_in_its_window_and_shows_what_lies_below() {
    // Laid out for an 800-point window and drawn whole in a page four
    // windows tall: everything is where the scrolled panel has it, and the
    // part below the first screen is drawn too, the tabs under the chart.
    let chart = chain(40, "TD");
    let scrolled = panel_harness(view_of(&over_tabs(0.6), None), host(&chart), WINDOWS[0]);
    let mut view = view_of(&over_tabs(0.6), None);
    view.draw_whole(Some(WINDOWS[0].y));
    let page = egui::vec2(WINDOWS[0].x, 4.0 * WINDOWS[0].y);
    let whole = panel_harness(view, host(&chart), page);
    for title in ["Step 1", "Step 2", "Step 40"] {
        assert_eq!(node(&whole, title), node(&scrolled, title), "{title}");
    }
    assert_eq!(tab(&whole, "Assets"), tab(&scrolled, "Assets"));
    let drawn = whole.state().view.drawn_height();
    assert!(drawn > tab(&whole, "Assets").bottom(), "{drawn}");
    assert!((drawn - scrolled.state().view.drawn_height()).abs() < 0.5);
    assert_eq!(cut_off(&whole.ctx), Vec::new());
}
