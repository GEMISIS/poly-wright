//! The binding check on panels that edit items.

use serde_json::json;

use super::*;

/// The problems in `document`, as (pointer, message).
fn problems(document: &Value) -> Vec<(String, String)> {
    binding_problems(document)
        .into_iter()
        .map(|problem| {
            assert_eq!(problem.code, Code::BadValue);
            assert_eq!(problem.hint.as_deref(), Some(USE_SELECTION));
            (problem.pointer, problem.message)
        })
        .collect()
}

/// A cast panel as a script would pick its heroes: a table's pick and the
/// items into one script, which feeds the form, the sprite editor's part
/// sink and the save script.
fn by_script() -> Value {
    json!({
        "pipeui": 1, "id": "art", "title": "Art", "edits": ["hero"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "form", "id": "fields", "schema": "hero"},
            {"kind": "raster", "id": "sprite"},
            {"kind": "form", "id": "notes", "schema": "notes"}
        ]},
        "sources": {"heroes": {"kind": "items", "of": "hero"}},
        "transforms": {
            "picked": {"kind": "js", "src": "transforms/picked.js"},
            "save-fields": {"kind": "js", "src": "transforms/save.js"}
        },
        "sinks": {
            "update": {"kind": "item_update", "of": "hero"},
            "part": {"kind": "item_part", "of": "hero"},
            "notes-file": {"kind": "file", "path": "notes.json"}
        },
        "pipes": [
            {"from": "heroes.value", "to": "picked.items"},
            {"from": "list.select", "to": "picked.select"},
            {"from": "picked.table", "to": "list.value"},
            {"from": "picked.fields", "to": "fields.value"},
            {"from": "picked.target", "to": "part.target"},
            {"from": "picked.item", "to": "save-fields.item"},
            {"from": "fields.submit", "to": "save-fields.submit"},
            {"from": "save-fields.update", "to": "update.update"},
            {"from": "sprite.save", "to": "part.write"},
            {"from": "notes.submit", "to": "notes-file.write"}
        ]
    })
}

/// The same panel bound by the selection builtin.
fn by_selection() -> Value {
    json!({
        "pipeui": 1, "id": "art", "title": "Art", "edits": ["hero"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "form", "id": "fields", "schema": "hero"},
            {"kind": "raster", "id": "sprite"},
            {"kind": "button", "id": "forget", "label": "Delete"}
        ]},
        "sources": {"heroes": {"kind": "items", "of": "hero"}},
        "transforms": {
            "open": {"kind": "builtin", "name": "selection", "config": {"slot": "sprite"}},
            "note": {"kind": "builtin", "name": "template"}
        },
        "sinks": {
            "update": {"kind": "item_update", "of": "hero"},
            "part": {"kind": "item_part", "of": "hero"},
            "remove": {"kind": "item_delete", "of": "hero"}
        },
        "pipes": [
            {"from": "heroes.value", "to": "open.items"},
            {"from": "list.select", "to": "open.select"},
            {"from": "open.rows", "to": "list.value"},
            {"from": "open.subject", "to": "fields.subject"},
            {"from": "open.subject", "to": "sprite.subject"},
            {"from": "open.part", "to": "sprite.src"},
            {"from": "open.target", "to": "part.target"},
            {"from": "fields.submit", "to": "update.update"},
            {"from": "sprite.save", "to": "part.write"},
            {"from": "forget.click", "to": "remove.delete", "via": ["note"]},
            {"from": "update.updated", "to": "note.in"}
        ]
    })
}

#[test]
fn a_panel_bound_by_the_selection_builtin_is_clean() {
    assert_eq!(problems(&by_selection()), []);
    // A panel that edits no kinds is not held to it.
    let mut plain = by_script();
    plain["edits"] = json!([]);
    assert_eq!(problems(&plain), []);
    plain.as_object_mut().unwrap().remove("edits");
    assert_eq!(problems(&plain), []);
}

#[test]
fn editors_without_a_subject_and_picks_by_place_are_refused() {
    let found = problems(&by_script());
    let at: Vec<&str> = found.iter().map(|(at, _)| at.as_str()).collect();
    // Not the notes form: it saves a file, not an item.
    assert_eq!(at, ["/ui/children/1", "/ui/children/2", "/pipes/1"]);
    assert_eq!(
        found[0].1,
        "fields edits the items update saves, but nothing says which item it has open: pipe \
         `selection.subject` to `fields.subject` (selection is the selection builtin, \
         {\"kind\": \"builtin\", \"name\": \"selection\"} in transforms)"
    );
    assert!(found[1].1.starts_with("sprite edits the items part saves"));
    assert!(
        found[2]
            .1
            .starts_with("list.select goes to picked, a script that also reads the items"),
        "{}",
        found[2].1
    );
    // It says which pipes make the selection builtin's.
    assert!(
        found[2].1.contains(
            "pipe `heroes.value` to `selection.items`, `list.select` to `selection.select` and \
             `selection.rows` to `list.value`, and remove picked from the pipes"
        ),
        "{}",
        found[2].1
    );
}

