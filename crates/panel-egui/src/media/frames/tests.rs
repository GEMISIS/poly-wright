use std::collections::BTreeMap;

use crate::view::ViewHost;
use egui::{Role, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{PartStatus, Playback, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::contracts::{hero, incomplete, spec, sprite_index};
use crate::tests::{FakeHost, ViewBench, item, view_harness};

/// A frame item, as sprites were once kept: its own picture, its place
/// and length its fields.
fn frame_item(id: &str, fields: serde_json::Value) -> SliceItem {
    let mut one = item("frame", id, fields);
    one.parts.push(SlicePart::made(
        "content",
        &format!("{id}.png"),
        "image/png",
    ));
    one
}

/// Three frame items, the old shape.
fn three() -> ModelSlice {
    ModelSlice::Collection {
        items: vec![
            frame_item("c", json!({"order": 2})),
            frame_item("a", json!({"order": 0, "duration_ms": 50})),
            frame_item("b", json!({"order": 1})),
        ],
    }
}

/// A plain picture, held to no contract.
fn sheet() -> ModelSlice {
    let mut one = item("art", "sheet", json!({}));
    one.parts
        .push(SlicePart::made("content", "sheet.png", "image/png"));
    ModelSlice::Asset {
        item: one,
        slot: "content".into(),
    }
}

fn host() -> FakeHost {
    let mut host = FakeHost::default();
    host.images
        .insert("art/sheet".into(), egui::TextureId::Managed(0));
    host.sizes.insert("art/sheet".into(), [64, 32]);
    host
}

fn bench(slice: ModelSlice, props: serde_json::Value) -> ViewBench {
    let mut bench = ViewBench::new(slice).props(props);
    bench.host = host();
    bench
}

fn strip(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(SpriteSheet, bench, vec2(400.0, 300.0))
}

#[test]
fn frames_play_in_order_each_a_tick_at_the_specs_fps() {
    // Idle: four frames at the spec's 8 fps, whatever the panel says.
    let harness = strip(frog_bench(json!({"fps": 10})));
    let timeline = harness.state().responses[0].timeline.unwrap();
    assert_eq!(timeline.duration_ms, 4 * 125);
    assert_eq!(timeline.step_ms, 125);
    let first = harness
        .get_by_role_and_label(Role::Button, "Frame 1")
        .rect();
    let second = harness
        .get_by_role_and_label(Role::Button, "Frame 2")
        .rect();
    assert!(second.left() > first.left());
    assert_eq!(harness.query_all_by_label("125 ms").count(), 4);
    assert!(harness.query_by_label("100 ms").is_none());
}

/// The invalid notice, with the sprite's first problem, and no frame.
fn invalid_with(harness: &egui_kittest::Harness<'static, ViewBench>, problem: &str) {
    assert!(harness.query_by_label(INVALID_SPRITE).is_some());
    assert!(
        harness
            .query_all_by_label_contains(problem)
            .next()
            .is_some(),
        "{problem:?} is said"
    );
    assert!(harness.query_by_label("Frame 1").is_none());
    assert!(harness.query_by_label("Nothing here").is_none());
}

#[test]
fn frame_items_are_no_sprite_and_show_the_notice_not_frames() {
    // Sprites were once a sprite item's linked frame items, each its own
    // picture with an `order` and a `duration_ms`: that shape holds to no
    // contract, so both views say so, never play it.
    let harness = strip(bench(three(), json!({"fps": 10})));
    invalid_with(&harness, "a list of items");
    assert!(harness.query_by_label("50 ms").is_none());
    let harness = animation(bench(three(), json!({})));
    invalid_with(&harness, "a list of items");
    assert!(harness.query_by_label_contains("of 3").is_none());
    // A field or a value is no part either.
    let field = ModelSlice::Field {
        item: "sprite/hero".into(),
        path: "/frames".into(),
        value: json!([]),
    };
    invalid_with(&strip(bench(field, json!({}))), "one field");
}

#[test]
fn a_plain_sheet_is_not_cut_by_the_panels_frame_size() {
    // A picture held to no contract was once cut into equal frames, as
    // tall as the sheet or as the `frame_width`/`frame_height` props said:
    // now its problem is shown, and the props change nothing.
    let harness = strip(bench(sheet(), json!({})));
    invalid_with(&harness, "names no contract");
    let harness = strip(bench(
        sheet(),
        json!({"frame_width": 16, "frame_height": 16}),
    ));
    invalid_with(&harness, "names no contract");
    assert!(harness.query_by_label("Frame 8").is_none());
    let harness = animation(bench(sheet(), json!({})));
    invalid_with(&harness, "names no contract");
    // A sheet not made yet has nothing to read: it says so.
    let ModelSlice::Asset { mut item, slot } = sheet() else {
        unreachable!()
    };
    item.parts[0].status = panel_spec::slice::PartStatus::Missing;
    let harness = strip(bench(ModelSlice::Asset { item, slot }, json!({})));
    assert!(harness.query_by_label("Not made yet").is_some());
    assert!(harness.query_by_label(INVALID_SPRITE).is_none());
}

#[test]
fn which_frame_shows_when() {
    let frame = |duration_ms| Frame {
        key: String::new(),
        item: String::new(),
        slot: String::new(),
        picture: true,
        uv: whole(),
        shape: 1.0,
        duration_ms,
    };
    let frames = [frame(100), frame(50)];
    assert_eq!(frame_at(&frames, 0), 0);
    assert_eq!(frame_at(&frames, 120), 1);
    assert_eq!(frame_at(&frames, 160), 0);
    assert_eq!(frame_at(&[frame(0)], 5), 0);
}

#[test]
fn a_click_picks_a_frame_and_the_selected_and_playing_ones_are_lit() {
    let mut bench = frog_bench(json!({}));
    bench.selected = vec!["hero/frog#idle-1".into()];
    bench.needs.transport = true;
    bench.playback = Playback {
        position_ms: 0,
        playing: true,
    };
    let mut harness = strip(bench);
    let lit = |harness: &egui_kittest::Harness<'static, ViewBench>, name: &str| {
        harness
            .get_by_role_and_label(Role::Button, name)
            .accesskit_node()
            .toggled()
    };
    let (on, off) = (
        Some(egui::accesskit::Toggled::True),
        Some(egui::accesskit::Toggled::False),
    );
    assert_eq!(lit(&harness, "Frame 1"), on);
    assert_eq!(lit(&harness, "Frame 2"), on);
    assert_eq!(lit(&harness, "Frame 3"), off);
    harness
        .get_by_role_and_label(Role::Button, "Frame 3")
        .click();
    harness.run_ok();
    let clicked = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.clicked.clone());
    assert_eq!(clicked.as_deref(), Some("hero/frog#idle-2"));
}

