//! Tests for [`super`]: edits by id, and the outline.

use serde_json::{Map, Value, json};

use super::*;

/// A panel with a toolbar row, a table, a source, a sink, a transform, a
/// schema and pipes.
fn panel() -> Value {
    json!({
        "pipeui": 1, "id": "board", "title": "Board",
        "ui": {"kind": "column", "children": [
            {"kind": "row", "id": "bar", "children": [
                {"kind": "text", "text": "A heading that goes on for far longer than an outline wants to show"},
                {"kind": "button", "id": "save", "label": "Save"}
            ]},
            {"kind": "table", "id": "list"}
        ]},
        "sources": {"items": {"kind": "items", "of": "entry"}},
        "transforms": {"pick": {"kind": "builtin", "name": "selection"}, "note": {"kind": "js", "src": "transforms/n.js"}},
        "sinks": {"keep": {"kind": "state", "key": "k"}},
        "schemas": {"fields": {"type": "object"}},
        "pipes": [
            {"from": "items.value", "to": "pick.items"},
            {"from": "pick.rows", "to": "list.value"},
            {"from": "save.click", "to": "keep.set", "via": ["note"]}
        ]
    })
}

/// An addition of `role` `id` as `node`.
fn addition<'a>(role: &'a str, id: &'a str, node: Value) -> Addition<'a> {
    Addition {
        role,
        id,
        node,
        parent: None,
        index: None,
    }
}

#[test]
fn nodes_are_found_by_id_wherever_they_are() {
    let doc = panel();
    assert_eq!(
        find(&doc, "save", false),
        Some(Place::Element("/ui/children/0/children/1".into()))
    );
    assert_eq!(find(&doc, "items", false), Some(Place::Node("sources")));
    assert_eq!(find(&doc, "fields", false), None);
    assert_eq!(find(&doc, "fields", true), Some(Place::Node("schemas")));
    assert_eq!(
        all_ids(&doc),
        ["bar", "save", "list", "items", "note", "pick", "keep"]
    );
    assert_eq!(role_map("sink"), Ok("sinks"));
    assert!(role_map("widget").unwrap_err().contains("element, source"));
    assert_eq!(blank("x", "X")["ui"]["children"], json!([]));
}

#[test]
fn elements_and_nodes_are_added_by_id() {
    let mut doc = panel();
    let mut button = addition("element", "new", json!({"kind": "button", "label": "New"}));
    button.parent = Some("bar");
    button.index = Some(0);
    assert_eq!(add(&mut doc, button), Ok("added the element new".into()));
    assert_eq!(doc["ui"]["children"][0]["children"][0]["id"], "new");
    // At the root's end by default, with children of its own.
    let card = json!({"kind": "card", "children": [{"kind": "text", "id": "inner"}]});
    assert!(add(&mut doc, addition("element", "card", card)).is_ok());
    assert_eq!(doc["ui"]["children"][2]["id"], "card");
    let sink = json!({"kind": "file", "id": "ignored", "path": "a.json"});
    assert_eq!(
        add(&mut doc, addition("sink", "save-file", sink)),
        Ok("added the sink save-file".into())
    );
    assert_eq!(
        doc["sinks"]["save-file"],
        json!({"kind": "file", "path": "a.json"})
    );
    let schema = addition("schema", "row", json!({"type": "object"}));
    assert_eq!(add(&mut doc, schema), Ok("added the schema row".into()));
    // A panel with no map of the role yet gets one.
    let mut bare = blank("b", "B");
    assert!(
        add(
            &mut bare,
            addition(
                "command",
                "run",
                json!({"kind": "process", "argv": ["x"], "category": "run"})
            )
        )
        .is_ok()
    );
    // A command has no kind, and the reply says it dropped one.
    assert!(bare["commands"]["run"].get("kind").is_none());
    let mut other = blank("c", "C");
    let said = add(
        &mut other,
        addition("command", "go", json!({"argv": ["x"], "category": "run"})),
    );
    assert_eq!(said, Ok("added the command go".into()));
}

