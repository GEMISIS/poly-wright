//! Tests for the JSON Schema subset: checking schemas, validating values
//! and the subset proof.

use serde_json::json;

use super::*;

/// The pointer and message of `check`'s problem.
fn refused(schema: Value) -> (String, String) {
    let problem = check(&schema).unwrap_err();
    (problem.pointer, problem.message)
}

/// The messages of `validate`.
fn messages(schema: Value, value: Value) -> Vec<String> {
    validate(&schema, &value)
        .into_iter()
        .map(|e| format!("{}: {}", e.pointer, e.message))
        .collect()
}

#[test]
fn every_supported_keyword_checks() {
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "t", "description": "d", "default": 1, "examples": [], "format": "date",
        "type": ["object", "null"],
        "enum": [null, {}],
        "const": null,
        "properties": {"a": {"type": "string", "minLength": 1, "maxLength": 3, "pattern": "^a"}},
        "required": ["a"],
        "additionalProperties": false,
        "propertyNames": {"pattern": "^[a-z]+$"},
        "minProperties": 0, "maxProperties": 3,
        "items": true, "prefixItems": [true], "minItems": 0, "maxItems": 2, "uniqueItems": true,
        "minimum": 0, "maximum": 1.5, "exclusiveMinimum": -1, "exclusiveMaximum": 2,
        "allOf": [true], "anyOf": [true], "oneOf": [true], "not": false,
        "$ref": "#/$defs/x", "$defs": {"x": true}
    });
    assert_eq!(check(&schema), Ok(()));
    assert_eq!(check(&json!(true)), Ok(()));
    assert_eq!(check(&json!({"type": "integer"})), Ok(()));
}

#[test]
fn bad_schemas_say_where() {
    let cases = [
        (
            json!(3),
            "",
            "a schema is an object or true/false, not a number 3",
        ),
        (json!({"type": "int"}), "/type", "\"int\" is not a type"),
        (json!({"type": []}), "/type", "type is a type name"),
        (json!({"type": [1]}), "/type", "type is a type name"),
        (json!({"type": 3}), "/type", "type is a type name"),
        (json!({"enum": []}), "/enum", "enum is a non-empty array"),
        (
            json!({"properties": 1}),
            "/properties",
            "properties is an object of schemas",
        ),
        (
            json!({"properties": {"a": 1}}),
            "/properties/a",
            "a schema is an object",
        ),
        (
            json!({"required": [1]}),
            "/required",
            "required is an array",
        ),
        (json!({"items": 2}), "/items", "a schema is an object"),
        (json!({"allOf": []}), "/allOf", "allOf is a non-empty array"),
        (
            json!({"anyOf": [true, 1]}),
            "/anyOf/1",
            "a schema is an object",
        ),
        (
            json!({"minItems": -1}),
            "/minItems",
            "minItems is a whole number",
        ),
        (
            json!({"uniqueItems": 1}),
            "/uniqueItems",
            "uniqueItems is true or false",
        ),
        (json!({"minimum": "1"}), "/minimum", "minimum is a number"),
        (
            json!({"pattern": 1}),
            "/pattern",
            "pattern is a regular expression string",
        ),
        (
            json!({"pattern": "("}),
            "/pattern",
            "\"(\" is not a regular expression",
        ),
        (json!({"$ref": 1}), "/$ref", "$ref is a string"),
        (
            json!({"$ref": "other.json"}),
            "/$ref",
            "must point into this schema",
        ),
        (
            json!({"$ref": "#/$defs/none"}),
            "/$ref",
            "points at nothing",
        ),
        (
            json!({"if": true}),
            "/if",
            "\"if\" is not a keyword panel-spec supports",
        ),
    ];
    for (schema, pointer, message) in cases {
        let (at, why) = refused(schema.clone());
        assert_eq!(at, pointer, "{schema}");
        assert!(why.contains(message), "{schema}: {why}");
    }
}

