//! The visualization components: Markdown, Diagram, Table, Chart, Progress,
//! Badge and Tabs, each parsed with its defaults and every error an agent
//! may need to act on, then rendered.

use std::collections::BTreeMap;

use polywright_a2ui::{
    A2uiError, BadgeTone, Bound, ChartKind, ChartSeries, Component, ComponentKind, MAX_SERIES,
    Node, NodeDetail, Series, Surface, Tab, TableColumn, parse, render,
};
use serde_json::{Value, json};

/// What `component` (id `c`) parses to under a root Column.
fn kind(component: Value) -> Result<ComponentKind, A2uiError> {
    parse(&json!({"components": [
        {"id": "root", "component": "Column", "children": ["c"]},
        component,
    ]}))
    .map(|surface| surface.components["c"].kind.clone())
}

/// `component` (id `c`, of `type_name`) with `props`.
fn of(type_name: &str, props: Value) -> Value {
    let mut component = json!({"id": "c", "component": type_name});
    if let (Some(fields), Value::Object(props)) = (component.as_object_mut(), props) {
        fields.extend(props);
    }
    component
}

/// The message `type_name` with `props` is refused with.
fn refused(type_name: &str, props: Value) -> String {
    match kind(of(type_name, props)) {
        Err(A2uiError::Invalid(message)) => message,
        other => panic!("{type_name}: expected an invalid view, got {other:?}"),
    }
}

/// What a view of `components` under a root Column draws, with `data`.
fn drawn(components: Value, data: Value) -> Node {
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
    let surface = parse(&json!({"components": components, "data": data})).expect("a valid view");
    match render(&surface).expect("renders") {
        Node::Column(mut children) if children.len() == 1 => children.remove(0),
        other => panic!("expected one child, got {other:?}"),
    }
}

fn literal(value: Value) -> Bound {
    Bound::Literal(value)
}

fn path(pointer: &str) -> Bound {
    Bound::Path(pointer.to_owned())
}

