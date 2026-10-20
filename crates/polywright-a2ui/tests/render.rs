//! `render`: every component, binding resolution (absolute, relative, the
//! item itself, escapes), templates and their ids, conversions, action
//! contexts, and the limits that hold even for hand-built surfaces.

use polywright_a2ui::{
    A2uiError, Bound, Children, Component, ComponentKind, MAX_RENDERED_NODES, Node, ResolvedAction,
    Surface, TextVariant, parse, render,
};
use serde_json::{Value, json};

fn draw(components: Value, data: Value) -> Result<Node, A2uiError> {
    render(&parse(&json!({"components": components, "data": data}))?)
}

fn text(text: &str, variant: TextVariant) -> Node {
    Node::Text {
        text: text.to_owned(),
        variant,
    }
}

fn body(text_: &str) -> Node {
    text(text_, TextVariant::Body)
}

fn check(id: &str, label: &str, checked: bool, path: Option<&str>) -> Node {
    Node::CheckBox {
        id: id.to_owned(),
        label: label.to_owned(),
        checked,
        path: path.map(str::to_owned),
    }
}

fn field(id: &str, label: &str, value: &str, path: Option<&str>) -> Node {
    Node::TextField {
        id: id.to_owned(),
        label: label.to_owned(),
        value: value.to_owned(),
        path: path.map(str::to_owned),
    }
}

fn button(id: &str, label: &str, primary: bool, action: Option<(&str, Value)>) -> Node {
    Node::Button {
        id: id.to_owned(),
        label: label.to_owned(),
        primary,
        local: None,
        action: action.map(|(name, context)| ResolvedAction {
            name: name.to_owned(),
            context,
        }),
    }
}

#[test]
fn every_component_draws() {
    let components = json!([
        {"id": "root", "component": "Column", "children": ["big", "medium", "plain", "quiet", "row", "card", "rule", "list"]},
        {"id": "big", "component": "Text", "text": "Title", "variant": "h1"},
        {"id": "medium", "component": "Text", "text": 2, "variant": "h2"},
        {"id": "plain", "component": "Text", "text": true},
        {"id": "quiet", "component": "Text", "text": {"path": "/note"}, "variant": "caption"},
        {"id": "row", "component": "Row", "children": ["done", "name"]},
        {"id": "done", "component": "CheckBox", "label": "Done", "value": true},
        {"id": "name", "component": "TextField", "label": "Name", "value": "Ada"},
        {"id": "card", "component": "Card", "child": "go"},
        {"id": "go", "component": "Button", "label": "Go", "primary": true,
         "action": {"event": {"name": "go", "context": {"n": 1}}}},
        {"id": "rule", "component": "Divider"},
        {"id": "list", "component": "List", "children": ["later"]},
        {"id": "later", "component": "Button", "label": "Later"},
    ]);
    assert_eq!(
        draw(components, json!({"note": "quiet"})),
        Ok(Node::Column(vec![
            text("Title", TextVariant::H1),
            text("2", TextVariant::H2),
            body("true"),
            text("quiet", TextVariant::Caption),
            Node::Row(vec![
                check("done", "Done", true, None),
                field("name", "Name", "Ada", None),
            ]),
            Node::Card(Box::new(button(
                "go",
                "Go",
                true,
                Some(("go", json!({"n": 1})))
            ))),
            Node::Divider,
            Node::List(vec![button("later", "Later", false, None)]),
        ]))
    );
}

#[test]
fn text_shows_strings_numbers_and_booleans_and_nothing_else() {
    let keys = ["s", "i", "f", "b", "n", "o", "a", "missing"];
    let mut components = vec![json!({"id": "root", "component": "Row", "children": keys})];
    components.extend(
        keys.map(
            |key| json!({"id": key, "component": "Text", "text": {"path": format!("/{key}")}}),
        ),
    );
    let data = json!({"s": "x", "i": -3, "f": 2.5, "b": false, "n": null, "o": {"k": 1}, "a": [1]});
    assert_eq!(
        draw(Value::Array(components), data),
        Ok(Node::Row(
            ["x", "-3", "2.5", "false", "", "", "", ""]
                .map(body)
                .to_vec()
        ))
    );
}