#[test]
fn values_are_checked_keyword_by_keyword() {
    let schema = json!({
        "type": "object",
        "required": ["name", "port"],
        "properties": {
            "name": {"type": "string", "minLength": 2, "maxLength": 4, "pattern": "^[a-z]+$"},
            "port": {"type": "integer", "minimum": 1, "maximum": 10, "exclusiveMinimum": 0, "exclusiveMaximum": 11},
            "mode": {"enum": ["a", "b"]},
            "fixed": {"const": 1},
            "tags": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 2, "uniqueItems": true},
            "pair": {"type": "array", "prefixItems": [{"type": "number"}], "items": false}
        },
        "additionalProperties": false,
        "minProperties": 1,
        "maxProperties": 6
    });
    assert!(validate(&schema, &json!({"name": "ab", "port": 2})).is_empty());
    assert!(validate(&schema, &json!({"name": "ab", "port": 2.0})).is_empty());
    let got = messages(
        schema.clone(),
        json!({"name": "A", "port": 11, "mode": "c", "fixed": 2,
               "tags": [], "pair": [1, 2], "extra": true}),
    );
    let want = [
        "/name: it needs at least 2 characters",
        "/name: \"A\" does not match \"^[a-z]+$\"",
        "/port: 11 must be at most 10",
        "/port: 11 must be less than 11",
        "/mode: a string \"c\" is not one of [\"a\",\"b\"]",
        "/fixed: it must be 1",
        "/tags: it needs at least 1 items",
        "/pair/1: no value is allowed here",
        // No name near it: what it takes, so the next try needn't guess.
        "/extra: the property \"extra\" is not allowed; it takes fixed, mode, name, pair, port, tags",
        ": it may have at most 6 properties",
    ];
    for line in want {
        assert!(got.iter().any(|g| g == line), "{line} not in {got:#?}");
    }
    let more = messages(
        schema.clone(),
        json!({"name": "abcde", "port": 0, "tags": ["a", "a", "b"]}),
    );
    for line in [
        "/name: it may have at most 4 characters",
        "/port: 0 must be at least 1",
        "/port: 0 must be more than 0",
        "/tags: it may have at most 2 items",
        "/tags: its items must all differ",
    ] {
        assert!(more.iter().any(|g| g == line), "{line} not in {more:#?}");
    }
    assert_eq!(
        messages(schema.clone(), json!({})),
        [
            ": it needs the property \"name\"",
            ": it needs the property \"port\"",
            ": it needs at least 1 properties"
        ]
    );
    assert_eq!(
        messages(
            schema.clone(),
            json!({"nme": "ab", "name": "ab", "port": 1})
        ),
        ["/nme: the property \"nme\" is not allowed; did you mean \"name\"?"]
    );
    assert_eq!(
        messages(schema, json!("x")),
        [": a string \"x\" is not of type object"]
    );
}

#[test]
fn types_and_open_objects() {
    for (name, value) in [
        ("null", json!(null)),
        ("boolean", json!(true)),
        ("object", json!({})),
        ("array", json!([])),
        ("number", json!(1.5)),
        ("string", json!("s")),
        ("integer", json!(-3)),
        ("integer", json!(3_u64)),
    ] {
        assert!(
            validate(&json!({"type": name}), &value).is_empty(),
            "{name}"
        );
    }
    assert_eq!(
        messages(json!({"type": ["string", "null"]}), json!(1.5)),
        [": a number 1.5 is not of type string or null"]
    );
    assert!(!validate(&json!({"type": "integer"}), &json!(1.5)).is_empty());
    assert!(!validate(&json!({"type": "integer"}), &json!("1")).is_empty());
    let open = json!({"properties": {"a": {"type": "string"}},
                      "additionalProperties": {"type": "number"},
                      "propertyNames": {"maxLength": 2}});
    assert_eq!(
        messages(open, json!({"a": "x", "b": "y", "long": 1})),
        [
            "/b: a string \"y\" is not of type number",
            "/long: it may have at most 2 characters"
        ]
    );
    let closed_without_properties = json!({"additionalProperties": false});
    assert_eq!(
        messages(closed_without_properties, json!({"x": 1})),
        ["/x: the property \"x\" is not allowed"]
    );
    assert_eq!(
        messages(json!(false), json!(1)),
        [": no value is allowed here"]
    );
    assert!(validate(&json!(true), &json!(1)).is_empty());
}

