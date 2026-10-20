//! `parse`: the document shape, every component's typed properties, and each
//! error an agent may need to act on.

use std::collections::BTreeMap;

use polywright_a2ui::{
    A2uiError, Action, Bound, Children, Component, ComponentKind, MAX_COMPONENTS, Surface,
    TextVariant, parse,
};
use serde_json::{Value, json};

/// A document with `component` (id `c`) as the root Column's only child.
fn under_root(component: Value) -> Value {
    json!({"components": [
        {"id": "root", "component": "Column", "children": ["c"]},
        component,
    ]})
}

/// What `component` (id `c`) parses to under a root Column.
fn kind(component: Value) -> Result<ComponentKind, A2uiError> {
    parse(&under_root(component)).map(|surface| surface.components["c"].kind.clone())
}

fn invalid(message: &str) -> Result<ComponentKind, A2uiError> {
    Err(A2uiError::Invalid(message.to_owned()))
}

fn literal(value: Value) -> Bound {
    Bound::Literal(value)
}

fn path(pointer: &str) -> Bound {
    Bound::Path(pointer.to_owned())
}

#[test]
fn a_minimal_document_parses_with_empty_data() {
    let surface = parse(&json!({"components": [
        {"id": "root", "component": "Text", "text": "Hello"}
    ]}));
    assert_eq!(
        surface,
        Ok(Surface {
            components: BTreeMap::from([(
                "root".to_owned(),
                Component {
                    id: "root".to_owned(),
                    kind: ComponentKind::Text {
                        text: literal(json!("Hello")),
                        variant: TextVariant::Body,
                    },
                },
            )]),
            data: json!({}),
        })
    );
}

#[test]
fn data_is_optional_and_null_means_empty() {
    let components = json!([{"id": "root", "component": "Divider"}]);
    for (data, expected) in [
        (json!(null), json!({})),
        (json!({"a": [1, 2]}), json!({"a": [1, 2]})),
    ] {
        let surface = parse(&json!({"components": components, "data": data}));
        assert_eq!(surface.map(|s| s.data), Ok(expected));
    }
}

#[test]
fn the_document_must_be_shaped_like_a_view() {
    let cases = [
        (
            json!([]),
            r#"the document must be an object {"components": [...], "data": {...}}; got an array []"#,
        ),
        (
            json!({"data": {}}),
            r#"the document has no "components" array; write {"components": [...], "data": {...}}"#,
        ),
        (
            json!({"components": {"root": {}}}),
            r#""components" must be an array of component objects; got an object {"root":{}}"#,
        ),
        (
            json!({"components": [{"id": "root", "component": "Divider"}], "data": [1]}),
            r#""data" must be an object; got an array [1]"#,
        ),
        (
            json!({"components": []}),
            r#"no component has the id "root"; give the top-level component (usually a Column) the id "root""#,
        ),
    ];
    for (document, message) in cases {
        assert_eq!(
            parse(&document),
            Err(A2uiError::Invalid(message.to_owned())),
            "{document}"
        );
    }
}

#[test]
fn every_component_needs_an_object_with_a_good_id_and_type() {
    let cases = [
        (
            json!("Hello"),
            r#"components[1] must be an object such as {"id": "title", "component": "Text", "text": "Hello"}; got a string "Hello""#,
        ),
        (
            json!({"component": "Text", "text": "x"}),
            r#"components[1] needs an "id" string; got nothing"#,
        ),
        (
            json!({"id": 7, "component": "Divider"}),
            r#"components[1] needs an "id" string; got a number 7"#,
        ),
        (
            json!({"id": "", "component": "Divider"}),
            r##"components[1] has the id ""; an id must be non-empty and must not contain "#", which numbers repeated template items"##,
        ),
        (
            json!({"id": "c#0", "component": "Divider"}),
            r##"components[1] has the id "c#0"; an id must be non-empty and must not contain "#", which numbers repeated template items"##,
        ),
        (
            json!({"id": "c"}),
            r#"component "c" needs a "component" type string, one of Text, Button, Row, Column, List, Card, Divider, CheckBox, TextField, Slider, Markdown, Diagram, Table, Chart, Progress, Badge, Tabs, Image, WebView, Model3D, Video; got nothing"#,
        ),
        (
            json!({"id": "c", "component": true}),
            r#"component "c" needs a "component" type string, one of Text, Button, Row, Column, List, Card, Divider, CheckBox, TextField, Slider, Markdown, Diagram, Table, Chart, Progress, Badge, Tabs, Image, WebView, Model3D, Video; got a boolean true"#,
        ),
    ];
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(message), "{component}");
    }
}

