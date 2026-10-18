//! `parse`'s structural rules: one root, references that resolve, one parent
//! per component, no cycles, and the depth limit.

use polywright_a2ui::{A2uiError, MAX_DEPTH, parse};
use serde_json::{Value, json};

fn parse_components(components: Value) -> Result<usize, A2uiError> {
    parse(&json!({ "components": components })).map(|surface| surface.components.len())
}

#[test]
fn a_view_needs_a_root() {
    assert_eq!(
        parse_components(json!([{"id": "main", "component": "Text", "text": "x"}])),
        Err(A2uiError::Invalid(
            r#"no component has the id "root"; give the top-level component (usually a Column) the id "root""#
                .to_owned()
        ))
    );
}

#[test]
fn every_reference_must_exist() {
    let missing = |from: &str, id: &str| {
        Err(A2uiError::Missing {
            from: from.to_owned(),
            missing: id.to_owned(),
        })
    };
    assert_eq!(
        parse_components(
            json!([{"id": "root", "component": "Row", "children": ["a", "nope"]},
                                 {"id": "a", "component": "Divider"}])
        ),
        missing("root", "nope")
    );
    assert_eq!(
        parse_components(json!([{"id": "root", "component": "List",
                                  "children": {"path": "/todos", "componentId": "todo"}}])),
        missing("root", "todo")
    );
    assert_eq!(
        parse_components(
            json!([{"id": "root", "component": "Column", "children": ["card"]},
                                 {"id": "card", "component": "Card", "child": "body"}])
        ),
        missing("card", "body")
    );
    assert_eq!(
        A2uiError::Missing {
            from: "card".to_owned(),
            missing: "body".to_owned(),
        }
        .to_string(),
        "component card references missing component body"
    );
}

#[test]
fn nothing_may_contain_the_root() {
    let error = parse_components(json!([
        {"id": "root", "component": "Column", "children": ["card"]},
        {"id": "card", "component": "Card", "child": "root"},
    ]));
    assert_eq!(
        error,
        Err(A2uiError::Limits(
            r#"component "card" places "root" inside itself; "root" is the top of the view and cannot be a child"#
                .to_owned()
        ))
    );
    assert_eq!(
        error.map_err(|e| e.to_string()),
        Err(r#"view too large or cyclic: component "card" places "root" inside itself; "root" is the top of the view and cannot be a child"#.to_owned())
    );
}

#[test]
fn a_component_sits_in_one_parent_only() {
    let twice = |child: &str, first: &str, second: &str| {
        Err(A2uiError::Invalid(format!(
            "component {child:?} is placed twice (in {first:?} and in {second:?}); a component \
             sits in one parent only, so give the second copy its own id"
        )))
    };
    assert_eq!(
        parse_components(json!([
            {"id": "root", "component": "Column", "children": ["rule", "rule"]},
            {"id": "rule", "component": "Divider"},
        ])),
        twice("rule", "root", "root")
    );
    assert_eq!(
        parse_components(json!([
            {"id": "root", "component": "Row", "children": ["left", "right"]},
            {"id": "left", "component": "Card", "child": "body"},
            {"id": "right", "component": "Card", "child": "body"},
            {"id": "body", "component": "Text", "text": "shared"},
        ])),
        twice("body", "left", "right")
    );
    assert_eq!(
        parse_components(json!([
            {"id": "root", "component": "Column", "children": ["item", "list"]},
            {"id": "list", "component": "List", "children": {"path": "/items", "componentId": "item"}},
            {"id": "item", "component": "Text", "text": {"path": "name"}},
        ])),
        twice("item", "root", "list")
    );
    // A component that contains itself has two parents when the root reaches it.
    assert_eq!(
        parse_components(json!([
            {"id": "root", "component": "Column", "children": ["loop"]},
            {"id": "loop", "component": "Card", "child": "loop"},
        ])),
        twice("loop", "root", "loop")
    );
}

#[test]
fn cycles_are_limits_errors() {
    let cycle = |parent: &str, chain: &str| {
        Err(A2uiError::Limits(format!(
            "component {parent:?} contains itself ({chain}); a view must be a tree, so break the loop"
        )))
    };
    assert_eq!(
        parse_components(json!([
            {"id": "root", "component": "Text", "text": "x"},
            {"id": "a", "component": "Card", "child": "a"},
        ])),
        cycle("a", "a -> a")
    );
    assert_eq!(
        parse_components(json!([
            {"id": "root", "component": "Text", "text": "x"},
            {"id": "a", "component": "Card", "child": "b"},
            {"id": "b", "component": "Column", "children": ["a"]},
        ])),
        cycle("a", "a -> b -> a")
    );
    // Walking up from `x` runs into a loop it is not part of.
    assert_eq!(
        parse_components(json!([
            {"id": "root", "component": "Text", "text": "x"},
            {"id": "x", "component": "Text", "text": "leaf"},
            {"id": "a", "component": "Row", "children": ["b", "x"]},
            {"id": "b", "component": "List", "children": {"path": "/n", "componentId": "c"}},
            {"id": "c", "component": "Card", "child": "a"},
        ])),
        cycle("a", "a -> b -> c -> a")
    );
}

/// A chain of `levels` components from `root` down: Cards, then a Text.
fn chain(levels: usize) -> Value {
    let id = |level: usize| {
        if level == 1 {
            "root".to_owned()
        } else {
            format!("c{level}")
        }
    };
    let mut components: Vec<Value> = (1..levels)
        .map(|level| json!({"id": id(level), "component": "Card", "child": id(level + 1)}))
        .collect();
    components.push(json!({"id": id(levels), "component": "Text", "text": "bottom"}));
    Value::Array(components)
}

#[test]
fn the_tree_may_nest_max_depth_levels() {
    assert_eq!(parse_components(chain(MAX_DEPTH)), Ok(MAX_DEPTH));
    assert_eq!(
        parse_components(chain(MAX_DEPTH + 1)),
        Err(A2uiError::Limits(
            r#"component "c33" is nested 33 levels deep under "root"; at most 32 are allowed, so flatten some Rows, Columns or Cards"#
                .to_owned()
        ))
    );
}

#[test]
fn components_outside_the_root_tree_are_allowed_at_any_depth() {
    // An orphan chain longer than MAX_DEPTH is never drawn, so it is not an
    // error, and neither is a component nothing places.
    let mut components = vec![json!({"id": "root", "component": "Text", "text": "x"})];
    for level in 0..=MAX_DEPTH {
        components.push(json!({"id": format!("o{level}"), "component": "Card", "child": format!("o{}", level + 1)}));
    }
    components.push(json!({"id": format!("o{}", MAX_DEPTH + 1), "component": "Divider"}));
    assert_eq!(
        parse_components(Value::Array(components)),
        Ok(MAX_DEPTH + 3)
    );
}
