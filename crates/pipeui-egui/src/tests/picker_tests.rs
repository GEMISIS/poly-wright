//! The pickers around a document element: `segmented`, `swatches` and
//! `layer_list`, and the button's `enabled` and `value`.

use egui::{Color32, ColorImage, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::editing::{json_on, press, press_button, raw, rect_of, set};
use super::graph_tests::double_click_at;
use super::*;
use crate::host::ImageKey;

/// The values emitted on `port`, in order; every event is taken.
fn on(harness: &mut Harness<'static, Bench>, port: &str) -> Vec<Value> {
    raw(harness)
        .into_iter()
        .filter(|event| event.port == port)
        .map(|event| event.signal.as_json().unwrap())
        .collect()
}

#[test]
fn a_segmented_control_emits_its_first_choice_then_each_one() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "segmented", "id": "tool", "label": "Tool", "options": [
            {"value": "pencil", "label": "Pencil", "key": "B", "icon": "pencil"},
            {"value": {"tool": "rect", "fill": true}, "label": "Box", "key": "R"},
            "plain",
            {"value": "nokey", "key": "??"}
        ]},
        {"kind": "text_input", "id": "name", "label": "Name"},
        {"kind": "segmented", "id": "empty", "label": "Nothing"}
    ]}));
    assert_eq!(on(&mut harness, "value"), [json!("pencil")]);
    press_button(&mut harness, "Box");
    assert_eq!(
        on(&mut harness, "value"),
        [json!({"tool": "rect", "fill": true})]
    );
    press(&mut harness, Modifiers::NONE, Key::B);
    assert_eq!(on(&mut harness, "value"), [json!("pencil")]);
    press_button(&mut harness, "plain");
    assert_eq!(on(&mut harness, "value"), [json!("plain")]);
    harness.get_by_label("nokey");
    // While a text field has focus, its keys are its own.
    harness.get_by_label("Name").focus();
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::R);
    assert!(on(&mut harness, "value").is_empty());
    // A value set from a port shows, and isn't emitted back.
    set(&mut harness, "tool", "value", json!("pencil"));
    assert!(on(&mut harness, "value").is_empty());
}

#[test]
fn a_segmented_control_without_a_label_draws_only_its_choices() {
    let mut harness = harness(json!({"kind": "segmented", "id": "bare", "options": ["x", "y"]}));
    assert_eq!(on(&mut harness, "value"), [json!("x")]);
    press_button(&mut harness, "y");
    assert_eq!(on(&mut harness, "value"), [json!("y")]);
}

#[test]
fn a_segmented_control_set_before_it_draws_emits_nothing() {
    let mut view = PanelView::new(&compiled(json!({"kind": "segmented", "id": "t",
        "label": "Tool", "options": ["a", "b"], "value": "b"})));
    view.apply(vec![value(
        "t",
        "value",
        pipeui_core::payload::Payload::json(&json!("a")),
    )]);
    let mut harness = bench(view, StandaloneHost::default());
    assert!(on(&mut harness, "value").is_empty());
}

#[test]
fn color_swatches_pick_add_and_remove() {
    let mut harness = harness(json!({"kind": "swatches", "id": "c", "label": "Colors",
        "editable": true, "items": ["#ff0000", "#00ff00", 3]}));
    assert_eq!(on(&mut harness, "value"), [json!("#ff0000")]);
    press_button(&mut harness, "Color #00ff00");
    assert_eq!(on(&mut harness, "value"), [json!("#00ff00")]);
    let field = harness.get_by_label("New color");
    field.focus();
    harness.run_ok();
    harness.get_by_label("New color").type_text("#0000ff");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let events = raw(&mut harness);
    assert_eq!(json_on(&events, "value"), Some(json!("#0000ff")));
    assert_eq!(
        json_on(&events, "change"),
        Some(json!(["#ff0000", "#00ff00", "#0000ff"]))
    );
    // A color already there is picked, not added twice.
    harness.get_by_label("New color").focus();
    harness.run_ok();
    harness.get_by_label("New color").type_text("#ff0000");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(
        json_on(&raw(&mut harness), "change")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        3
    );
    press_button(&mut harness, "Remove");
    let events = raw(&mut harness);
    assert_eq!(
        json_on(&events, "change"),
        Some(json!(["#00ff00", "#0000ff"]))
    );
    assert_eq!(json_on(&events, "value"), Some(json!("#00ff00")));
    // Not a color: nothing.
    harness.get_by_label("New color").focus();
    harness.run_ok();
    harness.get_by_label("New color").type_text("zz");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(json_on(&raw(&mut harness), "change").is_none());
    // Items and a pick from ports.
    set(&mut harness, "c", "items", json!(["#111111"]));
    set(&mut harness, "c", "value", json!("#111111"));
    press_button(&mut harness, "Remove");
    assert_eq!(json_on(&raw(&mut harness), "value"), Some(Value::Null));
    harness.get_by_label("Remove");
}

