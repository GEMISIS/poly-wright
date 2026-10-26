//! Tests for [`super`]: a recipe namespaced into a section and merged.

use serde_json::{Value, json};

use super::*;

/// The recipe `name` made for `panel` with no values, namespaced by `s`.
fn part(name: &str, s: &str) -> Value {
    namespaced(made(name, &Value::Null, "p").unwrap(), s).doc
}

#[test]
fn everything_a_recipe_names_is_namespaced_by_its_section() {
    let live = part("live-preview", "view");
    let text = live.to_string();
    assert!(
        text.contains("\"src\":\"view-preview\""),
        "a live view names its command: {text}"
    );
    assert!(!text.contains("\"view-view-"), "{text}");
    let publish = part("publish-runner", "pub");
    let params = &publish["commands"]["pub-publish"]["params"];
    let froms: Vec<&str> = params
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, p)| p["from"].as_str())
        .collect();
    assert!(
        !froms.is_empty() && froms.iter().all(|from| from.starts_with("pub-")),
        "{froms:?}"
    );
    let checklist = part("checklist", "todo");
    assert_eq!(checklist["sources"]["todo-items"]["schema"], "todo-items");
    assert!(checklist["schemas"]["todo-items"].is_object());
    // An id the section's root will take is namespaced too; one already
    // namespaced stays.
    let map = part("tile-map", "map");
    assert!(map.to_string().contains("\"id\":\"map-map\""), "{map}");
    let again = namespaced(
        Made {
            doc: map.clone(),
            assets: Vec::new(),
        },
        "map",
    )
    .doc;
    assert_eq!(again, map);
    assert_eq!(
        takes("log-tail").unwrap()["properties"]["path"]["type"],
        "string"
    );
    assert!(takes("nope").unwrap_err().contains("the recipes are: "));
}

#[test]
fn a_recipe_becomes_a_section_in_place_of_its_empty_root() {
    let mut doc = crate::panel_doc::blank("p", "P");
    doc["ui"]["children"] = json!([{"kind": "column", "id": "cast", "children": []}]);
    let board = part("item-board", "cast");
    assert_eq!(
        merge(&mut doc, &board, "cast", None),
        Ok("made the recipe the section cast".into())
    );
    assert_eq!(doc["ui"]["children"][0]["id"], "cast");
    assert_eq!(doc["edits"], json!(["entry"]));
    assert!(doc["sinks"]["cast-make-again"].is_object());
    // Its edits are listed once however many sections edit the kind.
    let mut more = board.clone();
    more["ui"]["children"] = json!([]);
    more["sources"] = json!({});
    more["transforms"] = json!({});
    more["sinks"] = json!({});
    more["pipes"] = json!([]);
    assert!(merge(&mut doc, &more, "again", None).is_ok());
    assert_eq!(doc["edits"], json!(["entry"]));
}

/// A skeleton laid out tabs, each tab's column with its name in a text,
/// and every item editor meant for a tab was refused for it: labels no one
/// can feed make way for the part, and the answer says so.
#[test]
fn a_root_that_holds_only_labels_takes_the_part_in_their_place() {
    let board = part("item-board", "cast");
    for (labels, said) in [
        (
            json!([{"kind": "text", "text": "Cast"}]),
            "made the recipe the section cast, in place of the label its root held",
        ),
        (
            json!([{"kind": "text", "text": "Cast"}, {"kind": "text", "text": "Who is in it"}]),
            "made the recipe the section cast, in place of the 2 labels its root held",
        ),
    ] {
        let mut doc = crate::panel_doc::blank("p", "P");
        doc["ui"]["children"] = json!([{"kind": "column", "id": "cast", "children": labels}]);
        assert_eq!(merge(&mut doc, &board, "cast", None), Ok(said.into()));
        assert_ne!(doc["ui"]["children"][0]["children"][0]["text"], "Cast");
    }
    // A text with an id may be fed: it stays, and so does the section.
    let mut doc = crate::panel_doc::blank("p", "P");
    doc["ui"]["children"] = json!([{"kind": "column", "id": "cast", "children": [
        {"kind": "text", "id": "cast-note", "text": "Cast"}
    ]}]);
    assert!(
        merge(&mut doc, &board, "cast", None)
            .unwrap_err()
            .contains("holds elements already")
    );
}

#[test]
fn a_section_that_can_t_take_the_recipe_is_left_as_it_was() {
    let base = || {
        let mut doc = crate::panel_doc::blank("p", "P");
        doc["ui"]["children"] = json!([{"kind": "column", "id": "full", "children": [{"kind": "text", "id": "full-x", "text": "x"}]}]);
        doc["sources"] = json!({"node": {"kind": "state", "key": "k"}, "log-app-log": {"kind": "state", "key": "x"}});
        doc
    };
    let log = part("log-tail", "log");
    let mut doc = base();
    assert!(
        merge(&mut doc, &log, "full", None)
            .unwrap_err()
            .contains("holds elements already")
    );
    assert!(
        merge(&mut doc, &log, "node", None)
            .unwrap_err()
            .contains("a node of the panel already")
    );
    assert!(
        merge(&mut doc, &log, "log", Some("nowhere"))
            .unwrap_err()
            .contains("no element nowhere")
    );
    assert!(
        merge(&mut doc, &log, "log", None)
            .unwrap_err()
            .contains("log-app-log already")
    );
    assert_eq!(doc, base());
    // In place of an empty root, an element of its taken elsewhere.
    let mut doc = base();
    doc["ui"]["children"] =
        json!([{"kind": "column", "id": "log"}, {"kind": "text", "id": "log-filter"}]);
    assert!(
        merge(&mut doc, &log, "log", None)
            .unwrap_err()
            .contains("log-filter already")
    );
    // A pipe that can't be made.
    let mut odd = log.clone();
    odd["pipes"] = json!([{"from": "nowhere.x", "to": "log-filter.value"}]);
    let mut doc = crate::panel_doc::blank("p", "P");
    assert!(
        merge(&mut doc, &odd, "log", None)
            .unwrap_err()
            .contains("no element or node nowhere")
    );
}
