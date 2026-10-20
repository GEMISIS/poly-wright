//! `json_schema`: checked with a small validator of just the keywords it
//! uses, against the documents `parse` accepts and refuses, so the schema
//! and the parser say the same thing wherever a schema can say it.

use std::collections::BTreeSet;

use polywright_a2ui::{A2uiError, MAX_COMPONENTS, MAX_SERIES, authoring_guide, json_schema, parse};
use serde_json::{Map, Value, json};

/// The keywords the checker understands, plus the ones that only annotate.
const KEYWORDS: [&str; 18] = [
    "type",
    "enum",
    "const",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "anyOf",
    "minItems",
    "maxItems",
    "minLength",
    "minimum",
    "maximum",
    "pattern",
    "$schema",
    "title",
    "description",
    "default",
];

/// Whether `value` is of the JSON Schema type `kind`.
fn is(kind: &str, value: &Value) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        other => panic!("the checker does not know the type {other}"),
    }
}

/// Checks `value` against `schema`, saying where it first fails.
fn check(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let fail = |why: String| Err(format!("{at}: {why}"));
    match schema.get("type") {
        Some(Value::String(kind)) if !is(kind, value) => return fail(format!("not a {kind}")),
        Some(Value::Array(kinds)) if !kinds.iter().any(|k| is(k.as_str().unwrap_or(""), value)) => {
            return fail(format!("not one of {kinds:?}"));
        }
        _ => {}
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.contains(value)
    {
        return fail(format!("{value} is not one of {options:?}"));
    }
    if let Some(constant) = schema.get("const")
        && constant != value
    {
        return fail(format!("{value} is not {constant}"));
    }
    if let Some(n) = value.as_f64() {
        if schema
            .get("minimum")
            .and_then(Value::as_f64)
            .is_some_and(|min| n < min)
        {
            return fail(format!("{n} is too small"));
        }
        if schema
            .get("maximum")
            .and_then(Value::as_f64)
            .is_some_and(|max| n > max)
        {
            return fail(format!("{n} is too big"));
        }
    }
    if let Some(text) = value.as_str() {
        let min = schema.get("minLength").and_then(Value::as_u64).unwrap_or(0);
        if (text.chars().count() as u64) < min {
            return fail(format!("{text:?} is too short"));
        }
        match schema.get("pattern").and_then(Value::as_str) {
            None => {}
            Some("^[^#]+$") if text.is_empty() || text.contains('#') => {
                return fail(format!("{text:?} does not match the pattern"));
            }
            Some("^[^#]+$") => {}
            Some(other) => panic!("the checker does not know the pattern {other}"),
        }
    }
    if let Some(items) = value.as_array() {
        let count = items.len() as u64;
        if schema
            .get("minItems")
            .and_then(Value::as_u64)
            .is_some_and(|min| count < min)
        {
            return fail("too few items".to_owned());
        }
        if schema
            .get("maxItems")
            .and_then(Value::as_u64)
            .is_some_and(|max| count > max)
        {
            return fail("too many items".to_owned());
        }
        if let Some(item) = schema.get("items") {
            for (index, value) in items.iter().enumerate() {
                check(item, value, &format!("{at}[{index}]"))?;
            }
        }
    }
    if let Some(object) = value.as_object() {
        for name in schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !object.contains_key(name) {
                return fail(format!("missing {name}"));
            }
        }
        let properties = schema.get("properties").and_then(Value::as_object);
        for (name, member) in object {
            match (
                properties.and_then(|p| p.get(name)),
                schema.get("additionalProperties"),
            ) {
                (Some(sub), _) | (None, Some(sub @ Value::Object(_))) => {
                    check(sub, member, &format!("{at}.{name}"))?;
                }
                (None, Some(Value::Bool(false))) => return fail(format!("unknown {name}")),
                (None, _) => {}
            }
        }
    }
    if let Some(branches) = schema.get("anyOf").and_then(Value::as_array) {
        let errors: Vec<String> = branches
            .iter()
            .filter_map(|branch| check(branch, value, at).err())
            .collect();
        if errors.len() == branches.len() {
            return fail(format!("fits none of anyOf: {errors:?}"));
        }
    }
    Ok(())
}

