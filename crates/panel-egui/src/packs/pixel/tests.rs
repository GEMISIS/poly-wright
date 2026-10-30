use std::collections::BTreeMap;
use std::sync::Arc;

use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::EditPolicy;
use panel_spec::raster::Raster;
use panel_spec::slice::{LayerInfo, PartStatus};

use super::*;
use crate::tests::media_panels::{BRAND_MEDIA, drag, media_host};
use crate::tests::{FakeHost, item, pack_cx, panel_harness, view_of};
use crate::theme::Theme;

fn picture(working: Option<WorkingInfo>) -> ModelSlice {
    let mut one = item("art", "a", serde_json::json!({}));
    let mut part = SlicePart::made("content", "a.png", "image/png");
    part.working = working;
    one.parts.push(part);
    ModelSlice::Asset {
        item: one,
        slot: "content".into(),
    }
}

fn strokes(id: &str, actor: Actor, ops: usize) -> LayerInfo {
    let op = json!({"op": "set", "points": [[0, 0]], "color": "#000000"});
    LayerInfo {
        id: id.into(),
        kind: LayerKind::Strokes,
        actor,
        visible: true,
        payload: json!({ "ops": vec![op; ops] }),
    }
}

fn dot() -> StrokeOp {
    StrokeOp::Set {
        points: vec![[1, 1]],
        color: "#ff0000".into(),
        size: 1,
    }
}

#[test]
fn there_is_nothing_to_paint_without_a_made_picture_or_with_a_refusing_policy() {
    assert_eq!(
        target(&ModelSlice::Pending, &Value::Null).unwrap_err(),
        NO_PICTURE
    );
    let ModelSlice::Asset { mut item, slot } = picture(None) else {
        unreachable!()
    };
    item.parts[0].status = PartStatus::Missing;
    let unmade = ModelSlice::Asset {
        item: item.clone(),
        slot: slot.clone(),
    };
    assert_eq!(target(&unmade, &Value::Null).unwrap_err(), NO_PICTURE);
    item.parts[0].status = PartStatus::Made;
    item.policy = EditPolicy::Locked;
    let locked = ModelSlice::Asset { item, slot };
    assert_eq!(target(&locked, &Value::Null).unwrap_err(), "Art is locked");
    assert!(target(&picture(None), &Value::Null).is_ok());
}

#[test]
fn the_first_stroke_adds_a_layer_and_later_ones_update_it() {
    let slice = picture(None);
    let (item, part) = target(&slice, &Value::Null).unwrap();
    let (first, id, ops) = layer_mutation(item, &part, None, dot());
    assert!(matches!(first, Mutation::AddEditLayer { .. }));
    assert_eq!(id, "user-1");
    // Before the slice catches up, the pending layer is updated.
    let (second, _, ops) = layer_mutation(item, &part, Some((id.clone(), ops)), dot());
    let Mutation::UpdateLayer { payload, layer, .. } = second else {
        panic!("an update");
    };
    assert_eq!(layer, "user-1");
    assert_eq!(StrokesPayload::of(&payload).ops.len(), 2);
    assert_eq!(ops.ops.len(), 2);
    // The topmost of the user's own strokes layers is the one updated.
    let agent = Actor::Agent {
        id: "maker".into(),
        run: None,
    };
    let working = WorkingInfo {
        layers: vec![
            strokes("user-1", Actor::User, 3),
            strokes("user-2", Actor::User, 1),
            strokes("agent-1", agent.clone(), 1),
        ],
        ..WorkingInfo::default()
    };
    let slice = picture(Some(working));
    let (item, part) = target(&slice, &Value::Null).unwrap();
    let (update, id, ops) = layer_mutation(item, &part, None, dot());
    assert!(matches!(update, Mutation::UpdateLayer { .. }));
    assert_eq!(id, "user-2");
    assert_eq!(ops.ops.len(), 2);
    // An agent's layer named like the user's first one: a fresh id.
    let taken = WorkingInfo {
        layers: vec![strokes("user-1", agent, 1)],
        ..WorkingInfo::default()
    };
    let slice = picture(Some(taken));
    let (item, part) = target(&slice, &Value::Null).unwrap();
    let (_, id, _) = layer_mutation(item, &part, None, dot());
    assert_eq!(id, "user-2");
}