#[test]
fn frames_drag_to_reorder_when_wanted() {
    let mut bench = frog_bench(json!({}));
    bench.needs.reorder = true;
    let mut harness = strip(bench);
    let from = harness
        .get_by_role_and_label(Role::Button, "Frame 1")
        .rect()
        .center();
    let to = harness
        .get_by_role_and_label(Role::Button, "Frame 3")
        .rect()
        .center();
    crate::tests::media_panels::drag(&mut harness, from, to);
    let reorder = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.reorder.clone());
    assert_eq!(reorder.map(|r| r.to), Some(2));
}

#[test]
fn empty_and_pending_strips_say_so() {
    let empty = ModelSlice::Empty {
        hint: String::new(),
    };
    let harness = strip(bench(empty, json!({})));
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = strip(bench(ModelSlice::Pending, json!({})));
    assert!(harness.query_by_label("Working on it...").is_some());
}

fn animation(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(Animation, bench, vec2(400.0, 500.0))
}

#[test]
fn an_animation_plays_by_itself_or_follows_its_playhead() {
    let harness = animation(frog_bench(json!({})));
    assert!(harness.query_all_by_label_contains("of 4").next().is_some());
    let mut bench = frog_bench(json!({}));
    bench.needs.transport = true;
    bench.playback = Playback {
        position_ms: 130,
        playing: false,
    };
    let harness = animation(bench);
    assert!(
        harness
            .query_all_by_label_contains("Frame 2 of 4")
            .next()
            .is_some()
    );
    let timeline = harness.state().responses[0].timeline.unwrap();
    assert_eq!(timeline.duration_ms, 4 * 125);
    assert!(
        harness
            .query_all_by_label_contains("0:00.5")
            .next()
            .is_some()
    );
}

#[test]
fn an_animation_with_nothing_to_play_says_so() {
    let empty = ModelSlice::Empty {
        hint: String::new(),
    };
    let harness = animation(bench(empty, json!({})));
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = animation(bench(ModelSlice::Pending, json!({})));
    assert!(harness.query_by_label("Working on it...").is_some());
    // Made and held to its contract, with no index yet.
    let ModelSlice::Asset { mut item, slot } = indexed() else {
        unreachable!()
    };
    item.parts.remove(0);
    let mut bench = frog_bench(json!({}));
    bench.slice = ModelSlice::Asset { item, slot };
    let harness = animation(bench);
    invalid_with(&harness, "no index");
}

