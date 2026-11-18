use std::collections::BTreeMap;

use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::playback::{Heard, Press};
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
            loops: false,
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
            loops: false,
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

const SOUND: &str = r#"
panel_id: sfx
title: "Sound"
layout: { single: wave }
components:
  - slot: wave
    component: view.audio
    bind: { item: "sfx/jump" }
    controllers: [ctl.transport]
"#;

/// A two-second sound, `sfx/jump`.
fn sound_host() -> FakeHost {
    let mut host = FakeHost::default();
    let mut jump = crate::tests::item("sfx", "jump", serde_json::json!({}));
    jump.parts.push(panel_spec::slice::SlicePart::made(
        "content",
        "sfx/jump.wav",
        "audio/wav",
    ));
    host.items.insert(jump.key.clone(), jump);
    host.waves.insert("sfx/jump".into(), vec![0.2, 0.8]);
    host.durations.insert("sfx/jump".into(), 2_000);
    host
}

/// The sound harness.
fn sound_harness(host: FakeHost) -> egui_kittest::Harness<'static, crate::tests::Bench> {
    panel_harness(view_of(SOUND, None), host, egui::vec2(600.0, 400.0))
}

fn saved(harness: &egui_kittest::Harness<'static, crate::tests::Bench>) -> Playback {
    harness
        .state()
        .view
        .view_state()
        .playback
        .get("wave")
        .copied()
        .unwrap_or_default()
}

/// Say the host hears `heard` of the wave's sound, and draw.
fn hear(harness: &mut egui_kittest::Harness<'static, crate::tests::Bench>, heard: Heard) {
    let bench = harness.state_mut();
    bench.host.heard.borrow_mut().insert("wave".into(), heard);
    harness.run_ok();
}

#[test]
fn a_sound_says_which_file_it_plays() {
    let harness = sound_harness(sound_host());
    let shown: Vec<_> = harness
        .state()
        .frames
        .iter()
        .flat_map(|frame| frame.sounds.iter())
        .collect();
    assert!(!shown.is_empty());
    for sound in shown {
        assert_eq!(
            (sound.component.as_str(), sound.item.as_str()),
            ("wave", "sfx/jump")
        );
        assert!(!sound.slot.is_empty());
    }
}

#[test]
fn while_the_sound_plays_the_playhead_is_where_it_is() {
    let mut harness = sound_harness(sound_host());
    // Heard while paused is nothing to follow.
    hear(&mut harness, Heard::Playing(900));
    assert!(harness.query_by_label("0:00.0 / 0:02.0").is_some());
    harness.get_by_label(PLAY).click();
    harness.run_ok();
    assert_eq!(
        saved(&harness),
        Playback {
            position_ms: 0,
            playing: true
        }
    );
    hear(&mut harness, Heard::Playing(1_250));
    assert!(harness.query_by_label("0:01.2 / 0:02.0").is_some());
    // Pausing keeps the place heard.
    harness.get_by_label(PAUSE).click();
    harness.run_ok();
    assert_eq!(
        saved(&harness),
        Playback {
            position_ms: 1_250,
            playing: false
        }
    );
}

/// The presses the frames drawn since the last call reported.
fn presses(harness: &mut egui_kittest::Harness<'static, crate::tests::Bench>) -> Vec<Press> {
    std::mem::take(&mut harness.state_mut().frames)
        .into_iter()
        .flat_map(|frame| frame.presses)
        .map(|press| {
            assert_eq!(press.component, "wave");
            press.press
        })
        .collect()
}

/// Click `label` and draw two frames (a playing timeline draws for ever).
fn press(harness: &mut egui_kittest::Harness<'static, crate::tests::Bench>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(2);
}

#[test]
fn a_sound_played_to_its_end_rests_there_and_plays_again_from_the_start() {
    let mut harness = sound_harness(sound_host());
    press(&mut harness, PLAY);
    assert_eq!(presses(&mut harness), [Press::Play(0)]);
    // The sound past its end: the playhead rests at the end, saved.
    hear(&mut harness, Heard::Playing(2_040));
    assert_eq!(
        saved(&harness),
        Playback {
            position_ms: 2_000,
            playing: false
        }
    );
    assert!(presses(&mut harness).is_empty(), "the rest is no gesture");
    // Everything says the end.
    assert!(harness.query_by_label("0:02.0 / 0:02.0").is_some());
    assert!(harness.query_by_label(PLAY).is_some());
    harness.state_mut().host.heard.borrow_mut().clear();
    press(&mut harness, PLAY);
    assert_eq!(presses(&mut harness), [Press::Play(0)]);
    assert_eq!(
        saved(&harness),
        Playback {
            position_ms: 0,
            playing: true
        }
    );
}