#[test]
fn an_empty_palette_emits_nothing_and_a_pick_from_a_port_wins() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "swatches", "id": "none", "label": "None"},
        {"kind": "swatches", "id": "set", "label": "Set", "items": ["#ff0000"], "value": "#00ff00"}
    ]}));
    assert_eq!(on(&mut harness, "value"), [json!("#00ff00")]);
}

#[test]
fn atlas_swatches_offer_its_cells() {
    let mut harness = harness(json!({"kind": "swatches", "id": "t", "label": "Tiles",
        "atlas": "art/tiles.png", "cell": "8x8", "count": 6}));
    assert_eq!(on(&mut harness, "value"), [json!(0)]);
    harness.get_by_label("Cell 5");
    assert!(harness.query_by_label("Cell 6").is_none());
    let ctx = harness.ctx.clone();
    let sheet = ColorImage::new([16, 8], vec![Color32::BLUE; 16 * 8]);
    harness
        .state_mut()
        .host
        .images
        .insert(&ctx, ImageKey::Path("art/tiles.png".into()), sheet);
    harness.run_ok();
    harness.get_by_label("Cell 1");
    assert!(harness.query_by_label("Cell 2").is_none());
    press_button(&mut harness, "Cell 1");
    assert_eq!(on(&mut harness, "value"), [json!(1)]);
    set(&mut harness, "t", "value", json!(0));
    harness.get_by_label("Cell 0");
}

#[test]
fn an_atlas_can_be_a_list_of_pictures_one_per_cell() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "swatches", "id": "t", "label": "Tiles"},
        {"kind": "tile_grid", "id": "map", "size": "2x1", "tile": 1, "label": "Map"}
    ]}));
    let ctx = harness.ctx.clone();
    let sprite = ColorImage::new([4, 4], vec![Color32::RED; 16]);
    harness
        .state_mut()
        .host
        .images
        .insert(&ctx, ImageKey::Path("art/a.png".into()), sprite);
    let files = typed(
        pipeui_core::wellknown::FILES,
        r#"{"files": [{"path": "art/a.png"}, {"path": "art/b.png"}]}"#,
    );
    apply(
        &mut harness,
        vec![
            value("t", "atlas", files.clone()),
            value("map", "tileset", files),
        ],
    );
    // One cell per picture: the one loaded drawn, the other numbered.
    harness.get_by_label("Cell 1");
    assert!(harness.query_by_label("Cell 2").is_none());
    let tiles = json!({"width": 2, "height": 1, "layers": [{"name": "g", "tiles": [0, 1]}]});
    set(&mut harness, "map", "value", tiles);
    harness.get_by_label_contains("2 x 1 cells");
    // A tile past the list, or none, draws a numbered cell.
    let past = json!({"width": 2, "height": 1, "layers": [{"name": "g", "tiles": [5, -2]}]});
    set(&mut harness, "map", "value", past);
    harness.get_by_label_contains("2 x 1 cells");
}

#[test]
fn an_atlas_and_its_cells_can_come_from_ports() {
    let mut harness = harness(json!({"kind": "swatches", "id": "t", "label": "Tiles"}));
    // A color palette until a picture arrives.
    assert!(harness.query_by_label("Cell 0").is_none());
    let ctx = harness.ctx.clone();
    let sheet = ColorImage::new([32, 16], vec![Color32::BLUE; 32 * 16]);
    harness
        .state_mut()
        .host
        .images
        .insert(&ctx, ImageKey::Path("art/set.png".into()), sheet);
    let file = typed(
        pipeui_core::wellknown::FILE_REF,
        r#"{"path": "art/set.png"}"#,
    );
    apply(&mut harness, vec![value("t", "atlas", file)]);
    // Cut at 16 pixels unless told: two cells.
    harness.get_by_label("Cell 1");
    assert!(harness.query_by_label("Cell 2").is_none());
    set(&mut harness, "t", "cell", json!("8x8"));
    harness.get_by_label("Cell 7");
    assert!(harness.query_by_label("Cell 8").is_none());
    // A cell size that isn't one is ignored.
    set(&mut harness, "t", "cell", json!("big"));
    harness.get_by_label("Cell 1");
    assert!(harness.query_by_label("Cell 2").is_none());
}