/// A frog as its artist writes it: the JSON index, the key pose, then the
/// 128 x 64 sheet, idle on the top row and hop below.
fn indexed() -> ModelSlice {
    let mut one = item("hero", "frog", json!({}));
    let mut index = SlicePart::made("sprite", "art/frog.json", "application/json");
    index.value = Some(json!({
        "frame_size": "32x32",
        "fps": 8,
        "sheet": "frog.png",
        "key": "frog-key.png",
        "states": [
            {"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0},
                                        {"x": 64, "y": 0}, {"x": 96, "y": 0}]},
            {"name": "hop", "fps": 4, "frames": [{"x": 0, "y": 32}, {"x": 32, "y": 32}]},
        ],
    }));
    one.parts.push(index);
    one.parts
        .push(SlicePart::made("sprite", "art/frog-key.png", "image/png"));
    one.parts
        .push(SlicePart::made("sprite", "art/frog.png", "image/png"));
    let states = json!([{"name": "idle", "frames": 4}, {"name": "hop", "frames": 2}]);
    one.specs.insert(
        "sprite".into(),
        spec(
            Contract::SpriteAnimation,
            json!({"frame_size": "32x32", "fps": 8, "states": states}),
        ),
    );
    ModelSlice::Asset {
        item: one,
        slot: "sprite".into(),
    }
}

fn frog_bench(props: serde_json::Value) -> ViewBench {
    let mut bench = bench(indexed(), props);
    bench
        .host
        .images
        .insert("hero/frog".into(), egui::TextureId::Managed(0));
    bench.host.sizes.insert("hero/frog".into(), [128, 64]);
    bench
}

#[test]
fn an_indexed_sheet_plays_its_states_cells_not_its_key_pose() {
    let harness = animation(frog_bench(json!({})));
    // Idle: four 32 x 32 cells of the top row, at the index's 8 fps.
    assert!(
        harness
            .query_all_by_label_contains(" of 4 ")
            .next()
            .is_some()
    );
    let timeline = harness.state().responses[0].timeline.unwrap();
    assert_eq!(timeline.duration_ms, 4 * 125);
    // Both states can be picked.
    assert!(harness.query_by_label("idle").is_some());
    assert!(harness.query_by_label("hop").is_some());
}

#[test]
fn the_state_picker_switches_what_plays() {
    let mut harness = animation(frog_bench(json!({})));
    harness.get_by_label("hop").click();
    harness.run_ok();
    harness.run_ok();
    assert!(
        harness
            .query_all_by_label_contains(" of 2 ")
            .next()
            .is_some()
    );
    // At hop's own 4 fps.
    let timeline = harness.state().responses.last().unwrap().timeline.unwrap();
    assert_eq!(timeline.duration_ms, 2 * 250);
    // A strip shows the state the `state` prop names first.
    let harness = strip(frog_bench(json!({"state": "hop"})));
    assert!(harness.query_by_label("Frame 2").is_some());
    assert!(harness.query_by_label("Frame 3").is_none());
}

#[test]
fn a_sprite_is_read_by_its_contract_and_nothing_else() {
    // The hero as its contract has it: a row per state, 32 px frames.
    let one = hero(sprite_index());
    let states = sprite_states(&one, "sprite", Some([128, 64]))
        .unwrap()
        .unwrap();
    let names: Vec<&str> = states.iter().map(|state| state.name.as_str()).collect();
    assert_eq!(names, ["idle", "hop"]);
    assert_eq!(states[1].cells, vec![[0, 32, 32, 32], [32, 32, 32, 32]]);
    // The spec's fps, and the index's own for a state.
    assert_eq!(states[0].fps, 8.0);
    assert_eq!(states[1].fps, 12.0);
    assert_eq!(pick_state(&states, Some("hop")), Some(1));
    assert_eq!(pick_state(&states, Some("gone")), Some(0));
    assert_eq!(pick_state(&[], None), None);
    // A frame outside the sheet, the spec's states not the index's, or a
    // frame size of its own: invalid, never cut some other way.
    let errors = sprite_states(&one, "sprite#2", Some([64, 32]))
        .unwrap()
        .unwrap_err();
    assert!(errors.iter().any(|e| e.pointer == "/states/0/frames/2"));
    let mut walk = sprite_index();
    walk["states"][1]["name"] = json!("walk");
    walk["frame_size"] = json!("16x16");
    let errors = sprite_states(&hero(walk), "sprite", None)
        .unwrap()
        .unwrap_err();
    assert!(errors.iter().any(|e| e.pointer == "/states"));
    assert!(errors.iter().any(|e| e.pointer == "/frame_size"));
    // An old index, its frames a count: not its shape.
    let mut counted = sprite_index();
    counted["states"][0]["frames"] = json!(4);
    assert!(
        sprite_states(&hero(counted), "sprite", None)
            .unwrap()
            .is_err()
    );
}

