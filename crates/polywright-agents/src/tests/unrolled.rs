//! The panel schema a model is given: no definition refers back to itself,
//! since no model API takes one that does, yet it still describes panels
//! that nest deeply.

use super::*;

/// The `$defs` names `value` refers to directly.
fn refs(value: &Value) -> Vec<String> {
    match value {
        Value::Object(fields) => {
            let own = fields.get("$ref").and_then(Value::as_str);
            let own = own.and_then(|reference| reference.strip_prefix("#/$defs/"));
            let own = own.map(|rest| rest.split('/').next().unwrap_or(rest).to_string());
            own.into_iter()
                .chain(fields.values().flat_map(refs))
                .collect()
        }
        Value::Array(items) => items.iter().flat_map(refs).collect(),
        _ => Vec::new(),
    }
}

/// Whether some definition in `schema`'s `$defs` reaches itself.
fn loops(schema: &Value) -> bool {
    let defs = schema["$defs"].as_object().cloned().unwrap_or_default();
    defs.iter().any(|(name, def)| {
        let mut seen = BTreeSet::new();
        let mut todo = refs(def);
        while let Some(next) = todo.pop() {
            if seen.insert(next.clone()) {
                todo.extend(defs.get(&next).map(refs).unwrap_or_default());
            }
        }
        seen.contains(name)
    })
}

/// `inner` wrapped in `levels` columns.
fn nested(levels: usize, inner: Value) -> Value {
    (0..levels).fold(
        inner,
        |inner, _| json!({"kind": "column", "children": [inner]}),
    )
}

#[test]
fn a_looping_definition_is_copied_out_to_a_depth() {
    let schema = json!({
        "$defs": {
            "node": {
                "type": "object",
                "properties": {
                    "kids": {"type": "array", "items": {"$ref": "#/$defs/node"}},
                    "leaf": {"$ref": "#/$defs/leaf"},
                    "name": {"$ref": "#/$defs/node/properties/leaf"}
                }
            },
            "leaf": {"type": "string"},
            "unused": {"type": "number"}
        },
        "$ref": "#/$defs/node",
        "properties": {"elsewhere": {"$ref": "other.json"}}
    });
    let open = json!({
        "type": "object",
        "description": "Nested too deeply to describe here; it is checked when the panel arrives."
    });
    let node = |kids: Value, name: Value| {
        json!({
            "type": "object",
            "properties": {
                "kids": {"type": "array", "items": kids},
                "leaf": {"$ref": "#/$defs/leaf"},
                "name": name
            }
        })
    };
    assert_eq!(
        panels::unrolled(schema, 2),
        json!({
            "$ref": "#/$defs/node.0",
            "properties": {"elsewhere": {"$ref": "other.json"}},
            "$defs": {
                "node.0": node(
                    json!({"$ref": "#/$defs/node.1"}),
                    json!({"$ref": "#/$defs/node.1/properties/leaf"})
                ),
                "node.1": node(open.clone(), open),
                "leaf": {"type": "string"}
            }
        })
    );
    // A schema with no definitions is left as it is.
    let plain = json!({"type": "object", "$defs": []});
    assert_eq!(panels::unrolled(plain.clone(), 2), plain);
    assert_eq!(panels::unrolled(json!(true), 2), json!(true));
}

#[test]
fn the_panel_schema_a_model_is_given_does_not_loop() {
    let catalog = pipe_catalog::catalog().json_schema();
    assert!(loops(&catalog), "the catalog's own schema nests elements");
    let (document, defs) = panels::hoisted(catalog);
    let schema = panels::with_defs(document, defs);
    assert!(!loops(&schema));
    assert!(!loops(&panels::panel_built(
        pipe_catalog::catalog().json_schema()
    )));
    let tools = super::catalog().project_agent.tools;
    assert!(!loops(&tool(&tools, PROPOSE_PANEL).parameters));
    // It still checks a panel nested as deeply as panels go, and an element
    // in it that is wrong.
    let panel = |ui: Value| json!({"pipeui": 1, "id": "deep", "title": "Deep", "ui": ui});
    let button = json!({"kind": "button", "id": "run", "label": "Run"});
    let errors = |value: &Value| pipeui_core::schema::validate(&schema, value);
    assert_eq!(errors(&small_panel()), Vec::new());
    assert_eq!(errors(&panel(nested(7, button))), Vec::new());
    assert!(!errors(&panel(nested(7, json!({"kind": "button", "nope": 1})))).is_empty());
    // Past that, it takes any object; PolyWright checks it when it arrives.
    assert_eq!(
        errors(&panel(nested(12, json!({"kind": "nope"})))),
        Vec::new()
    );
}
