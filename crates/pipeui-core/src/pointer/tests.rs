//! Tests for JSON Pointers, the write tests ported from `polywright-a2ui`.

use super::*;
use serde_json::json;

/// `data` after writing `value` at `path`, or the error with `data` unchanged.
fn write(data: Value, path: &str, value: Value) -> Result<Value, String> {
    let before = data.clone();
    let mut after = data;
    match set_value(&mut after, path, value) {
        Ok(()) => Ok(after),
        Err(error) => {
            assert_eq!(after, before, "a failed write must leave data unchanged");
            Err(error)
        }
    }
}

fn bad(message: &str) -> Result<Value, String> {
    Err(message.to_owned())
}

#[test]
fn replaces_an_existing_member() {
    assert_eq!(
        write(json!({"a": 1, "b": 2}), "/a", json!("one")),
        Ok(json!({"a": "one", "b": 2}))
    );
}

#[test]
fn creates_objects_along_the_way() {
    assert_eq!(
        write(json!({}), "/a/b/c", json!(true)),
        Ok(json!({"a": {"b": {"c": true}}}))
    );
    assert_eq!(
        write(json!({"a": {"keep": 1}}), "/a/b", json!(2)),
        Ok(json!({"a": {"keep": 1, "b": 2}}))
    );
    // A number-like token below a new member names an object key, not an index.
    assert_eq!(
        write(json!({}), "/rows/0", json!("x")),
        Ok(json!({"rows": {"0": "x"}}))
    );
}

#[test]
fn null_becomes_an_object_when_written_through() {
    assert_eq!(
        write(json!({"a": null}), "/a/b", json!(1)),
        Ok(json!({"a": {"b": 1}}))
    );
    assert_eq!(write(Value::Null, "/x", json!(1)), Ok(json!({"x": 1})));
    // Writing at a null member just replaces it.
    assert_eq!(
        write(json!({"a": null}), "/a", json!([1])),
        Ok(json!({"a": [1]}))
    );
}

#[test]
fn replaces_existing_array_elements() {
    let todos = json!({"todos": [{"title": "a", "done": false}, {"title": "b", "done": false}]});
    assert_eq!(
        write(todos.clone(), "/todos/1/done", json!(true)),
        Ok(json!({"todos": [{"title": "a", "done": false}, {"title": "b", "done": true}]}))
    );
    assert_eq!(
        write(todos, "/todos/0", json!("replaced")),
        Ok(json!({"todos": ["replaced", {"title": "b", "done": false}]}))
    );
}

#[test]
fn array_indices_must_exist() {
    let data = json!({"todos": [{"done": false}]});
    let past = r#""/todos/1": "1" is not an existing index of the 1-item array there; an edit replaces an element and cannot append one"#;
    assert_eq!(write(data.clone(), "/todos/1", json!({})), bad(past));
    assert_eq!(
        write(data.clone(), "/todos/-", json!({})),
        bad(
            r#""/todos/-": "-" is not an existing index of the 1-item array there; an edit replaces an element and cannot append one"#
        )
    );
    assert_eq!(
        write(data.clone(), "/todos/00/done", json!(true)),
        bad(
            r#""/todos/00/done": "00" is not an existing index of the 1-item array there; an edit replaces an element and cannot append one"#
        )
    );
    assert_eq!(
        write(data.clone(), "/todos/+0", json!(true)),
        bad(
            r#""/todos/+0": "+0" is not an existing index of the 1-item array there; an edit replaces an element and cannot append one"#
        )
    );
    assert_eq!(
        write(data, "/todos/done", json!(true)),
        bad(
            r#""/todos/done": "done" is not an existing index of the 1-item array there; an edit replaces an element and cannot append one"#
        )
    );
    assert_eq!(
        write(json!([]), "/0", json!(1)),
        Err(r#""/0": "0" is not an existing index of the 0-item array there; an edit replaces an element and cannot append one"#.to_owned())
    );
}

#[test]
fn scalars_cannot_be_written_through() {
    assert_eq!(
        write(json!({"a": "text"}), "/a/b", json!(1)),
        bad(r#""/a/b": "b" cannot be written inside a string "text""#)
    );
    assert_eq!(
        write(json!({"a": {"n": 3}}), "/a/n/x/y", json!(1)),
        bad(r#""/a/n/x/y": "x" cannot be written inside a number 3"#)
    );
    assert_eq!(
        write(json!(true), "/a", json!(1)),
        bad(r#""/a": "a" cannot be written inside a boolean true"#)
    );
}

#[test]
fn the_path_must_be_an_absolute_pointer() {
    let message = |path: &str| {
        format!(
            r#"{path:?}: an edit path must be an absolute JSON Pointer such as "/todos/0/done""#
        )
    };
    assert_eq!(write(json!({}), "done", json!(1)), bad(&message("done")));
    assert_eq!(write(json!({}), "", json!(1)), bad(&message("")));
    assert_eq!(
        write(json!({}), "/a~2", json!(1)),
        bad(r#""/a~2": every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#)
    );
    assert_eq!(
        write(json!({}), "/a/~", json!(1)),
        bad(r#""/a/~": every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#)
    );
}

#[test]
fn escapes_and_empty_tokens_name_keys() {
    assert_eq!(
        write(json!({}), "/a~1b/c~0d/~01", json!(1)),
        Ok(json!({"a/b": {"c~d": {"~1": 1}}}))
    );
    assert_eq!(write(json!({}), "/", json!(1)), Ok(json!({"": 1})));
    assert_eq!(
        write(json!({"a": {}}), "/a/", json!(1)),
        Ok(json!({"a": {"": 1}}))
    );
}

#[test]
fn checks_escapes_and_builds_pointers() {
    assert_eq!(check("/a~0b~1c"), Ok(()));
    assert_eq!(check("/a~"), Err(BAD_ESCAPE));
    assert_eq!(escape("a/b~c"), "a~1b~0c");
    assert_eq!(push("/ui", "a/b"), "/ui/a~1b");
    assert_eq!(push("", "ui"), "/ui");
    assert_eq!(absolute("/x", "/items/0"), "/x");
    assert_eq!(absolute("", "/items/0"), "/items/0");
    assert_eq!(absolute("title", "/items/0"), "/items/0/title");
}

#[test]
fn describes_values_briefly() {
    assert_eq!(describe(&json!(null)), "null");
    assert_eq!(describe(&json!([1])), "an array [1]");
    assert_eq!(describe(&json!({})), "an object {}");
    let long = describe(&json!("x".repeat(100)));
    assert!(
        long.starts_with("a string \"xxx") && long.ends_with("..."),
        "{long}"
    );
}