#[test]
fn a_sprite_with_no_contract_another_or_no_index_is_invalid() {
    let mut none = hero(sprite_index());
    none.specs.clear();
    let errors = sprite_states(&none, "sprite", None).unwrap().unwrap_err();
    assert!(errors[0].actual.contains("names no contract"));
    let mut other = hero(sprite_index());
    other.specs.insert(
        "sprite".into(),
        spec(Contract::TileSheet, json!({"tile_size": 16})),
    );
    assert!(sprite_states(&other, "sprite", None).unwrap().is_err());
    let mut partial = hero(sprite_index());
    partial.specs.insert(
        "sprite".into(),
        incomplete(Contract::SpriteAnimation, "states"),
    );
    let errors = sprite_states(&partial, "sprite", None)
        .unwrap()
        .unwrap_err();
    assert_eq!(errors[0].pointer, "/states");
    let mut odd = hero(sprite_index());
    odd.specs.insert(
        "sprite".into(),
        spec(Contract::SpriteAnimation, json!({"frame_size": "big"})),
    );
    let errors = sprite_states(&odd, "sprite", None).unwrap().unwrap_err();
    assert_eq!(errors[0].actual, "one it can't read");
    // Held to the contract with no index beside its pictures.
    let mut bare = hero(sprite_index());
    bare.parts.remove(0);
    let errors = sprite_states(&bare, "sprite", None).unwrap().unwrap_err();
    assert_eq!(errors[0].actual, "no index");
    // Not made: nothing to read yet.
    for part in &mut bare.parts {
        part.status = PartStatus::Missing;
    }
    assert!(sprite_states(&bare, "sprite", None).is_none());
    // A plain picture with no contract is no sprite: its problem, never
    // cut some other way.
    let plain = match sheet() {
        ModelSlice::Asset { item, .. } => item,
        _ => unreachable!(),
    };
    let errors = sprite_states(&plain, "content", None).unwrap().unwrap_err();
    assert!(errors[0].actual.contains("names no contract"));
}

#[test]
fn an_invalid_sprite_shows_why_in_both_views() {
    let mut walk = sprite_index();
    walk["states"][1]["name"] = json!("walk");
    let slice = ModelSlice::Asset {
        item: hero(walk),
        slot: "sprite".into(),
    };
    let mut bench = bench(slice.clone(), json!({}));
    bench.host.sizes.insert("character/hero".into(), [128, 64]);
    let harness = strip(bench);
    assert!(harness.query_by_label(INVALID_SPRITE).is_some());
    assert!(harness.query_by_label("Frame 1").is_none());
    let harness = animation(self::bench(slice, json!({})));
    assert!(harness.query_by_label(INVALID_SPRITE).is_some());
    assert!(
        harness
            .query_by_label(&format!("You can {}", crate::states::ASK_AGENT))
            .is_some()
    );
}

#[test]
fn a_sprite_kept_as_files_plays_its_files() {
    let mut index = sprite_index();
    index["storage"] = json!("frames");
    index["states"] = json!([
        {"name": "idle", "frames": [{"x": 0, "file": "idle-0.png"}, {"file": "idle-1.png"},
                                    {"file": "idle-2.png"}, {"file": "gone.png"}]},
        {"name": "hop", "frames": [{"file": "hop-0.png"}, {"file": "hop-1.png"}]}
    ]);
    let mut one = hero(index);
    for name in ["idle-0", "idle-1", "idle-2", "hop-0", "hop-1"] {
        let path = format!("art/hero/{name}.png");
        one.parts
            .push(SlicePart::made("sprite", &path, "image/png"));
    }
    let states = sprite_states(&one, "sprite", None).unwrap().unwrap();
    assert!(states[0].cells.is_empty());
    assert_eq!(states[0].files.len(), 4);
    let slice = ModelSlice::Asset {
        item: one,
        slot: "sprite".into(),
    };
    // The file not there is left out; each is drawn its own shape.
    let mut bench = bench(slice, json!({}));
    bench
        .host
        .sizes
        .insert("character/hero@sprite#4".into(), [32, 16]);
    let harness = strip(bench);
    assert!(harness.query_by_label("Frame 3").is_some());
    assert!(harness.query_by_label("Frame 4").is_none());
}