#[test]
fn a_layer_list_edits_and_emits_layer_ops() {
    let mut harness = harness(json!({"kind": "layer_list", "id": "l", "label": "Layers",
        "items": ["ground", {"name": "top", "visible": false, "locked": true}]}));
    assert!(raw(&mut harness).is_empty());
    harness.get_by_label("ground").click();
    harness.run_ok();
    assert_eq!(
        on(&mut harness, "select"),
        [json!({"index": 0, "name": "ground"})]
    );
    harness.get_all_by_label("Hide").next().unwrap().click();
    harness.run_ok();
    assert_eq!(
        on(&mut harness, "change"),
        [json!({"op": "layer_set", "index": 0, "visible": false})]
    );
    harness.get_by_label("Unlock").click();
    harness.run_ok();
    assert_eq!(
        on(&mut harness, "change"),
        [json!({"op": "layer_set", "index": 1, "locked": false})]
    );
    press_button(&mut harness, "Move down");
    assert_eq!(
        on(&mut harness, "change"),
        [json!({"op": "layer_move", "from": 0, "to": 1})]
    );
    press_button(&mut harness, "Move up");
    assert_eq!(
        on(&mut harness, "change"),
        [json!({"op": "layer_move", "from": 1, "to": 0})]
    );
    press_button(&mut harness, "Add");
    let events = raw(&mut harness);
    assert_eq!(
        json_on(&events, "change"),
        Some(json!({"op": "layer_add", "name": "Layer 3", "at": 1}))
    );
    assert_eq!(
        json_on(&events, "select"),
        Some(json!({"index": 1, "name": "Layer 3"}))
    );
    press_button(&mut harness, "Remove");
    assert_eq!(
        on(&mut harness, "change"),
        [json!({"op": "layer_remove", "index": 1})]
    );
    // Keys on the focused name: arrows pick, Alt+arrows move, F2 renames.
    harness.get_by_label("ground").click();
    harness.run_ok();
    raw(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(
        on(&mut harness, "select"),
        [json!({"index": 1, "name": "top"})]
    );
    press(&mut harness, Modifiers::ALT, Key::ArrowUp);
    assert_eq!(
        on(&mut harness, "change"),
        [json!({"op": "layer_move", "from": 1, "to": 0})]
    );
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    press(&mut harness, Modifiers::NONE, Key::F2);
    harness.get_by_label("Name").type_text(" level");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(
        on(&mut harness, "change"),
        [json!({"op": "layer_set", "index": 0, "name": "top level"})]
    );
    // Escape drops a rename; an unchanged name renames nothing.
    let at = rect_of(&harness, "top level").center();
    double_click_at(&mut harness, at);
    harness.run_ok();
    harness.get_by_label("Name").type_text("x");
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let at = rect_of(&harness, "top level").center();
    double_click_at(&mut harness, at);
    harness.run_ok();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(on(&mut harness, "change").is_empty());
    // The list from a port replaces it.
    set(&mut harness, "l", "value", json!([{"name": "only"}]));
    harness.get_by_label("only");
}

#[test]
fn a_fixed_layer_list_offers_no_edits_or_locks() {
    let mut harness = harness(json!({"kind": "layer_list", "id": "l", "label": "Layers",
        "editable": false, "locks": false, "items": ["a", "b"]}));
    assert!(harness.query_by_label("Add").is_none());
    assert!(harness.query_by_label("Lock").is_none());
    let at = rect_of(&harness, "a").center();
    double_click_at(&mut harness, at);
    harness.run_ok();
    press(&mut harness, Modifiers::ALT, Key::ArrowDown);
    press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    assert!(on(&mut harness, "change").is_empty());
    let mut empty = super::harness(json!({"kind": "layer_list", "id": "e", "label": "None"}));
    empty.get_by_label("Add").click();
    empty.run_ok();
    assert_eq!(
        on(&mut empty, "change"),
        [json!({"op": "layer_add", "name": "Layer 1", "at": 0})]
    );
}

#[test]
fn a_button_is_enabled_by_its_port_and_carries_its_value() {
    let mut harness = harness(json!({"kind": "button", "id": "b", "label": "Add frame",
        "disabled": true, "value": {"op": "frame_add"}}));
    set(&mut harness, "b", "enabled", json!(true));
    press_button(&mut harness, "Add frame");
    let click = on(&mut harness, "click").pop().unwrap();
    assert_eq!(click["value"], json!({"op": "frame_add"}));
    set(&mut harness, "b", "enabled", json!(false));
    press_button(&mut harness, "Add frame");
    assert!(on(&mut harness, "click").is_empty());
}

#[test]
fn layer_rows_line_up_whatever_their_toggles_say() {
    let mut harness = harness(json!({"kind": "layer_list", "id": "l", "label": "Layers",
        "items": ["ground", {"name": "top", "visible": false, "locked": true}]}));
    harness.run_ok();
    // "Hide" and "Show", "Lock" and "Unlock" differ in width, yet each row's
    // name starts at the same place and the rows are equally tall.
    let ground = harness.get_by_label("ground").rect();
    let top = harness.get_by_label("top").rect();
    assert!(
        (ground.left() - top.left()).abs() < 0.5,
        "{ground:?} {top:?}"
    );
    assert!((ground.height() - top.height()).abs() < 0.5);
    let hide = harness.get_by_label("Hide").rect();
    let show = harness.get_by_label("Show").rect();
    assert!((hide.left() - show.left()).abs() < 0.5);
}
