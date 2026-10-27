//! save_item: the Project Agent's own items, with their fields, links and
//! text.

use polywright_backend::tools::ItemLinks;
use polywright_context::testing::Seed;
use polywright_core::kind::KindDef;
use polywright_core::store::ItemStore;
use serde_json::{Map, Value, json};

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// The story, with a scene that keeps its script in `scenes/`, a note with
/// no folder for its files, and an odd kind whose text type has a bad
/// extension.
fn story() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let kinds = [
        r#"
id = "scene"
name = "Scene"
fields = { type = "object", properties = { title = { type = "string" } } }
[[parts]]
name = "script"
accepts = ["text/markdown"]
[[parts]]
name = "still"
accepts = ["image/*"]
[[refs]]
name = "cast"
kind = "character"
many = true
[layout]
folder = "scenes"
"#,
        r#"
id = "note"
name = "Note"
[[parts]]
name = "body"
accepts = ["text/*"]
"#,
        r#"
id = "odd"
name = "Odd"
[[parts]]
name = "body"
accepts = ["text/x-odd"]
[layout]
folder = "odd"
"#,
    ];
    for text in kinds {
        let kind: KindDef = toml::from_str(text).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let rows: toml::Table =
        toml::from_str("[\"text/x-odd\"]\nextensions = [\"a/../b\"]\n").unwrap();
    rig.store.inner.save_mime_rows(&rows).unwrap();
    rig.unit()
}

fn saving(kind: &str, item: &str) -> SaveItemArgs {
    SaveItemArgs {
        kind: kind.to_string(),
        item: item.to_string(),
        fields: Map::new(),
        links: Vec::new(),
        text: None,
    }
}

fn fields(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn links(name: &str, items: &[&str]) -> Vec<ItemLinks> {
    vec![ItemLinks {
        name: name.to_string(),
        items: items.iter().map(|item| (*item).to_string()).collect(),
    }]
}

fn text(slot: &str, content: &str) -> Option<ItemText> {
    Some(ItemText {
        slot: slot.to_string(),
        content: content.to_string(),
    })
}

fn load(unit: &Unit, text: &str) -> ItemRecord {
    unit.service.store.load_item(&key(text)).unwrap().unwrap()
}

#[test]
fn an_item_is_made_with_its_fields_links_and_script() {
    let unit = story();
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "The pilot"})),
            links: links("cast", &["character/mira"]),
            text: text("script", "# The pilot\n\nMira sails.\n"),
            ..saving("scene", "pilot")
        })
        .unwrap();
    assert_eq!(
        said,
        "Made scene/pilot. Its script is scenes/pilot-script.md."
    );
    let root = &unit.rig.project.root;
    assert_eq!(
        std::fs::read_to_string(root.join("scenes/pilot-script.md")).unwrap(),
        "# The pilot\n\nMira sails.\n"
    );
    let pilot = load(&unit, "scene/pilot");
    assert_eq!(pilot.fields["title"], "The pilot");
    assert_eq!(pilot.refs, vec![link("cast", "character/mira")]);
    assert_eq!(pilot.parts.len(), 1);
    assert_eq!(pilot.parts[0].blob.mime_type.as_str(), "text/markdown");
    assert!(pilot.created.is_some() && pilot.updated.is_some());

    // Saved again: a null field goes, an empty link clears, the script is
    // rewritten in place, and what it leaves out stays.
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": null})),
            links: links("cast", &[]),
            text: text("script", "# Retitled\n"),
            ..saving("scene", "pilot")
        })
        .unwrap();
    let pilot = load(&unit, "scene/pilot");
    assert!(pilot.fields.is_empty() && pilot.refs.is_empty());
    assert_eq!(
        std::fs::read_to_string(root.join("scenes/pilot-script.md")).unwrap(),
        "# Retitled\n"
    );
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Again"})),
            ..saving("scene", "pilot")
        })
        .unwrap();
    assert_eq!(said, "Saved scene/pilot.");
    assert_eq!(
        load(&unit, "scene/pilot").parts.len(),
        1,
        "its script stays"
    );
    // A slot that takes any text takes Markdown, but its kind must say
    // where its files go.
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            text: text("body", "Hello"),
            ..saving("note", "hello")
        })
        .unwrap_err();
    assert_eq!(said, "The kind note doesn't say where its files go.");
}

