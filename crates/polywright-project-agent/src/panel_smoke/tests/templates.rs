//! A template that reads the open item: the live run's Story Chapters
//! read a chapter's characters as `{{#refs.characters}}`, never there,
//! and said "none linked yet" of a chapter with two.

use pipeui_core::compile;
use pipeui_core::payload::Signal;
use pipeui_core::test_support::FakeAssets;
use polywright_core::item::{ItemRecord, PartStatus};
use polywright_core::pipe_catalog::catalog;
use polywright_core::pipe_items::ItemView;
use serde_json::{Value, json};

use super::super::*;
use super::{broken, runner};

/// A world of two chapters, as an `items` source sends them: the first
/// introduces two characters, the second none.
fn chapters() -> World {
    let record = |id: &str, refs: Value| -> Value {
        let record: ItemRecord = serde_json::from_value(
            json!({"id": id, "kind": "chapter", "fields": {"title": id}, "refs": refs}),
        )
        .unwrap();
        serde_json::to_value(ItemView::of(&record, &|_| PartStatus::Present)).unwrap()
    };
    let cast = json!([
        {"name": "characters", "kind": "character", "id": "lyra"},
        {"name": "characters", "kind": "character", "id": "imp"}
    ]);
    let items =
        json!({"kind": "chapter", "items": [record("one", cast), record("two", json!([]))]});
    World::new(
        BTreeMap::from([("chapter".to_owned(), items)]),
        None,
        Arc::new(|_| None),
    )
}

/// A panel of the open chapter's note, made by `template` from the
/// selection's `port`.
fn panel(template: &str, port: &str) -> Value {
    json!({
        "pipeui": 1, "id": "story", "title": "Story",
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "text", "id": "intro", "text": "Pick a chapter"}
        ]},
        "sources": {"chapters": {"kind": "items", "of": "chapter"}},
        "transforms": {
            "open": {"kind": "builtin", "name": "selection", "config": {"first": true}},
            "note": {"kind": "builtin", "name": "template", "config": {"template": template},
                     "in": {"in": "application/json"}, "out": {"out": "text/plain"}}
        },
        "pipes": [
            {"from": "chapters.value", "to": "open.items"},
            {"from": "open.rows", "to": "list.value"},
            {"from": "list.select", "to": "open.select"},
            {"from": format!("open.{port}"), "to": "intro.value", "via": ["note"]}
        ]
    })
}

/// The smoke test of `doc` among the chapters.
fn smoked(doc: &Value) -> Smoke {
    let compiled = compile(doc, &catalog(), &FakeAssets::default()).unwrap();
    smoke(&compiled, &FakeAssets::default(), runner(), &chapters())
}

#[test]
fn an_item_s_links_are_read_by_name_and_a_name_never_there_is_found() {
    let wrong = "Introduces: {{#refs.characters}}{{.}} {{/refs.characters}}\
                 {{^refs.characters}}none linked yet{{/refs.characters}}";
    let smoke = smoked(&panel(wrong, "item"));
    assert_eq!(
        broken(&smoke, Rule::NeverThere),
        [
            "/transforms/note/config/template smoke test: reads what is never there: note reads \
          refs.characters, which none of the project's chapter items has: they have it as \
          links.characters"
        ]
    );
    let hint = smoke.report.errors[0].hint.clone().unwrap_or_default();
    assert!(
        hint.contains("Read links.characters in its place, as {{#links.characters}}{{.}} {{/links.characters}}"),
        "{hint}"
    );
    // The subject holds the item as item.
    let smoke = smoked(&panel(
        "{{#item.refs.characters}}{{.}}{{/item.refs.characters}}",
        "subject",
    ));
    let found = broken(&smoke, Rule::NeverThere);
    assert!(
        found[0].ends_with("note reads item.refs.characters, which none of the project's chapter items has: they have it as item.links.characters"),
        "{found:?}"
    );
    // Read by name, the first chapter's two characters are shown.
    let right = wrong.replace("refs.characters", "links.characters");
    let smoke = smoked(&panel(&right, "item"));
    assert!(broken(&smoke, Rule::NeverThere).is_empty());
    let shown: Vec<String> = smoke
        .populated
        .iter()
        .filter_map(|update| match update {
            Update::Port {
                node,
                signal: Signal::Value(payload),
                ..
            } if node == "intro" => Some(String::from_utf8_lossy(&payload.data).into_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(shown, ["Introduces: character/lyra character/imp "]);
    // A name no item has anywhere, a section inside another, a name some
    // item has and a template fed something else are left alone.
    for (template, port) in [
        ("{{fields.notes}}", "item"),
        ("{{#fields}}{{refs.characters}}{{/fields}}", "item"),
        (
            "{{#links.characters}}{{.}}{{/links.characters}}{{fields.title}}",
            "item",
        ),
        ("{{refs.characters}}", "fields"),
    ] {
        let smoke = smoked(&panel(template, port));
        assert!(broken(&smoke, Rule::NeverThere).is_empty(), "{template}");
    }
}