#[test]
fn an_addition_that_doesn_t_fit_changes_nothing() {
    let mut doc = panel();
    let before = doc.clone();
    let refused = |doc: &mut Value, addition: Addition<'_>| add(doc, addition).unwrap_err();
    assert!(refused(&mut doc, addition("element", "x", json!(1))).contains("a JSON object"));
    assert!(
        refused(
            &mut doc,
            addition("element", "Bad", json!({"kind": "text"}))
        )
        .contains("is not an id")
    );
    assert!(refused(&mut doc, addition("element", "x", json!({}))).contains("\"kind\""));
    assert!(
        refused(
            &mut doc,
            addition("element", "save", json!({"kind": "text"}))
        )
        .contains("save already")
    );
    let inner = json!({"kind": "row", "children": [{"kind": "text", "id": "list"}]});
    assert!(refused(&mut doc, addition("element", "x", inner)).contains("list already"));
    let bad = json!({"kind": "row", "children": [{"kind": "text", "id": "Odd"}]});
    assert!(refused(&mut doc, addition("element", "x", bad)).contains("\"Odd\" is not an id"));
    let mut lost = addition("element", "x", json!({"kind": "text"}));
    lost.parent = Some("nowhere");
    assert!(refused(&mut doc, lost).contains("no element nowhere"));
    assert!(
        refused(&mut doc, addition("source", "items", json!({"kind": "x"})))
            .contains("items already")
    );
    assert!(refused(&mut doc, addition("gizmo", "g", json!({"kind": "x"}))).contains("no role"));
    assert!(refused(&mut doc, addition("schema", "Bad", json!({}))).contains("not a schema name"));
    assert!(refused(&mut doc, addition("schema", "fields", json!({}))).contains("fields already"));
    assert_eq!(doc, before);
    // A parent whose children aren't a list, and maps that aren't objects.
    let mut odd = json!({"pipeui": 1, "ui": "text", "sources": 5, "schemas": []});
    let root = addition("element", "x", json!({"kind": "text"}));
    assert!(
        add(&mut odd, root)
            .unwrap_err()
            .contains("the root has no children")
    );
    let mut under = addition("element", "y", json!({"kind": "text"}));
    let mut held = json!({"ui": {"kind": "row", "id": "r", "children": 3}});
    under.parent = Some("r");
    assert!(
        add(&mut held, under)
            .unwrap_err()
            .contains("r has no children")
    );
    assert!(
        add(&mut odd, addition("source", "s", json!({"kind": "x"})))
            .unwrap_err()
            .contains("sources are not")
    );
    assert!(
        add(&mut odd, addition("schema", "s", json!({})))
            .unwrap_err()
            .contains("schemas are not")
    );
}

#[test]
fn removing_a_node_takes_its_pipes_with_it() {
    let mut doc = panel();
    assert_eq!(
        remove(&mut doc, "note"),
        Ok("removed note and the pipe that touched it".into())
    );
    assert_eq!(doc["pipes"].as_array().map(Vec::len), Some(2));
    let mut doc = panel();
    assert_eq!(
        remove(&mut doc, "pick"),
        Ok("removed pick and the 2 pipes that touched it".into())
    );
    // An element goes with what it holds.
    let mut doc = panel();
    assert_eq!(
        remove(&mut doc, "bar"),
        Ok("removed bar and the pipe that touched it".into())
    );
    assert_eq!(find(&doc, "save", false), None);
    assert_eq!(remove(&mut doc, "fields"), Ok("removed fields".into()));
    assert!(
        remove(&mut doc, "nothing")
            .unwrap_err()
            .contains("no element, node or schema")
    );
    let mut rooted = json!({"ui": {"kind": "column", "id": "root"}});
    assert!(
        remove(&mut rooted, "root")
            .unwrap_err()
            .contains("root element stays")
    );
    // With no pipes at all.
    let mut bare = json!({"ui": {"kind": "column", "children": [{"kind": "text", "id": "t"}]}});
    assert_eq!(remove(&mut bare, "t"), Ok("removed t".into()));
}