#[test]
fn markdown_takes_a_string_or_a_binding() {
    assert_eq!(
        kind(of("Markdown", json!({"text": "# Hi"}))),
        Ok(ComponentKind::Markdown {
            text: literal(json!("# Hi")),
        })
    );
    assert_eq!(
        kind(of("Markdown", json!({"text": {"path": "/doc"}}))),
        Ok(ComponentKind::Markdown { text: path("/doc") })
    );
    let want =
        r#"a string, a binding {"path": "/pointer"}, or a file {"file": "docs/architecture.md"}"#;
    assert_eq!(
        refused("Markdown", json!({})),
        format!(r#"component "c" (Markdown) needs "text": {want}"#)
    );
    assert_eq!(
        refused("Markdown", json!({"text": 3})),
        format!(r#"component "c" (Markdown): "text" must be {want}; got a number 3"#)
    );
}

#[test]
fn a_diagram_takes_its_source_and_optional_details() {
    assert_eq!(
        kind(of("Diagram", json!({"source": "flowchart LR\n  a --> b"}))),
        Ok(ComponentKind::Diagram {
            source: literal(json!("flowchart LR\n  a --> b")),
            details: BTreeMap::new(),
        })
    );
    let details = json!({
        "api": {"text": "The API", "file": "src/api.ts", "panel": "endpoints", "extra": 1},
        "db": {}
    });
    assert_eq!(
        kind(of(
            "Diagram",
            json!({"source": {"path": "/src"}, "details": details})
        )),
        Ok(ComponentKind::Diagram {
            source: path("/src"),
            details: BTreeMap::from([
                (
                    "api".to_owned(),
                    NodeDetail {
                        text: Some("The API".to_owned()),
                        file: Some("src/api.ts".to_owned()),
                        panel: Some("endpoints".to_owned()),
                    },
                ),
                ("db".to_owned(), NodeDetail::default()),
            ]),
        })
    );
}

#[test]
fn a_diagram_refuses_bad_details() {
    let source = "graph TD";
    let cases = [
        (
            json!({"source": source, "details": []}),
            r#"component "c" (Diagram): "details" must be an object keyed by Mermaid node id, such as {"api": {"text": "The REST API", "file": "src/api.ts"}}; got an array []"#,
        ),
        (
            json!({"source": source, "details": {"api": "The API"}}),
            r#"component "c" (Diagram): "details.api" must be an object with any of the strings "text", "file" and "panel"; got a string "The API""#,
        ),
        (
            json!({"source": source, "details": {"api": {"panel": 3}}}),
            r#"component "c" (Diagram): "details.api.panel" must be a string; got a number 3"#,
        ),
        (
            json!({"source": source, "details": {"api": {"file": ["a"]}}}),
            r#"component "c" (Diagram): "details.api.file" must be a string; got an array ["a"]"#,
        ),
        (
            json!({"source": source, "details": {"api": {"text": false}}}),
            r#"component "c" (Diagram): "details.api.text" must be a string; got a boolean false"#,
        ),
        (
            json!({"source": source, "details": {"api": {"file": "../secrets.txt"}}}),
            r#"component "c" (Diagram): "details.api.file" names "../secrets.txt", but it has a "." or ".." part; name a file relative to the project root, with "/" between its parts and no "." or ".." parts, with no .git part and outside .polywright/worktrees/, such as "docs/architecture.md""#,
        ),
        (
            json!({}),
            r#"component "c" (Diagram) needs "source": a string, a binding {"path": "/pointer"}, or a file {"file": "docs/architecture.md"}"#,
        ),
    ];
    for (props, message) in cases {
        assert_eq!(refused("Diagram", props.clone()), message, "{props}");
    }
}

#[test]
fn a_table_takes_columns_and_rows() {
    let columns = json!([{"key": "name", "label": "Name"}, {"key": "role", "label": "Role"}]);
    let want = vec![
        TableColumn {
            key: "name".to_owned(),
            label: "Name".to_owned(),
        },
        TableColumn {
            key: "role".to_owned(),
            label: "Role".to_owned(),
        },
    ];
    assert_eq!(
        kind(of(
            "Table",
            json!({"columns": columns, "rows": [{"name": "Ada"}]})
        )),
        Ok(ComponentKind::Table {
            columns: want.clone(),
            rows: literal(json!([{"name": "Ada"}])),
        })
    );
    assert_eq!(
        kind(of(
            "Table",
            json!({"columns": columns, "rows": {"path": "/team"}})
        )),
        Ok(ComponentKind::Table {
            columns: want,
            rows: path("/team"),
        })
    );
}

#[test]
fn a_table_refuses_bad_columns_and_rows() {
    let columns_want = r#"a list of columns such as [{"key": "name", "label": "Name"}]"#;
    let rows_want = r#"an array of row objects such as [{"name": "Ada", "role": "Lead"}], a binding {"path": "/rows"}, or a file {"file": "data/team.json", "path": "/rows"}"#;
    let column = json!([{"key": "name", "label": "Name"}]);
    let cases = [
        (
            json!({"rows": []}),
            format!(r#"component "c" (Table) needs "columns": {columns_want}"#),
        ),
        (
            json!({"columns": "name", "rows": []}),
            format!(r#"component "c" (Table): "columns" must be {columns_want}; got a string "name""#),
        ),
        (
            json!({"columns": [], "rows": []}),
            format!(r#"component "c" (Table): "columns" is empty; it needs at least one: {columns_want}"#),
        ),
        (
            json!({"columns": ["name"], "rows": []}),
            format!(r#"component "c" (Table): "columns[0]" must be {columns_want}; got a string "name""#),
        ),
        (
            json!({"columns": [{"label": "Name"}], "rows": []}),
            r#"component "c" (Table): "columns[0]" needs "key": the row member it shows, such as "name"; got nothing"#.to_owned(),
        ),
        (
            json!({"columns": [{"key": "name", "label": 1}], "rows": []}),
            r#"component "c" (Table): "columns[0]" needs "label": its heading, such as "Name"; got a number 1"#.to_owned(),
        ),
        (
            json!({"columns": column}),
            format!(r#"component "c" (Table) needs "rows": {rows_want}"#),
        ),
        (
            json!({"columns": column, "rows": ["Ada"]}),
            format!(r#"component "c" (Table): "rows" must be {rows_want}; got an array ["Ada"]"#),
        ),
        (
            json!({"columns": column, "rows": {"name": "Ada"}}),
            format!(r#"component "c" (Table): "rows" must be {rows_want}; got an object {{"name":"Ada"}}"#),
        ),
    ];
    for (props, message) in cases {
        assert_eq!(refused("Table", props.clone()), message, "{props}");
    }
}

#[test]
fn a_chart_takes_a_kind_labels_and_series() {
    let props = json!({
        "kind": "line",
        "labels": ["Mon", 2, true],
        "series": [
            {"name": "Passed", "values": [1, 2.5, null]},
            {"name": "Failed", "values": {"path": "/failed"}}
        ]
    });
    assert_eq!(
        kind(of("Chart", props)),
        Ok(ComponentKind::Chart {
            kind: ChartKind::Line,
            labels: literal(json!(["Mon", 2, true])),
            series: vec![
                ChartSeries {
                    name: "Passed".to_owned(),
                    values: literal(json!([1, 2.5, null])),
                },
                ChartSeries {
                    name: "Failed".to_owned(),
                    values: path("/failed"),
                },
            ],
        })
    );
    let bars = kind(of(
        "Chart",
        json!({"kind": "bar", "labels": {"path": "/days"}, "series": [{"name": "n", "values": []}]}),
    ));
    assert!(
        matches!(
            bars,
            Ok(ComponentKind::Chart {
                kind: ChartKind::Bar,
                ..
            })
        ),
        "{bars:?}"
    );
}

#[test]
fn a_chart_refuses_bad_kinds_labels_and_series() {
    let kind_want = r#""bar" (amounts across categories) or "line" (a trend over time)"#;
    let labels_want = r#"an array of labels such as ["Mon", "Tue"], a binding {"path": "/days"}, or a file {"file": "data/stats.json", "path": "/days"}"#;
    let series_want = r#"a list of series such as [{"name": "Passed", "values": [12, 15]}]"#;
    let values_want = r#"an array of numbers such as [12, 15.5, null], a binding {"path": "/passed"}, or a file {"file": "data/stats.json", "path": "/passed"}"#;
    let one = json!([{"name": "n", "values": [1]}]);
    let too_many: Vec<Value> = (0..=MAX_SERIES)
        .map(|index| json!({"name": format!("s{index}"), "values": [index]}))
        .collect();
    let cases = [
        (
            json!({"labels": [], "series": one}),
            format!(r#"component "c" (Chart) needs "kind": {kind_want}"#),
        ),
        (
            json!({"kind": "pie", "labels": [], "series": one}),
            format!(r#"component "c" (Chart): "kind" must be {kind_want}; got a string "pie""#),
        ),
        (
            json!({"kind": 1, "labels": [], "series": one}),
            format!(r#"component "c" (Chart): "kind" must be {kind_want}; got a number 1"#),
        ),
        (
            json!({"kind": "bar", "series": one}),
            format!(r#"component "c" (Chart) needs "labels": {labels_want}"#),
        ),
        (
            json!({"kind": "bar", "labels": [["a"]], "series": one}),
            format!(r#"component "c" (Chart): "labels" must be {labels_want}; got an array [["a"]]"#),
        ),
        (
            json!({"kind": "bar", "labels": "Mon"}),
            format!(r#"component "c" (Chart): "labels" must be {labels_want}; got a string "Mon""#),
        ),
        (
            json!({"kind": "bar", "labels": []}),
            format!(r#"component "c" (Chart) needs "series": {series_want}"#),
        ),
        (
            json!({"kind": "bar", "labels": [], "series": too_many}),
            r#"component "c" (Chart): "series" has 9 series; at most 8 are allowed, so fold the smallest into one "Other" series or split the chart"#.to_owned(),
        ),
        (
            json!({"kind": "bar", "labels": [], "series": [{"values": [1]}]}),
            r#"component "c" (Chart): "series[0]" needs "name": what the legend calls it, such as "Passed"; got nothing"#.to_owned(),
        ),
        (
            json!({"kind": "bar", "labels": [], "series": [{"name": "n"}]}),
            format!(r#"component "c" (Chart): "series[0]" needs "values": {values_want}"#),
        ),
        (
            json!({"kind": "bar", "labels": [], "series": [{"name": "n", "values": [1, "2"]}]}),
            format!(r#"component "c" (Chart): "series[0].values" must be {values_want}; got an array [1,"2"]"#),
        ),
        (
            json!({"kind": "bar", "labels": [], "series": [{"name": "n", "values": 3}]}),
            format!(r#"component "c" (Chart): "series[0].values" must be {values_want}; got a number 3"#),
        ),
    ];
    for (props, message) in cases {
        assert_eq!(refused("Chart", props.clone()), message, "{props}");
    }
}

#[test]
fn progress_takes_a_value_and_an_optional_label() {
    assert_eq!(
        kind(of("Progress", json!({"value": 0.4}))),
        Ok(ComponentKind::Progress {
            value: literal(json!(0.4)),
            label: None,
        })
    );
    assert_eq!(
        kind(of(
            "Progress",
            json!({"value": {"path": "/p"}, "label": "Tests"})
        )),
        Ok(ComponentKind::Progress {
            value: path("/p"),
            label: Some(literal(json!("Tests"))),
        })
    );
    let want = r#"a number from 0 to 1 such as 0.4, or a binding {"path": "/progress"}"#;
    assert_eq!(
        refused("Progress", json!({"value": "40%"})),
        format!(r#"component "c" (Progress): "value" must be {want}; got a string "40%""#)
    );
    assert_eq!(
        refused("Progress", json!({"value": 1, "label": [1]})),
        r#"component "c" (Progress): "label" must be a string, number or boolean, or a binding {"path": "/pointer"}; got an array [1]"#
    );
}

#[test]
fn a_badge_takes_text_and_a_tone() {
    for (tone, want) in [
        (None, BadgeTone::Neutral),
        (Some("neutral"), BadgeTone::Neutral),
        (Some("accent"), BadgeTone::Accent),
        (Some("success"), BadgeTone::Success),
        (Some("warning"), BadgeTone::Warning),
        (Some("danger"), BadgeTone::Danger),
    ] {
        let mut props = json!({"text": "Live"});
        if let Some(tone) = tone {
            props["tone"] = json!(tone);
        }
        assert_eq!(
            kind(of("Badge", props)),
            Ok(ComponentKind::Badge {
                text: literal(json!("Live")),
                tone: want,
            })
        );
    }
    assert_eq!(
        refused("Badge", json!({"text": "Live", "tone": "red"})),
        r#"component "c" (Badge): "tone" must be one of "neutral", "accent", "success", "warning" or "danger"; got a string "red""#
    );
    assert_eq!(
        refused("Badge", json!({"tone": "accent"})),
        r#"component "c" (Badge) needs "text": a string, number or boolean, or a binding {"path": "/pointer"}"#
    );
}

#[test]
fn tabs_name_their_children() {
    let document = json!({"components": [
        {"id": "root", "component": "Tabs", "tabs": [
            {"label": "Overview", "child": "a"},
            {"label": "Details", "child": "b"}
        ]},
        {"id": "a", "component": "Text", "text": "A"},
        {"id": "b", "component": "Text", "text": "B"},
    ]});
    let surface = parse(&document).expect("valid");
    assert_eq!(
        surface.components["root"].kind,
        ComponentKind::Tabs {
            tabs: vec![
                Tab {
                    label: "Overview".to_owned(),
                    child: "a".to_owned(),
                },
                Tab {
                    label: "Details".to_owned(),
                    child: "b".to_owned(),
                },
            ],
        }
    );
    let text = |text: &str| Node::Text {
        text: text.to_owned(),
        variant: polywright_a2ui::TextVariant::Body,
    };
    assert_eq!(
        render(&surface),
        Ok(Node::Tabs {
            id: "root".to_owned(),
            tabs: vec![
                ("Overview".to_owned(), text("A")),
                ("Details".to_owned(), text("B")),
            ],
        })
    );
}

#[test]
fn a_hand_built_tab_with_a_missing_child_fails_to_render() {
    let surface = Surface {
        components: BTreeMap::from([(
            "root".to_owned(),
            Component {
                id: "root".to_owned(),
                kind: ComponentKind::Tabs {
                    tabs: vec![Tab {
                        label: "A".to_owned(),
                        child: "gone".to_owned(),
                    }],
                },
            },
        )]),
        data: json!({}),
    };
    assert_eq!(
        render(&surface),
        Err(A2uiError::Missing {
            from: "root".to_owned(),
            missing: "gone".to_owned(),
        })
    );
}

#[test]
fn tabs_refuse_bad_tabs() {
    let want = r#"a list of tabs such as [{"label": "Overview", "child": "overview"}]"#;
    let cases = [
        (
            json!({}),
            format!(r#"component "c" (Tabs) needs "tabs": {want}"#),
        ),
        (
            json!({"tabs": []}),
            format!(r#"component "c" (Tabs): "tabs" is empty; it needs at least one: {want}"#),
        ),
        (
            json!({"tabs": [{"child": "x"}]}),
            r#"component "c" (Tabs): "tabs[0]" needs "label": what the tab says, such as "Overview"; got nothing"#.to_owned(),
        ),
        (
            json!({"tabs": [{"label": "A", "child": 1}]}),
            r#"component "c" (Tabs): "tabs[0]" needs "child": a component id string; got a number 1"#.to_owned(),
        ),
    ];
    for (props, message) in cases {
        assert_eq!(refused("Tabs", props.clone()), message, "{props}");
    }
    assert_eq!(
        kind(of(
            "Tabs",
            json!({"tabs": [{"label": "A", "child": "nope"}]})
        )),
        Err(A2uiError::Missing {
            from: "c".to_owned(),
            missing: "nope".to_owned(),
        })
    );
}

#[test]
fn markdown_and_diagrams_render_their_text() {
    assert_eq!(
        drawn(
            json!([{"id": "c", "component": "Markdown", "text": {"path": "/doc"}}]),
            json!({"doc": "# Plan"})
        ),
        Node::Markdown {
            id: "c".to_owned(),
            text: "# Plan".to_owned(),
        }
    );
    let details = BTreeMap::from([(
        "a".to_owned(),
        NodeDetail {
            text: Some("A".to_owned()),
            ..NodeDetail::default()
        },
    )]);
    assert_eq!(
        drawn(
            json!([{"id": "c", "component": "Diagram", "source": "graph TD\n  a", "details": {"a": {"text": "A"}}}]),
            json!({})
        ),
        Node::Diagram {
            id: "c".to_owned(),
            source: "graph TD\n  a".to_owned(),
            details,
        }
    );
}

#[test]
fn table_cells_are_text() {
    let table = drawn(
        json!([{"id": "c", "component": "Table",
            "columns": [{"key": "name", "label": "Name"}, {"key": "tags", "label": "Tags"}, {"key": "more", "label": "More"}],
            "rows": {"path": "/rows"}}]),
        json!({"rows": [
            {"name": "Ada", "tags": ["lead", 1, true, null], "more": {"a": 1}},
            {"name": 7, "tags": [{"x": 1}], "more": null},
            "loose",
            {}
        ]}),
    );
    assert_eq!(
        table,
        Node::Table {
            id: "c".to_owned(),
            columns: vec!["Name".to_owned(), "Tags".to_owned(), "More".to_owned()],
            rows: vec![
                vec![
                    "Ada".to_owned(),
                    "lead, 1, true, ".to_owned(),
                    r#"{"a":1}"#.to_owned()
                ],
                vec!["7".to_owned(), r#"[{"x":1}]"#.to_owned(), String::new()],
                vec!["loose".to_owned(), String::new(), String::new()],
                vec![String::new(), String::new(), String::new()],
            ],
        }
    );
    // Rows that are not an array draw an empty table.
    let empty = drawn(
        json!([{"id": "c", "component": "Table", "columns": [{"key": "a", "label": "A"}], "rows": {"path": "/none"}}]),
        json!({}),
    );
    assert_eq!(
        empty,
        Node::Table {
            id: "c".to_owned(),
            columns: vec!["A".to_owned()],
            rows: Vec::new(),
        }
    );
}

#[test]
fn chart_labels_and_values_are_padded_to_the_longest() {
    let chart = drawn(
        json!([{"id": "c", "component": "Chart", "kind": "bar", "labels": ["Mon", 2],
        "series": [
            {"name": "Passed", "values": [1, 2, 3.5]},
            {"name": "Failed", "values": {"path": "/failed"}},
            {"name": "Skipped", "values": {"path": "/nothing"}}
        ]}]),
        json!({"failed": [0, "x"]}),
    );
    assert_eq!(
        chart,
        Node::Chart {
            id: "c".to_owned(),
            kind: ChartKind::Bar,
            labels: vec!["Mon".to_owned(), "2".to_owned(), "3".to_owned()],
            series: vec![
                Series {
                    name: "Passed".to_owned(),
                    values: vec![Some(1.0), Some(2.0), Some(3.5)],
                },
                Series {
                    name: "Failed".to_owned(),
                    values: vec![Some(0.0), None, None],
                },
                Series {
                    name: "Skipped".to_owned(),
                    values: vec![None, None, None],
                },
            ],
        }
    );
}

#[test]
fn progress_is_clamped_and_badges_show_their_text() {
    let progress = |value: Value| {
        drawn(
            json!([{"id": "c", "component": "Progress", "value": {"path": "/p"}, "label": {"path": "/l"}}]),
            json!({"p": value, "l": "Tests"}),
        )
    };
    for (value, want) in [
        (json!(0.25), 0.25),
        (json!(2), 1.0),
        (json!(-1), 0.0),
        (json!("half"), 0.0),
    ] {
        assert_eq!(
            progress(value),
            Node::Progress {
                value: want,
                label: Some("Tests".to_owned()),
            }
        );
    }
    assert_eq!(
        drawn(
            json!([{"id": "c", "component": "Progress", "value": 0.5}]),
            json!({})
        ),
        Node::Progress {
            value: 0.5,
            label: None,
        }
    );
    assert_eq!(
        drawn(
            json!([{"id": "c", "component": "Badge", "text": 3, "tone": "warning"}]),
            json!({})
        ),
        Node::Badge {
            text: "3".to_owned(),
            tone: BadgeTone::Warning,
        }
    );
}

#[test]
fn components_in_a_template_get_numbered_ids() {
    let document = json!({"components": [
        {"id": "root", "component": "List", "children": {"path": "/docs", "componentId": "c"}},
        {"id": "c", "component": "Markdown", "text": {"path": "body"}},
    ], "data": {"docs": [{"body": "one"}, {"body": "two"}]}});
    assert_eq!(
        render(&parse(&document).expect("valid")),
        Ok(Node::List(vec![
            Node::Markdown {
                id: "c#0".to_owned(),
                text: "one".to_owned(),
            },
            Node::Markdown {
                id: "c#1".to_owned(),
                text: "two".to_owned(),
            },
        ]))
    );
}
