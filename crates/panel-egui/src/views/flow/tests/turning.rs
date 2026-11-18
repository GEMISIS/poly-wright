//! A chart laid out the other way when that shows more of it, and what
//! says it runs on: its fades' edges and the two buttons in its corner.

use super::*;

/// Whether every node `N0` to `N{count - 1}` shows inside `window`.
fn all_show(harness: &Harness<'static, ViewBench>, count: usize, window: Vec2) -> bool {
    let names: Vec<String> = (0..count).map(|at| format!("N{at}")).collect();
    all_named_show(harness, &names, window)
}

/// Whether every node of `names` shows inside `window`.
fn all_named_show(harness: &Harness<'static, ViewBench>, names: &[String], window: Vec2) -> bool {
    let inside = Rect::from_min_size(egui::Pos2::ZERO, window);
    names.iter().all(|name| {
        harness
            .query_by_role_and_label(Role::Button, name)
            .is_some_and(|node| inside.contains_rect(node.rect()))
    })
}

/// A window tall enough to hold [`wide`]'s chart shown whole.
const TALL: Vec2 = vec2(800.0, 900.0);

/// A bench drawing [`row`]'s chart of `count` alone in its pane.
fn filling(count: usize) -> ViewBench {
    let mut bench = bench(&row(count));
    bench.fill = true;
    bench
}

#[test]
fn a_left_to_right_chart_too_wide_for_a_tall_pane_is_drawn_top_down() {
    let window = vec2(300.0, 700.0);
    let harness = view_harness(Diagram, filling(6), window);
    let (first, last) = (node(&harness, "N0"), node(&harness, "N5"));
    assert!(last.top() > first.bottom(), "{first:?} {last:?}");
    assert!(all_show(&harness, 6, window));
    // Nothing is hidden, nothing was moved: no button.
    assert!(harness.query_by_label(SHOW_ALL).is_none());
    assert!(harness.query_by_label(BACK).is_none());
}

#[test]
fn the_authors_way_is_kept_whenever_it_fits() {
    // The pane holds it across, and would down too: across it stays.
    let window = vec2(900.0, 700.0);
    let harness = view_harness(Diagram, filling(6), window);
    let (first, last) = (node(&harness, "N0"), node(&harness, "N5"));
    assert!((first.center().y - last.center().y).abs() < 1.0);
    assert!(last.left() > first.right());
    assert!(all_show(&harness, 6, window));
}

#[test]
fn a_top_down_chart_taller_than_its_pane_stays_top_down_and_whole() {
    let mut tall = bench(&column(6));
    tall.fill = true;
    let harness = view_harness(Diagram, tall, vec2(900.0, 200.0));
    let (first, last) = (node(&harness, "N0"), node(&harness, "N5"));
    // Height is free: it is not turned, and the canvas holds all of it,
    // past the pane's bottom, the panel scrolling to it.
    assert!(last.top() > first.bottom(), "{first:?} {last:?}");
    assert!(last.bottom() > 200.0, "{last:?}");
    assert!(all_show(&harness, 6, vec2(900.0, 1000.0)));
    assert!(harness.query_by_label(SHOW_ALL).is_none());
}

/// A bench drawing `source` alone in a pane whose share of the first
/// screen is `screen` tall.
fn in_share(source: &str, screen: f32) -> ViewBench {
    let mut bench = pane(source);
    bench.screen = Some(screen);
    bench
}

#[test]
fn a_top_down_chain_in_a_wide_short_share_is_turned_and_in_a_narrow_tall_one_kept() {
    // Eight steps: taller than a short share top-down, and whole
    // across a wide one turned.
    let wide = view_harness(Diagram, in_share(&column(8), 220.0), vec2(1400.0, 220.0));
    let (first, next) = (node(&wide, "N0"), node(&wide, "N1"));
    assert!(next.left() > first.right(), "{first:?} {next:?}");
    assert!(all_show(&wide, 8, vec2(1400.0, 220.0)));
    // In a narrow, tall share it keeps its author's way.
    let tall = view_harness(Diagram, in_share(&column(8), 1100.0), vec2(300.0, 1100.0));
    let (first, next) = (node(&tall, "N0"), node(&tall, "N1"));
    assert!(next.top() > first.bottom(), "{first:?} {next:?}");
    assert!(all_show(&tall, 8, vec2(300.0, 1100.0)));
}

