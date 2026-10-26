//! Tests for [`super`]; the edits themselves are held in
//! [`crate::panel_tools`]'s tests, on a real workspace.

use pipeui_core::{Code, Diagnostic, Report};
use serde_json::json;

use super::*;

#[test]
fn one_more_of_an_error_the_panel_had_is_new() {
    let doc = json!({"ui": {"kind": "column", "id": "a"}});
    let error = || Diagnostic::new(Code::BadProp, "/ui", "twice");
    let mut before = Report::new();
    before.error(error());
    let mut after = before.clone();
    after.error(error());
    assert_eq!(
        brought(&doc, &before, &doc, &after),
        ["- bad-prop on a: twice"]
    );
}

#[test]
fn an_error_is_a_section_s_by_the_ids_it_is_on_never_by_its_words() {
    let doc = json!({
        "ui": {"kind": "column", "children": [
            {"kind": "column", "id": "form", "children": [{"kind": "text"}]},
            {"kind": "table", "id": "list-table"}
        ]},
        "transforms": {"form-say": {"kind": "js"}},
        "pipes": [{"from": "list-table.select", "to": "x.y", "via": ["form-say"]}]
    });
    let on = |pointer: &str, message: &str| Diagnostic::new(Code::BadProp, pointer, message);
    // The section's own root, and an element without an id inside it.
    assert!(in_section(&doc, &on("/ui/children/0", "x"), Some("form")));
    assert!(in_section(
        &doc,
        &on("/ui/children/0/children/0/text", "x"),
        Some("form")
    ));
    // A message that says the section's id, on another's node, is not its.
    let words = on("/ui/children/1", "a form a table");
    assert!(!in_section(&doc, &words, Some("form")));
    assert!(in_section(&doc, &words, Some("list")));
    // A pipe is on its ends and the transforms it runs through.
    assert!(in_section(&doc, &on("/pipes/0/via", "x"), Some("form")));
    assert!(!in_section(&doc, &on("/title", "form"), Some("form")));
    assert!(in_section(&doc, &on("/title", "x"), None));
}

#[test]
fn an_asset_that_can_t_be_put_back_is_logged() {
    let _t = polywright_testkit::tracing_guard();
    let temp = tempfile::tempdir().unwrap();
    let check = CheckSite {
        work: temp.path().to_path_buf(),
        project: temp.path().to_path_buf(),
        storage: polywright_core::panel::PanelStorage::Committed,
        look_wait: std::time::Duration::ZERO,
    };
    let validate: PanelValidator =
        std::sync::Arc::new(|_: &Value, _: &dyn pipeui_core::host::AssetReader| Report::new());
    let site = Site {
        check: &check,
        validate: &validate,
        runner: None,
    };
    // A file that was never there and isn't now can't be taken away.
    site.put_back("p", vec![(temp.path().join("gone.js"), None)]);
    let held = temp.path().join("held.js");
    site.put_back("p", vec![(held.clone(), Some(b"x".to_vec()))]);
    assert_eq!(std::fs::read(held).unwrap(), b"x");
}

#[test]
fn only_the_errors_an_edit_brings_are_held_against_it() {
    let doc = json!({"ui": {"kind": "column", "children": [{"kind": "text", "id": "a"}]}});
    let mut before = Report::new();
    before.error(Diagnostic::new(Code::BadProp, "/ui/children/0", "old"));
    let mut after = before.clone();
    after.error(Diagnostic::new(Code::BadProp, "/ui/children/0/text", "new"));
    assert_eq!(
        brought(&doc, &before, &doc, &after),
        ["- bad-prop on a: new"]
    );
    assert!(brought(&doc, &after, &doc, &before).is_empty());
    assert_eq!(Change::from("x".to_string()).said, "x");
}

#[test]
fn a_section_is_a_scope_only_in_a_panel_that_has_it() {
    assert!(scoped(None, None).unwrap().is_none());
    assert!(
        scoped(None, Some("a"))
            .unwrap_err()
            .contains("not a section builder")
    );
    let plan = Plan::default();
    assert!(
        scoped(Some(&plan), Some("a"))
            .unwrap_err()
            .contains("no section")
    );
}