#[test]
fn a_sheet_of_one_state_plays_it_with_no_picker() {
    let ModelSlice::Asset { mut item, slot } = indexed() else {
        unreachable!()
    };
    item.parts[0].value = Some(json!({
        "frame_size": "32x32",
        "fps": 8,
        "sheet": "frog.png",
        "states": [{"name": "flutter", "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0}]}],
    }));
    let states = json!([{"name": "flutter", "frames": 2}]);
    item.specs.insert(
        "sprite".into(),
        spec(
            Contract::SpriteAnimation,
            json!({"frame_size": "32x32", "states": states}),
        ),
    );
    let mut bench = frog_bench(json!({}));
    bench.slice = ModelSlice::Asset { item, slot };
    let harness = animation(bench);
    assert!(
        harness
            .query_all_by_label_contains(" of 2 ")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("flutter").is_none());
}

const FROG_PART: &str = "hero/frog@sprite";

fn picked(harness: &egui_kittest::Harness<'static, ViewBench>) -> Option<FramePick> {
    crate::view::frame_picked(&harness.state().state, FROG_PART)
}

#[test]
fn a_cell_picked_on_the_sheet_plays_its_state_and_holds_its_frame() {
    // A cell of hop clicked on the raw sheet, in another view of the part.
    let mut bench = frog_bench(json!({}));
    let pick = FramePick {
        state: "hop".into(),
        frame: Some(1),
    };
    crate::view::pick_frame(&mut bench.state, FROG_PART, &pick);
    let mut harness = animation(bench);
    // On its own, it holds on the frame picked.
    assert!(
        harness
            .query_all_by_label_contains("Frame 2 of 2")
            .next()
            .is_some()
    );
    // A state's tab plays it again, and picks it for every view.
    harness.get_by_label("idle").click();
    harness.run_ok();
    harness.run_ok();
    assert_eq!(
        picked(&harness),
        Some(FramePick {
            state: "idle".into(),
            frame: None
        })
    );
    assert!(
        harness
            .query_all_by_label_contains(" of 4 ")
            .next()
            .is_some()
    );
}

#[test]
fn with_a_transport_a_picked_frame_moves_the_playhead_once() {
    let mut bench = frog_bench(json!({}));
    bench.needs.transport = true;
    let pick = FramePick {
        state: "hop".into(),
        frame: Some(1),
    };
    crate::view::pick_frame(&mut bench.state, FROG_PART, &pick);
    let mut harness = animation(bench);
    // Hop plays at 4 fps: its second frame starts at 250 ms.
    let seeks: Vec<u64> = harness
        .state()
        .responses
        .iter()
        .filter_map(|response| response.seek)
        .collect();
    assert_eq!(seeks, [250]);
    harness.run_ok();
    let again = harness
        .state()
        .responses
        .iter()
        .filter(|r| r.seek.is_some());
    assert_eq!(
        again.count(),
        1,
        "it goes there once, then follows its playhead"
    );
    // A frame past the state's end is no pick.
    let mut past = frog_bench(json!({}));
    let pick = FramePick {
        state: "hop".into(),
        frame: Some(9),
    };
    crate::view::pick_frame(&mut past.state, FROG_PART, &pick);
    let harness = animation(past);
    assert!(
        harness
            .query_all_by_label_contains(" of 2 ")
            .next()
            .is_some()
    );
}

#[test]
fn a_frame_clicked_in_a_strip_is_picked_for_every_view_of_the_part() {
    let mut harness = strip(frog_bench(json!({})));
    harness.get_by_label("Frame 3").click();
    harness.run_ok();
    assert_eq!(
        picked(&harness),
        Some(FramePick {
            state: "idle".into(),
            frame: Some(2)
        })
    );
    // The frame picked is lit; a pick of another state is not this one's.
    let lit = |harness: &egui_kittest::Harness<'static, ViewBench>, name: &str| {
        harness
            .get_by_role_and_label(Role::Button, name)
            .accesskit_node()
            .toggled()
    };
    assert_eq!(
        lit(&harness, "Frame 3"),
        Some(egui::accesskit::Toggled::True)
    );
    let mut other = frog_bench(json!({}));
    let pick = FramePick {
        state: "nope".into(),
        frame: Some(0),
    };
    crate::view::pick_frame(&mut other.state, FROG_PART, &pick);
    let harness = strip(other);
    assert_eq!(
        lit(&harness, "Frame 1"),
        Some(egui::accesskit::Toggled::False)
    );
}

#[test]
fn a_stage_filling_a_short_room_shrinks_to_leave_its_caption() {
    assert_eq!(stage_side(1000.0, f32::INFINITY, true), STAGE);
    assert_eq!(stage_side(200.0, 900.0, false), 200.0);
    assert_eq!(stage_side(1000.0, 200.0, false), STAGE);
    // Filling a tall room it takes all of it, past its square.
    assert_eq!(stage_side(200.0, 900.0, true), 900.0 - STAGE_UNDER);
    assert_eq!(stage_side(1000.0, 200.0, true), 200.0 - STAGE_UNDER);
    assert_eq!(stage_side(1000.0, 100.0, true), 100.0 - STAGE_UNDER);
    assert_eq!(stage_side(1000.0, 50.0, true), MIN_FITTED_STAGE);
}

/// The frog with a host that answers as the worker does: by the address a
/// view asks for, over the pictures it decodes (the 32 x 32 key pose and,
/// when `sheet`, the 128 x 64 sheet; never the JSON index).
fn worker_frog(sheet: bool) -> ViewBench {
    let mut bench = ViewBench::new(indexed());
    let ModelSlice::Asset { item, .. } = &bench.slice else {
        unreachable!()
    };
    bench.host.items.insert(item.key.clone(), item.clone());
    let mut pictures = BTreeMap::from([("art/frog-key.png".to_owned(), [32, 32])]);
    if sheet {
        pictures.insert("art/frog.png".to_owned(), [128, 64]);
    }
    bench.host.worker = Some(pictures);
    bench
}

#[test]
fn a_sprite_part_s_address_means_the_same_to_the_panel_and_the_worker() {
    // The bare slot is the sheet to both: the frames are cut from it.
    let harness = animation(worker_frog(true));
    assert!(harness.query_all_by_label_contains("of 4").next().is_some());
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    let host = &harness.state().host;
    let asked = host.asked.borrow().clone();
    assert!(
        asked.iter().all(|ask| ask == "hero/frog@sprite"),
        "{asked:?}"
    );
    // The numbering is shared too: the key pose is `sprite#2`, the index
    // `sprite#1` is no picture.
    assert_eq!(host.image_size("hero/frog", "sprite#2"), Some([32, 32]));
    assert!(host.image_failure("hero/frog", "sprite#1").is_some());
    assert!(host.image_failure("hero/frog", "sprite#3").is_none());
}

#[test]
fn a_sheet_that_could_not_be_loaded_says_so_instead_of_numbering_frames() {
    let harness = animation(worker_frog(false));
    assert!(harness.query_by_label(COULDNT_LOAD).is_some());
    assert!(
        harness
            .query_all_by_label_contains("Frame 1 of")
            .next()
            .is_none()
    );
    let harness = strip(worker_frog(false));
    assert!(harness.query_by_label(COULDNT_LOAD).is_some());
    assert!(harness.query_by_label("Frame 1").is_none());
    // And once it is there, the strip is its frames.
    let harness = strip(worker_frog(true));
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    assert!(harness.query_by_label("Frame 1").is_some());
}

#[test]
fn a_sprite_whose_sheet_has_not_landed_is_not_made_yet_not_unloadable() {
    // Only the index is there, so the slot's picture is the index itself.
    let ModelSlice::Asset { mut item, slot } = indexed() else {
        unreachable!()
    };
    item.parts.truncate(1);
    let bench = || {
        let mut bench = ViewBench::new(ModelSlice::Asset {
            item: item.clone(),
            slot: slot.clone(),
        });
        bench.host.items.insert(item.key.clone(), item.clone());
        bench.host.worker = Some(BTreeMap::new());
        bench
    };
    let harness = animation(bench());
    assert!(harness.query_by_label(NOT_MADE).is_some());
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    // The strip keeps its cells to click and says why they are empty.
    let harness = strip(bench());
    assert!(harness.query_by_label(NOT_MADE).is_some());
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    assert!(harness.query_by_label("Frame 1").is_some());
}

#[test]
fn one_damaged_file_of_a_sprite_kept_as_files_is_marked_on_its_own() {
    let mut index = sprite_index();
    index["storage"] = json!("frames");
    index["states"] = json!([
        {"name": "idle", "frames": [{"file": "idle-0.png"}, {"file": "idle-1.png"},
                                    {"file": "idle-2.png"}, {"file": "idle-3.png"}]},
        {"name": "hop", "frames": [{"file": "hop-0.png"}, {"file": "hop-1.png"}]}
    ]);
    let mut one = hero(index);
    let mut worker = BTreeMap::new();
    for name in ["idle-0", "idle-1", "idle-2", "idle-3", "hop-0", "hop-1"] {
        let path = format!("art/hero/{name}.png");
        one.parts
            .push(SlicePart::made("sprite", &path, "image/png"));
        // The worker could not decode the third.
        if name != "idle-2" {
            worker.insert(path, [32, 32]);
        }
    }
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: one.clone(),
        slot: "sprite".into(),
    });
    let slice_item = one.clone();
    let slice_parts = one.parts.clone();
    bench.host.items.insert(one.key.clone(), one);
    bench.host.worker = Some(worker);
    // Every frame stays: no message over the whole view, a mark on the one.
    let harness = strip(bench);
    assert!(harness.query_by_label(COULDNT_LOAD).is_none());
    // The damaged one is called so to a screen reader.
    let damaged = format!("Frame 3: {COULDNT_LOAD}");
    for frame in ["Frame 1", damaged.as_str(), "Frame 4"] {
        assert!(harness.query_by_label(frame).is_some(), "{frame}");
    }
    let host = &harness.state().host;
    let address = |name: &str| {
        let at = slice_parts
            .iter()
            .position(|part| part.path.as_deref() == Some(&format!("art/hero/{name}.png")));
        slice_item.address(at.unwrap()).unwrap()
    };
    assert!(
        host.image_failure("character/hero", &address("idle-2"))
            .is_some()
    );
    assert!(
        host.image_failure("character/hero", &address("idle-1"))
            .is_none()
    );
}

