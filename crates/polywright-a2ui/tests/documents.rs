//! Whole views as an agent would write them: the authoring guide's own
//! example, a todo list with edits written back, and a status dashboard.

use polywright_a2ui::{
    A2uiError, MAX_COMPONENTS, MAX_DEPTH, MAX_RENDERED_NODES, MAX_SERIES, Node, ResolvedAction,
    TextVariant, authoring_guide, parse, render, set_value,
};
use serde_json::{Value, json};

fn draw(document: &Value) -> Result<Node, A2uiError> {
    render(&parse(document)?)
}

/// The JSON after "Example:" in the authoring guide.
fn guide_example() -> Value {
    let example = authoring_guide()
        .split_once("Example:\n")
        .map(|(_, example)| example)
        .unwrap_or_default();
    serde_json::from_str(example).unwrap_or_default()
}

#[test]
fn the_guide_states_the_real_limits() {
    let guide = authoring_guide();
    for fact in [
        format!("at most {MAX_COMPONENTS} components"),
        format!("nested at most {MAX_DEPTH} deep"),
        format!("at most\n  {MAX_RENDERED_NODES} nodes"),
        format!("at most {MAX_SERIES} series"),
        "Text      text, variant".to_owned(),
        "Choose the visualization by what the project is: any kind of work, not only code"
            .to_owned(),
        "decisions, overview, model-viewer and media-editor, each fitting any kind of project"
            .to_owned(),
        "structure or flow                -> Diagram".to_owned(),
        r#"{"file": "docs/overview.md"}"#.to_owned(),
    ] {
        assert!(guide.contains(&fact), "the guide should say {fact:?}");
    }
    assert!(guide.is_ascii());
}

#[test]
fn the_guide_example_parses_and_renders() {
    let example = guide_example();
    assert_eq!(
        draw(&example),
        Ok(Node::Column(vec![
            Node::Text {
                text: "Open todos".to_owned(),
                variant: TextVariant::H2,
            },
            Node::List(vec![Node::CheckBox {
                id: "todo#0".to_owned(),
                label: "Write tests".to_owned(),
                checked: false,
                path: Some("/todos/0/done".to_owned()),
            }]),
        ]))
    );
}

fn todo_view() -> Value {
    json!({
        "components": [
            {"id": "root", "component": "Column", "children": ["header", "composer", "rule", "todos"]},
            {"id": "header", "component": "Row", "children": ["title", "count"]},
            {"id": "title", "component": "Text", "text": {"path": "/list/name"}, "variant": "h1"},
            {"id": "count", "component": "Text", "text": {"path": "/list/open"}, "variant": "caption"},
            {"id": "composer", "component": "Row", "children": ["draft", "add"]},
            {"id": "draft", "component": "TextField", "label": "New todo", "value": {"path": "/draft"}},
            {"id": "add", "component": "Button", "label": "Add", "primary": true,
             "action": {"event": {"name": "add_todo", "context": {"title": {"path": "/draft"}}}}},
            {"id": "rule", "component": "Divider"},
            {"id": "todos", "component": "List", "children": {"path": "/todos", "componentId": "todo"}},
            {"id": "todo", "component": "Row", "children": ["done", "remove"]},
            {"id": "done", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}},
            {"id": "remove", "component": "Button", "label": "Remove",
             "action": {"event": {"name": "remove_todo", "context": {"id": {"path": "id"}, "list": {"path": "/list/name"}}}}}
        ],
        "data": {
            "list": {"name": "Groceries", "open": 2},
            "draft": "",
            "todos": [
                {"id": "t1", "title": "Milk", "done": false},
                {"id": "t2", "title": "Bread", "done": true}
            ]
        }
    })
}

fn todo_row(index: usize, id: &str, title: &str, done: bool) -> Node {
    Node::Row(vec![
        Node::CheckBox {
            id: format!("done#{index}"),
            label: title.to_owned(),
            checked: done,
            path: Some(format!("/todos/{index}/done")),
        },
        Node::Button {
            id: format!("remove#{index}"),
            label: "Remove".to_owned(),
            primary: false,
            local: None,
            action: Some(ResolvedAction {
                name: "remove_todo".to_owned(),
                context: json!({"id": id, "list": "Groceries"}),
            }),
        },
    ])
}

fn todo_tree(draft: &str, first_done: bool) -> Node {
    Node::Column(vec![
        Node::Row(vec![
            Node::Text {
                text: "Groceries".to_owned(),
                variant: TextVariant::H1,
            },
            Node::Text {
                text: "2".to_owned(),
                variant: TextVariant::Caption,
            },
        ]),
        Node::Row(vec![
            Node::TextField {
                id: "draft".to_owned(),
                label: "New todo".to_owned(),
                value: draft.to_owned(),
                path: Some("/draft".to_owned()),
            },
            Node::Button {
                id: "add".to_owned(),
                label: "Add".to_owned(),
                primary: true,
                local: None,
                action: Some(ResolvedAction {
                    name: "add_todo".to_owned(),
                    context: json!({ "title": draft }),
                }),
            },
        ]),
        Node::Divider,
        Node::List(vec![
            todo_row(0, "t1", "Milk", first_done),
            todo_row(1, "t2", "Bread", true),
        ]),
    ])
}