#[test]
fn save_item_is_a_tool_the_project_agent_calls() {
    let rig = Rig::new(vec![
        calls(vec![call(
            "s",
            polywright_backend::tools::SAVE_ITEM,
            json!({"kind": "shot", "item": "storm", "fields": {"title": "Storm"}}),
        )]),
        reply("Saved it."),
    ]);
    with_story(&rig);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Add a storm shot");
    h.turn_finished();
    let (said, failed) = result_of(&h.requests(2)[1], "s");
    assert!(!failed && said == "Made shot/storm.", "{said}");
}

#[test]
fn what_cannot_be_saved_says_why_and_writes_nothing() {
    let unit = story();
    let refused = |args: SaveItemArgs| unit.service.save_item(&args).unwrap_err();
    assert!(
        refused(saving("attachment", "x")).starts_with("There is no project kind \"attachment\"")
    );
    assert!(refused(saving("ghost", "x")).starts_with("There is no project kind \"ghost\""));
    assert!(!refused(saving("scene", "Not An Id")).is_empty());
    let link = |items: &[&str]| SaveItemArgs {
        links: links("cast", items),
        ..saving("scene", "pilot")
    };
    assert!(
        refused(link(&["character/ghost"]))
            .starts_with("There is no item character/ghost to link scene/pilot's cast to"),
    );
    assert!(!refused(link(&["not a key"])).is_empty());
    let write = |slot: &str| SaveItemArgs {
        text: text(slot, "words"),
        ..saving("scene", "pilot")
    };
    assert_eq!(refused(write("nope")), "A scene has no part \"nope\".");
    // A slot is never refused a file for its type: text saved to a picture
    // slot is kept as text, and the record says so.
    assert_eq!(
        unit.service.save_item(&write("still")).unwrap(),
        "Made scene/pilot. Its still is scenes/pilot-still.md."
    );
    let saved = unit
        .service
        .store
        .load_item(&key("scene/pilot"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.parts[0].blob.mime_type.as_str(), "text/markdown");
    assert!(
        !refused(SaveItemArgs {
            text: text("body", "words"),
            ..saving("odd", "x")
        })
        .is_empty()
    );
    let wrong = SaveItemArgs {
        fields: fields(json!({"title": 5})),
        ..saving("scene", "pilot")
    };
    assert!(refused(wrong).starts_with("scene/pilot wouldn't fit its kind: "));
    // A file that is there already and isn't the item's own.
    let root = unit.rig.project.root.clone();
    std::fs::create_dir_all(root.join("scenes")).unwrap();
    std::fs::write(root.join("scenes/pilot-script.md"), "theirs").unwrap();
    assert_eq!(
        refused(write("script")),
        "scenes/pilot-script.md is already there and isn't scene/pilot's; save it under \
         another item id."
    );
    // A file where its folder goes.
    std::fs::write(root.join("blocked"), "").unwrap();
    let blocked: KindDef = toml::from_str(
        "id = \"blocked\"\nname = \"B\"\n[[parts]]\nname = \"body\"\naccepts = [\"text/plain\"]\n\
         [layout]\nfolder = \"blocked\"\n",
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&blocked).unwrap();
    let said = refused(SaveItemArgs {
        text: text("body", "words"),
        ..saving("blocked", "x")
    });
    assert!(
        said.starts_with("PolyWright couldn't write blocked/x-body.txt: "),
        "{said}"
    );
    assert!(
        unit.service
            .store
            .load_item(&key("blocked/x"))
            .unwrap()
            .is_none()
    );
    // The store fails.
    unit.rig.store.fail.set("load_item");
    assert!(
        refused(saving("scene", "pilot")).starts_with("PolyWright couldn't read scene/pilot: ")
    );
    unit.rig.store.fail.clear("load_item");
    unit.rig.store.fail.set("save_item");
    assert!(
        refused(saving("scene", "pilot")).starts_with("PolyWright couldn't save scene/pilot: ")
    );
    unit.rig.store.fail.clear("save_item");
    unit.rig.store.fail.set("load_kinds");
    assert!(!refused(saving("scene", "pilot")).is_empty());
}