#[test]
fn a_sprite_that_failed_says_why_and_an_index_alone_asks_for_no_picture() {
    let why = "art/frog.png isn't a picture PolyWright shows.";
    for harness in [animation(worker_frog(false)), strip(worker_frog(false))] {
        assert!(harness.query_by_label(COULDNT_LOAD).is_some());
        assert!(harness.query_by_label(why).is_some());
    }
    // Only the index landed: nothing is asked for, for its JSON or its size.
    let ModelSlice::Asset { mut item, slot } = indexed() else {
        unreachable!()
    };
    item.parts.truncate(1);
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: item.clone(),
        slot,
    });
    bench.host.items.insert(item.key.clone(), item);
    bench.host.worker = Some(BTreeMap::new());
    let harness = strip(bench);
    assert!(harness.state().host.asked.borrow().is_empty());
}

#[test]
fn a_frame_that_failed_is_called_so_to_a_screen_reader() {
    let mut index = sprite_index();
    index["storage"] = json!("frames");
    index["states"] = json!([
        {"name": "idle", "frames": [{"file": "idle-0.png"}, {"file": "idle-1.png"},
                                    {"file": "idle-2.png"}, {"file": "idle-3.png"}]},
        {"name": "hop", "frames": [{"file": "hop-0.png"}, {"file": "hop-1.png"}]}
    ]);
    let mut one = hero(index);
    let mut worker = BTreeMap::new();
    for name in ["idle-0", "idle-1", "idle-2", "idle-3", "hop-0", "hop-1"] {
        let path = format!("art/hero/{name}.png");
        one.parts
            .push(SlicePart::made("sprite", &path, "image/png"));
        if name != "idle-1" {
            worker.insert(path, [32, 32]);
        }
    }
    let mut bench = ViewBench::new(ModelSlice::Asset {
        item: one.clone(),
        slot: "sprite".into(),
    });
    bench.host.items.insert(one.key.clone(), one);
    bench.host.worker = Some(worker.clone());
    let failed = format!("Frame 2: {COULDNT_LOAD}");
    let harness = strip(bench);
    assert!(harness.query_by_label("Frame 1").is_some());
    assert!(harness.query_by_label(&failed).is_some());
    // The animation names the frame it is on: the second, here.
    let mut bench = ViewBench::new(harness.state().slice.clone());
    bench.host.items = harness.state().host.items.clone();
    bench.host.worker = Some(worker);
    bench.needs.transport = true;
    bench.playback = Playback {
        position_ms: 130,
        playing: false,
    };
    let harness = animation(bench);
    let line = format!("Frame 2 of 4: {COULDNT_LOAD}");
    assert!(harness.query_all_by_label_contains(&line).next().is_some());
}