#[test]
fn by_the_clock_a_timeline_that_doesnt_loop_reaches_its_end_and_rests() {
    let mut harness = sound_harness(sound_host());
    press(&mut harness, PLAY);
    // Two seconds of frames go by: it reaches the end and rests there
    // rather than going round.
    harness.run_steps(400);
    assert_eq!(
        saved(&harness),
        Playback {
            position_ms: 2_000,
            playing: false
        }
    );
    assert!(harness.query_by_label("0:02.0 / 0:02.0").is_some());
}

#[test]
fn a_looping_timeline_goes_round_and_says_where_it_is() {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.transport");
    let mut cx = pack_cx(&theme, &host, &attached, &decls, None);
    cx.playback = Playback {
        position_ms: 1_300,
        playing: true,
    };
    let mut state = ViewState::default();
    let frames = ViewResponse {
        timeline: Some(Timeline {
            duration_ms: 1_000,
            step_ms: 100,
            loops: true,
        }),
        ..ViewResponse::default()
    };
    Transport.handle_input(&cx, &mut state, &ModelSlice::Pending, &frames);
    assert!(
        !state.playback.contains_key("main"),
        "past its length it plays on"
    );
    assert_eq!(state.components["main/ctl.transport"]["loops"], json!(true));
    // One that doesn't loop, its length not known yet, isn't at its end.
    let unknown = ViewResponse {
        timeline: Some(Timeline {
            duration_ms: 0,
            step_ms: 100,
            loops: false,
        }),
        ..ViewResponse::default()
    };
    let mut fresh = ViewState::default();
    Transport.handle_input(&cx, &mut fresh, &ModelSlice::Pending, &unknown);
    assert!(!fresh.playback.contains_key("main"));
    let kept = kept(&mut state, &cx);
    assert_eq!(place(1_300, kept), 300);
    let once = Kept {
        loops: false,
        ..kept
    };
    assert_eq!(place(1_300, once), 1_000);
}

#[test]
fn pause_steps_and_seeks_say_what_they_do_to_the_sound() {
    let host = sound_host();
    host.heard
        .borrow_mut()
        .insert("wave".into(), Heard::Playing(500));
    let mut harness = sound_harness(host);
    press(&mut harness, PLAY);
    assert_eq!(presses(&mut harness), [Press::Play(0)]);
    harness.run_steps(2);
    press(&mut harness, PAUSE);
    assert_eq!(presses(&mut harness), [Press::Stop]);
    press(&mut harness, FORWARD);
    press(&mut harness, BACK);
    assert_eq!(presses(&mut harness), [Press::Stop, Press::Stop]);
    // A seek on the timeline: quiet while paused, from there while playing.
    harness
        .get_by_role_and_label(egui::Role::Slider, "Timeline, 0:02.0")
        .click();
    harness.run_steps(2);
    assert_eq!(presses(&mut harness), [Press::Stop]);
    press(&mut harness, PLAY);
    presses(&mut harness);
    harness
        .get_by_role_and_label(egui::Role::Slider, "Timeline, 0:02.0")
        .click();
    harness.run_steps(2);
    let after = presses(&mut harness);
    assert!(
        matches!(after[..], [Press::Play(at)] if (900..=1_100).contains(&at)),
        "{after:?}"
    );
}

#[test]
fn the_knob_held_is_quiet_and_let_go_plays_from_there_once() {
    let host = sound_host();
    host.heard
        .borrow_mut()
        .insert("wave".into(), Heard::Playing(200));
    let mut harness = sound_harness(host);
    press(&mut harness, PLAY);
    presses(&mut harness);
    harness.run_steps(2);
    let knob = harness
        .get_by_role_and_label(egui::Role::Slider, "Playhead")
        .rect();
    let to = egui::pos2(knob.right() - knob.width() / 4.0, knob.center().y);
    let from = egui::pos2(knob.left() + 2.0, knob.center().y);
    harness.hover_at(from);
    harness.run_steps(1);
    harness.drag_at(from);
    harness.run_steps(1);
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_steps(1);
    }
    // Held: quiet, once, and the playhead is the knob's, not playing.
    assert_eq!(presses(&mut harness), [Press::Stop]);
    let held = saved(&harness);
    assert!(!held.playing && held.position_ms > 1_000, "{held:?}");
    harness.drop_at(to);
    harness.run_steps(2);
    let after = presses(&mut harness);
    assert_eq!(after.len(), 1, "one start: {after:?}");
    assert!(
        matches!(after[0], Press::Play(at) if at > 1_000),
        "{after:?}"
    );
    assert!(saved(&harness).playing);
    // A drag on a paused knob only moves the playhead.
    press(&mut harness, PAUSE);
    presses(&mut harness);
    let knob = harness
        .get_by_role_and_label(egui::Role::Slider, "Playhead")
        .rect();
    crate::tests::media_panels::drag(&mut harness, knob.center(), knob.left_center());
    let paused = presses(&mut harness);
    assert!(
        paused.iter().all(|press| *press == Press::Stop),
        "{paused:?}"
    );
    assert!(!saved(&harness).playing);
}