#[test]
fn a_todo_list_renders_and_takes_edits() {
    let mut surface = parse(&todo_view()).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(render(&surface), Ok(todo_tree("", false)));

    // The UI writes edits to the paths the nodes carry, then draws again.
    assert_eq!(
        set_value(&mut surface.data, "/todos/0/done", json!(true)),
        Ok(())
    );
    assert_eq!(
        set_value(&mut surface.data, "/draft", json!("Eggs")),
        Ok(())
    );
    assert_eq!(render(&surface), Ok(todo_tree("Eggs", true)));
}

#[test]
fn a_status_dashboard_renders() {
    let document = json!({
        "components": [
            {"id": "root", "component": "Column", "children": ["heading", "updated", "metrics", "rule", "services"]},
            {"id": "heading", "component": "Text", "text": "Production status", "variant": "h1"},
            {"id": "updated", "component": "Text", "text": {"path": "/updated"}, "variant": "caption"},
            {"id": "metrics", "component": "Row", "children": {"path": "/metrics", "componentId": "metric"}},
            {"id": "metric", "component": "Card", "child": "metric-body"},
            {"id": "metric-body", "component": "Column", "children": ["metric-value", "metric-label"]},
            {"id": "metric-value", "component": "Text", "text": {"path": "value"}, "variant": "h2"},
            {"id": "metric-label", "component": "Text", "text": {"path": "label"}, "variant": "caption"},
            {"id": "rule", "component": "Divider"},
            {"id": "services", "component": "List", "children": {"path": "/services", "componentId": "service"}},
            {"id": "service", "component": "Card", "child": "service-body"},
            {"id": "service-body", "component": "Column", "children": ["service-head", "checks"]},
            {"id": "service-head", "component": "Row", "children": ["service-name", "service-up", "restart"]},
            {"id": "service-name", "component": "Text", "text": {"path": "name"}},
            {"id": "service-up", "component": "CheckBox", "label": "Healthy", "value": {"path": "healthy"}},
            {"id": "restart", "component": "Button", "label": "Restart",
             "action": {"event": {"name": "restart", "context": {"service": {"path": "name"}, "env": {"path": "/env"}}}}},
            {"id": "checks", "component": "Column", "children": {"path": "checks", "componentId": "check"}},
            {"id": "check", "component": "Text", "text": {"path": ""}, "variant": "caption"}
        ],
        "data": {
            "env": "prod",
            "updated": "Updated 2 minutes ago",
            "metrics": [{"label": "Uptime", "value": "99.9%"}, {"label": "p95 ms", "value": 182}],
            "services": [
                {"name": "api", "healthy": true, "checks": ["http ok", "db ok"]},
                {"name": "worker", "healthy": false, "checks": []}
            ]
        }
    });
    let metric = |value: &str, label: &str| {
        Node::Card(Box::new(Node::Column(vec![
            Node::Text {
                text: value.to_owned(),
                variant: TextVariant::H2,
            },
            Node::Text {
                text: label.to_owned(),
                variant: TextVariant::Caption,
            },
        ])))
    };
    let service = |index: usize, name: &str, healthy: bool, checks: &[&str]| {
        Node::Card(Box::new(Node::Column(vec![
            Node::Row(vec![
                Node::Text {
                    text: name.to_owned(),
                    variant: TextVariant::Body,
                },
                Node::CheckBox {
                    id: format!("service-up#{index}"),
                    label: "Healthy".to_owned(),
                    checked: healthy,
                    path: Some(format!("/services/{index}/healthy")),
                },
                Node::Button {
                    id: format!("restart#{index}"),
                    label: "Restart".to_owned(),
                    primary: false,
                    local: None,
                    action: Some(ResolvedAction {
                        name: "restart".to_owned(),
                        context: json!({"service": name, "env": "prod"}),
                    }),
                },
            ]),
            Node::Column(
                checks
                    .iter()
                    .map(|check| Node::Text {
                        text: (*check).to_owned(),
                        variant: TextVariant::Caption,
                    })
                    .collect(),
            ),
        ])))
    };
    assert_eq!(
        draw(&document),
        Ok(Node::Column(vec![
            Node::Text {
                text: "Production status".to_owned(),
                variant: TextVariant::H1,
            },
            Node::Text {
                text: "Updated 2 minutes ago".to_owned(),
                variant: TextVariant::Caption,
            },
            Node::Row(vec![metric("99.9%", "Uptime"), metric("182", "p95 ms")]),
            Node::Divider,
            Node::List(vec![
                service(0, "api", true, &["http ok", "db ok"]),
                service(1, "worker", false, &[]),
            ]),
        ]))
    );
}

#[test]
fn a_typical_agent_mistake_gets_a_fixable_message() {
    // Reusing one Divider in two places is the most likely slip.
    let document = json!({"components": [
        {"id": "root", "component": "Column", "children": ["a", "rule", "b", "rule"]},
        {"id": "a", "component": "Text", "text": "A"},
        {"id": "b", "component": "Text", "text": "B"},
        {"id": "rule", "component": "Divider"}
    ]});
    assert_eq!(
        parse(&document).map_err(|error| error.to_string()),
        Err(r#"invalid view: component "rule" is placed twice (in "root" and in "root"); a component sits in one parent only, so give the second copy its own id"#.to_owned())
    );
}