#[test]
fn item_sinks_must_name_the_editor_s_own_item() {
    let mut document = by_script();
    document["pipes"] = json!([
        {"from": "heroes.value", "to": "picked.items"},
        {"from": "picked.subject", "to": "fields.subject"},
        {"from": "picked.subject", "to": "sprite.subject"},
        {"from": "picked.target", "to": "part.target"},
        {"from": "fields.submit", "to": "update.update", "via": ["save-fields"]},
        {"from": "sprite.save", "to": "part.write"}
    ]);
    // The part sink's target comes from the editor's own selection; the
    // update goes through a script with no subject of its own.
    let found = problems(&document);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "/sinks/update");
    assert!(
        found[0]
            .1
            .contains("pipe `fields.submit` straight to `update.update`")
    );
    assert!(
        found[0]
            .1
            .contains("or pipe `picked.subject` to `update.subject`")
    );
    // A subject from the same selection settles it.
    let pipes = document["pipes"].as_array_mut().unwrap();
    pipes.push(json!({"from": "picked.subject", "to": "update.subject"}));
    assert_eq!(problems(&document), []);
    // A part sink aimed elsewhere is refused, as is a delete fed by a
    // script.
    let mut document = by_selection();
    let pipes = document["pipes"].as_array_mut().unwrap();
    pipes.retain(|pipe| pipe["to"] != "part.target");
    pipes.push(json!({"from": "heroes.value", "to": "part.target"}));
    pipes.push(json!({"from": "fields.draft", "to": "remove.delete", "via": ["note"]}));
    let found = problems(&document);
    let at: Vec<&str> = found.iter().map(|(at, _)| at.as_str()).collect();
    assert_eq!(at, ["/sinks/remove", "/sinks/part"]);
    assert!(found[1].1.contains("pipe `open.target` to `part.target`"));
    assert!(found[0].1.contains("remove.delete"));
}

#[test]
fn pipes_are_read_by_node_and_port() {
    assert_eq!(end("a.b"), ("a".to_owned(), "b".to_owned()));
    assert_eq!(end("a"), ("a".to_owned(), String::new()));
    // A pick to a script that reads no items, or to the selection, is fine;
    // so is a pick through the selection named in via.
    let document = json!({
        "edits": ["hero"],
        "ui": {"kind": "table", "id": "list"},
        "transforms": {"note": {"kind": "js"}, "open": {"kind": "builtin", "name": "selection"}},
        "pipes": [
            {"from": "list.click", "to": "note.in"},
            {"from": "list.select", "to": "x.y", "via": ["open"]}
        ]
    });
    assert_eq!(problems(&document), []);
}

#[test]
fn every_item_recipe_binds_its_editors_to_their_items() {
    for recipe in polywright_core::pipe_recipes::ITEM_RECIPES
        .iter()
        .chain(polywright_core::pipe_recipes::CODE_RECIPES)
    {
        let document: Value = serde_json::from_str(recipe.panel).unwrap();
        assert_eq!(problems(&document), [], "{}", recipe.name);
    }
}

#[test]
fn a_pick_is_refused_only_unkeyed_and_when_what_it_picks_is_acted_on() {
    let board = |keyed: bool, acts: bool| {
        let expect = match keyed {
            true => json!({"table": {"json": {"rows": [{"$key": "hero/a"}]}}}),
            false => json!({"table": {"json": {"rows": [{"id": "a"}]}}}),
        };
        let mut pipes = vec![
            json!({"from": "heroes.value", "to": "rows.items"}),
            json!({"from": "rows.table", "to": "list.value"}),
            json!({"from": "heroes.value", "to": "picked.items"}),
            json!({"from": "list.select", "to": "picked.select"}),
            json!({"from": "picked.details", "to": "details.value"}),
        ];
        if acts {
            pipes.push(json!({"from": "picked.item", "to": "again.dispatch"}));
        }
        json!({
            "edits": ["hero"],
            "ui": {"kind": "column", "children": [
                {"kind": "table", "id": "list"},
                {"kind": "markdown", "id": "details"}
            ]},
            "sources": {"heroes": {"kind": "items", "of": "hero"}},
            "transforms": {
                "rows": {"kind": "js", "tests": [{"expect": expect}]},
                "picked": {"kind": "js"}
            },
            "sinks": {"again": {"kind": "dispatch", "agent": "maker"}},
            "pipes": pipes
        })
    };
    // A preview that only shows what was picked is not refused, nor is a
    // pick of keyed rows.
    assert_eq!(problems(&board(false, false)), []);
    assert_eq!(problems(&board(true, true)), []);
    let found = problems(&board(false, true));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "/pipes/3");
}

#[test]
fn an_editor_is_told_to_take_the_subject_of_the_selection_the_panel_has() {
    let mut document = by_selection();
    let pipes = document["pipes"].as_array_mut().unwrap();
    pipes.retain(|pipe| pipe["to"] != "fields.subject");
    let found = problems(&document);
    let named = found.iter().find(|(at, _)| at == "/ui/children/1");
    let (_, message) = named.expect("the form is refused");
    assert!(
        message.contains("pipe `open.subject` to `fields.subject`"),
        "{message}"
    );
}