/// What the frog's raw sheet is called on a canvas.
const FROG_SHEET: &str = "frog (frog.png)";

/// The frog as a piece shown by `image.frames` is drawn: an animation
/// told what of it to `show`, in a tall room.
fn shown_as(show: &str) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(
        Animation,
        frog_bench(json!({"show": show})),
        vec2(400.0, 900.0),
    )
}

/// Where the frog's sheet's pixel `at` is on screen.
fn on_sheet(harness: &egui_kittest::Harness<'static, ViewBench>, at: [f64; 2]) -> egui::Pos2 {
    let well = harness
        .get_by_role_and_label(Role::Image, FROG_SHEET)
        .rect();
    crate::media::Viewport::new(well, [128, 64], [0.0, 0.0], 1.0).to_screen(at)
}

#[test]
fn told_to_show_both_an_animation_is_the_sheet_over_its_frames_played() {
    let mut harness = shown_as("both");
    // The raw sheet, then the states' tabs, then the stage: one view.
    let sheet = harness
        .get_by_role_and_label(Role::Image, FROG_SHEET)
        .rect();
    let tabs = harness.get_by_label("hop").rect();
    let stage = harness
        .query_all_by_role(Role::Image)
        .map(|node| node.rect())
        .find(|rect| rect.top() > sheet.bottom())
        .unwrap();
    assert!(sheet.bottom() <= tabs.top() && tabs.bottom() <= stage.top());
    assert!(
        harness
            .query_all_by_label_contains("128 x 64 px")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains(" of 4 ")
            .next()
            .is_some()
    );
    let timeline = harness.state().responses[0].timeline.unwrap();
    assert_eq!(timeline.duration_ms, 4 * 125);
    // A cell of hop clicked on the sheet plays hop, held on that frame:
    // x 32-64, y 32-64 is its second.
    let at = on_sheet(&harness, [48.0, 48.0]);
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    harness.run_ok();
    assert_eq!(
        picked(&harness),
        Some(FramePick {
            state: "hop".into(),
            frame: Some(1)
        })
    );
    assert!(
        harness
            .query_all_by_label_contains("Frame 2 of 2")
            .next()
            .is_some()
    );
    // A state's tab plays it from its start again.
    harness.get_by_label("idle").click();
    harness.run_ok();
    harness.run_ok();
    assert!(
        harness
            .query_all_by_label_contains(" of 4 ")
            .next()
            .is_some()
    );
    // It zooms only when navigation is wanted, with the sheet's own row.
    assert!(harness.query_by_label("Zoom in").is_none());
    let mut bench = frog_bench(json!({"show": "both"}));
    bench.needs.navigate = true;
    let mut harness = view_harness(Animation, bench, vec2(400.0, 900.0));
    harness.get_by_label("Zoom in").click();
    harness.run_ok();
    let zoomed = harness.state().responses.iter().find_map(|r| r.zoom);
    assert!(zoomed.is_some_and(|zoom| zoom > 1.0));
    // Still the frames' length, for the transport under both.
    assert!(
        harness
            .state()
            .responses
            .iter()
            .all(|r| r.timeline.is_some())
    );
}

