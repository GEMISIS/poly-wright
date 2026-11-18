use std::sync::Arc;

use egui::vec2;

use super::*;
use crate::tests::ui_harness;

#[test]
fn turning_a_chart_swaps_down_and_across_and_keeps_its_sense() {
    for (from, to) in [
        (Direction::TopDown, Direction::LeftRight),
        (Direction::BottomUp, Direction::RightLeft),
    ] {
        assert_eq!(turn(from), to);
        assert_eq!(turn(to), from);
    }
}

/// What two frames of laying out a chart keep: the first frame's layouts,
/// and the last's after `change` changed the chart, the theme or the
/// context between them.
fn two_frames(change: fn(&egui::Context, &mut Flowchart, &mut Theme)) -> (Arc<Laid>, Arc<Laid>) {
    let mut chart =
        pipeui_graph::parse("flowchart LR\n  a[Alpha] --> b[Beta] --> c[Gamma]").expect("a chart");
    let mut theme = Theme::default();
    let id = Id::unique("laid");
    let mut harness = ui_harness(
        Vec::new(),
        vec2(400.0, 300.0),
        move |ui, kept: &mut Vec<_>| {
            if !kept.is_empty() {
                change(ui.ctx(), &mut chart, &mut theme);
            }
            kept.push(laid(ui, &theme, &chart, id));
        },
    );
    harness.run_ok();
    let kept = harness.state();
    assert!(kept.len() >= 2, "{}", kept.len());
    (Arc::clone(&kept[0]), Arc::clone(&kept[kept.len() - 1]))
}

#[test]
fn a_chart_is_laid_out_once_while_it_and_what_it_measures_by_stay_the_same() {
    let (first, last) = two_frames(|_, _, _| {});
    assert!(Arc::ptr_eq(&first, &last));
    // Only the author's way, until the other is asked for.
    assert!(first.other.get().is_none());
}

#[test]
fn the_turned_layout_is_laid_out_when_asked_and_kept() {
    let chart =
        pipeui_graph::parse("flowchart LR\n  a[Alpha] --> b[Beta] --> c[Gamma]").expect("a chart");
    let harness = ui_harness((), vec2(400.0, 300.0), move |ui, _| {
        let theme = Theme::default();
        let laid = laid(ui, &theme, &chart, Id::unique("asked"));
        let (author, other) = (size_of(&laid.author), size_of(laid.other(ui, &theme)));
        // Across, and turned down, taller than it is wide.
        assert!(
            author.x > author.y && other.y > other.x,
            "{author:?} {other:?}"
        );
        assert!(std::ptr::eq(laid.other(ui, &theme), laid.other(ui, &theme)));
    });
    drop(harness);
}

#[test]
fn a_change_to_the_chart_or_what_it_measures_by_lays_it_out_again() {
    let (first, last) =
        two_frames(|_, chart, _| chart.nodes[0].label = "Alpha and more".to_owned());
    assert!(!Arc::ptr_eq(&first, &last));
    assert!(size_of(&last.author).x > size_of(&first.author).x);
    let (first, last) = two_frames(|_, _, theme| theme.body_size += 4.0);
    assert!(!Arc::ptr_eq(&first, &last));
    let (first, last) = two_frames(|_, _, theme| theme.caption_size += 1.0);
    assert!(!Arc::ptr_eq(&first, &last));
    let (first, last) =
        two_frames(|ctx, _, _| ctx.set_pixels_per_point(ctx.pixels_per_point() + 0.5));
    assert!(!Arc::ptr_eq(&first, &last));
}