#[test]
fn a_left_to_right_chain_that_fits_across_only_small_is_turned_in_a_tall_share() {
    // Six steps across a 760-point pane show whole only under full size;
    // top-down they show at full size in a tall share: turned. By width
    // alone, outside a pane, the author's way is kept.
    let window = vec2(760.0, 700.0);
    let tall = view_harness(Diagram, in_share(&row(6), 700.0), window);
    let (first, next) = (node(&tall, "N0"), node(&tall, "N1"));
    assert!(next.top() > first.bottom(), "{first:?} {next:?}");
    assert!((first.width() - NODE.0).abs() < 0.5, "{first:?}");
    let flowing = view_harness(Diagram, filling(6), window);
    let (first, next) = (node(&flowing, "N0"), node(&flowing, "N1"));
    assert!(next.left() > first.right(), "{first:?} {next:?}");
    assert!(first.width() < NODE.0, "{first:?}");
    // In a wide share it keeps its author's way, at full size.
    let wide = view_harness(Diagram, in_share(&row(6), 300.0), vec2(1200.0, 300.0));
    let (first, next) = (node(&wide, "N0"), node(&wide, "N1"));
    assert!(next.left() > first.right(), "{first:?} {next:?}");
}

#[test]
fn a_zoomed_chart_keeps_its_layout_while_both_ways_show_it_whole_across() {
    // Turned in a wide, short share and zoomed; the share grows until at
    // rest its author's way would be drawn. Both ways still show it whole
    // across, so it keeps the way the person zoomed it in, and their zoom.
    let mut zoomed = in_share(&column(8), 220.0);
    zoomed.state = json!({"zoom": 0.6});
    let mut harness = view_harness(Diagram, zoomed, vec2(1400.0, 220.0));
    let (first, next) = (node(&harness, "N0"), node(&harness, "N1"));
    assert!(next.left() > first.right(), "{first:?} {next:?}");
    harness.state_mut().screen = Some(1100.0);
    harness.set_size(vec2(1400.0, 1100.0));
    harness.run_ok();
    let (first, next) = (node(&harness, "N0"), node(&harness, "N1"));
    assert!(next.left() > first.right(), "{first:?} {next:?}");
    assert_eq!(chart_view(&harness.state().state).1, 0.6);
    // At rest, the same change draws it the author's way.
    let mut harness = view_harness(Diagram, in_share(&column(8), 220.0), vec2(1400.0, 220.0));
    harness.state_mut().screen = Some(1100.0);
    harness.set_size(vec2(1400.0, 1100.0));
    harness.run_ok();
    let (first, next) = (node(&harness, "N0"), node(&harness, "N1"));
    assert!(next.top() > first.bottom(), "{first:?} {next:?}");
}

#[test]
fn a_pan_saved_while_too_wide_holds_no_layout_once_both_ways_show_whole() {
    // A pan saved from a drag while the chart was too wide clamps to
    // nothing once both ways show it whole across: at rest, the chart takes
    // the layout its share chooses, as one never touched does, on that
    // frame and the next.
    let across = |harness: &Harness<'static, ViewBench>| {
        node(harness, "N1").left() > node(harness, "N0").right()
    };
    let drawn = |pan: Option<[f32; 2]>| {
        let mut bench = in_share(&column(8), 1100.0);
        if let Some(pan) = pan {
            bench.state = json!({"pan": pan, "zoom": 1.0});
        }
        let mut harness = view_harness(Diagram, bench, vec2(1400.0, 1100.0));
        assert!(!across(&harness));
        harness.state_mut().screen = Some(220.0);
        harness.set_size(vec2(1400.0, 220.0));
        harness.run_ok();
        let first = across(&harness);
        harness.run_ok();
        (first, across(&harness))
    };
    let untouched = drawn(None);
    assert_eq!(untouched, (true, true));
    assert_eq!(drawn(Some([-200.0, 0.0])), untouched);
}

