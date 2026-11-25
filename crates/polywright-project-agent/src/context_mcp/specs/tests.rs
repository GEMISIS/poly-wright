//! Every tool's input schema is one the checker reads, closed at every
//! object.

use panel_spec::schema;
use serde_json::{Value, json};

use super::{all_specs, input_schema, is_read_tool, is_two_way_tool};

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
fn the_tools_that_only_read_are_marked_so() {
    let marked = |name: &str| {
        let spec = all_specs().into_iter().find(|spec| spec["name"] == name);
        spec.expect(name)["annotations"]["readOnlyHint"].clone()
    };
    assert_eq!(marked("find_items"), json!(true));
    assert_eq!(marked("propose_create"), json!(false));
    assert!(is_read_tool("items__describe_registry"));
    assert!(!is_read_tool("describe_registry"));
    assert!(is_two_way_tool("items__find_items"));
    assert!(!is_two_way_tool("items__write_panel_spec"));
    assert!(!is_two_way_tool("find_items"));
}