/// A block that replaces a badge wired by hand goes where the badge was:
/// the badge goes with its pipes, and an empty column takes its place.
#[test]
fn an_element_is_cleared_for_a_part_in_its_place() {
    let mut doc = panel();
    assert_eq!(
        clear_for(&mut doc, "save", "save"),
        Ok("removed save and the pipe that touched it".into())
    );
    assert_eq!(
        doc["ui"]["children"][0]["children"][1],
        json!({"kind": "column", "id": "save", "children": []})
    );
    assert_eq!(doc["pipes"].as_array().map(Vec::len), Some(2));
    let mut doc = panel();
    assert!(
        clear_for(&mut doc, "items", "x")
            .unwrap_err()
            .contains("items is no element")
    );
    assert!(
        clear_for(&mut doc, "save", "list")
            .unwrap_err()
            .contains("an element or node list already")
    );
    let mut rooted = json!({"ui": {"kind": "column", "id": "root"}});
    assert!(
        clear_for(&mut rooted, "root", "x")
            .unwrap_err()
            .contains("root element stays")
    );
}

#[test]
fn ports_are_piped_and_unpiped_by_their_ends() {
    let mut doc = panel();
    let options: Map<String, Value> = json!({"via": ["note"], "collect": true, "ignored": 1})
        .as_object()
        .cloned()
        .unwrap();
    assert_eq!(
        connect(&mut doc, "save.click", "list.value", &options),
        Ok("piped save.click to list.value".into())
    );
    assert_eq!(
        doc["pipes"][3],
        json!({"from": "save.click", "to": "list.value", "via": ["note"], "collect": true})
    );
    let none = Map::new();
    assert!(
        connect(&mut doc, "save.click", "list.value", &none)
            .unwrap_err()
            .contains("already")
    );
    assert!(
        connect(&mut doc, "save", "list.value", &none)
            .unwrap_err()
            .contains("not a port reference")
    );
    assert!(
        connect(&mut doc, "save.click", "list", &none)
            .unwrap_err()
            .contains("not a port reference")
    );
    assert!(
        connect(&mut doc, "gone.x", "list.value", &none)
            .unwrap_err()
            .contains("no element or node gone")
    );
    let through: Map<String, Value> = json!({"via": ["nope"]}).as_object().cloned().unwrap();
    assert!(
        connect(&mut doc, "save.click", "keep.set", &through)
            .unwrap_err()
            .contains("no transform")
    );
    assert_eq!(
        disconnect(&mut doc, "save.click", "list.value"),
        Ok("unpiped save.click from list.value".into())
    );
    assert!(
        disconnect(&mut doc, "save.click", "list.value")
            .unwrap_err()
            .contains("is not piped")
    );
    // A panel with no pipes yet gets some; pipes that aren't a list refuse.
    let mut bare = panel();
    bare.as_object_mut().unwrap().remove("pipes");
    assert!(connect(&mut bare, "save.click", "keep.set", &none).is_ok());
    assert!(disconnect(&mut json!({"ui": {}}), "a.b", "c.d").is_err());
    let mut odd = panel();
    odd["pipes"] = json!({});
    assert!(
        connect(&mut odd, "save.click", "keep.set", &none)
            .unwrap_err()
            .contains("not a list")
    );
}

#[test]
fn props_are_set_by_id_and_by_path() {
    let mut doc = panel();
    let set: Map<String, Value> = json!({"label": "Keep", "style": "primary"})
        .as_object()
        .cloned()
        .unwrap();
    assert_eq!(
        patch(&mut doc, "save", &set),
        Ok("set label, style on save".into())
    );
    assert_eq!(doc["ui"]["children"][0]["children"][1]["label"], "Keep");
    let set: Map<String, Value> = json!({"config/slot": "art", "config/columns": null})
        .as_object()
        .cloned()
        .unwrap();
    assert!(patch(&mut doc, "pick", &set).is_ok());
    assert_eq!(doc["transforms"]["pick"]["config"], json!({"slot": "art"}));
    let set: Map<String, Value> = json!({"required": ["name"]}).as_object().cloned().unwrap();
    assert!(patch(&mut doc, "fields", &set).is_ok());
    let fixed: Map<String, Value> = json!({"children": []}).as_object().cloned().unwrap();
    assert!(
        patch(&mut doc, "bar", &fixed)
            .unwrap_err()
            .contains("bar's children stays")
    );
    assert!(
        patch(&mut doc, "nothing", &fixed)
            .unwrap_err()
            .contains("no element")
    );
    let through: Map<String, Value> = json!({"kind/x": 1}).as_object().cloned().unwrap();
    assert!(
        patch(&mut doc, "keep", &through)
            .unwrap_err()
            .contains("not an object")
    );
    let deep: Map<String, Value> = json!({"key/a/b": 1}).as_object().cloned().unwrap();
    assert!(
        patch(&mut doc, "keep", &deep)
            .unwrap_err()
            .contains("key/a/b: a is inside")
    );
}

