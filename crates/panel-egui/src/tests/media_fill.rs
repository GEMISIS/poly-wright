//! A panel that is all one picture: it fills the room it is drawn in (so
//! a page can give it the window), and a picture that couldn't be loaded
//! offers no tools.

use std::collections::BTreeMap;

use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::slice::SlicePart;
use serde_json::json;

use super::media_panels::media_host;
use super::*;
use crate::media::COULDNT_LOAD;
use crate::packs::pixel::SAVE;

/// What the zoom row says.
const ZOOM_IN: &str = "Zoom in";
const FIT: &str = "Fit";

/// The Honolulu picture alone in a panel, with the tools a panel that
/// edits it has.
const ALONE: &str = r#"
panel_id: pic
title: "Picture"
layout: media
components:
  - slot: media
    component: view.image_canvas
    bind: { item: "brand_asset/honolulu", asset: content }
    controllers: [ctl.navigate, ctl.pixel_edit]
"#;

/// The label of the picture's well.
const WELL: &str = "Honolulu shoreline reference (honolulu.png)";

fn alone(filling: bool, host: FakeHost, size: egui::Vec2) -> Harness<'static, Bench> {
    let mut view = view_of(ALONE, None);
    view.fill_room(filling);
    panel_harness(view, host, size)
}

/// The host as the worker answers it, with Honolulu not decoding.
fn failed_host() -> FakeHost {
    let mut host = media_host();
    host.images.clear();
    host.sizes.clear();
    host.worker = Some(BTreeMap::new());
    host
}