#[test]
fn a_zoomed_chart_whose_way_no_longer_shows_whole_across_starts_from_rest() {
    // Turned and zoomed in a wide share, then narrowed until the turned
    // way is cut across: its author's way, from rest.
    let mut zoomed = in_share(&column(8), 220.0);
    zoomed.state = json!({"pan": [0.0, 0.0], "zoom": 0.6});
    let mut harness = view_harness(Diagram, zoomed, vec2(1400.0, 220.0));
    harness.set_size(vec2(300.0, 220.0));
    harness.run_ok();
    let (first, next) = (node(&harness, "N0"), node(&harness, "N1"));
    assert!(next.top() > first.bottom(), "{first:?} {next:?}");
    assert_eq!(chart_view(&harness.state().state), ([0.0, 0.0], 1.0));
}

#[test]
fn the_same_share_gives_the_same_layout_frame_after_frame() {
    for (screen, window) in [
        (220.0, vec2(1400.0, 220.0)),
        (1100.0, vec2(300.0, 1100.0)),
        (700.0, vec2(760.0, 700.0)),
    ] {
        let mut harness = view_harness(Diagram, in_share(&column(8), screen), window);
        let first = (node(&harness, "N0"), node(&harness, "N1"));
        for _ in 0..10 {
            harness.step();
            assert_eq!((node(&harness, "N0"), node(&harness, "N1")), first);
        }
    }
}

#[test]
fn a_chart_that_fits_neither_way_offers_to_show_all_of_it_from_the_first_frame() {
    let mut harness = view_harness(Diagram, pane(&wide(15, 13)), WINDOW);
    assert!(harness.query_by_label(SHOW_ALL).is_some());
    assert!(harness.query_by_label(BACK).is_none());
    assert!(!all_named_show(&harness, &wide_names(15, 13), TALL));
    harness.get_by_label(SHOW_ALL).click();
    harness.run_ok();
    // Every node shows, smaller than readable as zooming out allows, and
    // the way back is offered in its place.
    let (_, zoom) = view_of(&harness.state().state);
    assert!(zoom < floor(), "{zoom}");
    assert!(all_named_show(&harness, &wide_names(15, 13), TALL));
    assert!(harness.query_by_label(SHOW_ALL).is_none());
    harness.get_by_label(BACK).click();
    harness.run_ok();
    assert_eq!(view_of(&harness.state().state), ([0.0, 0.0], 1.0));
    assert!(harness.query_by_label(SHOW_ALL).is_some());
    assert!(harness.query_by_label(BACK).is_none());
}

#[test]
fn a_moved_chart_still_cut_offers_both_and_show_all_brings_its_start_back_too() {
    let mut moved = pane(&wide(15, 13));
    moved.state = json!({"pan": [-200.0, 0.0], "zoom": 1.0});
    let mut harness = view_harness(Diagram, moved, WINDOW);
    let (all, back) = (
        harness.get_by_label(SHOW_ALL).rect(),
        harness.get_by_label(BACK).rect(),
    );
    assert!(!all.intersects(back), "{all:?} {back:?}");
    harness.get_by_label(SHOW_ALL).click();
    harness.run_ok();
    let (pan, _) = view_of(&harness.state().state);
    assert_eq!(pan, [0.0, 0.0]);
    assert!(all_named_show(&harness, &wide_names(15, 13), TALL));
}

/// The exact view a bench's view reported last, if any.
fn reported_view(harness: &Harness<'static, ViewBench>) -> Option<([f32; 2], f32)> {
    harness
        .state()
        .responses
        .iter()
        .rev()
        .find_map(|response| response.view)
}

