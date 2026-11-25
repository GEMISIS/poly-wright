//! A sound and a clip as an arrangement compiles them when their piece
//! says a part of them is dragged out (`select`): the strip plays and
//! scrubs as ever, a drag along it selects a stretch of time into the
//! piece's own selection, and the button of the agent that makes the
//! piece hands that stretch over.

use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{Region, SlicePart};
use serde_json::json;

use super::media_panels::drag;
use super::*;
use crate::packs::region::{describe, whole};

/// One take's sound or clip, as its kind's own panel has it.
fn take(view: &str) -> String {
    format!(
        r#"
panel_id: takes
title: "Takes"
layout: {{ single: take_media }}
selections:
  take_media_part: {{ of: take_media, shape: time_range }}
components:
  - slot: take_media
    component: {view}
    bind: {{ item: "take/one", asset: media }}
    controllers:
      - {{ pack: ctl.select_region, into: take_media_part }}
      - ctl.transport
      - {{ pack: ctl.invoke, agent: maker, item: "take/one", slot: media,
          slice: $take_media_part, prompt: "Make {{{{item.title}}}}'s media.", label: "Generate" }}
"#
    )
}

/// A host with the take, its file of `mime` two seconds long.
fn host(mime: &str) -> FakeHost {
    let mut host = FakeHost::default();
    let mut one = item("take", "one", json!({"title": "Take one"}));
    one.parts
        .push(SlicePart::made("media", "takes/one.bin", mime));
    host.items.insert(one.key.clone(), one);
    host.durations.insert("take/one".into(), 2000);
    host
}

fn picked(harness: &Harness<'static, Bench>) -> Option<Region> {
    let state = harness.state().view.view_state();
    state.region("take_media_part").cloned()
}

#[test]
fn a_stretch_dragged_out_of_a_sound_or_a_clip_is_handed_to_its_agent() {
    for (view, mime) in [("view.audio", "audio/wav"), ("view.video", "video/mp4")] {
        // A window tall enough that the button under a clip is in it.
        let panel = view_of(&take(view), None);
        let mut harness = panel_harness(panel, host(mime), egui::vec2(700.0, 900.0));
        assert_eq!(picked(&harness), None, "{view}");
        let nothing = whole(Some(panel_spec::spec::RegionShape::TimeRange));
        assert!(harness.query_by_label(nothing).is_some(), "{view}");
        // It plays as ever: the transport is part of it.
        assert!(harness.query_by_label("Play").is_some(), "{view}");
        let strip = harness
            .get_by_role_and_label(Role::Slider, "Timeline, 0:02.0")
            .rect();
        let from = strip.left_center() + egui::vec2(strip.width() * 0.25, 0.0);
        let to = strip.left_center() + egui::vec2(strip.width() * 0.75, 0.0);
        drag(&mut harness, from, to);
        let stretch = picked(&harness).expect("a stretch was selected");
        let Region::TimeRange { start_ms, end_ms } = stretch else {
            panic!("a stretch of time: {stretch:?}");
        };
        // The drag is one once the pointer has moved, a step in.
        assert!((400..=800).contains(&start_ms), "{view}: {start_ms}");
        assert!((1400..=1600).contains(&end_ms), "{view}: {end_ms}");
        assert!(harness.query_by_label(&describe(&stretch)).is_some());
        harness
            .get_by_role_and_label(Role::Button, "Generate")
            .click();
        harness.run_ok();
        let taken = harness.state_mut().taken();
        assert!(taken.errors.is_empty(), "{:?}", taken.errors);
        let ask = taken.invokes.last().expect("the agent was asked");
        assert_eq!(ask.agent, "maker");
        assert_eq!(ask.region, Some(stretch));
        assert_eq!(ask.slot.as_deref(), Some("media"));
        // Selecting is never a change.
        assert!(taken.submissions.is_empty());
    }
}