/// Run `response` through the pack with the tool `tool`, returning what it
/// emitted and the view state after.
fn feed(
    host: &FakeHost,
    slice: &ModelSlice,
    state: &mut ViewState,
    response: ViewResponse,
) -> PackOutput {
    let theme = Theme::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.pixel_edit");
    let cx = pack_cx(&theme, host, &attached, &decls, None);
    PixelEdit.handle_input(&cx, state, slice, &response)
}

fn with_tool(tool: &str) -> ViewState {
    let mut state = ViewState::default();
    state.components.insert(
        "main".into(),
        json!({"tool": tool, "color": "#00ff00", "size": 2}),
    );
    state
}

#[test]
fn each_tool_turns_a_gesture_into_its_op() {
    let host = FakeHost::default();
    let slice = picture(None);
    let stroke = ViewResponse {
        stroke: Some(vec![[0, 0], [3, 0]]),
        ..ViewResponse::default()
    };
    let tap = ViewResponse {
        tap: Some([2, 2]),
        ..ViewResponse::default()
    };
    let op_of = |out: PackOutput| match &out.mutations[..] {
        [Mutation::AddEditLayer { layer, .. }] => StrokesPayload::of(&layer.payload).ops[0].clone(),
        other => panic!("one new layer: {other:?}"),
    };
    let set = op_of(feed(
        &host,
        &slice,
        &mut with_tool("pencil"),
        stroke.clone(),
    ));
    assert!(matches!(set, StrokeOp::Set { size: 2, .. }));
    let erase = op_of(feed(
        &host,
        &slice,
        &mut with_tool("eraser"),
        stroke.clone(),
    ));
    assert!(matches!(erase, StrokeOp::Erase { .. }));
    let dot = op_of(feed(&host, &slice, &mut with_tool("pencil"), tap.clone()));
    assert!(matches!(dot, StrokeOp::Set { ref points, .. } if points == &vec![[2, 2]]));
    let rub = op_of(feed(&host, &slice, &mut with_tool("eraser"), tap.clone()));
    assert!(matches!(rub, StrokeOp::Erase { .. }));
    let fill = op_of(feed(&host, &slice, &mut with_tool("fill"), tap.clone()));
    assert!(matches!(fill, StrokeOp::Fill { at: [2, 2], .. }));
    // The defaults: a black pencil, one pixel.
    let plain = op_of(feed(
        &host,
        &slice,
        &mut ViewState::default(),
        stroke.clone(),
    ));
    assert!(matches!(plain, StrokeOp::Set { size: 1, ref color, .. } if color == "#000000"));
    // Select, a stroke with the fill tool, or nothing: no op.
    assert!(feed(&host, &slice, &mut with_tool("select"), stroke.clone()).is_empty());
    assert!(feed(&host, &slice, &mut with_tool("fill"), stroke).is_empty());
    assert!(
        feed(
            &host,
            &slice,
            &mut with_tool("pencil"),
            ViewResponse::default()
        )
        .is_empty()
    );
    // A refusing slice: nothing.
    assert!(feed(&host, &ModelSlice::Pending, &mut with_tool("pencil"), tap).is_empty());
}

#[test]
fn the_picker_takes_the_color_under_the_pointer_into_the_hand() {
    let mut host = FakeHost::default();
    let mut pixels = Raster::new(4, 4);
    pixels.put([2, 2], [255, 0, 0, 255]);
    host.rasters.insert("art/a".into(), Arc::new(pixels));
    let slice = picture(None);
    let tap = |at| ViewResponse {
        tap: Some(at),
        ..ViewResponse::default()
    };
    let mut state = with_tool("picker");
    assert!(feed(&host, &slice, &mut state, tap([2, 2])).is_empty());
    assert_eq!(state.components["main"]["color"], json!("#ff0000"));
    // Off the picture, or with no pixels, the hand keeps its color.
    feed(&host, &slice, &mut state, tap([9, 9]));
    assert_eq!(state.components["main"]["color"], json!("#ff0000"));
    let mut state = with_tool("picker");
    feed(&FakeHost::default(), &slice, &mut state, tap([2, 2]));
    assert_eq!(state.components["main"]["color"], json!("#00ff00"));
    // A canvas state that is not an object is replaced.
    let mut state = ViewState::default();
    state.components.insert("main".into(), json!(3));
    state.components.get_mut("main").unwrap();
    let theme = Theme::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.pixel_edit");
    let cx = pack_cx(&theme, &host, &attached, &decls, None);
    assert_eq!(brush(&mut state, &cx).0, "pencil");
}