#[test]
fn the_outline_lists_every_node_with_the_pipes_that_leave_it() {
    let doc = panel();
    let all = outline(&doc, &|_| true);
    assert_eq!(
        all,
        "panel board \"Board\"\nui:\n  column\n    row bar\n      text \"A heading that goes on for far longer th...\"\n      \
         button save \"Save\"  [click -> keep.set via note]\n    table list\n\
         source items: items of=entry  [value -> pick.items]\n\
         transform note: js src=transforms/n.js\n\
         transform pick: builtin name=selection  [rows -> list.value]\n\
         sink keep: state key=k\nschema fields:"
    );
    // Only what is shown, and the elements that hold it.
    let mine = outline(&doc, &|id| id == "save");
    assert_eq!(
        mine,
        "panel board \"Board\"\nui:\n  column\n    row bar\n      button save \"Save\"  [click -> keep.set via note]"
    );
    let odd = json!({"ui": {"kind": "box", "children": [{"id": "x"}]}, "sinks": {"s": {}}});
    assert_eq!(
        outline(&odd, &|_| true),
        "panel  null\nui:\n  box\n    ? x\nsink s: ?"
    );
}

#[test]
fn a_pointer_is_named_by_what_it_points_at() {
    let doc = panel();
    assert_eq!(
        name_of(&doc, "/pipes/2/to"),
        "the pipe save.click -> keep.set"
    );
    assert_eq!(name_of(&doc, "/pipes/9"), "a pipe");
    assert_eq!(
        name_of(&json!({"pipes": [{}]}), "/pipes/0"),
        "the pipe ? -> ?"
    );
    assert_eq!(name_of(&doc, "/ui/children/0/children/0/text"), "bar");
    assert_eq!(name_of(&doc, "/ui/children/1"), "list");
    assert_eq!(name_of(&doc, "/ui/kind"), "the root element");
    assert_eq!(name_of(&doc, "/ui/children/9/text"), "the root element");
    assert_eq!(name_of(&doc, "/ui/children/0/children/1/label"), "save");
    assert_eq!(name_of(&doc, "/transforms/note/src"), "note");
    assert_eq!(name_of(&doc, "/schemas/a~1b"), "a/b");
    assert_eq!(name_of(&doc, "/title"), "the panel");
    assert_eq!(name_of(&doc, ""), "the panel");
}

/// The docs-viewer recipe's tabs, as a live run's builder found them: no
/// id on the tabs or on the scrolls that hold each view.
fn tabbed() -> Value {
    json!({
        "pipeui": 1, "id": "docs", "title": "Docs",
        "ui": {"kind": "tabs", "labels": ["README", "Architecture", "All docs"], "children": [
            {"kind": "scroll", "children": [{"kind": "markdown", "id": "readme"}]},
            {"kind": "scroll", "children": [{"kind": "markdown", "id": "architecture"}]},
            {"kind": "table", "id": "index"}
        ]},
        "sources": {"architecture-file": {"kind": "file", "path": "docs/architecture.md"}},
        "pipes": [{"from": "architecture-file.value", "to": "architecture.value"}]
    })
}