#[test]
fn inputs_take_their_own_type_and_carry_their_path() {
    let components = json!([
        {"id": "root", "component": "Column", "children": ["on", "odd", "gone", "name", "count", "blank"]},
        {"id": "on", "component": "CheckBox", "label": {"path": "/label"}, "value": {"path": "/on"}},
        {"id": "odd", "component": "CheckBox", "label": 7, "value": {"path": "/name"}},
        {"id": "gone", "component": "CheckBox", "label": {"path": "/nope"}, "value": {"path": "/nope"}},
        {"id": "name", "component": "TextField", "label": "Name", "value": {"path": "/name"}},
        {"id": "count", "component": "TextField", "label": "Count", "value": {"path": "/count"}},
        {"id": "blank", "component": "TextField", "label": "New", "value": {"path": "/draft/title"}},
    ]);
    let data = json!({"label": "Ready", "on": true, "name": "Ada", "count": 3});
    assert_eq!(
        draw(components, data),
        Ok(Node::Column(vec![
            check("on", "Ready", true, Some("/on")),
            check("odd", "7", false, Some("/name")),
            check("gone", "", false, Some("/nope")),
            field("name", "Name", "Ada", Some("/name")),
            field("count", "Count", "", Some("/count")),
            field("blank", "New", "", Some("/draft/title")),
        ]))
    );
}

#[test]
fn templates_repeat_per_item_with_stable_ids() {
    let components = json!([
        {"id": "root", "component": "List", "children": {"path": "/todos", "componentId": "todo"}},
        {"id": "todo", "component": "Row", "children": ["done", "owner"]},
        {"id": "done", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}},
        {"id": "owner", "component": "Text", "text": {"path": "/owner"}, "variant": "caption"},
    ]);
    let data = json!({"owner": "Sam", "todos": [
        {"title": "Write tests", "done": true},
        {"title": "Ship", "done": false},
    ]});
    assert_eq!(
        draw(components, data),
        Ok(Node::List(vec![
            Node::Row(vec![
                check("done#0", "Write tests", true, Some("/todos/0/done")),
                text("Sam", TextVariant::Caption),
            ]),
            Node::Row(vec![
                check("done#1", "Ship", false, Some("/todos/1/done")),
                text("Sam", TextVariant::Caption),
            ]),
        ]))
    );
}

#[test]
fn nested_templates_resolve_relative_paths_against_the_inner_item() {
    let components = json!([
        {"id": "root", "component": "Column", "children": {"path": "/groups", "componentId": "group"}},
        {"id": "group", "component": "Column", "children": ["name", "items"]},
        {"id": "name", "component": "Text", "text": {"path": "name"}, "variant": "h2"},
        {"id": "items", "component": "Row", "children": {"path": "items", "componentId": "item"}},
        {"id": "item", "component": "TextField", "label": {"path": "/label"}, "value": {"path": "t"}},
    ]);
    let data = json!({"label": "Item", "groups": [
        {"name": "A", "items": [{"t": "a1"}, {"t": "a2"}]},
        {"name": "B", "items": [{"t": "b1"}]},
    ]});
    assert_eq!(
        draw(components, data),
        Ok(Node::Column(vec![
            Node::Column(vec![
                text("A", TextVariant::H2),
                Node::Row(vec![
                    field("item#0#0", "Item", "a1", Some("/groups/0/items/0/t")),
                    field("item#0#1", "Item", "a2", Some("/groups/0/items/1/t")),
                ]),
            ]),
            Node::Column(vec![
                text("B", TextVariant::H2),
                Node::Row(vec![field(
                    "item#1#0",
                    "Item",
                    "b1",
                    Some("/groups/1/items/0/t")
                )]),
            ]),
        ]))
    );
}

#[test]
fn the_empty_path_is_the_item_itself() {
    let components = json!([
        {"id": "root", "component": "Column", "children": ["tags", "flags"]},
        {"id": "tags", "component": "Row", "children": {"path": "/tags", "componentId": "tag"}},
        {"id": "tag", "component": "Text", "text": {"path": ""}},
        {"id": "flags", "component": "List", "children": {"path": "/flags", "componentId": "flag"}},
        {"id": "flag", "component": "CheckBox", "label": "Flag", "value": {"path": ""}},
    ]);
    let data = json!({"tags": ["rust", 2026], "flags": [true, false]});
    assert_eq!(
        draw(components, data),
        Ok(Node::Column(vec![
            Node::Row(vec![body("rust"), body("2026")]),
            Node::List(vec![
                check("flag#0", "Flag", true, Some("/flags/0")),
                check("flag#1", "Flag", false, Some("/flags/1")),
            ]),
        ]))
    );
}