#[test]
fn an_unsupported_type_names_the_supported_ones() {
    let error = kind(json!({"id": "c", "component": "Gallery", "url": "x.png"}));
    assert_eq!(
        error,
        Err(A2uiError::Unsupported {
            id: "c".to_owned(),
            kind: "Gallery".to_owned(),
        })
    );
    assert_eq!(
        error.map_err(|e| e.to_string()),
        Err(
            "component c uses unsupported type Gallery; supported: Text, Button, Row, Column, \
             List, Card, Divider, CheckBox, TextField, Slider, Markdown, Diagram, Table, Chart, \
             Progress, Badge, Tabs, Image, WebView, Model3D, Video"
                .to_owned()
        )
    );
}

#[test]
fn ids_must_be_unique() {
    let document = json!({"components": [
        {"id": "root", "component": "Column", "children": ["a"]},
        {"id": "a", "component": "Divider"},
        {"id": "a", "component": "Text", "text": "again"},
    ]});
    assert_eq!(
        parse(&document),
        Err(A2uiError::Invalid(
            r#"components[1] and components[2] both have the id "a"; every component needs its own id"#
                .to_owned()
        ))
    );
}

#[test]
fn too_many_components_is_a_limits_error() {
    let mut components = vec![json!({"id": "root", "component": "Column", "children": []})];
    components.extend(
        (1..=MAX_COMPONENTS).map(|i| json!({"id": format!("t{i}"), "component": "Divider"})),
    );
    assert_eq!(
        parse(&json!({ "components": components })),
        Err(A2uiError::Limits(
            "the view has 501 components; at most 500 are allowed, so show less or repeat one \
             template over an array in data"
                .to_owned()
        ))
    );
    components.pop();
    assert_eq!(
        parse(&json!({ "components": components })).map(|s| s.components.len()),
        Ok(MAX_COMPONENTS)
    );
}

#[test]
fn text_takes_scalars_or_bindings_and_a_variant() {
    let cases = [
        (
            json!({"text": "Hi"}),
            literal(json!("Hi")),
            TextVariant::Body,
        ),
        (
            json!({"text": 3, "variant": "h1"}),
            literal(json!(3)),
            TextVariant::H1,
        ),
        (
            json!({"text": false, "variant": "h2"}),
            literal(json!(false)),
            TextVariant::H2,
        ),
        (
            json!({"text": {"path": "/title"}, "variant": "body"}),
            path("/title"),
            TextVariant::Body,
        ),
        (
            json!({"text": {"path": "name"}, "variant": "caption"}),
            path("name"),
            TextVariant::Caption,
        ),
        (json!({"text": {"path": ""}}), path(""), TextVariant::Body),
        (
            json!({"text": {"path": "/a~0b~1c"}}),
            path("/a~0b~1c"),
            TextVariant::Body,
        ),
    ];
    for (props, text, variant) in cases {
        let mut component = json!({"id": "c", "component": "Text"});
        if let (Some(fields), Value::Object(props)) = (component.as_object_mut(), props) {
            fields.extend(props);
        }
        assert_eq!(kind(component), Ok(ComponentKind::Text { text, variant }));
    }
}

#[test]
fn unknown_properties_are_ignored() {
    let component = json!({
        "id": "c", "component": "Text", "text": "Hi", "weight": 2, "accessibility": {"label": "x"}
    });
    assert_eq!(
        kind(component),
        Ok(ComponentKind::Text {
            text: literal(json!("Hi")),
            variant: TextVariant::Body,
        })
    );
}

