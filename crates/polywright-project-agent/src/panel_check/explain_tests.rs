//! The check's errors said by the ids of what they point at.

use pipeui_core::{Code, Diagnostic, Report};
use serde_json::{Value, json};

use super::explain::by_id;

/// A panel with a pipe that goes through a transform, one that doesn't, a
/// pipe with no ends, and a nested layout whose elements have ids.
fn document() -> Value {
    json!({
        "ui": {"kind": "column", "id": "root", "children": [
            {"kind": "row", "children": [
                {"kind": "button", "id": "save", "label": "Save"}
            ]},
            {"kind": "card", "id": "side", "children": [{"kind": "text"}]}
        ]},
        "pipes": [
            {"from": "a.x", "to": "b.y", "via": ["t", "u"]},
            {"from": "save.click", "to": "run.run"},
            {}
        ]
    })
}

/// The report of `code` at each of `pointers`, with `hint` on the first.
fn report(code: Code, pointers: &[&str], hint: Option<&str>) -> Report {
    let mut report = Report::new();
    for (index, pointer) in pointers.iter().enumerate() {
        let mut found = Diagnostic::new(code, pointer, "wrong");
        if let (0, Some(hint)) = (index, hint) {
            found = found.with_hint(hint);
        }
        report.error(found);
    }
    report
}

/// The pointer and hint `by_id` leaves of one diagnostic of `code` at
/// `pointer`.
fn said(code: Code, pointer: &str, hint: Option<&str>) -> (String, Option<String>) {
    let mut report = report(code, &[pointer], hint);
    by_id(&mut report, &document());
    let first = &report.errors[0];
    (first.pointer.clone(), first.hint.clone())
}

#[test]
fn a_pipe_is_named_by_its_ends_and_told_what_to_change() {
    let through = "pipe \"a.x\" -> \"b.y\" via t, u";
    assert_eq!(
        said(
            Code::UnknownNode,
            "/pipes/0/to",
            Some("did you mean \"c\"?")
        ),
        (
            through.to_owned(),
            Some(
                "did you mean \"c\"?. Patch: change this pipe's \"to\" to an end that exists"
                    .to_owned()
            )
        )
    );
    assert_eq!(
        said(Code::UnknownPort, "/pipes/1/from", None),
        (
            "pipe \"save.click\" -> \"run.run\"".to_owned(),
            Some("Patch: change this pipe's \"from\" to an end that exists".to_owned())
        )
    );
    assert_eq!(
        said(Code::BadPortRef, "/pipes/1/to", None).1.unwrap(),
        "Patch: change this pipe's \"to\" to an end that exists"
    );
    assert_eq!(
        said(Code::UnknownNode, "/pipes/0/via/1", None).1.unwrap(),
        "Patch: fix or remove the bad entry of this pipe's \"via\""
    );
    assert_eq!(
        said(Code::BadVia, "/pipes/0/via/0", None).1.unwrap(),
        "Patch: fix or remove the bad entry of this pipe's \"via\""
    );
    let mismatch = said(Code::MimeMismatch, "/pipes/1", Some("reshape it"));
    assert_eq!(mismatch.0, "pipe \"save.click\" -> \"run.run\"");
    assert!(
        mismatch
            .1
            .unwrap()
            .starts_with("reshape it. Patch: add to this pipe's \"via\" a transform"),
    );
    // Other problems keep their own hint, and a pipe with no ends is named
    // as far as it goes.
    assert_eq!(
        said(Code::Cycle, "/pipes/1", Some("break the loop")),
        (
            "pipe \"save.click\" -> \"run.run\"".to_owned(),
            Some("break the loop".to_owned())
        )
    );
    assert_eq!(said(Code::Cycle, "/pipes/2", None).0, "pipe \"?\" -> \"?\"");
    // A pointer that is not a pipe of the document is left as it is.
    for pointer in ["/pipes/9/to", "/pipes/x", "/sources/a", ""] {
        assert_eq!(
            said(Code::UnknownNode, pointer, None),
            (pointer.to_owned(), None)
        );
    }
}

#[test]
fn an_element_is_named_by_its_id_and_where_in_it_the_problem_is() {
    assert_eq!(
        said(Code::BadProp, "/ui", None).0,
        "element \"root\" (column)"
    );
    assert_eq!(
        said(Code::BadProp, "/ui/label", None).0,
        "element \"root\" (column) at /label"
    );
    // The row has no id: the problem is told at the nearest element with one.
    assert_eq!(
        said(Code::BadProp, "/ui/children/0", None).0,
        "element \"root\" (column) at /children/0"
    );
    assert_eq!(
        said(Code::BadProp, "/ui/children/0/children/0/label", None).0,
        "element \"save\" (button) at /label"
    );
    assert_eq!(
        said(Code::BadProp, "/ui/children/1/children/0", None).0,
        "element \"side\" (card) at /children/0"
    );
    // Past the children there are, or not through `children`.
    assert_eq!(
        said(Code::BadProp, "/ui/children/7/kind", None).0,
        "element \"root\" (column) at /children/7/kind"
    );
    assert_eq!(
        said(Code::BadProp, "/ui/children/x", None).0,
        "element \"root\" (column) at /children/x"
    );
    // No element on the way has an id: the pointer stays.
    let mut report = report(Code::BadProp, &["/ui/children/0"], None);
    by_id(
        &mut report,
        &json!({"ui": {"kind": "row", "children": [{"kind": "text"}]}}),
    );
    assert_eq!(report.errors[0].pointer, "/ui/children/0");
}

#[test]
fn warnings_are_named_too() {
    let mut report = Report::new();
    report.warning(Diagnostic::new(
        Code::Unused,
        "/ui/children/0/children/0",
        "unused",
    ));
    by_id(&mut report, &document());
    assert_eq!(report.warnings[0].pointer, "element \"save\" (button)");
}

#[test]
fn a_pipe_that_would_start_work_on_its_own_is_told_to_go() {
    let (at, hint) = said(Code::NotByUser, "/pipes/1", Some("pipe a button's click"));
    assert_eq!(at, "pipe \"save.click\" -> \"run.run\"");
    let hint = hint.unwrap();
    assert!(
        hint.starts_with("pipe a button's click. Patch: remove this pipe"),
        "{hint}"
    );
    assert!(hint.contains("{\"block\": \"generate\"}"), "{hint}");
}