#[test]
fn a_picture_that_failed_offers_no_tools_in_a_panel_that_edits_it() {
    let harness = alone(false, failed_host(), egui::vec2(800.0, 700.0));
    assert!(harness.query_by_label(COULDNT_LOAD).is_some());
    for label in [ZOOM_IN, FIT, "Pencil", SAVE] {
        assert!(harness.query_by_label(label).is_none(), "{label}");
    }
    // The same panel with a picture that loaded has them.
    let harness = alone(false, media_host(), egui::vec2(800.0, 700.0));
    for label in [ZOOM_IN, FIT, "Pencil"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn a_panel_that_fills_its_room_takes_it_at_any_size() {
    let well = |size: egui::Vec2| {
        let harness = alone(true, media_host(), size);
        let least = harness.state().view.least_height();
        (
            harness.get_by_role_and_label(Role::Image, WELL).rect(),
            least,
        )
    };
    let (tall, least) = well(egui::vec2(800.0, 800.0));
    let (short, _) = well(egui::vec2(800.0, 500.0));
    assert!(tall.height() > short.height() + 200.0, "{tall:?} {short:?}");
    // It says the least it shows whole in, for the page to keep.
    assert!(least.is_some_and(|least| least > 100.0), "{least:?}");
    // Not asked to fill, it has no least to say.
    let harness = alone(false, media_host(), egui::vec2(800.0, 800.0));
    assert_eq!(harness.state().view.least_height(), None);
}

#[test]
fn a_panel_that_fills_a_room_shorter_than_its_least_scrolls_whole() {
    // The view keeps its least: nothing is squeezed past it.
    let harness = alone(true, media_host(), egui::vec2(800.0, 120.0));
    let well = harness.get_by_role_and_label(Role::Image, WELL).rect();
    assert!(well.height() >= 90.0, "{well:?}");
}

/// The failed Honolulu picture with a regenerate button beside its zoom.
const WITH_MENDER: &str = r#"
panel_id: pic
title: "Picture"
layout: media
components:
  - slot: media
    component: view.image_canvas
    bind: { item: "brand_asset/honolulu", asset: content }
    controllers:
      - ctl.navigate
      - { pack: ctl.invoke, agent: brand-asset-maker, item: "brand_asset/honolulu", prompt: "Draw it again", label: "Regenerate" }
"#;

#[test]
fn a_failed_picture_keeps_the_controls_that_do_not_act_on_it() {
    let mut view = view_of(WITH_MENDER, None);
    view.fill_room(true);
    let harness = panel_harness(view, failed_host(), egui::vec2(800.0, 700.0));
    assert!(harness.query_by_label(COULDNT_LOAD).is_some());
    // The button that could mend it stays; the zoom row does not.
    assert!(harness.query_by_label("Regenerate").is_some());
    assert!(harness.query_by_label(ZOOM_IN).is_none());
}

/// A video on its own, with a transport.
const VIDEO: &str = r#"
panel_id: vid
title: "Video"
layout: media
components:
  - slot: media
    component: view.video
    bind: { item: "clip/a", asset: content }
    controllers: [ctl.transport]
"#;

/// A host with the video `clip/a`, whose frames can't be read when
/// `failed`.
fn video_host(failed: bool) -> FakeHost {
    let mut host = FakeHost::default();
    let mut clip = item("clip", "a", json!({"title": "A"}));
    clip.parts
        .push(SlicePart::made("content", "film/a.mp4", "video/mp4"));
    host.items.insert(clip.key.clone(), clip);
    host.durations.insert("clip/a".into(), 4000);
    if failed {
        host.frames_failed.insert("clip/a".into());
    }
    host
}

fn video(host: FakeHost) -> Harness<'static, Bench> {
    let mut view = view_of(VIDEO, None);
    view.fill_room(true);
    panel_harness(view, host, egui::vec2(800.0, 700.0))
}

#[test]
fn controls_come_back_when_the_view_returns_early_without_saying_anything() {
    let mut harness = video(video_host(true));
    assert!(harness.query_by_label("Play").is_none());
    // The slice now waits: the view returns early, so what it said
    // before is not held against it.
    harness.state_mut().host.pending = true;
    harness.state_mut().view.refresh();
    harness.run_ok();
    harness.run_ok();
    assert!(harness.query_by_label("Play").is_some());
    // Drawn again, it says it again.
    harness.state_mut().host.pending = false;
    harness.state_mut().view.refresh();
    harness.run_ok();
    harness.run_ok();
    assert!(harness.query_by_label("Play").is_none());
}

#[test]
fn a_playing_video_that_turns_out_not_to_show_stops() {
    let mut harness = video(video_host(false));
    harness.get_by_label("Play").click();
    // Two frames: run to its end, it would rest there, not playing.
    harness.run_steps(2);
    assert!(harness.state().view.view_state().playback["media"].playing);
    harness
        .state_mut()
        .host
        .frames_failed
        .insert("clip/a".into());
    harness.run_ok();
    harness.run_ok();
    assert!(harness.query_by_label("Play").is_none());
    assert!(!harness.state().view.view_state().playback["media"].playing);
}

/// A video over a table, each in a pane.
const STACKED: &str = r#"
panel_id: stacked
title: "Stacked"
layout: { split: { direction: vertical, a: clip, b: list } }
components:
  - slot: clip
    component: view.video
    bind: { item: "clip/a", asset: content }
    controllers: [ctl.transport]
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
"#;

#[test]
fn a_video_in_a_pane_beside_another_keeps_a_pane_as_tall_as_it_draws() {
    let host = || {
        let mut host = video_host(false);
        host.frames
            .insert("clip/a".into(), egui::TextureId::Managed(0));
        host.schemas = FakeHost::brand().schemas;
        host
    };
    assert_eq!(
        super::panel_fit::cuts_at_each_size(STACKED, host),
        Vec::<String>::new()
    );
}

#[test]
fn the_least_is_said_only_once_drawn_filling_and_counts_what_stands_over_the_view() {
    // Not drawn yet.
    let mut view = view_of(ALONE, None);
    view.fill_room(true);
    assert_eq!(view.least_height(), None);
    // A panel that isn't one view (a split) never fills, asked or not.
    let mut split = view_of(STACKED, None);
    split.fill_room(true);
    let mut host = video_host(false);
    host.schemas = FakeHost::brand().schemas;
    let harness = panel_harness(split, host, egui::vec2(800.0, 700.0));
    assert_eq!(harness.state().view.least_height(), None);
    // A header over the view is part of what it needs.
    let headed = ALONE.replace(
        "components:",
        "header:\n  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: \"brand_asset/honolulu\", label: Redraw, prompt: Go }]\ncomponents:",
    );
    let least = |yaml: &str| {
        let mut view = view_of(yaml, None);
        view.fill_room(true);
        let harness = panel_harness(view, media_host(), egui::vec2(800.0, 700.0));
        harness.state().view.least_height().expect("filled")
    };
    assert!(least(&headed) > least(ALONE) + 20.0);
}

/// A sound alone, with a transport.
const SOUND: &str = r#"
panel_id: snd
title: "Sound"
layout: media
components:
  - slot: media
    component: view.audio
    bind: { item: "sfx/jump", asset: content }
    controllers: [ctl.transport]
"#;

/// A host with the sound `sfx/jump`.
fn sound_host() -> FakeHost {
    let mut host = FakeHost::default();
    let mut jump = item("sfx", "jump", json!({"title": "Jump"}));
    jump.parts
        .push(SlicePart::made("content", "sfx/jump.wav", "audio/wav"));
    host.items.insert(jump.key.clone(), jump);
    host.durations.insert("sfx/jump".into(), 2000);
    host
}

#[test]
fn a_sound_needs_the_same_in_any_room() {
    let at = |height: f32| {
        let mut view = view_of(SOUND, None);
        view.fill_room(true);
        let harness = panel_harness(view, sound_host(), egui::vec2(800.0, height));
        harness.state().view.least_height()
    };
    assert!(at(500.0).is_some());
    assert_eq!(at(500.0), at(900.0));
}
