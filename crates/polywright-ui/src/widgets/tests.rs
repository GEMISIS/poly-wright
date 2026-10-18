use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;

/// Everything the widgets under test read and change.
struct Bench {
    feedback: Feedback,
    on: bool,
    volume: f32,
    selected: bool,
    clicks: u32,
}

impl Default for Bench {
    fn default() -> Self {
        Self {
            feedback: Feedback::default(),
            on: false,
            volume: 0.5,
            selected: false,
            clicks: 0,
        }
    }
}

fn bench_ui(ui: &mut Ui, bench: &mut Bench) {
    if button(ui, &mut bench.feedback, "Press").clicked() {
        bench.clicks += 1;
    }
    cue_button(ui, &mut bench.feedback, "Chime", Cue::Done);
    if selectable(ui, &mut bench.feedback, bench.selected, "Pick me").clicked() {
        bench.selected = true;
    }
    icon_button(ui, &mut bench.feedback, "42%", "Level");
    toggle(ui, &mut bench.feedback, &mut bench.on, "Power");
    slider(
        ui,
        &mut bench.feedback,
        &mut bench.volume,
        0.0..=1.0,
        "Amount",
    );
}

fn harness() -> Harness<'static, Bench> {
    Harness::new_ui_state(bench_ui, Bench::default())
}

#[test]
fn feedback_queues_cues_in_order_and_hands_them_over() {
    let mut feedback = Feedback::default();
    feedback.push(Cue::Click);
    feedback.push(Cue::Error);
    assert_eq!(feedback.cues(), [Cue::Click, Cue::Error]);
    assert_eq!(feedback.take(), [Cue::Click, Cue::Error]);
    assert!(feedback.cues().is_empty());
}

#[test]
fn nothing_sounds_until_a_control_fires() {
    let harness = harness();
    assert!(harness.state().feedback.cues().is_empty());
}

#[test]
fn a_button_clicks_pulses_and_settles() {
    let mut harness = harness();
    harness.get_by_label("Press").click();
    harness.step();
    assert_eq!(harness.state().clicks, 1);
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
    // The pulse keeps frames coming until it has faded, then stops asking.
    assert!(harness.run() >= 1);
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn hovering_a_control_shows_the_pointing_hand() {
    let mut harness = harness();
    harness.get_by_label("Press").hover();
    harness.run();
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
}

#[test]
fn a_cue_button_plays_its_own_cue() {
    let mut harness = harness();
    harness.get_by_label("Chime").click();
    harness.run();
    assert_eq!(harness.state().feedback.cues(), [Cue::Done]);
}

#[test]
fn a_selectable_shows_its_state_and_clicks() {
    let mut harness = harness();
    assert_eq!(
        harness.get_by_label("Pick me").accesskit_node().toggled(),
        Some(Toggled::False)
    );
    harness.get_by_label("Pick me").click();
    harness.run();
    assert!(harness.state().selected);
    assert_eq!(
        harness.get_by_label("Pick me").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn an_icon_button_is_found_by_its_name_and_explains_itself() {
    let mut harness = harness();
    assert!(harness.query_by_label("42%").is_none());
    assert_eq!(
        harness.get_by_label("Level").value().as_deref(),
        Some("42%")
    );
    assert_eq!(harness.query_all_by_label("Level").count(), 1);
    harness.get_by_label("Level").hover();
    harness.run_steps(4);
    assert_eq!(harness.query_all_by_label("Level").count(), 2, "tooltip");
    harness.get_by_role_and_label(Role::Button, "Level").click();
    harness.run();
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn a_toggle_flips_and_plays_on_then_off() {
    let mut harness = harness();
    let switch = harness.get_by_role_and_label(Role::Switch, "Power");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::False));
    switch.click();
    harness.run();
    assert!(harness.state().on);
    assert_eq!(
        harness.get_by_label("Power").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    harness.get_by_label("Power").click();
    harness.run();
    assert!(!harness.state().on);
    assert_eq!(
        harness.state().feedback.cues(),
        [Cue::ToggleOn, Cue::ToggleOff]
    );
}

#[test]
fn letting_go_of_a_slider_clicks() {
    let mut harness = harness();
    let rect = harness.get_by_role_and_label(Role::Slider, "Amount").rect();
    let start = egui::pos2(rect.left() + 4.0, rect.center().y);
    let end = egui::pos2(rect.left() + 20.0, rect.center().y);
    harness.hover_at(start);
    harness.drag_at(start);
    harness.hover_at(end);
    harness.drop_at(end);
    harness.run();
    assert!(harness.state().volume < 0.5, "{}", harness.state().volume);
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn widgets_draw_in_the_light_theme_too() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .build_ui_state(bench_ui, Bench::default());
    harness.get_by_label("Power").click();
    harness.run();
    harness.get_by_label("Press").click();
    harness.run();
    assert_eq!(harness.state().feedback.cues(), [Cue::ToggleOn, Cue::Click]);
}
