//! File bindings: the forms `parse` accepts and the paths it refuses, the
//! files a view binds, and rendering with and without their text.

use std::collections::{BTreeMap, BTreeSet};

use polywright_a2ui::{
    A2uiError, Bound, ChartKind, ComponentKind, Node, ResolvedAction, Series, Surface, TextVariant,
    files, parse, render, render_with_files,
};
use serde_json::{Value, json};

/// The view of `components`, under a root Column holding every component
/// whose id starts with `c`.
fn view(components: Value) -> Surface {
    let Value::Array(mut components) = components else {
        panic!("components must be an array");
    };
    let ids: Vec<Value> = components
        .iter()
        .filter(|component| {
            component["id"]
                .as_str()
                .is_some_and(|id| id.starts_with('c'))
        })
        .map(|component| component["id"].clone())
        .collect();
    components.insert(
        0,
        json!({"id": "root", "component": "Column", "children": ids}),
    );
    parse(&json!({"components": components, "data": {"n": 1}})).expect("a valid view")
}

/// What `view` draws under its root with `files`.
fn drawn(surface: &Surface, files: &[(&str, &str)]) -> Vec<Node> {
    let files: BTreeMap<String, String> = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect();
    match render_with_files(surface, &files) {
        Ok(Node::Column(children)) => children,
        other => panic!("expected the root Column, got {other:?}"),
    }
}

/// What a Text whose `text` is `bound` parses to.
fn text_binding(bound: Value) -> Result<Bound, A2uiError> {
    parse(&json!({"components": [{"id": "root", "component": "Text", "text": bound}]})).map(
        |surface| match &surface.components["root"].kind {
            ComponentKind::Text { text, .. } => text.clone(),
            other => panic!("not a Text: {other:?}"),
        },
    )
}

fn file(path: &str, pointer: Option<&str>) -> Bound {
    Bound::File {
        path: path.to_owned(),
        pointer: pointer.map(str::to_owned),
    }
}

#[test]
fn a_file_binding_names_a_file_and_an_optional_pointer() {
    assert_eq!(
        text_binding(json!({"file": "docs/architecture.md"})),
        Ok(file("docs/architecture.md", None))
    );
    assert_eq!(
        text_binding(json!({"file": "data/roadmap.json", "path": "/items/0"})),
        Ok(file("data/roadmap.json", Some("/items/0")))
    );
    assert_eq!(
        text_binding(json!({"file": "data/roadmap.json", "path": ""})),
        Ok(file("data/roadmap.json", Some("")))
    );
    for allowed in [
        ".polywright/panels/roadmap.json",
        ".gitignore",
        "docs/a:b.md",
        "src/.git-hooks/x",
        "README",
    ] {
        assert_eq!(
            text_binding(json!({"file": allowed})),
            Ok(file(allowed, None)),
            "{allowed}"
        );
    }
}

