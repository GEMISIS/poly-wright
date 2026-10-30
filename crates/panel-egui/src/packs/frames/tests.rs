use std::collections::BTreeMap;

use egui_kittest::kittest::Queryable;
use panel_spec::slice::SlicePart;
use panel_spec::{Binding, EditPolicy};

use super::*;
use crate::tests::media_panels::{frame_items_host, frame_picked};
use crate::tests::{FakeHost, item, pack_cx, panel_harness, view_of};
use crate::theme::Theme;

fn linked(from: ItemRef) -> Binding {
    Binding::new(Source::Linked {
        from,
        link: "frames".into(),
    })
}

#[test]
fn the_sprite_is_the_one_the_frames_are_linked_from() {
    let state = ViewState::default();
    let by_key = linked(ItemRef::Key("sprite/hero".into()));
    assert_eq!(
        sprite(Some(&by_key), &state),
        Some(("sprite/hero".into(), "frames".into()))
    );
    let by_selection = linked(ItemRef::Selection("picked".into()));
    assert_eq!(sprite(Some(&by_selection), &state), None);
    let mut state = ViewState::default();
    state.select("picked", vec!["sprite/villain".into()]);
    assert_eq!(
        sprite(Some(&by_selection), &state).unwrap().0,
        "sprite/villain"
    );
    let items = Binding::new(Source::Items {
        kind: "frame".into(),
        filter: Default::default(),
    });
    assert_eq!(sprite(Some(&items), &state), None);
    assert_eq!(sprite(None, &state), None);
}

fn frames() -> Vec<SliceItem> {
    let host = frame_items_host();
    ["frame/f0", "frame/f1", "frame/f2"]
        .iter()
        .map(|key| host.items[*key].clone())
        .collect()
}

#[test]
fn a_duplicate_shares_its_picture_and_takes_the_next_place() {
    let mut items = frames();
    // A copy already there: the next name.
    let mut copy = item("frame", "f1-copy", json!({"order": 9}));
    copy.parts.push(SlicePart {
        slot: "content".into(),
        ..SlicePart::default()
    });
    items.push(copy);
    let ordered = ordered(&items, "order");
    let made = duplicate(&ordered, 1, ("sprite/hero", "frames"), "order");
    let Mutation::CreateItem { id, fields, .. } = &made[0] else {
        panic!("a create first");
    };
    assert_eq!(id.as_deref(), Some("f1-copy2"));
    assert_eq!(fields["order"], json!(2));
    assert!(made.contains(&Mutation::SetAsset {
        item: "frame/f1-copy2".into(),
        slot: "content".into(),
        path: "hero/1.png".into(),
    }));
    assert!(made.contains(&Mutation::AddLink {
        from: "sprite/hero".into(),
        link: "frames".into(),
        to: "frame/f1-copy2".into(),
    }));
    // The frames after it move one along; the old copy (place 3) goes to 4.
    assert!(made.contains(&Mutation::SetField {
        item: "frame/f2".into(),
        path: "/order".into(),
        value: json!(3),
    }));
    assert!(made.contains(&Mutation::SetField {
        item: "frame/f1-copy".into(),
        path: "/order".into(),
        value: json!(4),
    }));
    // A copy of a copy with no picture names no asset.
    let made = duplicate(&ordered, 3, ("sprite/hero", "frames"), "order");
    assert!(!made.iter().any(|m| matches!(m, Mutation::SetAsset { .. })));
}

fn feed(slice: &ModelSlice, state: &mut ViewState, response: ViewResponse) -> PackOutput {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.sprite_frames");
    let binding = linked(ItemRef::Key("sprite/hero".into()));
    let cx = pack_cx(&theme, &host, &attached, &decls, Some(&binding));
    SpriteFrames.handle_input(&cx, state, slice, &response)
}

#[test]
fn a_click_picks_and_a_drag_reorders_unless_refused() {
    let slice = ModelSlice::Collection { items: frames() };
    let mut state = ViewState::default();
    let click = ViewResponse {
        clicked: Some("frame/f2".into()),
        ..ViewResponse::default()
    };
    assert!(feed(&slice, &mut state, click).is_empty());
    assert_eq!(
        state.components["main/ctl.sprite_frames"]["frame"],
        json!("frame/f2")
    );
    let drag = ViewResponse {
        reorder: Some(Reorder {
            key: "frame/f2".into(),
            to: 0,
        }),
        ..ViewResponse::default()
    };
    let out = feed(&slice, &mut state, drag.clone());
    assert_eq!(out.mutations.len(), 3);
    let mut locked = frames();
    locked[0].policy = EditPolicy::Derived;
    let locked = ModelSlice::Collection { items: locked };
    assert!(feed(&locked, &mut state, drag.clone()).is_empty());
    assert!(feed(&ModelSlice::Pending, &mut state, drag).is_empty());
}

#[test]
fn frames_that_are_not_a_sprites_or_are_refused_say_why() {
    let sheet = r#"
panel_id: sheet
title: "Sheet"
layout: { single: strip }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { items: [frame] }
    controllers: [ctl.sprite_frames]
"#;
    let harness = panel_harness(
        view_of(sheet, None),
        frame_items_host(),
        egui::vec2(600.0, 400.0),
    );
    // On a sheet's frames that are no sprite's, the controls could change
    // nothing: none are drawn, and no note says so in jargon (live run 6).
    assert!(harness.query_by_label(PICK).is_none());
    assert!(
        harness
            .query_by_label_contains("Frames can be changed")
            .is_none()
    );
    let mut host = frame_items_host();
    host.items.get_mut("frame/f0").unwrap().policy = EditPolicy::Derived;
    let linked = sheet.replace(
        "{ items: [frame] }",
        "{ linked: [\"sprite/hero\", frames] }",
    );
    let harness = panel_harness(view_of(&linked, None), host, egui::vec2(600.0, 400.0));
    assert!(
        harness
            .query_by_label("These frames are derived, so they cannot be changed here")
            .is_some()
    );
}

#[test]
fn a_sprite_s_frames_with_no_sprite_picked_draw_no_controls() {
    let yaml = r#"
panel_id: hero
title: "Hero"
layout: { single: strip }
selections:
  sprite: { kind: sprite }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { linked: [$sprite, frames] }
    controllers: [ctl.sprite_frames]
"#;
    let harness = panel_harness(
        view_of(yaml, None),
        frame_items_host(),
        egui::vec2(600.0, 400.0),
    );
    assert!(harness.query_by_label(PICK).is_none());
    assert!(harness.query_by_label("Move earlier").is_none());
}

#[test]
fn the_first_frame_cannot_move_earlier_nor_the_last_later() {
    let yaml = r#"
panel_id: hero
title: "Hero"
layout: { single: strip }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { linked: ["sprite/hero", frames] }
    controllers: [{ pack: ctl.sprite_frames, order_field: order, duration_field: duration_ms }]
"#;
    // The strip plays no frame items, so the picks are the pack's state.
    let harness = panel_harness(
        view_of(yaml, Some(frame_picked("frame/f0"))),
        frame_items_host(),
        egui::vec2(600.0, 400.0),
    );
    use egui_kittest::kittest::NodeT;
    let earlier = harness.get_by_label("Move earlier");
    assert!(earlier.accesskit_node().is_disabled());
    let harness = panel_harness(
        view_of(yaml, Some(frame_picked("frame/f2"))),
        frame_items_host(),
        egui::vec2(600.0, 400.0),
    );
    let later = harness.get_by_label("Move later");
    assert!(later.accesskit_node().is_disabled());
}