#[test]
fn text_rejects_what_it_cannot_show() {
    let want = r#"a string, number or boolean, or a binding {"path": "/pointer"}"#;
    let cases = [
        (
            json!({"id": "c", "component": "Text"}),
            format!(r#"component "c" (Text) needs "text": {want}"#),
        ),
        (
            json!({"id": "c", "component": "Text", "text": null}),
            format!(r#"component "c" (Text): "text" must be {want}; got null"#),
        ),
        (
            json!({"id": "c", "component": "Text", "text": ["a", "b"]}),
            format!(r#"component "c" (Text): "text" must be {want}; got an array ["a","b"]"#),
        ),
        (
            json!({"id": "c", "component": "Text", "text": {"value": "x"}}),
            format!(r#"component "c" (Text): "text" must be {want}; got an object {{"value":"x"}}"#),
        ),
        (
            json!({"id": "c", "component": "Text", "text": {"path": 3}}),
            r#"component "c" (Text): "text" is a binding, so its "path" must be a JSON Pointer string such as "/todos/0/title"; got a number 3"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Text", "text": "x", "variant": "h3"}),
            r#"component "c" (Text): "variant" must be one of "h1", "h2", "body" or "caption"; got a string "h3""#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Text", "text": "x", "variant": 1}),
            r#"component "c" (Text): "variant" must be one of "h1", "h2", "body" or "caption"; got a number 1"#.to_owned(),
        ),
    ];
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(&message), "{component}");
    }
}

#[test]
fn a_long_wrong_value_is_quoted_in_part() {
    let numbers: Vec<u32> = (0..40).collect();
    let quoted: String = serde_json::to_string(&numbers)
        .unwrap_or_default()
        .chars()
        .take(60)
        .collect();
    assert_eq!(
        kind(json!({"id": "c", "component": "Text", "text": numbers})),
        invalid(&format!(
            r#"component "c" (Text): "text" must be a string, number or boolean, or a binding {{"path": "/pointer"}}; got an array {quoted}..."#
        ))
    );
}

#[test]
fn bad_pointer_escapes_are_path_errors() {
    let cases = [
        (
            json!({"id": "c", "component": "Text", "text": {"path": "/a~2"}}),
            r#""/a~2" in component "c" property "text": every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#,
        ),
        (
            json!({"id": "c", "component": "CheckBox", "label": "x", "value": {"path": "done~"}}),
            r#""done~" in component "c" property "value": every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#,
        ),
        (
            json!({"id": "c", "component": "List", "children": {"path": "/~x", "componentId": "t"}}),
            r#""/~x" in component "c" property "children.path": every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#,
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go",
                   "action": {"event": {"name": "go", "context": {"id": {"path": "~~"}}}}}),
            r#""~~" in component "c" property "action.event.context.id": every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#,
        ),
    ];
    for (component, message) in cases {
        let error = kind(component.clone());
        assert_eq!(
            error,
            Err(A2uiError::Path(message.to_owned())),
            "{component}"
        );
        assert_eq!(
            error.map_err(|e| e.to_string()),
            Err(format!("bad path {message}"))
        );
    }
}

#[test]
fn buttons_take_a_label_a_primary_flag_and_an_action() {
    assert_eq!(
        kind(json!({"id": "c", "component": "Button", "label": "Refresh"})),
        Ok(ComponentKind::Button {
            label: literal(json!("Refresh")),
            primary: false,
            local: None,
            action: None,
        })
    );
    assert_eq!(
        kind(
            json!({"id": "c", "component": "Button", "label": {"path": "/cta"}, "primary": true,
                    "action": {"event": {"name": "save"}}})
        ),
        Ok(ComponentKind::Button {
            label: path("/cta"),
            primary: true,
            local: None,
            action: Some(Action {
                name: "save".to_owned(),
                context: BTreeMap::new(),
            }),
        })
    );
    assert_eq!(
        kind(
            json!({"id": "c", "component": "Button", "label": "Delete", "primary": false,
            "action": {"event": {"name": "delete", "context": {
                "id": {"path": "id"},
                "from": {"path": "/list/name"},
                "confirm": true,
                "tags": ["a"],
                "meta": {"source": "view"},
            }}}})
        ),
        Ok(ComponentKind::Button {
            label: literal(json!("Delete")),
            primary: false,
            local: None,
            action: Some(Action {
                name: "delete".to_owned(),
                context: BTreeMap::from([
                    ("id".to_owned(), path("id")),
                    ("from".to_owned(), path("/list/name")),
                    ("confirm".to_owned(), literal(json!(true))),
                    ("tags".to_owned(), literal(json!(["a"]))),
                    ("meta".to_owned(), literal(json!({"source": "view"}))),
                ]),
            }),
        })
    );
}

