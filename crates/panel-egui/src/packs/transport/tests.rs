use std::collections::BTreeMap;

use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::tests::media_panels::sprite_host;
use crate::tests::{FakeHost, pack_cx, panel_harness, view_of};
use crate::theme::Theme;
use crate::view::Timeline;

const STRIP: &str = r#"
panel_id: hero
title: "Hero"
layout: { single: strip }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { item: "sprite/hero", asset: sprite }
    controllers: [ctl.transport]
"#;

fn playback(harness: &egui_kittest::Harness<'static, crate::tests::Bench>) -> Playback {
    harness.state().view.view_state().playback["strip"]
}

#[test]
fn play_pause_step_and_scrub_move_only_the_playhead() {
    let mut harness = panel_harness(
        view_of(STRIP, None),
        sprite_host(),
        egui::vec2(600.0, 500.0),
    );
    // Idle: four frames at the spec's 8 fps, a step 125 ms.
    harness.get_by_label(FORWARD).click();
    harness.run_ok();
    assert_eq!(playback(&harness).position_ms, 125);
    harness.get_by_label(BACK).click();
    harness.run_ok();
    harness.get_by_label(BACK).click();
    harness.run_ok();
    // Back from the start wraps to the last step.
    assert_eq!(playback(&harness).position_ms, 375);
    harness.get_by_label(PLAY).click();
    harness.run_ok();
    assert!(playback(&harness).playing);
    harness.get_by_label(PAUSE).click();
    harness.run_ok();
    assert!(!playback(&harness).playing);
    let slider = harness.get_by_role(egui::Role::Slider).rect();
    crate::tests::media_panels::drag(&mut harness, slider.center(), slider.left_center());
    assert!(playback(&harness).position_ms < 250);
    assert!(harness.state_mut().taken().submissions.is_empty());
}

#[test]
fn the_time_is_one_line_however_narrow_the_pane() {
    // Live run 12's Character Sprites at 1200 wide broke "0:00.0 /
    // 0:00.5" over two lines beside its buttons.
    for width in (260..=520).step_by(10) {
        let harness = panel_harness(
            view_of(STRIP, None),
            sprite_host(),
            egui::vec2(width as f32, 500.0),
        );
        let time = harness.get_by_label_contains(" / ").rect();
        let play = harness.get_by_label(PLAY).rect();
        assert!(
            time.height() < play.height(),
            "at {width}: the time is {time:?}"
        );
    }
}

#[test]
fn with_nothing_to_play_the_controls_are_off() {
    let mut host = FakeHost::default();
    host.items.insert(
        "sprite/hero".into(),
        crate::tests::item("sprite", "hero", serde_json::json!({})),
    );
    let harness = panel_harness(view_of(STRIP, None), host, egui::vec2(600.0, 500.0));
    // An empty strip reports no length: nothing to play.
    assert!(harness.get_by_label(PLAY).accesskit_node().is_disabled());
}

#[test]
fn a_seek_moves_the_playhead_and_a_timeline_is_remembered_once() {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.transport");
    let cx = pack_cx(&theme, &host, &attached, &decls, None);
    let mut state = ViewState::default();
    let response = ViewResponse {
        timeline: Some(Timeline {
            duration_ms: 1000,
            step_ms: 40,
        }),
        seek: Some(300),
        ..ViewResponse::default()
    };
    Transport.handle_input(&cx, &mut state, &ModelSlice::Pending, &response);
    assert_eq!(state.playback["main"].position_ms, 300);
    assert_eq!(state.components["main/ctl.transport"]["step"], json!(40));
    // The same length again changes nothing.
    state.components.get_mut("main/ctl.transport").unwrap()["step"] = json!(1);
    Transport.handle_input(&cx, &mut state, &ModelSlice::Pending, &response);
    assert_eq!(state.components["main/ctl.transport"]["step"], json!(1));
    let mut needs = ViewNeeds::default();
    Transport.configure(&attached, &mut needs);
    assert!(needs.transport);
}

#[test]
fn a_view_that_has_nothing_to_play_now_forgets_the_last_length() {
    // Live run 10: a new level's player showed the old level's 0:30.6.
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.transport");
    let cx = pack_cx(&theme, &host, &attached, &decls, None);
    let mut state = ViewState::default();
    let music = ViewResponse {
        timeline: Some(Timeline {
            duration_ms: 30_600,
            step_ms: 100,
        }),
        seek: Some(5_000),
        ..ViewResponse::default()
    };
    Transport.handle_input(&cx, &mut state, &ModelSlice::Pending, &music);
    let kept = &state.components["main/ctl.transport"];
    assert_eq!(kept["duration"], json!(30_600));
    let nothing = ViewResponse::default();
    Transport.handle_input(&cx, &mut state, &ModelSlice::Pending, &nothing);
    assert_eq!(state.components["main/ctl.transport"]["duration"], json!(0));
    assert_eq!(state.playback["main"], Playback::default());
}
