//! The live pieces, drawn on a bench and read the way a screen reader
//! reads them.

use eframe::egui::{self, Ui, pos2, vec2};
use egui_kittest::kittest::Queryable;

use super::*;
use crate::tests::{themed, themed_in};

#[test]
fn the_dot_breathes_faster_as_agents_get_busier_but_never_frantic() {
    assert_eq!(pulse_period(0), motion::PULSE);
    assert!(pulse_period(30) < pulse_period(0));
    assert!(pulse_period(60) < pulse_period(30));
    assert_eq!(pulse_period(120), motion::PULSE / 2.0);
    assert_eq!(pulse_period(10_000), motion::PULSE / 2.0, "no faster");
}

#[test]
fn a_breath_runs_from_whole_to_faint_and_back() {
    assert_eq!(breath(0.0, 1.0), 1.0);
    assert!((breath(0.5, 1.0) - 0.45).abs() < 1e-4);
    assert!((breath(1.0, 1.0) - 1.0).abs() < 1e-4);
    assert!((breath(1.0, 2.0) - 0.45).abs() < 1e-4, "a slower breath");
}

#[test]
fn the_sparkline_scales_to_the_busiest_second() {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 4.0));
    let points = spark_points(&[0, 2, 4], rect);
    assert_eq!(points, [pos2(0.0, 4.0), pos2(5.0, 2.0), pos2(10.0, 0.0)]);
    let flat = spark_points(&[0, 0], rect);
    assert_eq!(flat, [pos2(0.0, 4.0), pos2(10.0, 4.0)]);
    assert_eq!(spark_points(&[3], rect), [pos2(0.0, 0.0)]);
    assert!(spark_points(&[], rect).is_empty());
}

#[test]
fn a_rounded_outline_goes_all_the_way_round() {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
    let outline = rounded_outline(rect, 12.0);
    assert_eq!(outline.first(), outline.last(), "closed");
    assert_eq!(outline.len(), 2 + 4 * 7);
    for point in &outline {
        assert!(rect.expand(0.01).contains(*point), "{point:?} is inside");
    }
    // A corner wider than the box is held to half its height.
    assert!(outline.contains(&pos2(10.0, 0.0)));
}

#[derive(Default)]
struct Bench {
    pill_clicks: usize,
    tile_clicks: usize,
}

fn bench_ui(ui: &mut Ui, bench: &mut Bench) {
    let counted = AgentPill {
        label: "agents",
        count: Some(3),
        tone: Tone::Accent,
        pulse: Some(0.8),
    };
    if agent_pill(ui, counted).clicked() {
        bench.pill_clicks += 1;
    }
    let still = AgentPill {
        label: "Ready",
        count: None,
        tone: Tone::Success,
        pulse: None,
    };
    agent_pill(ui, still);
    sparkline(ui, &[1, 4, 2, 0, 3], vec2(60.0, 12.0));
    ui.allocate_ui(vec2(240.0, 140.0), |ui| {
        if add_tile(ui, "New panel", "Ask the Project Agent for one", 120.0).clicked() {
            bench.tile_clicks += 1;
        }
    });
}

#[test]
fn the_pill_says_what_it_counts_and_opens_on_a_click() {
    let mut harness = themed(bench_ui, Bench::default());
    harness.run_steps(2);
    harness.get_by_label("3 agents").hover();
    harness.run_steps(2);
    harness.get_by_label("3 agents").click();
    harness.run_steps(2);
    assert_eq!(harness.state().pill_clicks, 1);
    assert!(harness.query_by_label("Ready").is_some());
    assert!(
        harness
            .query_by_label("10 actions in the last minute")
            .is_some()
    );
}

#[test]
fn the_add_tile_is_a_button() {
    let mut harness = themed_in(egui::Theme::Light, bench_ui, Bench::default());
    harness.run_steps(2);
    harness.get_by_label("New panel").hover();
    harness.run_steps(2);
    harness.get_by_label("New panel").click();
    harness.run_steps(2);
    assert_eq!(harness.state().tile_clicks, 1);
}