/// Every subschema of `schema`, itself included.
fn subschemas(schema: &Value) -> Vec<&Value> {
    let mut all = vec![schema];
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        all.extend(properties.values().flat_map(subschemas));
    }
    for key in ["items", "additionalProperties"] {
        if let Some(sub @ Value::Object(_)) = schema.get(key) {
            all.extend(subschemas(sub));
        }
    }
    if let Some(branches) = schema.get("anyOf").and_then(Value::as_array) {
        all.extend(branches.iter().flat_map(subschemas));
    }
    all
}

fn valid(document: &Value) -> Result<(), String> {
    check(&json_schema(), document, "$")
}

/// The JSON documents in the authoring guide: the panel example and the
/// closing example.
fn guide_documents() -> Vec<Value> {
    let guide = authoring_guide();
    let panel = guide
        .split_once("with a flowchart:\n")
        .and_then(|(_, rest)| rest.split_once("\nwith docs/"))
        .map(|(document, _)| document)
        .unwrap_or_default();
    let example = guide
        .split_once("Example:\n")
        .map(|(_, example)| example)
        .unwrap_or_default();
    [panel, example]
        .iter()
        .map(|text| serde_json::from_str(text).expect("the guide's examples are JSON"))
        .collect()
}

/// One full example of each component type, as component `c` (with `x` and
/// `y` for the components it places), every optional property set.
fn full_examples() -> Vec<(&'static str, Value)> {
    let bound_file = json!({"file": "data/stats.json", "path": "/days"});
    vec![
        ("Text", json!({"text": "Hi", "variant": "h2"})),
        (
            "Button",
            json!({"label": "Go", "primary": true, "action": {"event": {"name": "go", "context": {"a": {"path": "/a"}}}}}),
        ),
        ("Row", json!({"children": ["x"]})),
        (
            "Column",
            json!({"children": {"path": "/items", "componentId": "x"}}),
        ),
        ("List", json!({"children": ["x", "y"]})),
        ("Card", json!({"child": "x"})),
        ("Divider", json!({})),
        (
            "CheckBox",
            json!({"label": "Done", "value": {"path": "/done"}}),
        ),
        ("TextField", json!({"label": "Name", "value": "Ada"})),
        (
            "Slider",
            json!({"value": {"file": ".polywright/panels/c/state.json", "path": "/t"}, "min": 0, "max": {"path": "/d"}, "step": 0.5, "label": "Time"}),
        ),
        (
            "Markdown",
            json!({"text": {"file": "docs/architecture.md"}}),
        ),
        (
            "Diagram",
            json!({"source": "graph TD\n  a --> b", "details": {"a": {"text": "A", "file": "src/a.ts", "panel": "p"}}}),
        ),
        (
            "Table",
            json!({"columns": [{"key": "name", "label": "Name"}], "rows": {"file": "data/team.json", "path": ""}}),
        ),
        (
            "Chart",
            json!({"kind": "line", "labels": bound_file, "series": [{"name": "Runs", "values": [1, null, 2.5]}]}),
        ),
        (
            "Progress",
            json!({"value": 0.5, "label": {"path": "/what"}}),
        ),
        ("Badge", json!({"text": "Live", "tone": "success"})),
        (
            "Tabs",
            json!({"tabs": [{"label": "A", "child": "x"}, {"label": "B", "child": "y"}]}),
        ),
        (
            "Image",
            json!({"src": {"file": "art/cover.png"}, "alt": "The cover", "caption": {"path": "/c"}, "fit": "cover", "height": 160}),
        ),
        (
            "WebView",
            json!({"src": ".polywright/panels/map/index.html", "note": "No native map", "height": 300, "capabilities": {"network": ["https://tile.openstreetmap.org"], "files": ["data/*.json"]}}),
        ),
        (
            "Model3D",
            json!({"file": "models/robot.glb", "aspect": "4:3", "toolbar": false, "details": {"arm": {"text": "The arm", "file": "src/arm.ts", "panel": "p"}}}),
        ),
        (
            "Video",
            json!({"file": {"file": "footage/ep12.mp4"}, "poster": "art/ep12.png", "controls": false, "muted": true, "aspect": "16:9", "trim": true, "bind": {"time": "/t", "in": {"file": ".polywright/panels/c/state.json", "path": "/in"}}}),
        ),
    ]
}

/// A document with `props` as component `c` of `type_name` under the root.
fn document(type_name: &str, props: &Value) -> Value {
    let mut component = json!({"id": "c", "component": type_name});
    if let (Some(fields), Some(props)) = (component.as_object_mut(), props.as_object()) {
        fields.extend(props.clone());
    }
    json!({"components": [
        {"id": "root", "component": "Column", "children": ["c"]},
        component,
        {"id": "x", "component": "Divider"},
        {"id": "y", "component": "Divider"},
    ], "data": {"items": []}})
}