#[test]
fn told_to_show_the_sheet_or_nothing_an_animation_is_that_alone() {
    // The sheet alone: no stage, no tabs, nothing to play.
    let harness = shown_as("sheet");
    assert!(
        harness
            .query_by_role_and_label(Role::Image, FROG_SHEET)
            .is_some()
    );
    assert!(harness.query_by_label("hop").is_none());
    assert!(
        harness
            .query_all_by_label_contains(" of 4 ")
            .next()
            .is_none()
    );
    assert_eq!(harness.state().responses[0].timeline, None);
    // Told nothing, or anything else, it is the frames played as it
    // always was: an old panel's animation has no sheet over it.
    for props in [json!({}), json!({"show": "play"}), json!({"show": "strip"})] {
        let harness = animation(frog_bench(props));
        assert!(
            harness
                .query_by_role_and_label(Role::Image, FROG_SHEET)
                .is_none()
        );
        assert!(
            harness
                .query_all_by_label_contains(" of 4 ")
                .next()
                .is_some()
        );
    }
}

#[test]
fn a_sprite_not_made_or_not_readable_says_so_once_with_its_sheet() {
    // Not made: said once, where the frames would play, with no well of
    // a sheet over it; the sheet alone says it itself.
    let unmade = |show: &str| {
        let mut bench = frog_bench(json!({"show": show}));
        let ModelSlice::Asset { item, .. } = &mut bench.slice else {
            unreachable!()
        };
        item.parts.clear();
        view_harness(Animation, bench, vec2(400.0, 900.0))
    };
    assert_eq!(unmade("both").query_all_by_label("Not made yet").count(), 1);
    assert_eq!(
        unmade("sheet").query_all_by_label("Not made yet").count(),
        1
    );
    // An index that doesn't hold to its spec: the notice once, over the
    // sheet as it is, and nothing played under it.
    let mut bench = frog_bench(json!({"show": "both"}));
    let ModelSlice::Asset { item, .. } = &mut bench.slice else {
        unreachable!()
    };
    item.parts[0].value = Some(json!({"frame_size": "32x32", "fps": 8, "sheet": "frog.png",
        "states": [{"name": "idle", "frames": 4}, {"name": "hop", "frames": 2}]}));
    let mut harness = view_harness(Animation, bench, vec2(400.0, 900.0));
    assert_eq!(harness.query_all_by_label(INVALID_SPRITE).count(), 1);
    assert!(
        harness
            .query_all_by_label_contains("same as above")
            .next()
            .is_none()
    );
    let sheet = harness
        .get_by_role_and_label(Role::Image, FROG_SHEET)
        .rect();
    assert!(sheet.top() > harness.get_by_label(INVALID_SPRITE).rect().bottom());
    assert!(harness.query_by_label("hop").is_none());
    // Its cells are unmarked: a click on one picks nothing.
    let at = on_sheet(&harness, [48.0, 48.0]);
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    assert_eq!(picked(&harness), None);
    // A slice that is no part has no sheet to show: its notice alone.
    for show in ["both", "sheet"] {
        let harness = animation(bench_of(three(), show));
        invalid_with(&harness, "a list of items");
        assert_eq!(harness.query_all_by_role(Role::Image).count(), 0);
    }
}

/// A bench of `slice` told what to `show`.
fn bench_of(slice: ModelSlice, show: &str) -> ViewBench {
    bench(slice, json!({"show": show}))
}