#[test]
fn strokes_in_quick_succession_go_to_the_layer_being_added() {
    let host = FakeHost::default();
    let slice = picture(None);
    let mut state = with_tool("pencil");
    let stroke = ViewResponse {
        stroke: Some(vec![[0, 0]]),
        ..ViewResponse::default()
    };
    let first = feed(&host, &slice, &mut state, stroke.clone());
    assert!(matches!(first.mutations[0], Mutation::AddEditLayer { .. }));
    let second = feed(&host, &slice, &mut state, stroke.clone());
    let Mutation::UpdateLayer { payload, .. } = &second.mutations[0] else {
        panic!("an update of the layer being added");
    };
    assert_eq!(StrokesPayload::of(payload).ops.len(), 2);
    // Once the item moves on, the slice is the truth: here the layer was
    // removed, so the next stroke adds one again.
    let ModelSlice::Asset { mut item, slot } = slice else {
        unreachable!()
    };
    item.version += 2;
    let moved = ModelSlice::Asset { item, slot };
    let third = feed(&host, &moved, &mut state, stroke);
    assert!(matches!(third.mutations[0], Mutation::AddEditLayer { .. }));
}

#[test]
fn layers_are_named_by_who_made_them() {
    let agent = Actor::Agent {
        id: "brand-asset-maker".into(),
        run: None,
    };
    assert_eq!(layer_name(&Actor::User, LayerKind::Strokes), "Your strokes");
    assert_eq!(
        layer_name(&agent, LayerKind::Image),
        "Brand asset maker picture"
    );
    assert_eq!(
        layer_name(&Actor::External, LayerKind::Mask),
        "Outside mask"
    );
    assert_eq!(
        layer_name(&Actor::System, LayerKind::TransformOp),
        "Outside transform"
    );
}

#[test]
fn the_tool_palette_and_brush_are_the_canvas_state() {
    let mut harness = panel_harness(
        view_of(BRAND_MEDIA, None),
        media_host(),
        egui::vec2(1000.0, 1400.0),
    );
    assert!(harness.query_by_label(NOTHING_TO_SAVE).is_some());
    harness.get_by_label("Fill").click();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::Button, "Color #ff3b30")
        .click();
    harness.run_ok();
    let canvas = |harness: &egui_kittest::Harness<'static, crate::tests::Bench>| {
        harness.state().view.view_state().components["preview"].clone()
    };
    assert_eq!(canvas(&harness)["tool"], json!("fill"));
    assert_eq!(canvas(&harness)["color"], json!("#ff3b30"));
    let slider = harness.get_by_role_and_label(Role::Slider, "Brush").rect();
    drag(&mut harness, slider.left_center(), slider.center());
    assert!(
        canvas(&harness)["size"]
            .as_u64()
            .is_some_and(|size| size > 1)
    );
    // A fill on the picture adds a layer.
    let picture = harness
        .get_by_role_and_label(Role::Image, "Honolulu shoreline reference (honolulu.png)")
        .rect();
    harness.hover_at(picture.center());
    harness.drag_at(picture.center());
    harness.run_ok();
    harness.drop_at(picture.center());
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert!(matches!(
        taken.mutations()[..],
        [Mutation::AddEditLayer { .. }]
    ));
}

#[test]
fn the_canvas_state_is_made_an_object_when_it_is_not() {
    let host = FakeHost::default();
    let mut state = ViewState::default();
    state.components.insert("main".into(), json!("odd"));
    let slice = picture(None);
    let out = feed(
        &host,
        &slice,
        &mut state,
        ViewResponse {
            tap: Some([0, 0]),
            ..ViewResponse::default()
        },
    );
    assert_eq!(out.mutations.len(), 1);
    assert!(state.components["main"].is_object());
}

#[test]
fn a_remembered_version_without_a_layer_is_no_pending_layer() {
    let host = FakeHost::default();
    let slice = picture(None);
    let mut state = with_tool("pencil");
    state
        .components
        .insert("main/ctl.pixel_edit".into(), json!({"version": 1}));
    let out = feed(
        &host,
        &slice,
        &mut state,
        ViewResponse {
            tap: Some([0, 0]),
            ..ViewResponse::default()
        },
    );
    assert!(matches!(out.mutations[0], Mutation::AddEditLayer { .. }));
}
