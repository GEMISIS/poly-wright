//! The bridge against the real A2UI subset.

use super::*;
use crate::tests::fixtures::{TODO_VIEW, view};

/// No bound files.
fn none() -> BTreeMap<String, String> {
    BTreeMap::new()
}

const SMALL: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["done", "name"]},
  {"id": "done", "component": "CheckBox", "label": "Done", "value": {"path": "/done"}},
  {"id": "name", "component": "TextField", "label": "Name", "value": {"path": "/name"}}
 ], "data": {"done": false, "name": "a"}}"#;

#[test]
fn a_valid_view_builds_into_a_tree() {
    let (surface, tree) = build(&view("v", "V", SMALL, true), &none()).expect("valid");
    assert_eq!(surface.components.len(), 3);
    assert_eq!(
        tree,
        Node::Column(vec![
            Node::CheckBox {
                id: "done".to_string(),
                label: "Done".to_string(),
                checked: false,
                path: Some("/done".to_string()),
            },
            Node::TextField {
                id: "name".to_string(),
                label: "Name".to_string(),
                value: "a".to_string(),
                path: Some("/name".to_string()),
            },
        ])
    );
    assert!(build(&view("t", "T", TODO_VIEW, true), &none()).is_ok());
}

#[test]
fn an_invalid_view_says_why() {
    let error = build(
        &view("v", "V", r#"{"components": [{"id": "x"}]}"#, true),
        &none(),
    )
    .expect_err("no root");
    assert!(error.starts_with("invalid view"), "{error}");
}

#[test]
fn edits_write_bools_and_text_then_draw_again() {
    let (mut surface, _) = build(&view("v", "V", SMALL, true), &none()).expect("valid");
    let tree = edit(&mut surface, "/done", EditValue::Bool(true), &none()).expect("written");
    let tree = format!("{tree:?}");
    assert!(tree.contains("checked: true"), "{tree}");
    let tree = edit(
        &mut surface,
        "/name",
        EditValue::Text("b".to_string()),
        &none(),
    )
    .expect("written");
    assert!(format!("{tree:?}").contains("value: \"b\""));
}

#[test]
fn a_bad_path_is_reported() {
    let (mut surface, _) = build(&view("v", "V", SMALL, true), &none()).expect("valid");
    let error =
        edit(&mut surface, "no-slash", EditValue::Bool(true), &none()).expect_err("bad path");
    assert!(error.starts_with("bad path"), "{error}");
}