#[test]
fn refs_and_combinators() {
    let schema = json!({
        "$defs": {"item": {"type": "string"}, "loop": {"$ref": "#/$defs/loop"}},
        "type": "array",
        "items": {"$ref": "#/$defs/item"}
    });
    assert_eq!(
        messages(schema.clone(), json!(["a", 1])),
        ["/1: a number 1 is not of type string"]
    );
    let looping = json!({"$defs": {"loop": {"$ref": "#/$defs/loop"}}, "$ref": "#/$defs/loop"});
    assert_eq!(
        messages(looping, json!(1)),
        [": \"#/$defs/loop\" nests too deeply"]
    );
    assert_eq!(
        messages(json!({"$ref": "#/nowhere"}), json!(1)),
        [": \"#/nowhere\" points at nothing in this schema"]
    );
    let all = json!({"allOf": [{"type": "number"}, {"minimum": 5}]});
    assert_eq!(messages(all, json!(3)), [": 3 must be at least 5"]);
    let any = json!({"anyOf": [{"type": "string"}, {"type": "number", "minimum": 5}]});
    assert!(validate(&any, &json!("x")).is_empty());
    assert_eq!(
        messages(any, json!(3)),
        [
            ": it matches none of the 2 allowed shapes (nearest: (value): a number 3 is not of type string)"
        ]
    );
    let one = json!({"oneOf": [{"type": "number"}, {"type": "integer"}]});
    assert!(validate(&one, &json!(1.5)).is_empty());
    assert_eq!(
        messages(one.clone(), json!(1)),
        [": it matches 2 of the oneOf shapes; it must match exactly one"]
    );
    assert_eq!(
        messages(one, json!("x")),
        [
            ": it matches none of the 2 allowed shapes (nearest: (value): a string \"x\" is not of type number)"
        ]
    );
    let not = json!({"not": {"type": "string"}});
    assert!(validate(&not, &json!(1)).is_empty());
    assert_eq!(
        messages(not, json!("s")),
        [": it matches a shape it must not"]
    );
}

#[test]
fn pinned_properties_rule_out_branches_quickly() {
    let schema = json!({
        "$defs": {
            "a": {"type": "object", "properties": {"kind": {"const": "a"}, "x": {"type": "number"}},
                  "additionalProperties": false},
            "b": {"type": "object", "properties": {"kind": {"const": "b"}}, "additionalProperties": false}
        },
        "oneOf": [{"$ref": "#/$defs/a"}, {"$ref": "#/$defs/b"}]
    });
    assert!(validate(&schema, &json!({"kind": "a", "x": 1})).is_empty());
    assert_eq!(
        messages(schema.clone(), json!({"kind": "a", "x": "1"})),
        [
            ": it matches none of the 2 allowed shapes (nearest: /x: a string \"1\" is not of type number)"
        ]
    );
    assert_eq!(
        messages(schema.clone(), json!({"kind": "c"})),
        [": it matches none of the 2 allowed shapes (nearest: /kind: it must be \"a\")"]
    );
    // A missing pinned member, a non-object value, a branch with no
    // properties and an unpinned property all fall back to the full walk.
    assert!(!validate(&schema, &json!({})).is_empty());
    assert!(!validate(&schema, &json!(1)).is_empty());
    let plain = json!({"oneOf": [{"type": "string"}, {"properties": 1}]});
    assert!(validate(&plain, &json!({})).is_empty());
}

#[test]
fn patterns_are_cached_per_thread() {
    assert!(cached_pattern("^a$").unwrap().is_match("a"));
    assert!(cached_pattern("(").is_err());
    for n in 0..PATTERN_CACHE + 1 {
        assert!(cached_pattern(&format!("^{n}$")).is_ok());
    }
    assert!(cached_pattern("^0$").unwrap().is_match("0"));
    let bad = json!({"type": "string", "pattern": "("});
    assert_eq!(
        messages(bad, json!("x"))[0],
        ": \"(\" is not a regular expression: error: unclosed group"
    );
}