#[test]
fn why_nothing_is_heard_is_said_beside_the_controls() {
    let mut host = sound_host();
    host.notes
        .insert("wave".into(), "This computer has no sound output.".into());
    let mut harness = sound_harness(host);
    assert!(
        harness
            .query_by_label("This computer has no sound output.")
            .is_some()
    );
    // The playhead still moves, by the clock.
    press(&mut harness, PLAY);
    assert!(saved(&harness).playing);
}

#[test]
fn a_sound_stopped_from_outside_rests_where_it_stopped() {
    let mut harness = sound_harness(sound_host());
    press(&mut harness, PLAY);
    hear(&mut harness, Heard::Stopped(700));
    assert_eq!(
        saved(&harness),
        Playback {
            position_ms: 700,
            playing: false
        }
    );
    assert!(harness.query_by_label("0:00.7 / 0:02.0").is_some());
}

#[test]
fn the_knob_moved_by_the_keys_moves_the_sound_with_it() {
    let host = sound_host();
    host.heard
        .borrow_mut()
        .insert("wave".into(), Heard::Playing(500));
    let mut harness = sound_harness(host);
    let knob = |harness: &egui_kittest::Harness<'static, crate::tests::Bench>| {
        harness
            .get_by_role_and_label(egui::Role::Slider, "Playhead")
            .focus();
    };
    // Paused, a key only moves the playhead.
    knob(&harness);
    harness.run_steps(1);
    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(2);
    assert_eq!(presses(&mut harness), [Press::Stop]);
    let moved = saved(&harness).position_ms;
    assert!(moved > 0, "{moved}");
    // Playing, it plays from where the key put it.
    press(&mut harness, PLAY);
    presses(&mut harness);
    knob(&harness);
    harness.run_steps(1);
    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(2);
    let after = presses(&mut harness);
    assert!(
        matches!(after[..], [Press::Play(at)] if at > 500),
        "{after:?}"
    );
}

#[test]
fn step_back_on_a_sound_goes_no_further_than_its_start() {
    // (A sprite's frames, which loop, wrap from the start to the last step:
    // `play_pause_step_and_scrub_move_only_the_playhead`.)
    let mut harness = sound_harness(sound_host());
    press(&mut harness, BACK);
    assert_eq!(saved(&harness).position_ms, 0, "at the start, it stays");
    // At its end, it goes back one step.
    press(&mut harness, PLAY);
    hear(&mut harness, Heard::Playing(2_040));
    assert_eq!(saved(&harness).position_ms, 2_000);
    harness.state_mut().host.heard.borrow_mut().clear();
    press(&mut harness, BACK);
    assert_eq!(
        saved(&harness),
        Playback {
            position_ms: 1_900,
            playing: false
        }
    );
}

#[test]
fn a_hold_whose_letting_go_was_never_drawn_leaves_nothing_to_resume() {
    let host = sound_host();
    host.heard
        .borrow_mut()
        .insert("wave".into(), Heard::Playing(200));
    let mut harness = sound_harness(host);
    press(&mut harness, PLAY);
    harness.run_steps(2);
    // Held while playing; then the panel goes away before the knob is let
    // go, so that frame is never drawn: the view comes back with the hold
    // still on record.
    let knob = harness
        .get_by_role_and_label(egui::Role::Slider, "Playhead")
        .rect();
    let from = egui::pos2(knob.left() + 2.0, knob.center().y);
    harness.hover_at(from);
    harness.run_steps(1);
    harness.drag_at(from);
    harness.run_steps(1);
    harness.hover_at(knob.center());
    harness.run_steps(1);
    let held = harness.state().view.view_state().clone();
    assert_eq!(
        held.components["wave/ctl.transport"]["resume"],
        serde_json::json!(true)
    );
    let mut harness = sound_harness(sound_host());
    harness.state_mut().view.restore(held);
    harness.run_steps(2);
    presses(&mut harness);
    // A frame with the knob neither held nor let go has forgotten it: a
    // hold and let go while paused stays paused, and plays nothing.
    assert!(!saved(&harness).playing);
    let knob = harness
        .get_by_role_and_label(egui::Role::Slider, "Playhead")
        .rect();
    crate::tests::media_panels::drag(&mut harness, knob.center(), knob.left_center());
    let after = presses(&mut harness);
    assert!(after.iter().all(|press| *press == Press::Stop), "{after:?}");
    assert!(!saved(&harness).playing);
}
