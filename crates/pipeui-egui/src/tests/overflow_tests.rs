//! Content never widens its container: a card in a split's pane, with a
//! row of a wide segmented control, a button and a badge, stays inside the
//! pane at every width, and the row wraps whole children.

use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::*;

/// The tool row of a map editor: a labelled segmented control of seven
/// options, a button and a badge.
fn tool_row() -> Value {
    let options: Vec<Value> = [
        "Paint",
        "Erase",
        "Fill",
        "Rectangle",
        "Pick tile",
        "Spawn",
        "Door",
    ]
    .iter()
    .map(|label| json!({"value": label.to_lowercase(), "label": label}))
    .collect();
    json!({"kind": "row", "align": "center", "gap": 8, "children": [
        {"kind": "segmented", "id": "tool", "label": "Tool", "options": options},
        {"kind": "button", "id": "save-map", "label": "Save map"},
        {"kind": "badge", "id": "saved", "text": "Saved", "level": "ok"}
    ]})
}

/// A split with a list on the left and a card of the tool row on the right.
fn panel() -> Value {
    json!({"kind": "split", "ratio": 0.32, "children": [
        {"kind": "card", "title": "Levels", "children": [{"kind": "text", "text": "None"}]},
        {"kind": "column", "gap": 8, "children": [
            {"kind": "card", "title": "Map", "children": [tool_row()]}
        ]}
    ]})
}

#[test]
fn a_card_in_a_split_never_runs_past_its_pane() {
    for width in (420..1500).step_by(13) {
        let width = width as f32;
        let harness = sized(
            PanelView::new(&compiled(panel())),
            StandaloneHost::default(),
            egui::vec2(width, 500.0),
        );
        for label in ["Paint", "Door", "Save map", "Saved"] {
            let rect = harness.get_by_label(label).rect();
            assert!(
                rect.right() <= width + 0.5,
                "at {width}: {label} ends at {}",
                rect.right()
            );
        }
    }
}

#[test]
fn a_row_wraps_a_wide_child_to_the_next_line_whole() {
    let harness = sized(
        PanelView::new(&compiled(panel())),
        StandaloneHost::default(),
        egui::vec2(760.0, 500.0),
    );
    let tool = harness.get_by_label("Paint").rect();
    let save = harness.get_by_label("Save map").rect();
    let door = harness.get_by_label("Door").rect();
    // The segmented's options stay together (one line or two, never past
    // the pane), and the button comes after them, under or beside.
    assert!(door.right() <= 760.0);
    assert!(save.top() >= tool.top());
    assert!(save.left() >= door.right() || save.top() >= door.bottom());
}

#[test]
fn a_child_wider_than_a_line_wraps_its_own_options() {
    let harness = sized(
        PanelView::new(&compiled(panel())),
        StandaloneHost::default(),
        egui::vec2(300.0, 600.0),
    );
    for label in ["Paint", "Rectangle", "Door", "Save map", "Saved"] {
        assert!(
            harness.get_by_label(label).rect().right() <= 300.5,
            "{label}"
        );
    }
}

/// An edge from `from` (`node.port`) to `to`.
fn edge(from: &str, to: &str) -> pipeui_core::compile::Edge {
    let at = |text: &str| {
        let (node, port) = text.split_once('.').unwrap();
        pipeui_core::doc::PortRef::new(node, port)
    };
    pipeui_core::compile::Edge {
        from: at(from),
        to: at(to),
        collect: false,
        debounce_ms: None,
        min_interval_ms: None,
        pointer: String::new(),
        fast: false,
    }
}

/// Controls piped to a map whose subject is piped, and ones piped
/// elsewhere too.
fn mapped() -> Compiled {
    let mut compiled = compiled(json!({"kind": "column", "children": [
        {"kind": "segmented", "id": "tool", "options": ["Paint", "Erase"]},
        {"kind": "button", "id": "save", "label": "Save map"},
        {"kind": "button", "id": "note", "label": "Note"},
        {"kind": "button", "id": "both", "label": "Both"},
        {"kind": "tile_grid", "id": "map", "size": "4x3", "tile_size": "16x16", "height": 80}
    ]}));
    compiled.edges = vec![
        edge("tool.value", "map.tool"),
        edge("save.click", "map.save"),
        edge("note.click", "log.in"),
        edge("both.click", "map.save"),
        edge("both.click", "log.in"),
        edge("sel.subject", "map.subject"),
    ];
    compiled
}

#[test]
fn controls_of_a_closed_editor_are_disabled_until_a_record_opens() {
    let mut harness = bench(PanelView::new(&mapped()), StandaloneHost::default());
    let disabled = |harness: &Harness<'static, Bench>, label: &str| {
        harness.get_by_label(label).accesskit_node().is_disabled()
    };
    assert!(disabled(&harness, "Paint"));
    assert!(disabled(&harness, "Save map"));
    // Piped somewhere else too, a control stays live.
    assert!(!disabled(&harness, "Note"));
    assert!(!disabled(&harness, "Both"));
    let subject = json!({"key": "level/a", "item": {"key": "level/a", "fields": {}}});
    let open = typed(pipeui_core::wellknown::SUBJECT, &subject.to_string());
    apply(&mut harness, vec![value("map", "subject", open)]);
    assert!(!disabled(&harness, "Paint"));
    assert!(!disabled(&harness, "Save map"));
}

#[test]
fn an_image_with_no_picture_yet_is_calm_not_an_error() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "image", "id": "a", "src": "", "alt": "Level background", "height": 100},
        {"kind": "image", "id": "b", "empty": "Paint one", "height": 100},
        {"kind": "image", "id": "c", "height": 100}
    ]}));
    let empty = typed(pipeui_core::wellknown::FILE_REF, r#"{"path": ""}"#);
    apply(&mut harness, vec![value("c", "src", empty)]);
    harness.get_by_label("Paint one");
    assert_eq!(
        harness.get_all_by_label(crate::media::NO_PICTURE).count(),
        2
    );
    assert!(harness.query_by_label_contains("isn't a picture").is_none());
}

#[test]
fn a_real_non_picture_still_says_so_with_its_path() {
    let mut harness =
        harness(json!({"kind": "image", "id": "a", "src": "notes/a.txt", "height": 100}));
    let why = "notes/a.txt isn't a picture PolyWright shows.";
    let key = crate::host::ImageKey::Path("notes/a.txt".into());
    let failed = crate::host::Picture::Failed(why.to_owned());
    harness.state_mut().host.images.fail(key, failed);
    harness.run_ok();
    harness.get_by_label(why);
}