#[test]
fn outside_a_template_relative_paths_start_at_the_data_root() {
    let components = json!([
        {"id": "root", "component": "Column", "children": ["title", "done", "whole"]},
        {"id": "title", "component": "Text", "text": {"path": "page/title"}},
        {"id": "done", "component": "CheckBox", "label": "Done", "value": {"path": "done"}},
        {"id": "whole", "component": "CheckBox", "label": "All", "value": {"path": ""}},
    ]);
    assert_eq!(
        draw(components, json!({"page": {"title": "Home"}, "done": true})),
        Ok(Node::Column(vec![
            body("Home"),
            check("done", "Done", true, Some("/done")),
            check("whole", "All", false, Some("")),
        ]))
    );
}

#[test]
fn a_template_over_anything_but_an_array_draws_nothing() {
    let components = json!([
        {"id": "root", "component": "Row", "children": ["object", "string", "missing", "empty"]},
        {"id": "object", "component": "List", "children": {"path": "/object", "componentId": "a"}},
        {"id": "string", "component": "List", "children": {"path": "/string", "componentId": "b"}},
        {"id": "missing", "component": "List", "children": {"path": "/missing", "componentId": "c"}},
        {"id": "empty", "component": "List", "children": {"path": "/empty", "componentId": "d"}},
        {"id": "a", "component": "Divider"},
        {"id": "b", "component": "Divider"},
        {"id": "c", "component": "Divider"},
        {"id": "d", "component": "Divider"},
    ]);
    let data = json!({"object": {"0": 1}, "string": "abc", "empty": []});
    assert_eq!(
        draw(components, data),
        Ok(Node::Row(vec![
            Node::List(vec![]),
            Node::List(vec![]),
            Node::List(vec![]),
            Node::List(vec![]),
        ]))
    );
}

#[test]
fn pointer_escapes_resolve_in_absolute_and_relative_paths() {
    let components = json!([
        {"id": "root", "component": "Column", "children": ["direct", "list"]},
        {"id": "direct", "component": "Text", "text": {"path": "/a~1b/m~0n"}},
        {"id": "list", "component": "List", "children": {"path": "/odd~1keys", "componentId": "entry"}},
        {"id": "entry", "component": "TextField", "label": "Key", "value": {"path": "k~11~0"}},
    ]);
    let data = json!({"a/b": {"m~n": "v"}, "odd/keys": [{"k/1~": "w"}]});
    assert_eq!(
        draw(components, data),
        Ok(Node::Column(vec![
            body("v"),
            Node::List(vec![field(
                "entry#0",
                "Key",
                "w",
                Some("/odd~1keys/0/k~11~0")
            )]),
        ]))
    );
}

#[test]
fn action_contexts_resolve_into_an_object() {
    let components = json!([
        {"id": "root", "component": "List", "children": {"path": "/todos", "componentId": "remove"}},
        {"id": "remove", "component": "Button", "label": {"path": "title"},
         "action": {"event": {"name": "remove", "context": {
             "id": {"path": "id"},
             "list": {"path": "/name"},
             "gone": {"path": "nope"},
             "fixed": [1, {"deep": true}],
         }}}},
    ]);
    let data = json!({"name": "Inbox", "todos": [{"id": 7, "title": "Seven"}, {"id": "x", "title": "Ex"}]});
    assert_eq!(
        draw(components, data),
        Ok(Node::List(vec![
            button(
                "remove#0",
                "Seven",
                false,
                Some((
                    "remove",
                    json!({"id": 7, "list": "Inbox", "gone": null, "fixed": [1, {"deep": true}]})
                )),
            ),
            button(
                "remove#1",
                "Ex",
                false,
                Some((
                    "remove",
                    json!({"id": "x", "list": "Inbox", "gone": null, "fixed": [1, {"deep": true}]})
                )),
            ),
        ]))
    );
}