#[test]
fn a_file_outside_the_project_or_in_its_machinery_is_refused() {
    let rule = r#"name a file relative to the project root, with "/" between its parts and no "." or ".." parts, with no .git part and outside .polywright/worktrees/, such as "docs/architecture.md""#;
    let cases = [
        ("", "it is empty"),
        ("/etc/passwd", r#"it starts with "/""#),
        (r"docs\a.md", r#"it uses "\" between its parts"#),
        ("docs/a\u{7}.md", "it has a control character"),
        ("C:/x.md", "it names a drive or a URL"),
        ("https://example.com/a.md", "it names a drive or a URL"),
        ("docs//a.md", "it has an empty part"),
        ("docs/", "it has an empty part"),
        ("./docs/a.md", r#"it has a "." or ".." part"#),
        ("docs/../../a.md", r#"it has a "." or ".." part"#),
        (".git/config", "it points into .git/"),
        (".GIT/HEAD", "it points into .git/"),
        // At any depth: a nested repository's, or a vendored one's.
        ("vendor/lib/.git/config", "it points into .git/"),
        ("docs/.Git/hooks/pre-commit", "it points into .git/"),
        (
            ".polywright/worktrees/task_1/docs/a.md",
            "it points into .polywright/worktrees/, where tasks keep their own copies",
        ),
        (
            ".Polywright/WorkTrees/x",
            "it points into .polywright/worktrees/, where tasks keep their own copies",
        ),
    ];
    for (path, why) in cases {
        assert_eq!(
            text_binding(json!({"file": path})),
            Err(A2uiError::Invalid(format!(
                r#"component "root" (Text): "text" binds the file {path:?}, but {why}; {rule}"#
            ))),
            "{path}"
        );
    }
}

#[test]
fn a_file_binding_needs_a_path_string_and_a_good_pointer() {
    assert_eq!(
        text_binding(json!({"file": 3})),
        Err(A2uiError::Invalid(
            r#"component "root" (Text): "text" binds a file, so its "file" must be a path string such as "docs/architecture.md"; got a number 3"#.to_owned()
        ))
    );
    let pointer = |got: &str| {
        Err(A2uiError::Invalid(format!(
            r#"component "root" (Text): "text" binds the file "data/a.json", so its "path" must be a JSON Pointer into the file read as JSON, such as "/items" (or "" for the whole file); got {got}"#
        )))
    };
    assert_eq!(
        text_binding(json!({"file": "data/a.json", "path": "items"})),
        pointer(r#"a string "items""#)
    );
    assert_eq!(
        text_binding(json!({"file": "data/a.json", "path": 0})),
        pointer("a number 0")
    );
    assert_eq!(
        text_binding(json!({"file": "data/a.json", "path": "/a~2"})),
        Err(A2uiError::Path(
            r#""/a~2" in component "root" property "text": every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#.to_owned()
        ))
    );
}

/// A view binding a file from every place a binding can sit.
fn everywhere() -> Surface {
    let f = |name: &str| json!({"file": format!("f/{name}")});
    view(json!([
        {"id": "c-text", "component": "Text", "text": f("text")},
        {"id": "c-button", "component": "Button", "label": f("label"),
         "action": {"event": {"name": "go", "context": {"a": f("context"), "b": 1}}}},
        {"id": "c-plain", "component": "Button", "label": "Plain"},
        {"id": "c-box", "component": "CheckBox", "label": f("box"), "value": f("checked")},
        {"id": "c-field", "component": "TextField", "label": "Name", "value": f("field")},
        {"id": "c-md", "component": "Markdown", "text": f("md")},
        {"id": "c-diagram", "component": "Diagram", "source": f("diagram")},
        {"id": "c-table", "component": "Table", "columns": [{"key": "a", "label": "A"}], "rows": f("rows")},
        {"id": "c-chart", "component": "Chart", "kind": "bar", "labels": f("labels"),
         "series": [{"name": "s", "values": f("values")}]},
        {"id": "c-progress", "component": "Progress", "value": f("progress"), "label": f("progress-label")},
        {"id": "c-bare", "component": "Progress", "value": 1},
        {"id": "c-badge", "component": "Badge", "text": f("badge")},
        {"id": "c-row", "component": "Row", "children": ["frame"]},
        {"id": "frame", "component": "Card", "child": "tabs"},
        {"id": "tabs", "component": "Tabs", "tabs": [{"label": "A", "child": "rule"}]},
        {"id": "rule", "component": "Divider"},
        {"id": "c-list", "component": "List", "children": {"path": "/items", "componentId": "item"}},
        {"id": "item", "component": "Text", "text": {"path": "/n"}},
        {"id": "c-column", "component": "Column", "children": []},
    ]))
}

#[test]
fn files_lists_every_bound_file_once() {
    let want: BTreeSet<String> = [
        "text",
        "label",
        "context",
        "box",
        "checked",
        "field",
        "md",
        "diagram",
        "rows",
        "labels",
        "values",
        "progress",
        "progress-label",
        "badge",
    ]
    .iter()
    .map(|name| format!("f/{name}"))
    .collect();
    assert_eq!(files(&everywhere()), want);
    let twice = view(json!([
        {"id": "c1", "component": "Markdown", "text": {"file": "docs/a.md"}},
        {"id": "c2", "component": "Text", "text": {"file": "docs/a.md", "path": "/x"}},
    ]));
    assert_eq!(files(&twice), BTreeSet::from(["docs/a.md".to_owned()]));
    assert!(files(&view(json!([]))).is_empty());
}

#[test]
fn render_is_render_with_no_files() {
    let surface = everywhere();
    assert_eq!(
        render(&surface),
        render_with_files(&surface, &BTreeMap::new())
    );
}

#[test]
fn without_their_files_bindings_draw_empty_and_documents_wait() {
    let children = drawn(&everywhere(), &[]);
    let waiting = |id: &str, name: &str| Node::Waiting {
        id: id.to_owned(),
        file: format!("f/{name}"),
        problem: None,
    };
    assert_eq!(
        children[0],
        Node::Text {
            text: String::new(),
            variant: TextVariant::Body,
        }
    );
    assert_eq!(
        children[1],
        Node::Button {
            id: "c-button".to_owned(),
            label: String::new(),
            primary: false,
            local: None,
            action: Some(ResolvedAction {
                name: "go".to_owned(),
                context: json!({"a": null, "b": 1}),
            }),
        }
    );
    assert_eq!(
        children[3],
        Node::CheckBox {
            id: "c-box".to_owned(),
            label: String::new(),
            checked: false,
            path: None,
        }
    );
    assert_eq!(children[5], waiting("c-md", "md"));
    assert_eq!(children[6], waiting("c-diagram", "diagram"));
    assert_eq!(children[7], waiting("c-table", "rows"));
    assert_eq!(children[8], waiting("c-chart", "labels"));
    assert_eq!(
        children[9],
        Node::Progress {
            value: 0.0,
            label: Some(String::new()),
        }
    );
}

#[test]
fn files_resolve_as_text_or_as_json() {
    let surface = view(json!([
        {"id": "c-md", "component": "Markdown", "text": {"file": "docs/a.md"}},
        {"id": "c-title", "component": "Text", "text": {"file": "data/r.json", "path": "/title"}},
        {"id": "c-raw", "component": "Text", "text": {"file": "data/r.json"}},
        {"id": "c-all", "component": "Text", "text": {"file": "data/r.json", "path": ""}},
        {"id": "c-gone", "component": "Text", "text": {"file": "data/r.json", "path": "/nope"}},
        {"id": "c-table", "component": "Table", "columns": [{"key": "name", "label": "Name"}],
         "rows": {"file": "data/r.json", "path": "/items"}},
        {"id": "c-chart", "component": "Chart", "kind": "line", "labels": {"file": "data/days.json"},
         "series": [{"name": "Runs", "values": {"file": "data/r.json", "path": "/runs"}}]},
        {"id": "c-box", "component": "CheckBox", "label": "Ok", "value": {"file": "data/r.json", "path": "/ok"}},
    ]));
    let json = r#"{"title": "Roadmap", "items": [{"name": "Auth"}], "runs": [3, 4], "ok": true}"#;
    let children = drawn(
        &surface,
        &[
            ("docs/a.md", "# Plan"),
            ("data/r.json", json),
            ("data/days.json", r#"["Mon", "Tue"]"#),
        ],
    );
    let text = |text: &str| Node::Text {
        text: text.to_owned(),
        variant: TextVariant::Body,
    };
    assert_eq!(
        children,
        vec![
            Node::Markdown {
                id: "c-md".to_owned(),
                text: "# Plan".to_owned(),
            },
            text("Roadmap"),
            text(json),
            // The whole file is an object, which a Text cannot show.
            text(""),
            text(""),
            Node::Table {
                id: "c-table".to_owned(),
                columns: vec!["Name".to_owned()],
                rows: vec![vec!["Auth".to_owned()]],
            },
            Node::Chart {
                id: "c-chart".to_owned(),
                kind: ChartKind::Line,
                labels: vec!["Mon".to_owned(), "Tue".to_owned()],
                series: vec![Series {
                    name: "Runs".to_owned(),
                    values: vec![Some(3.0), Some(4.0)],
                }],
            },
            // A file cannot be edited, so the box is read-only.
            Node::CheckBox {
                id: "c-box".to_owned(),
                label: "Ok".to_owned(),
                checked: true,
                path: None,
            },
        ]
    );
}

#[test]
fn a_file_that_is_not_json_resolves_as_missing_and_says_why() {
    let surface = view(json!([
        {"id": "c-md", "component": "Markdown", "text": {"file": "data/bad.json", "path": "/doc"}},
        {"id": "c-text", "component": "Text", "text": {"file": "data/bad.json", "path": "/title"}},
        {"id": "c-chart", "component": "Chart", "kind": "bar", "labels": ["a"],
         "series": [{"name": "s", "values": {"file": "data/bad.json"}}]},
        {"id": "c-diagram", "component": "Diagram", "source": {"file": "docs/flow.mmd"}},
    ]));
    let children = drawn(
        &surface,
        &[
            ("data/bad.json", "{not json"),
            ("docs/flow.mmd", "graph TD"),
        ],
    );
    let problem = Some("it isn’t valid JSON (key must be a string at line 1 column 2)".to_owned());
    assert_eq!(
        children,
        vec![
            Node::Waiting {
                id: "c-md".to_owned(),
                file: "data/bad.json".to_owned(),
                problem: problem.clone(),
            },
            Node::Text {
                text: String::new(),
                variant: TextVariant::Body,
            },
            Node::Waiting {
                id: "c-chart".to_owned(),
                file: "data/bad.json".to_owned(),
                problem,
            },
            Node::Diagram {
                id: "c-diagram".to_owned(),
                source: "graph TD".to_owned(),
                details: BTreeMap::new(),
            },
        ]
    );
}