/// The pointer and message of a refused subset.
fn not_subset(narrow: Value, wide: Value) -> (String, String) {
    let problem = subset(&narrow, &wide).unwrap_err();
    (problem.pointer, problem.message)
}

#[test]
fn subsets_accept_what_is_provably_narrower() {
    let wide = json!({
        "type": "object",
        "required": ["a"],
        "properties": {"a": {"type": "number", "minimum": 0}, "b": {"enum": ["x", "y"]}},
    });
    let narrow = json!({
        "type": "object",
        "required": ["a", "b"],
        "properties": {"a": {"type": "integer", "minimum": 1}, "b": {"const": "x"}, "c": {}},
        "additionalProperties": false
    });
    assert_eq!(subset(&narrow, &wide), Ok(()));
    assert_eq!(subset(&wide, &wide), Ok(()));
    assert_eq!(subset(&json!(false), &json!({"type": "string"})), Ok(()));
    assert_eq!(subset(&json!({"type": "string"}), &json!(true)), Ok(()));
    assert_eq!(subset(&json!(true), &json!({})), Ok(()));
    assert_eq!(subset(&json!(3), &json!({"type": "string"})), Ok(()));
    let refs = json!({"$defs": {"n": {"type": "integer"}}, "$ref": "#/$defs/n"});
    assert_eq!(subset(&refs, &json!({"type": "number"})), Ok(()));
    let items = json!({"type": "array", "items": {"type": "string", "pattern": "^a"}});
    assert_eq!(
        subset(
            &items,
            &json!({"type": "array", "items": {"type": "string"}})
        ),
        Ok(())
    );
    let open = json!({"type": "object", "additionalProperties": {"type": "number"}});
    assert_eq!(
        subset(
            &json!({"type": "object", "properties": {"x": {"type": "integer"}}, "additionalProperties": false}),
            &open
        ),
        Ok(())
    );
    assert_eq!(
        subset(
            &json!({"additionalProperties": false}),
            &json!({"properties": {"a": {"type": "string"}}})
        ),
        Ok(())
    );
    let closed = json!({"properties": {"a": {"type": "number"}}, "additionalProperties": false});
    assert_eq!(
        subset(
            &closed,
            &json!({"properties": {"a": {}}, "additionalProperties": false})
        ),
        Ok(())
    );
    let logic =
        json!({"allOf": [{"type": "string"}], "anyOf": [{"type": "string"}, {"type": "number"}]});
    assert_eq!(subset(&json!({"type": "string"}), &logic), Ok(()));
    assert_eq!(
        subset(
            &json!({"type": "array", "uniqueItems": true}),
            &json!({"uniqueItems": true})
        ),
        Ok(())
    );
}