#[test]
fn the_schema_uses_only_keywords_the_checker_knows() {
    let schema = json_schema();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    for sub in subschemas(&schema) {
        for key in sub
            .as_object()
            .expect("every subschema is an object")
            .keys()
        {
            assert!(
                KEYWORDS.contains(&key.as_str()),
                "unknown keyword {key} in {sub}"
            );
        }
    }
    assert!(!schema.to_string().contains("$ref"));
}

#[test]
fn the_schema_names_every_type_parse_supports() {
    let schema = json_schema();
    let item = &schema["properties"]["components"]["items"];
    let types: Vec<&str> = item["properties"]["component"]["enum"]
        .as_array()
        .expect("an enum")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let examples: Vec<&str> = full_examples().iter().map(|(name, _)| *name).collect();
    assert_eq!(types, examples);
    assert_eq!(item["anyOf"].as_array().map(Vec::len), Some(types.len()));
    let message = A2uiError::Unsupported {
        id: "c".to_owned(),
        kind: "Gallery".to_owned(),
    }
    .to_string();
    assert!(message.ends_with(&types.join(", ")), "{message}");
    assert_eq!(
        schema["properties"]["components"]["maxItems"],
        MAX_COMPONENTS
    );
}

#[test]
fn every_full_example_fits_both() {
    for (type_name, props) in full_examples() {
        let document = document(type_name, &props);
        assert_eq!(valid(&document), Ok(()), "{type_name}");
        assert!(
            parse(&document).is_ok(),
            "{type_name}: {:?}",
            parse(&document)
        );
    }
    let recipes = polywright_a2ui::recipes()
        .iter()
        .map(|recipe| serde_json::from_str(recipe.example).expect("JSON"));
    for document in guide_documents().into_iter().chain(recipes) {
        assert_eq!(valid(&document), Ok(()), "{document}");
        assert!(parse(&document).is_ok(), "{document}");
    }
}

#[test]
fn the_schema_requires_exactly_what_parse_requires() {
    for (type_name, props) in full_examples() {
        let mut required = BTreeSet::new();
        for name in props.as_object().map(Map::keys).into_iter().flatten() {
            let mut partial = props.clone();
            partial.as_object_mut().map(|fields| fields.remove(name));
            let document = document(type_name, &partial);
            let by_parse = parse(&document).is_ok();
            assert_eq!(
                valid(&document).is_ok(),
                by_parse,
                "{type_name} without {name}"
            );
            if !by_parse {
                required.insert(name.clone());
            }
        }
        assert!(
            !required.is_empty() || matches!(type_name, "Divider"),
            "{type_name} requires something"
        );
    }
}