#[test]
fn show_all_shows_all_of_a_chart_far_bigger_than_its_canvas_in_one_click() {
    // A hundred and twenty steps: the whole chart is far under a quarter
    // of the readable scale.
    let mut harness = view_harness(Diagram, pane(&wide(120, 120)), WINDOW);
    harness.get_by_label(SHOW_ALL).click();
    harness.run_ok();
    let (_, zoom) = chart_view(&harness.state().state);
    assert!(zoom < ZOOM.0, "{zoom}");
    assert!(all_named_show(&harness, &wide_names(120, 120), TALL));
    assert!(harness.query_by_label(SHOW_ALL).is_none());
    // With a controller the view asks for that pan and zoom exactly; kept
    // as the controller keeps it, every node shows and the button goes.
    let mut navigated = pane(&wide(120, 120));
    navigated.needs.navigate = true;
    navigated.state = json!({"pan": [-300.0, 0.0], "zoom": 1.0});
    let mut harness = view_harness(Diagram, navigated, WINDOW);
    harness.get_by_label(SHOW_ALL).click();
    harness.run_ok();
    let (pan, zoom) = reported_view(&harness).expect("a view is asked for");
    assert_eq!(pan, [0.0, 0.0]);
    assert!(zoom < ZOOM.0, "{zoom}");
    // The view left the state to the controller.
    assert_eq!(harness.state().state["pan"], json!([-300.0, 0.0]));
    // Kept a hair off, as a controller's arithmetic may: still all of it.
    save_view(&mut harness.state_mut().state, pan, zoom * 1.000_01);
    harness.run_ok();
    assert!(all_named_show(&harness, &wide_names(120, 120), TALL));
    assert!(harness.query_by_label(SHOW_ALL).is_none());
}

#[test]
fn a_pinch_out_goes_no_further_than_the_whole_chart_however_small() {
    let mut out = pane(&wide(120, 120));
    out.needs.navigate = true;
    let mut harness = view_harness(Diagram, out, WINDOW);
    let at = node(&harness, "N1").center();
    harness.hover_at(at);
    harness.run_ok();
    harness.event(egui::Event::Zoom(0.001));
    harness.run_ok();
    let (_, zoom) = reported_view(&harness).expect("a zoom is asked for");
    assert!(zoom < ZOOM.0 && zoom > LEAST_ZOOM, "{zoom}");
    let mut zoomed = pane(&wide(120, 120));
    zoomed.state = json!({"zoom": zoom});
    let harness = view_harness(Diagram, zoomed, WINDOW);
    assert!(all_named_show(&harness, &wide_names(120, 120), TALL));
}

/// Where the nodes `N0` and `N1` of [`row`]'s chart of six are, drawn in
/// the flow of a page in a window `width` wide that shows `viewport`
/// points of it, scrolled `offset`, and the width the chart had.
fn on_a_page(width: f32, viewport: f32, offset: f32) -> (Rect, Rect, f32) {
    let chart = pipeui_graph::parse(&row(6)).expect("a chart");
    let harness = ui_harness(0.0, vec2(width, 700.0), move |ui, room: &mut f32| {
        egui::ScrollArea::vertical()
            .max_height(viewport)
            .vertical_scroll_offset(offset)
            .show(ui, |ui| {
                let theme = Theme::default();
                let needs = ViewNeeds::default();
                let cx = ViewCx {
                    theme: &theme,
                    host: &crate::tests::FakeHost::brand(),
                    id: egui::Id::unique("flow on a page"),
                    needs: &needs,
                    selected: &[],
                    empty_hint: "",
                    region: None,
                    playback: Default::default(),
                    linked: None,
                    fill: false,
                    alone: false,
                    screen: None,
                    kind: None,
                };
                let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
                *room = ui.available_width();
                draw(ui, &cx, &chart, &keys, &mut serde_json::Value::Null);
            });
    });
    let first = harness.get_by_role_and_label(Role::Button, "N0").rect();
    let next = harness.get_by_role_and_label(Role::Button, "N1").rect();
    (first, next, *harness.state())
}

/// The width the chart of [`on_a_page`] takes across at the floor, with
/// its canvas's margins: the boundary between its two layouts.
fn row_of_six_across() -> f32 {
    let chart = pipeui_graph::parse(&row(6)).expect("a chart");
    let harness = ui_harness(0.0, vec2(400.0, 300.0), move |ui, wide: &mut f32| {
        let laid = laid::laid(
            ui,
            &Theme::default(),
            &chart,
            egui::Id::unique("row of six"),
        );
        *wide = laid::size_of(&laid.author).x * floor();
    });
    *harness.state()
}