#[test]
fn an_element_with_no_id_is_named_by_its_pointer() {
    let mut doc = tabbed();
    assert_eq!(find(&doc, "/ui", false), Some(Place::Element("/ui".into())));
    assert_eq!(
        find(&doc, "/ui/children/1", false),
        Some(Place::Element("/ui/children/1".into()))
    );
    // Only an element: not a prop, nor a place with nothing there.
    assert_eq!(find(&doc, "/ui/labels", false), None);
    assert_eq!(find(&doc, "/ui/children/9", false), None);
    assert_eq!(find(&doc, "/uix", false), None);
    // The tabs' labels are set on the root by its pointer.
    let mut set = Map::new();
    set.insert("labels".into(), json!(["README", "Checklist", "All docs"]));
    assert_eq!(
        patch(&mut doc, "/ui", &set),
        Ok("set labels on /ui".to_string())
    );
    assert_eq!(doc["ui"]["labels"][1], "Checklist");
    // An element is added under one with no id, by its pointer.
    let mut node = addition("element", "notes", json!({"kind": "text", "text": "Hi"}));
    node.parent = Some("/ui/children/0");
    add(&mut doc, node).unwrap();
    assert_eq!(doc["ui"]["children"][0]["children"][1]["id"], "notes");
    assert_eq!(
        remove(&mut doc, "/ui"),
        Err("the root element stays: change its children instead".to_string())
    );
}

#[test]
fn a_tab_comes_and_goes_with_its_label() {
    let mut doc = tabbed();
    // Taking a tab out takes its label and what it shows.
    let said = remove(&mut doc, "/ui/children/1").unwrap();
    assert_eq!(
        said,
        "removed /ui/children/1 and the pipe that touched it, with its tab label \"Architecture\""
    );
    assert_eq!(doc["ui"]["labels"], json!(["README", "All docs"]));
    assert_eq!(doc["ui"]["children"][1]["id"], "index");
    // A tab added is labelled: by its title, else its id in words.
    let card = json!({"kind": "card", "title": "Posting checklist", "children": [{"kind": "markdown", "id": "checklist"}]});
    let mut tab = addition("element", "checklist-tab", card);
    tab.parent = Some("/ui");
    tab.index = Some(1);
    assert_eq!(
        add(&mut doc, tab),
        Ok(
            "added the element checklist-tab, as the tab \"Posting checklist\" (patch the tabs' \
             labels to rename it)"
                .to_string()
        )
    );
    let scroll = json!({"kind": "scroll", "children": [{"kind": "markdown", "id": "brand"}]});
    let mut tab = addition("element", "brand-assets", scroll);
    tab.parent = Some("/ui");
    add(&mut doc, tab).unwrap();
    assert_eq!(
        doc["ui"]["labels"],
        json!(["README", "Posting checklist", "All docs", "Brand assets"])
    );
    assert_eq!(doc["ui"]["children"][3]["id"], "brand-assets");
    // Labels that already don't match the tabs are left for the check to
    // tell of.
    doc["ui"]["labels"] = json!(["Only"]);
    let mut tab = addition("element", "more", json!({"kind": "text", "text": "x"}));
    tab.parent = Some("/ui");
    assert_eq!(add(&mut doc, tab), Ok("added the element more".to_string()));
    assert_eq!(doc["ui"]["labels"], json!(["Only"]));
    assert_eq!(remove(&mut doc, "more"), Ok("removed more".to_string()));
    // A blank id still makes a label.
    assert_eq!(tab_label(&json!({}), "-"), "-");
    assert_eq!(tab_label(&json!({"title": " "}), "x_y"), "X y");
}

#[test]
fn a_tab_cleared_for_a_part_keeps_its_label() {
    let mut doc = tabbed();
    clear_for(&mut doc, "readme", "readme-part").unwrap();
    assert_eq!(doc["ui"]["labels"].as_array().unwrap().len(), 3);
    let mut doc = tabbed();
    doc["ui"]["children"][0] = json!({"kind": "markdown", "id": "readme"});
    clear_for(&mut doc, "readme", "readme-part").unwrap();
    assert_eq!(doc["ui"]["children"][0]["id"], "readme-part");
    assert_eq!(doc["ui"]["labels"][0], "README");
}