#[test]
fn subsets_say_what_they_cannot_prove() {
    let cases = [
        (
            json!({}),
            json!(false),
            "",
            "the consumer allows no value here",
        ),
        (
            json!({}),
            json!({"type": "string"}),
            "",
            "the producer's schema allows any type",
        ),
        (
            json!({"type": "number"}),
            json!({"type": "integer"}),
            "",
            "the producer may send number",
        ),
        (
            json!({"type": "string"}),
            json!({"enum": ["a"]}),
            "",
            "the consumer allows only certain values",
        ),
        (
            json!({"enum": ["a", "b"]}),
            json!({"const": "a"}),
            "",
            "the consumer allows only certain values",
        ),
        (
            json!({"type": "object"}),
            json!({"required": ["a"]}),
            "",
            "the consumer requires \"a\"",
        ),
        (
            json!({"properties": {"a": {"type": "string"}}}),
            json!({"properties": {"a": {"type": "number"}}}),
            "/properties/a",
            "the producer may send string",
        ),
        (
            json!({}),
            json!({"properties": {"a": {"type": "number"}}}),
            "/properties/a",
            "allows any type",
        ),
        (
            json!({"properties": {"x": {"type": "string"}}}),
            json!({"additionalProperties": {"type": "number"}}),
            "/additionalProperties/x",
            "the producer may send string",
        ),
        (
            json!({}),
            json!({"additionalProperties": false}),
            "/additionalProperties",
            "the consumer allows no value here",
        ),
        (
            json!({"type": "array"}),
            json!({"items": {"type": "string"}}),
            "/items",
            "allows any type",
        ),
        (
            json!({"type": "number"}),
            json!({"minimum": 1}),
            "/minimum",
            "the consumer needs minimum 1",
        ),
        (
            json!({"maximum": 9}),
            json!({"maximum": 5}),
            "/maximum",
            "the consumer needs maximum 5",
        ),
        (
            json!({"pattern": "b"}),
            json!({"pattern": "a"}),
            "/pattern",
            "the consumer needs the pattern",
        ),
        (
            json!({"type": "number"}),
            json!({"allOf": [{"type": "string"}]}),
            "/allOf/0",
            "the producer may send number",
        ),
        (
            json!({"type": "boolean"}),
            json!({"anyOf": [{"type": "string"}]}),
            "/anyOf",
            "doesn't fit any of the consumer's anyOf",
        ),
        (
            json!({"type": "boolean"}),
            json!({"oneOf": [{"type": "string"}]}),
            "/oneOf",
            "doesn't fit any of the consumer's oneOf",
        ),
        (
            json!({}),
            json!({"not": {"type": "string"}}),
            "/not",
            "can't be proven",
        ),
    ];
    for (narrow, wide, pointer, message) in cases {
        let (at, why) = not_subset(narrow.clone(), wide.clone());
        assert_eq!(at, pointer, "{narrow} in {wide}");
        assert!(why.contains(message), "{narrow} in {wide}: {why}");
    }
    let deep =
        json!({"$defs": {"d": {"properties": {"a": {"$ref": "#/$defs/d"}}}}, "$ref": "#/$defs/d"});
    let deep_wide = json!({"$defs": {"d": {"properties": {"a": {"$ref": "#/$defs/d"}}, "required": []}}, "$ref": "#/$defs/d"});
    assert!(not_subset(deep, deep_wide).1.contains("nest too deeply"));
}

#[test]
fn arrays_without_item_schemas_take_anything() {
    assert_eq!(
        validate(&json!({"type": "array"}), &json!([1, "a"])),
        vec![]
    );
}

#[test]
fn humanize_reads_snake_kebab_and_camel_case() {
    assert_eq!(humanize("movement_speed"), "Movement speed");
    assert_eq!(humanize("movementSpeed"), "Movement speed");
    assert_eq!(humanize("brand-asset"), "Brand asset");
    assert_eq!(humanize("x"), "X");
    assert_eq!(humanize(""), "");
}

#[test]
fn plurals_read_as_english() {
    assert_eq!(plural("brand asset"), "brand assets");
    assert_eq!(plural("playtest"), "playtests");
    assert_eq!(plural("box"), "boxes");
    assert_eq!(plural("sketch"), "sketches");
    assert_eq!(plural("story"), "stories");
    assert_eq!(plural("day"), "days");
    assert_eq!(plural("y"), "ys");
}

#[test]
fn a_list_marked_unique_by_a_name_holds_each_name_once() {
    let schema = json!({"type": "array", "x-unique": "name",
        "items": {"type": "object", "properties": {"name": {"type": "string"}}}});
    assert_eq!(check(&schema), Ok(()));
    let rows = json!([
        {"name": "grass"}, {"name": ""}, {"name": "sand"}, {"name": ""}, {}, {"name": "grass"}
    ]);
    assert_eq!(
        messages(schema.clone(), rows),
        ["/5/name: \"grass\" is used again: each needs its own name"]
    );
    assert_eq!(
        messages(schema, json!([{"name": "a"}, {"name": "b"}])),
        Vec::<String>::new()
    );
}