#[test]
fn the_schema_refuses_shapes_parse_refuses() {
    let wrong = [
        ("Text", json!({"text": [1]})),
        ("Text", json!({"text": "a", "variant": "h3"})),
        ("Button", json!({"label": "Go", "primary": "yes"})),
        (
            "Button",
            json!({"label": "Go", "action": {"event": {"name": ""}}}),
        ),
        ("Row", json!({"children": "x"})),
        ("Row", json!({"children": {"path": "/a"}})),
        ("Card", json!({"child": 1})),
        ("CheckBox", json!({"label": "a", "value": "yes"})),
        ("TextField", json!({"label": "a", "value": 1})),
        ("Markdown", json!({"text": 1})),
        ("Markdown", json!({"text": {"file": ""}})),
        (
            "Diagram",
            json!({"source": "graph TD", "details": {"a": {"text": 1}}}),
        ),
        ("Table", json!({"columns": [], "rows": []})),
        ("Table", json!({"columns": [{"key": "a"}], "rows": []})),
        (
            "Table",
            json!({"columns": [{"key": "a", "label": "A"}], "rows": [1]}),
        ),
        (
            "Chart",
            json!({"kind": "pie", "labels": [], "series": [{"name": "s", "values": []}]}),
        ),
        (
            "Chart",
            json!({"kind": "bar", "labels": [[1]], "series": [{"name": "s", "values": []}]}),
        ),
        ("Chart", json!({"kind": "bar", "labels": [], "series": []})),
        (
            "Chart",
            json!({"kind": "bar", "labels": [], "series": [{"name": "s", "values": ["1"]}]}),
        ),
        ("Progress", json!({"value": "half"})),
        ("Badge", json!({"text": "a", "tone": "red"})),
        ("Tabs", json!({"tabs": [{"label": "A"}]})),
        ("WebView", json!({"src": 1, "note": "n"})),
        (
            "WebView",
            json!({"src": ".polywright/panels/m/a.html", "note": ""}),
        ),
        (
            "WebView",
            json!({"src": ".polywright/panels/m/a.html", "note": "n", "height": 100}),
        ),
        (
            "WebView",
            json!({"src": ".polywright/panels/m/a.html", "note": "n", "capabilities": {"keys": []}}),
        ),
        ("Model3D", json!({"file": 1})),
        ("Model3D", json!({"file": {"file": "a.glb", "path": "/x"}})),
        ("Model3D", json!({"file": "a.glb", "aspect": "2:1"})),
        ("Model3D", json!({"file": "a.glb", "toolbar": "no"})),
        ("Image", json!({"url": "a.png"})),
        ("Image", json!({"src": "a.png", "alt": "a", "fit": "fill"})),
        ("Image", json!({"src": "a.png", "alt": "a", "height": 10})),
        ("Image", json!({"src": 1, "alt": "a"})),
        ("Video", json!({"file": 1})),
        ("Video", json!({"file": "a.mp4", "trim": 1})),
        ("Video", json!({"file": "a.mp4", "bind": {"speed": "/s"}})),
        ("Video", json!({"file": "a.mp4", "bind": {"time": 3}})),
        ("Slider", json!({"value": 1, "min": 0})),
        ("Slider", json!({"value": "x", "min": 0, "max": 1})),
        (
            "Slider",
            json!({"value": 1, "min": 0, "max": 1, "step": -1}),
        ),
        (
            "Button",
            json!({"label": "Go", "action": {"set": {"value": 1}}}),
        ),
        ("Button", json!({"label": "Go", "action": {"toggle": 1}})),
        ("Video", json!({"file": "a.mp4", "muted": "yes"})),
        ("Video", json!({"file": "a.mp4", "controls": 1})),
        ("Video", json!({"file": "a.mp4", "height": 10})),
    ];
    for (type_name, props) in wrong {
        let document = document(type_name, &props);
        assert!(
            parse(&document).is_err(),
            "parse accepts {type_name} {props}"
        );
        assert!(
            valid(&document).is_err(),
            "the schema accepts {type_name} {props}"
        );
    }
    let too_many: Vec<Value> = (0..=MAX_SERIES)
        .map(|index| json!({"name": format!("s{index}"), "values": []}))
        .collect();
    let document = document(
        "Chart",
        &json!({"kind": "bar", "labels": [], "series": too_many}),
    );
    assert!(parse(&document).is_err() && valid(&document).is_err());
    for bad in [
        json!([]),
        json!({}),
        json!({"components": []}),
        json!({"components": [{"component": "Divider"}]}),
        json!({"components": [{"id": "a#1", "component": "Divider"}]}),
        json!({"components": [{"id": "root", "component": "Divider"}], "data": [1]}),
    ] {
        assert!(parse(&bad).is_err(), "parse accepts {bad}");
        assert!(valid(&bad).is_err(), "the schema accepts {bad}");
    }
}

#[test]
fn the_checker_catches_what_it_claims_to() {
    let schema = json!({
        "type": "object",
        "properties": {
            "n": {"type": ["number", "null"], "minimum": 0, "maximum": 1},
            "s": {"type": "string", "minLength": 2, "pattern": "^[^#]+$"},
            "k": {"const": "x"},
            "m": {"type": "object", "additionalProperties": {"type": "boolean"}},
            "c": {"type": "object", "additionalProperties": false}
        }
    });
    assert_eq!(
        check(
            &schema,
            &json!({"n": null, "s": "ab", "k": "x", "m": {"a": true}, "c": {}}),
            "$"
        ),
        Ok(())
    );
    for bad in [
        json!({"n": 2}),
        json!({"n": -1}),
        json!({"n": "1"}),
        json!({"s": "a"}),
        json!({"s": "a#b"}),
        json!({"k": "y"}),
        json!({"m": {"a": 1}}),
        json!({"c": {"a": 1}}),
    ] {
        assert!(check(&schema, &bad, "$").is_err(), "accepted {bad}");
    }
}