#[test]
fn buttons_reject_bad_labels_flags_and_actions() {
    let action = r#"{"event": {"name": "...", "context": {...}}}, {"set": {"path": "/x", "value": 1}}, {"set": {"path": "/in", "from": "/time"}} or {"toggle": "/playing"}"#;
    let cases = [
        (
            json!({"id": "c", "component": "Button"}),
            r#"component "c" (Button) needs "label": a string, number or boolean, or a binding {"path": "/pointer"}"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go", "primary": "yes"}),
            r#"component "c" (Button): "primary" must be true or false; got a string "yes""#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go", "action": "save"}),
            format!(r#"component "c" (Button): "action" must be {action}; got a string "save""#),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go", "action": {"name": "save"}}),
            format!(r#"component "c" (Button): "action" must be {action}; got an object {{"name":"save"}}"#),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go", "action": {"event": "save"}}),
            format!(r#"component "c" (Button): "action" must be {action}; got an object {{"event":"save"}}"#),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go", "action": {"event": {}}}),
            r#"component "c" (Button): "action"."event" needs a non-empty "name" string such as "save"; got nothing"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go", "action": {"event": {"name": ""}}}),
            r#"component "c" (Button): "action"."event" needs a non-empty "name" string such as "save"; got a string """#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go", "action": {"event": {"name": 1}}}),
            r#"component "c" (Button): "action"."event" needs a non-empty "name" string such as "save"; got a number 1"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go",
                   "action": {"event": {"name": "go", "context": ["id"]}}}),
            r#"component "c" (Button): "action.event.context" must be an object of named values; got an array ["id"]"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Button", "label": "Go",
                   "action": {"event": {"name": "go", "context": {"id": {"path": null}}}}}),
            r#"component "c" (Button): "action.event.context.id" is a binding, so its "path" must be a JSON Pointer string such as "/todos/0/title"; got null"#.to_owned(),
        ),
    ];
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(&message), "{component}");
    }
}

#[test]
fn containers_take_ids_or_a_template() {
    let explicit = Children::Explicit(vec!["a".to_owned(), "b".to_owned()]);
    let template = Children::Template {
        file: None,
        path: "/items".to_owned(),
        component: "a".to_owned(),
    };
    let leaves = json!([
        {"id": "a", "component": "Divider"},
        {"id": "b", "component": "Divider"},
    ]);
    for (type_name, children, expected) in [
        ("Row", json!(["a", "b"]), explicit.clone()),
        ("Column", json!(["a", "b"]), explicit),
        (
            "List",
            json!({"path": "/items", "componentId": "a"}),
            template,
        ),
    ] {
        let mut components =
            vec![json!({"id": "root", "component": type_name, "children": children})];
        components.extend(leaves.as_array().cloned().unwrap_or_default());
        let surface = parse(&json!({ "components": components }));
        let kind = surface.map(|s| s.components["root"].kind.clone());
        let expected = match type_name {
            "Row" => ComponentKind::Row { children: expected },
            "Column" => ComponentKind::Column { children: expected },
            _ => ComponentKind::List { children: expected },
        };
        assert_eq!(kind, Ok(expected));
    }
}