#[test]
fn in_the_flow_of_a_page_a_chart_is_turned_by_width_alone() {
    // At the boundary, either way, and wherever the page is scrolled or
    // however little of it shows: wide enough, across; a point short,
    // down, whole and readable.
    let (_, _, room) = on_a_page(1000.0, 700.0, 0.0);
    // It shows whole while its width at the floor is no more than the
    // room (the width less two margins) and the one margin it may run into.
    let wide = row_of_six_across() + MARGIN - 0.5 + (1000.0 - room);
    for (viewport, offset) in [(700.0, 0.0), (120.0, 0.0), (120.0, 60.0)] {
        let (first, next, _) = on_a_page(wide + 1.0, viewport, offset);
        assert!(next.left() > first.right(), "{first:?} {next:?}");
        let (first, next, _) = on_a_page(wide - 1.0, viewport, offset);
        assert!(next.top() > first.bottom(), "{first:?} {next:?}");
        assert!(first.width() >= NODE.0 * floor() - 0.5);
    }
}

#[test]
fn a_view_moved_in_one_layout_starts_from_rest_in_the_other() {
    // Zoomed and moved in a pane that holds it across, then narrowed until
    // it turns: drawn at rest, and the state put back to rest.
    let mut moved = pane(&row(6));
    moved.state = json!({"pan": [-40.0, 0.0], "zoom": 0.6});
    let mut harness = view_harness(Diagram, moved, vec2(900.0, 700.0));
    let across = node(&harness, "N0");
    assert!(across.width() < NODE.0 * 0.7, "{across:?}");
    harness.set_size(vec2(300.0, 700.0));
    harness.run_ok();
    assert_eq!(chart_view(&harness.state().state), ([0.0, 0.0], 1.0));
    let (first, next) = (node(&harness, "N0"), node(&harness, "N1"));
    assert!(next.top() > first.bottom(), "{first:?} {next:?}");
    assert!(first.width() >= NODE.0 * floor() - 0.5);
    // With a controller it is asked to fit, and the state left to it.
    let mut navigated = pane(&row(6));
    navigated.needs.navigate = true;
    navigated.state = json!({"zoom": 0.6});
    let mut harness = view_harness(Diagram, navigated, vec2(900.0, 700.0));
    harness.set_size(vec2(300.0, 700.0));
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|response| response.fit)
    );
    assert_eq!(harness.state().state["zoom"], json!(0.6));
}

/// Whether a node of [`wide`]'s chart meets either control in `harness`.
fn covered(harness: &Harness<'static, ViewBench>) -> bool {
    let controls: Vec<Rect> = [SHOW_ALL, BACK]
        .into_iter()
        .filter_map(|label| harness.query_by_label(label).map(|node| node.rect()))
        .collect();
    wide_names(15, 13).iter().any(|name| {
        harness
            .query_by_role_and_label(Role::Button, name)
            .is_some_and(|node| {
                controls
                    .iter()
                    .any(|control| control.intersects(node.rect()))
            })
    })
}

#[test]
fn the_controls_never_cover_the_chart_at_rest_or_moved_and_stay_put() {
    // A chart too wide both ways: cut across, at rest.
    let mut harness = view_harness(Diagram, pane(&wide(15, 13)), WINDOW);
    let at_rest = harness.get_by_label(SHOW_ALL).rect();
    assert!(!covered(&harness));
    // Moved to its far end across, part way, and back: the controls stay
    // where they were and cover nothing.
    for pan in [[-5000.0, 0.0], [-400.0, 0.0], [0.0, 0.0]] {
        save_view(&mut harness.state_mut().state, pan, 1.0);
        harness.run_ok();
        assert_eq!(harness.get_by_label(SHOW_ALL).rect(), at_rest);
        assert!(!covered(&harness), "{pan:?}");
    }
}

#[test]
fn a_drag_that_cannot_move_the_chart_tells_a_controller_nothing() {
    let mut small = bench("flowchart TD\nA[First] --> B[Second]");
    small.needs.navigate = true;
    let mut harness = view_harness(Diagram, small, WINDOW);
    drag(&mut harness, "First", vec2(-80.0, -40.0));
    let responses = &harness.state().responses;
    assert!(
        responses
            .iter()
            .all(|response| response.pan.is_none() && response.view.is_none())
    );
}
