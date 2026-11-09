//! Every tool's input schema is one the checker reads, closed at every
//! object, and names every key a kind's definition holds.

use panel_spec::schema;
use serde_json::{Value, json};

use super::{all_specs, definition, input_schema, is_read_tool, is_two_way_tool, launch_allows};

/// Every object schema inside `schema`, at its pointer.
fn objects<'a>(schema: &'a Value, at: &str, out: &mut Vec<(String, &'a Value)>) {
    match schema {
        Value::Object(map) => {
            if map.contains_key("properties") {
                out.push((at.to_owned(), schema));
            }
            for (key, inner) in map {
                objects(inner, &format!("{at}/{key}"), out);
            }
        }
        Value::Array(list) => {
            for (index, inner) in list.iter().enumerate() {
                objects(inner, &format!("{at}/{index}"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn every_input_schema_is_checkable_and_closed() {
    for spec in all_specs() {
        let name = spec["name"].as_str().unwrap();
        let input = &spec["inputSchema"];
        assert_eq!(schema::check(input), Ok(()), "{name}");
        let mut found = Vec::new();
        objects(input, "", &mut found);
        assert!(!found.is_empty(), "{name}");
        for (at, object) in found {
            // A schema's `properties` map is itself no object schema.
            if at.ends_with("/properties") {
                continue;
            }
            assert_eq!(
                object["additionalProperties"],
                json!(false),
                "{name} at {at:?} is open"
            );
        }
        assert_eq!(input_schema(name).as_ref(), Some(input));
    }
    assert_eq!(input_schema("no_such_tool"), None);
}

#[test]
fn a_definition_takes_every_key_a_kinds_file_does() {
    // A kind with every key set: each must be one the schema names, so a
    // key added to a kind is never refused as a guess.
    let kind = json!({
        "id": "hero", "name": "Hero", "description": "d", "extends": "file",
        "fields": {"type": "object"}, "identity": ["name"], "policy": "locked", "internal": true,
        "layout": {"folder": "heroes", "file": "{id}.json"},
        "parts": [{"name": "sprite", "accepts": ["image/*"], "many": true, "description": "d",
                   "purpose": "sprite", "contract": "image@1", "spec": {"width": 8, "height": 8}}],
        "refs": [{"name": "friends", "kind": "hero", "many": true, "description": "d"}]
    });
    let def: polywright_context::kind::KindDef = serde_json::from_value(kind.clone()).unwrap();
    let written = serde_json::to_value(&def).unwrap();
    assert_eq!(written, kind, "the example holds every key a kind writes");
    assert_eq!(schema::validate(&definition(), &kind), vec![]);
    let typo = schema::validate(&definition(), &json!({"name": "Hero", "identiy": ["name"]}));
    assert_eq!(typo.len(), 1);
    assert!(
        typo[0].message.contains("did you mean \"identity\""),
        "{typo:?}"
    );
}

#[test]
fn the_tools_that_only_read_are_marked_so_and_a_launch_allows_just_those_a_stage_is_given() {
    let marked = |name: &str| {
        let spec = all_specs().into_iter().find(|spec| spec["name"] == name);
        spec.expect(name)["annotations"]["readOnlyHint"].clone()
    };
    assert_eq!(marked("find_items"), json!(true));
    assert_eq!(marked("check_panel_spec"), json!(true));
    assert_eq!(marked("write_panel_spec"), json!(false));
    assert_eq!(marked("propose_create"), json!(false));
    assert!(is_read_tool("items__describe_registry"));
    assert!(!is_read_tool("describe_registry"));
    assert!(!is_read_tool("items__look_panel"));
    assert_eq!(
        marked("look_panel"),
        json!(false),
        "it draws, so it is no read"
    );
    assert!(is_two_way_tool("items__look_panel"));
    assert!(is_two_way_tool("items__find_items"));
    assert!(!is_two_way_tool("items__write_panel_spec"));
    assert!(!is_two_way_tool("look_panel"));
    let graph = json!({"stages": [
        {"tools": ["read_file", "items__find_items", "items__propose_create"]},
        {"tools": ["items__find_items", "items__read_item", 7]},
        {"mode": "output"},
    ]});
    let allow = launch_allows(&graph, vec!["write_file".into(), "items__read_item".into()]);
    assert_eq!(
        allow,
        ["write_file", "items__read_item", "items__find_items"]
    );
    assert_eq!(launch_allows(&json!({}), Vec::new()), Vec::<String>::new());
}

#[test]
fn a_store_write_or_the_look_goes_unasked_only_where_the_graph_allows_it() {
    let graph = json!({
        "tool_permissions": {
            "items__write_panel_spec": "allow",
            "items__look_panel": "allow",
            "items__propose_create": "ask",
            "read_file": "allow",
        },
        "stages": [
            // A fan-out worker that writes panels.
            {"tools": ["items__write_panel_spec", "items__look_panel", "items__propose_create", "read_file"]},
            // A stage's own word wins over the graph's.
            {"tools": ["items__propose_link", "items__write_panel_spec"],
             "tool_permissions": {"items__propose_link": "allow"}},
            {"tools": ["items__propose_set_field"], "tool_permissions": {"items__propose_set_field": "ask"}},
        ],
    });
    let allow = launch_allows(&graph, Vec::new());
    assert_eq!(
        allow,
        [
            "items__write_panel_spec",
            "items__look_panel",
            "items__propose_link"
        ]
    );
}