#[test]
fn containers_reject_bad_children() {
    let want = r#"a list of component ids such as ["title", "items"], or a template {"path": "/array", "componentId": "item"} (with "file" for an array in a project file read as JSON)"#;
    let mut cases = Vec::new();
    for type_name in ["Row", "Column", "List"] {
        cases.push((
            json!({"id": "c", "component": type_name}),
            format!(r#"component "c" ({type_name}) needs "children": {want}"#),
        ));
    }
    cases.extend([
        (
            json!({"id": "c", "component": "Row", "children": "a"}),
            format!(r#"component "c" (Row): "children" must be {want}; got a string "a""#),
        ),
        (
            json!({"id": "c", "component": "Column", "children": ["a", 2]}),
            r#"component "c" (Column): "children[1]" must be a component id string; got a number 2"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "List", "children": {"componentId": "a"}}),
            r#"component "c" (List): the "children" template needs "path": a JSON Pointer string to an array, such as "/todos"; got nothing"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "List", "children": {"path": ["todos"], "componentId": "a"}}),
            r#"component "c" (List): the "children" template needs "path": a JSON Pointer string to an array, such as "/todos"; got an array ["todos"]"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "List", "children": {"path": "/todos"}}),
            r#"component "c" (List): the "children" template needs "componentId": the id of the component to repeat for each item; got nothing"#.to_owned(),
        ),
    ]);
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(&message), "{component}");
    }
}

#[test]
fn cards_take_one_child_id() {
    let document = json!({"components": [
        {"id": "root", "component": "Card", "child": "body"},
        {"id": "body", "component": "Text", "text": "Inside"},
    ]});
    assert_eq!(
        parse(&document).map(|s| s.components["root"].kind.clone()),
        Ok(ComponentKind::Card {
            child: "body".to_owned()
        })
    );
    assert_eq!(
        kind(json!({"id": "c", "component": "Card"})),
        invalid(r#"component "c" (Card) needs "child": a component id string"#)
    );
    assert_eq!(
        kind(json!({"id": "c", "component": "Card", "child": ["body"]})),
        invalid(
            r#"component "c" (Card): "child" must be a component id string; got an array ["body"]"#
        )
    );
}

#[test]
fn dividers_take_nothing() {
    assert_eq!(
        kind(json!({"id": "c", "component": "Divider", "label": "ignored"})),
        Ok(ComponentKind::Divider)
    );
}

#[test]
fn checkboxes_take_a_label_and_a_boolean() {
    assert_eq!(
        kind(json!({"id": "c", "component": "CheckBox", "label": "Done", "value": true})),
        Ok(ComponentKind::CheckBox {
            label: literal(json!("Done")),
            value: literal(json!(true)),
        })
    );
    assert_eq!(
        kind(
            json!({"id": "c", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}})
        ),
        Ok(ComponentKind::CheckBox {
            label: path("title"),
            value: path("done"),
        })
    );
    let cases = [
        (
            json!({"id": "c", "component": "CheckBox", "value": true}),
            r#"component "c" (CheckBox) needs "label": a string, number or boolean, or a binding {"path": "/pointer"}"#,
        ),
        (
            json!({"id": "c", "component": "CheckBox", "label": "Done"}),
            r#"component "c" (CheckBox) needs "value": true, false or a binding {"path": "/pointer"}"#,
        ),
        (
            json!({"id": "c", "component": "CheckBox", "label": "Done", "value": "yes"}),
            r#"component "c" (CheckBox): "value" must be true, false or a binding {"path": "/pointer"}; got a string "yes""#,
        ),
    ];
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(message), "{component}");
    }
}

#[test]
fn text_fields_take_a_label_and_a_string() {
    assert_eq!(
        kind(json!({"id": "c", "component": "TextField", "label": "Name", "value": ""})),
        Ok(ComponentKind::TextField {
            label: literal(json!("Name")),
            value: literal(json!("")),
        })
    );
    assert_eq!(
        kind(json!({"id": "c", "component": "TextField", "label": 1, "value": {"path": "/draft"}})),
        Ok(ComponentKind::TextField {
            label: literal(json!(1)),
            value: path("/draft"),
        })
    );
    let cases = [
        (
            json!({"id": "c", "component": "TextField", "value": "x"}),
            r#"component "c" (TextField) needs "label": a string, number or boolean, or a binding {"path": "/pointer"}"#,
        ),
        (
            json!({"id": "c", "component": "TextField", "label": "Name"}),
            r#"component "c" (TextField) needs "value": a string or a binding {"path": "/pointer"}"#,
        ),
        (
            json!({"id": "c", "component": "TextField", "label": "Name", "value": 5}),
            r#"component "c" (TextField): "value" must be a string or a binding {"path": "/pointer"}; got a number 5"#,
        ),
    ];
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(message), "{component}");
    }
}