#[test]
fn rendering_stops_at_max_rendered_nodes() {
    let components = json!([
        {"id": "root", "component": "List", "children": {"path": "/items", "componentId": "row"}},
        {"id": "row", "component": "Divider"},
    ]);
    let items = |count: usize| json!({"items": vec![Value::Null; count]});
    let drawn = draw(components.clone(), items(MAX_RENDERED_NODES - 1));
    assert_eq!(
        drawn.map(|node| match node {
            Node::List(children) => children.len(),
            _ => 0,
        }),
        Ok(MAX_RENDERED_NODES - 1)
    );
    let error = Err(A2uiError::Limits(
        "the view draws more than 10000 nodes once its templates repeat; show fewer items, or \
         avoid nesting templates over large arrays"
            .to_owned(),
    ));
    assert_eq!(draw(components, items(MAX_RENDERED_NODES)), error);
    // Two templates nested over the same 100 items draw 1 + 100 + 100 * 100.
    let nested = json!([
        {"id": "root", "component": "List", "children": {"path": "/items", "componentId": "outer"}},
        {"id": "outer", "component": "Row", "children": {"path": "/items", "componentId": "inner"}},
        {"id": "inner", "component": "Divider"},
    ]);
    assert_eq!(draw(nested, items(100)), error);
}

fn surface(components: Vec<(&str, ComponentKind)>, data: Value) -> Surface {
    Surface {
        components: components
            .into_iter()
            .map(|(id, kind)| {
                (
                    id.to_owned(),
                    Component {
                        id: id.to_owned(),
                        kind,
                    },
                )
            })
            .collect(),
        data,
    }
}

fn ids(ids: &[&str]) -> Children {
    Children::Explicit(ids.iter().map(|id| (*id).to_owned()).collect())
}

fn missing(from: &str, id: &str) -> Result<Node, A2uiError> {
    Err(A2uiError::Missing {
        from: from.to_owned(),
        missing: id.to_owned(),
    })
}

#[test]
fn a_hand_built_surface_without_a_root_is_invalid() {
    assert_eq!(
        render(&surface(vec![("main", ComponentKind::Divider)], json!({}))),
        Err(A2uiError::Invalid(
            r#"no component has the id "root"; give the top-level component (usually a Column) the id "root""#
                .to_owned()
        ))
    );
}

#[test]
fn a_hand_built_surface_with_dangling_references_is_missing() {
    let row = surface(
        vec![(
            "root",
            ComponentKind::Row {
                children: ids(&["ghost"]),
            },
        )],
        json!({}),
    );
    assert_eq!(render(&row), missing("root", "ghost"));

    let column = surface(
        vec![(
            "root",
            ComponentKind::Column {
                children: Children::Template {
                    file: None,
                    path: "/items".to_owned(),
                    component: "ghost".to_owned(),
                },
            },
        )],
        json!({"items": [1]}),
    );
    assert_eq!(render(&column), missing("root", "ghost"));
    // Over no items, the template is never looked up.
    let empty = Surface {
        data: json!({"items": []}),
        ..column
    };
    assert_eq!(render(&empty), Ok(Node::Column(vec![])));

    let list = surface(
        vec![
            (
                "root",
                ComponentKind::List {
                    children: ids(&["card"]),
                },
            ),
            (
                "card",
                ComponentKind::Card {
                    child: "ghost".to_owned(),
                },
            ),
        ],
        json!({}),
    );
    assert_eq!(render(&list), missing("card", "ghost"));
}

#[test]
fn a_hand_built_cycle_hits_the_depth_limit() {
    let looped = surface(
        vec![
            (
                "root",
                ComponentKind::Card {
                    child: "loop".to_owned(),
                },
            ),
            (
                "loop",
                ComponentKind::Card {
                    child: "loop".to_owned(),
                },
            ),
        ],
        json!({}),
    );
    assert_eq!(
        render(&looped),
        Err(A2uiError::Limits(
            r#"component "loop" is nested more than 32 levels deep; at most 32 are allowed (a cycle also shows up this way)"#
                .to_owned()
        ))
    );
}

#[test]
fn hand_built_literals_of_other_types_draw_as_empty_or_false() {
    let odd = surface(
        vec![
            (
                "root",
                ComponentKind::Row {
                    children: ids(&["t", "c", "f"]),
                },
            ),
            (
                "t",
                ComponentKind::Text {
                    text: Bound::Literal(json!({"not": "text"})),
                    variant: TextVariant::Body,
                },
            ),
            (
                "c",
                ComponentKind::CheckBox {
                    label: Bound::Literal(json!(null)),
                    value: Bound::Literal(json!("true")),
                },
            ),
            (
                "f",
                ComponentKind::TextField {
                    label: Bound::Literal(json!([])),
                    value: Bound::Literal(json!(5)),
                },
            ),
        ],
        json!(null),
    );
    assert_eq!(
        render(&odd),
        Ok(Node::Row(vec![
            body(""),
            check("c", "", false, None),
            field("f", "", "", None),
        ]))
    );
}
