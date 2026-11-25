//! A run's documents, seen the same way by the check, the task's end and
//! the look.

use super::*;

/// A copy with `docs/map.md` holding `body`.
fn copy_with(body: &str) -> tempfile::TempDir {
    let copy = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(copy.path().join("docs")).unwrap();
    std::fs::write(copy.path().join("docs/map.md"), body).unwrap();
    copy
}

/// A panel with a diagram (in its layout, or with no slot in its header)
/// bound to `docs/map.md`, and a named binding to it too.
const SPEC: &str = "panel_id: map\ntitle: Map\nlayout: main\nbindings:\n  doc: { item: file/docs/map.md, asset: content }\nheader:\n  - component: view.diagram\n    bind: { item: file/docs/map.md, asset: content }\ncomponents:\n  - slot: main\n    component: view.diagram\n    bind: { item: file/docs/map.md, asset: content }\n  - slot: other\n    component: view.text_doc\n    bind: { item: file/README.md }\n";

/// Parsed.
fn spec() -> PanelSpec {
    panel_spec::yaml::parse_panel(SPEC).unwrap()
}

#[test]
fn a_file_is_known_by_its_hash() {
    assert_eq!(panel_hash("{}"), panel_hash("{}"));
    assert_ne!(panel_hash("{}"), panel_hash("{ }"));
    assert_eq!(panel_hash("").len(), 64);
}

#[test]
fn a_page_prop_that_is_not_a_plain_string_is_left_to_the_spec_check() {
    let here = tempfile::tempdir().unwrap();
    let places = [here.path()];
    let catalog = panel_spec::catalog::Catalog::builtin();
    let web = |props: &str| {
        let text = format!(
            "panel_id: w\ntitle: W\nlayout: main\ncomponents:\n  - slot: main\n    component: view.web\n{props}"
        );
        panel_spec::yaml::parse_panel(&text).unwrap()
    };
    let errors = |props: &str| page_errors(&web(props), &catalog, &places);
    assert!(errors("").is_empty());
    assert!(errors("    props: { entry: 5 }\n").is_empty());
    assert_eq!(errors("    props: { entry: a.html }\n").len(), 1);
    // With no place known, only the name is checked.
    let none = page_errors(&web("    props: { entry: a.html }\n"), &catalog, &[]);
    assert!(none.is_empty());
}

#[test]
fn a_diagram_bound_to_a_document_that_does_not_draw_is_refused() {
    let copy = copy_with("# Map\n\n```mermaid\nflowchart TD\n  a -->\n```\n");
    let docs = RunDocs::new(copy.path());
    let errors = docs.diagram_errors(&spec());
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors
            .iter()
            .all(|error| error.code == ErrorCode::ParseError)
    );
    assert!(
        errors[0]
            .message
            .starts_with("the diagram in docs/map.md can't be drawn: line 5"),
        "{}",
        errors[0].message
    );
    assert_eq!(errors[0].at.component.as_deref(), Some("main"));
    assert_eq!(errors[1].at.component, None);
    // A diagram bound to no document of the copy is none of its business.
    let others = "panel_id: o\ntitle: O\nlayout: main\nheader:\n  - component: view.diagram\n  - component: view.diagram\n    bind: { items: [file] }\n  - component: view.diagram\n    bind: { item: note/flow }\ncomponents:\n  - slot: main\n    component: view.diagram\n    bind: { item: file/docs/none.md }\n";
    let others = panel_spec::yaml::parse_panel(others).unwrap();
    assert!(docs.diagram_errors(&others).is_empty());
    // One that draws is fine; so is a document the copy hasn't.
    std::fs::write(
        copy.path().join("docs/map.md"),
        "```mermaid\nflowchart TD\n  a --> b\n```\n",
    )
    .unwrap();
    assert!(docs.diagram_errors(&spec()).is_empty());
    assert_eq!(drawn("flowchart TD\n  a --> b\n  b --> c"), Ok((3, 2)));
    std::fs::remove_file(copy.path().join("docs/map.md")).unwrap();
    assert!(docs.diagram_errors(&spec()).is_empty());
}

#[test]
fn a_diagram_bound_by_name_to_a_document_of_the_copy_is_checked() {
    let copy = copy_with("```mermaid\nflowchart TD\n  a --> b\n```\n");
    let docs = RunDocs::new(copy.path());
    // Bound by name, or by a name for that name, it is the copy's.
    let by_name = panel_spec::yaml::parse_panel(
        "panel_id: p\ntitle: P\nlayout: main\nbindings:\n  doc: { item: file/docs/map.md, asset: content }\n  again: doc\ncomponents:\n  - slot: main\n    component: view.diagram\n    bind: doc\n  - slot: other\n    component: view.diagram\n    bind: nothing\n  - slot: third\n    component: view.diagram\n    bind: again\n",
    )
    .unwrap();
    assert_eq!(bound_docs(&by_name), ["docs/map.md"]);
    // A diagram bound by name to a document that does not draw is refused.
    std::fs::write(copy.path().join("docs/map.md"), "# Map\n\nNo diagram.\n").unwrap();
    let errors = docs.diagram_errors(&by_name);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].at.component.as_deref(), Some("main"));
}

#[test]
fn a_diagram_with_no_node_draws_nothing() {
    assert_eq!(drawn("flowchart TD\n  a --> b"), Ok((2, 1)));
    assert_eq!(
        drawn("# Map\n\n```mermaid\nflowchart TD\n```\n"),
        Err((4, 1, DRAWS_NOTHING.to_owned()))
    );
}
