//! save_item: the Project Agent's own items, with their fields, links and
//! text.

use polywright_backend::tools::{FindItemsArgs, ItemLinks, MergeItemsArgs, PlaceOutputArgs};
use polywright_context::testing::Seed;
use polywright_core::conversation::Answer;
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
id = "memo"
name = "Memo"
internal = true
fields = { type = "object", properties = { title = { type = "string" } } }
"#,
        r#"
id = "level"
name = "Level"
fields = { type = "object", properties = { title = { type = "string" } } }
[[parts]]
name = "tilemap"
accepts = ["application/json"]
[layout]
folder = "levels"
file = "{id}-{slot}.{ext}"
"#,
        r#"
id = "tune"
name = "Tune"
fields = { type = "object", properties = { title = { type = "string" }, mood = { type = "string", enum = ["calm", "tense"] }, role = { type = "string", enum = ["theme", "stinger"] }, tempo = { type = "string", enum = ["slow", "fast"], default = "slow" } } }
"#,
        r#"
id = "foe"
name = "Foe"
fields = { type = "object", properties = { tags = { type = "array", items = { type = "string", enum = ["fast", "small"] } }, size = { type = "string", enum = ["small", "large"] } } }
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
fn making_an_item_with_a_fixed_value_field_left_out_names_the_field_and_its_values() {
    let unit = story();
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Theme", "role": "theme"})),
            ..saving("tune", "theme")
        })
        .unwrap();
    // The default counts as a value; nothing is filled in.
    assert_eq!(
        said,
        "Made tune/theme.\nLeft empty: mood (calm or tense). Set any the request already \
         answers with save_item."
    );
    assert_eq!(load(&unit, "tune/theme").fields.get("mood"), None);
}

#[test]
fn making_an_item_with_every_fixed_value_field_set_says_only_made() {
    let unit = story();
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"mood": "calm", "role": "theme"})),
            ..saving("tune", "theme")
        })
        .unwrap();
    assert_eq!(said, "Made tune/theme.");
}

#[test]
fn a_field_with_a_default_is_not_left_empty_though_the_record_does_not_hold_it() {
    // The kind's default is what a reader falls back to, so the record
    // holds nothing for it and the answer does not name it.
    let unit = story();
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"mood": "calm", "role": "theme"})),
            ..saving("tune", "theme")
        })
        .unwrap();
    assert!(!said.contains("tempo"));
    assert_eq!(load(&unit, "tune/theme").fields.get("tempo"), None);
}

#[test]
fn saving_an_existing_item_adds_nothing_unless_the_save_empties_a_fixed_value_field() {
    let unit = story();
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"mood": "calm"})),
            ..saving("tune", "theme")
        })
        .unwrap();
    // The item was made without a role; changing its title says nothing new.
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Theme"})),
            ..saving("tune", "theme")
        })
        .unwrap();
    assert_eq!(said, "Saved tune/theme.");
    // Removing a value it held leaves that field empty, and says so.
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"mood": null})),
            ..saving("tune", "theme")
        })
        .unwrap();
    assert_eq!(
        said,
        "Saved tune/theme.\nLeft empty: mood (calm or tense). Set any the request already \
         answers with save_item."
    );
}

#[test]
fn a_list_of_fixed_values_left_empty_is_named_as_one_that_takes_several() {
    let unit = story();
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"tags": [], "size": "small"})),
            ..saving("foe", "imp")
        })
        .unwrap();
    // An empty list is no value; the fields come by name.
    assert_eq!(
        said,
        "Made foe/imp.\nLeft empty: tags (any of fast, small). Set any the request already \
         answers with save_item."
    );
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"tags": ["fast"], "size": null})),
            ..saving("foe", "bat")
        })
        .unwrap();
    // A null size is no size.
    assert_eq!(
        said,
        "Made foe/bat.\nLeft empty: size (small or large). Set any the request already \
         answers with save_item."
    );
}

#[test]
fn a_data_part_is_saved_as_the_type_its_slot_takes() {
    // A level's tile map is JSON: written as markdown, the slot refused it
    // and the whole level went unsaved.
    let unit = story();
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Pondside"})),
            text: text("tilemap", "{\"rows\": [\"..P..\"]}"),
            ..saving("level", "pondside")
        })
        .unwrap();
    assert_eq!(
        said,
        "Made level/pondside. Its tilemap is levels/pondside-tilemap.json."
    );
    let level = load(&unit, "level/pondside");
    assert_eq!(level.parts[0].blob.mime_type.as_str(), "application/json");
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
fn a_save_refused_after_its_text_was_written_puts_the_file_back() {
    let unit = story();
    let root = unit.rig.project.root.clone();
    let script = root.join("scenes/pilot-script.md");
    // A new item whose record can't be saved leaves no file behind.
    unit.rig.store.fail.set("save_item");
    let said = unit.service.save_item(&SaveItemArgs {
        text: text("script", "# Pilot\n"),
        ..saving("scene", "pilot")
    });
    assert!(said.is_err());
    assert!(!script.exists(), "nothing written");
    unit.rig.store.fail.clear("save_item");
    unit.service
        .save_item(&SaveItemArgs {
            text: text("script", "# Pilot\n"),
            ..saving("scene", "pilot")
        })
        .unwrap();
    // A change refused before its part takes the file keeps the old text.
    unit.rig.store.fail.set("save_item");
    let said = unit.service.save_item(&SaveItemArgs {
        fields: fields(json!({"title": "New"})),
        text: text("script", "# Rewritten\n"),
        ..saving("scene", "pilot")
    });
    assert!(said.is_err());
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "# Pilot\n");
    unit.rig.store.fail.clear("save_item");
}

#[cfg(unix)]
#[test]
fn a_file_that_cant_be_put_back_is_logged() {
    use std::os::unix::fs::PermissionsExt;
    let _t = polywright_testkit::tracing_guard();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.md");
    std::fs::write(&file, "x").unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    put_back(&file, None);
    put_back(&file, Some(b"y"));
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "x");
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
fn a_command_item_is_the_project_agents_to_make_but_no_other_core_kind() {
    let unit = story();
    let said = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(
                json!({"title": "Run tests", "argv": ["cargo", "test"], "category": "check"}),
            ),
            ..saving("command", "test")
        })
        .unwrap();
    assert!(said.contains("command/test"), "{said}");
    let made = load(&unit, "command/test");
    assert_eq!(made.fields["argv"], json!(["cargo", "test"]));
    for core in ["task", "agent", "panel", "decision", "conversation"] {
        let refused = unit.service.save_item(&saving(core, "x")).unwrap_err();
        assert!(refused.starts_with("There is no project kind"), "{refused}");
    }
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
    // A slot takes only the types it says: text for a picture slot is
    // refused, and nothing is written.
    assert!(
        refused(write("still")).contains("which still does not take"),
        "refused"
    );
    assert!(
        unit.service
            .store
            .load_item(&key("scene/pilot"))
            .unwrap()
            .is_none()
    );
    assert!(!unit.rig.project.root.join("scenes/pilot-still.md").exists());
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

#[test]
fn an_item_that_may_exist_already_is_not_made_twice() {
    let unit = story();
    let said = unit
        .service
        .save_item(&saving("character", "mira"))
        .unwrap();
    assert_eq!(said, "Saved character/mira.");
    let mut twin = load(&unit, "character/mira");
    twin.id = polywright_core::ItemId("twin".to_owned());
    let candidates = vec![polywright_context::registry::Candidate::same_key(&twin)];
    let said = refused("character/twin", &Refusal::PossibleDuplicate { candidates });
    assert!(said.starts_with("character/twin may already be in the project as character/twin"));
    let failed = Refusal::Failed {
        message: "disk full".to_owned(),
    };
    assert_eq!(
        refused("a/b", &failed),
        "PolyWright couldn't save a/b: disk full"
    );
}

#[test]
fn items_are_found_merged_and_outputs_placed() {
    let unit = story();
    let found = |args: FindItemsArgs| unit.service.find_items_call(&args).unwrap();
    let all = found(FindItemsArgs {
        kind: Some("shot".to_owned()),
        ..FindItemsArgs::default()
    });
    assert_eq!(all, "- shot/opening \"The opening\" (version 1)");
    let unnamed = found(FindItemsArgs {
        kind: Some("character".to_owned()),
        ..FindItemsArgs::default()
    });
    assert_eq!(unnamed, "- character/mira (version 1)");
    assert_eq!(
        found(FindItemsArgs {
            name_like: Some("zebra".to_owned()),
            ..FindItemsArgs::default()
        }),
        "No item matches."
    );
    // An agent's own items are merged at once: the duplicate is left a
    // tombstone.
    for (kind, id, title) in [
        ("memo", "a", "Another"),
        ("memo", "b", "Other"),
        ("scene", "a", "Another"),
        ("scene", "b", "Other"),
    ] {
        unit.service
            .save_item(&SaveItemArgs {
                fields: fields(json!({"title": title})),
                ..saving(kind, id)
            })
            .unwrap();
    }
    let conversation = unit.service.open_conversation();
    let _ = unit.events();
    let merging = |survivor: &str, duplicate: &str| {
        let merge = MergeItemsArgs {
            survivor: survivor.to_owned(),
            duplicate: duplicate.to_owned(),
        };
        unit.service.merge_items_call(&conversation, &merge)
    };
    let said = merging("memo/a", "memo/b").unwrap();
    assert!(said.starts_with("Merged memo/b into memo/a"), "{said}");
    assert!(said.contains("Both had title"), "{said}");
    assert!(load(&unit, "memo/b").tombstone.is_some());
    assert!(merging("memo/a", "memo/b").is_err(), "merged once");
    assert!(
        merging("memo/a", "memo/ghost")
            .unwrap_err()
            .starts_with("There is no item memo/ghost")
    );
    assert!(merging("nope", "memo/b").is_err());
    // Items the user sees are theirs to merge: a card asks, and "Keep
    // both" merges nothing.
    let said = merging("scene/a", "scene/b").unwrap();
    assert!(said.starts_with("Asked the user"), "{said}");
    assert!(load(&unit, "scene/b").tombstone.is_none(), "not yet");
    let asked: Vec<Question> = unit.events().iter().filter_map(question_of).collect();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].prompt.contains("Merge scene/b into scene/a?"));
    unit.service
        .answer_question(&conversation, &asked[0].id, &Answer::Option(1));
    assert!(load(&unit, "scene/b").tombstone.is_none(), "kept both");
    // "Merge them" merges.
    merging("scene/a", "scene/b").unwrap();
    let asked: Vec<Question> = unit.events().iter().filter_map(question_of).collect();
    unit.service
        .answer_question(&conversation, &asked[0].id, &Answer::Option(0));
    assert!(load(&unit, "scene/b").tombstone.is_some(), "merged");
    // A card the survivor changed under merges nothing.
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "C"})),
            ..saving("scene", "c")
        })
        .unwrap();
    merging("scene/a", "scene/c").unwrap();
    let asked: Vec<Question> = unit.events().iter().filter_map(question_of).collect();
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Changed"})),
            ..saving("scene", "a")
        })
        .unwrap();
    unit.service
        .answer_question(&conversation, &asked[0].id, &Answer::Option(0));
    let _ = unit.events();
    assert!(
        load(&unit, "scene/c").tombstone.is_none(),
        "held, not merged"
    );
    // Placed: the entry waits for the user, pointed at its item.
    let root = unit.rig.project.root.clone();
    inbox::append(&root, &entry("scene/a", "delete it")).unwrap();
    let place = |entry: &str, target: &str, why: &str| {
        unit.service.place_output_call(&PlaceOutputArgs {
            entry: entry.to_owned(),
            target: target.to_owned(),
            why: why.to_owned(),
        })
    };
    let said = place("e1", "scene/a", "It is the pilot's.").unwrap();
    assert!(said.contains("for scene/a"), "{said}");
    let waiting = inbox::read(&root).unwrap();
    assert_eq!(waiting[0].target.as_deref(), Some("scene/a"));
    assert_eq!(waiting[0].diff, "It is the pilot's.\ndelete it");
    place("e1", "scene/a", " ").unwrap();
    assert_eq!(
        inbox::read(&root).unwrap()[0].diff,
        "It is the pilot's.\ndelete it"
    );
    assert!(
        place("e9", "scene/a", "")
            .unwrap_err()
            .starts_with("There is no inbox entry")
    );
    assert!(
        place("e1", "scene/ghost", "")
            .unwrap_err()
            .starts_with("There is no item")
    );
    assert!(place("e1", "nope", "").is_err());
    // An inbox or kinds that can't be read.
    let path = inbox::inbox_path(&root);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(&path).unwrap();
    assert!(
        place("e1", "scene/a", "")
            .unwrap_err()
            .starts_with("PolyWright couldn't update")
    );
    unit.rig.store.fail.set("load_kinds");
    assert!(
        unit.service
            .find_items_call(&FindItemsArgs::default())
            .is_err()
    );
}

/// An inbox entry `e1` deleting `item`, saying `diff`.
fn entry(item: &str, diff: &str) -> inbox::InboxEntry {
    inbox::InboxEntry {
        id: "e1".to_owned(),
        run: "r".to_owned(),
        proposal: Envelope::new(
            Mutation::DeleteItem {
                item: item.to_owned(),
            },
            project_agent(),
            Origin::System,
        ),
        target: None,
        diff: diff.to_owned(),
        created: Timestamp::now(),
    }
}

#[cfg(unix)]
#[test]
fn a_why_that_cant_be_written_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let unit = story();
    let root = unit.rig.project.root.clone();
    inbox::append(&root, &entry("character/mira", "")).unwrap();
    let local = root.join(".polywright/local");
    std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o555)).unwrap();
    let said = unit.service.place_output_call(&PlaceOutputArgs {
        entry: "e1".to_owned(),
        target: "character/mira".to_owned(),
        why: "because".to_owned(),
    });
    std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        said.unwrap_err()
            .starts_with("PolyWright couldn't update the inbox")
    );
}

#[test]
fn the_project_agent_calls_its_model_tools() {
    use polywright_backend::tools::{EDIT_PANEL, FIND_ITEMS, MERGE_ITEMS, PLACE_OUTPUT};
    let rig = Rig::new(vec![
        calls(vec![
            call("f", FIND_ITEMS, json!({"kind": "shot"})),
            call(
                "m",
                MERGE_ITEMS,
                json!({"survivor": "shot/opening", "duplicate": "shot/ghost"}),
            ),
            call(
                "p",
                PLACE_OUTPUT,
                json!({"entry": "e", "target": "shot/opening"}),
            ),
            call("e", EDIT_PANEL, json!({"id": "ghost", "patch": {}})),
        ]),
        reply("Done."),
    ]);
    with_story(&rig);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Tidy up");
    h.turn_finished();
    let request = &h.requests(2)[1];
    let (found, failed) = result_of(request, "f");
    assert!(!failed && found.contains("shot/opening"), "{found}");
    assert!(result_of(request, "m").1);
    assert!(result_of(request, "p").1);
    assert!(result_of(request, "e").1);
    h.stop();
}

#[test]
fn a_text_that_cant_be_copied_to_check_says_why() {
    use leviath_core::mime::{Blob, MimeRegistry, MimeType};
    let temp = tempfile::tempdir().unwrap();
    // Where the copy would go is a file.
    let blocked = temp.path().join("blocked");
    std::fs::write(&blocked, "a file").unwrap();
    let path = panel_spec::path::ProjectPath::new("story/script.md").unwrap();
    let blob = Blob::new(MimeType::parse("text/markdown").unwrap(), b"Once".to_vec());
    let part = PartRef::describe("script", path, &blob, &MimeRegistry::builtin());
    let written = (part, b"Once".to_vec());
    let said = rehearsal_copy(Some(&written), &blocked)
        .err()
        .unwrap_or_default();
    assert!(
        said.starts_with("PolyWright couldn't check story/script.md: "),
        "{said}"
    );
    // With nothing written there is nothing to copy.
    assert!(rehearsal_copy(None, &blocked).is_ok());
}

#[test]
fn a_save_whose_check_copy_cannot_be_made_writes_nothing() {
    let unit = story();
    let temp = tempfile::tempdir().unwrap();
    let blocked = temp.path().join("blocked");
    std::fs::write(&blocked, "a file").unwrap();
    let said = unit
        .service
        .save_item_in(
            &SaveItemArgs {
                text: text("script", "Once"),
                ..saving("scene", "pilot")
            },
            &blocked,
        )
        .unwrap_err();
    assert!(said.starts_with("PolyWright couldn't check "), "{said}");
    assert!(
        unit.service
            .store
            .load_item(&key("scene/pilot"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_link_its_where_does_not_take_is_refused_with_why() {
    let rig = Rig::new(Vec::new());
    let person = r#"
id = "person"
name = "Person"
[fields]
type = "object"
properties = { name = { type = "string" }, role = { type = "string", enum = ["author", "reviewer", "lead"] } }
"#;
    let meeting = r#"
id = "meeting"
name = "Meeting"
fields = { type = "object", properties = { title = { type = "string" } } }
[[refs]]
name = "reviewers"
kind = "person"
many = true
where = { role = ["reviewer", "lead"] }
"#;
    for text in [person, meeting] {
        let kind: KindDef = toml::from_str(text).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let unit = rig.unit();
    for (id, name, role) in [("ada", "Ada", "author"), ("bo", "Bo", "reviewer")] {
        unit.service
            .save_item(&SaveItemArgs {
                fields: fields(json!({"name": name, "role": role})),
                ..saving("person", id)
            })
            .unwrap();
    }
    let refused = unit
        .service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Standup"})),
            links: links("reviewers", &["person/bo", "person/ada"]),
            ..saving("meeting", "standup")
        })
        .unwrap_err();
    assert_eq!(
        refused,
        "PolyWright couldn't save meeting/standup: Reviewers takes a person whose role is \
         reviewer or lead; Ada's role is author"
    );
    assert!(
        unit.service
            .store
            .load_item(&key("meeting/standup"))
            .unwrap()
            .is_none()
    );
    unit.service
        .save_item(&SaveItemArgs {
            links: links("reviewers", &["person/bo"]),
            ..saving("meeting", "standup")
        })
        .unwrap();
}

#[test]
fn a_field_the_kind_does_not_name_is_refused_with_the_kinds_fields() {
    let unit = story();
    let refused = |args: SaveItemArgs| unit.service.save_item(&args).unwrap_err();
    // A scene calls its name `title`: `name` is the usual mistake.
    let said = refused(SaveItemArgs {
        fields: fields(json!({"name": "Pilot"})),
        ..saving("scene", "pilot")
    });
    assert_eq!(
        said,
        "scene/pilot wouldn't fit its kind: its field \"name\" is not a field of a scene, \
         which calls it \"title\" (its fields are title)."
    );
    // A close spelling is suggested, and a stranger just lists the fields.
    let said = refused(SaveItemArgs {
        fields: fields(json!({"titel": "Pilot", "area": "pond"})),
        ..saving("scene", "pilot")
    });
    assert!(said.contains("did you mean \"title\"?"));
    assert!(said.contains("\"area\" is not a field of a scene (its fields are title)"));
    assert!(
        unit.service
            .store
            .load_item(&key("scene/pilot"))
            .unwrap()
            .is_none()
    );
    // Its own field saves.
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Pilot"})),
            ..saving("scene", "pilot")
        })
        .unwrap();
    // A kind with no fields schema takes any.
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"anything": 1})),
            ..saving("note", "n")
        })
        .unwrap();
}

#[test]
fn an_old_record_with_an_unknown_field_loads_and_saves_again() {
    let unit = story();
    let mut old = ItemRecord::new(
        polywright_core::kind::KindId::new("scene").unwrap(),
        polywright_core::ItemId("old".to_string()),
    );
    old.fields = fields(json!({"title": "Old", "area": "pond"}));
    unit.rig.store.inner.save_item(&old).unwrap();
    assert_eq!(load(&unit, "scene/old").fields["area"], "pond");
    // Another field changes: the one it never named is kept as it was.
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "Older"})),
            ..saving("scene", "old")
        })
        .unwrap();
    let kept = load(&unit, "scene/old");
    assert_eq!(kept.fields["title"], "Older");
    assert_eq!(kept.fields["area"], "pond");
    // Changing it is refused; nulling it drops it.
    let changed = SaveItemArgs {
        fields: fields(json!({"area": "lake"})),
        ..saving("scene", "old")
    };
    assert!(unit.service.save_item(&changed).is_err());
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"area": null})),
            ..saving("scene", "old")
        })
        .unwrap();
    assert!(!load(&unit, "scene/old").fields.contains_key("area"));
}

#[test]
fn a_kind_that_takes_more_fields_keeps_taking_them() {
    let rig = Rig::new(Vec::new());
    let open = r#"
id = "bag"
name = "Bag"
fields = { type = "object", properties = { name = { type = "string" } }, additionalProperties = true }
"#;
    let kind: KindDef = toml::from_str(open).unwrap();
    rig.store.inner.save_kind(&kind).unwrap();
    let unit = rig.unit();
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"name": "A", "extra": 1})),
            ..saving("bag", "a")
        })
        .unwrap();
}

/// A copy of `from`, with everything carried into a new item.
fn copying(from: &str) -> CopyItemArgs {
    CopyItemArgs {
        from: from.to_string(),
        ..CopyItemArgs::default()
    }
}

/// The story with a pilot scene: titled, cast, and scripted.
fn piloted() -> Unit {
    let unit = story();
    unit.rig.store.on_disk(&unit.rig.project.root);
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "The pilot"})),
            links: links("cast", &["character/mira"]),
            text: text("script", "# The pilot\n"),
            ..saving("scene", "pilot")
        })
        .unwrap();
    unit
}

#[test]
fn an_item_is_copied_with_a_name_and_a_script_of_its_own() {
    let unit = piloted();
    let said = unit.service.copy_item(&copying("scene/pilot")).unwrap();
    assert_eq!(
        said,
        "Copied scene/pilot to scene/pilot-copy: its fields title; its parts script; its links \
         cast."
    );
    let copy = load(&unit, "scene/pilot-copy");
    assert_eq!(copy.fields["title"], "The pilot copy");
    assert_eq!(copy.refs, vec![link("cast", "character/mira")]);
    assert_eq!(copy.parts[0].path.as_str(), "scenes/pilot-copy-script.md");
    let root = &unit.rig.project.root;
    assert_eq!(
        std::fs::read_to_string(root.join("scenes/pilot-copy-script.md")).unwrap(),
        "# The pilot\n"
    );
    let by = copy.provenance.unwrap();
    assert_eq!(by.from, vec![key("scene/pilot")]);
    assert_eq!(by.agent.as_deref(), Some("project-agent"));
}

#[test]
fn an_item_is_copied_onto_another_and_into_another_kind_with_what_was_left_out_said() {
    let unit = piloted();
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(json!({"title": "The finale"})),
            ..saving("scene", "finale")
        })
        .unwrap();
    // Onto the finale: only its script, and a title set on the way.
    let onto = CopyItemArgs {
        onto: Some("scene/finale".to_string()),
        parts: Some(vec!["script".to_string()]),
        set: fields(json!({"title": "The end"})),
        ..copying("scene/pilot")
    };
    let said = unit.service.copy_item(&onto).unwrap();
    assert_eq!(
        said,
        "Copied scene/pilot to scene/finale: its fields title; its parts script."
    );
    let finale = load(&unit, "scene/finale");
    assert_eq!(finale.fields["title"], "The end");
    assert_eq!(finale.parts[0].path.as_str(), "scenes/finale-script.md");
    // Into a note, which keeps a text as its body and links nothing.
    let mut map = polywright_backend::tools::CopyNames::default();
    map.parts.insert("script".to_string(), "body".to_string());
    let note = CopyItemArgs {
        kind: Some("note".to_string()),
        id: Some("pilot-notes".to_string()),
        map,
        ..copying("scene/pilot")
    };
    let said = unit.service.copy_item(&note).unwrap();
    let (did, left) = said.split_once('\n').unwrap();
    assert_eq!(
        did,
        "Copied scene/pilot to note/pilot-notes: its fields title; its parts body."
    );
    assert_eq!(left, "Left out its link cast: a note has no link \"cast\".");
    assert_eq!(load(&unit, "note/pilot-notes").parts[0].slot, "body");
    // With nothing it names there, nothing is copied, and it says so.
    let nothing = CopyItemArgs {
        onto: Some("scene/finale".to_string()),
        fields: Some(vec!["mood".to_string()]),
        ..copying("scene/pilot")
    };
    let said = unit.service.copy_item(&nothing).unwrap();
    assert!(
        said.starts_with("Copied nothing from scene/pilot to scene/finale.\nLeft out its field"),
        "{said}"
    );
}

#[test]
fn what_cannot_be_copied_says_why_and_writes_nothing() {
    let unit = piloted();
    let refused = |args: &CopyItemArgs| unit.service.copy_item(args).unwrap_err();
    assert!(refused(&copying("pilot")).contains("doesn't name an item"));
    let onto = CopyItemArgs {
        onto: Some("finale".to_string()),
        ..copying("scene/pilot")
    };
    assert!(refused(&onto).contains("doesn't name an item"));
    assert_eq!(
        refused(&copying("scene/gone")),
        "PolyWright couldn't copy scene/gone: there is no item scene/gone"
    );
    // PolyWright's own kinds are no target, by name, by the item copied
    // onto, or by the item copied.
    let own = "is PolyWright's own, not an item to copy into";
    let as_task = CopyItemArgs {
        kind: Some("task".to_string()),
        ..copying("scene/pilot")
    };
    assert!(refused(&as_task).contains(own));
    let onto_task = CopyItemArgs {
        onto: Some("task/t1".to_string()),
        ..copying("scene/pilot")
    };
    assert!(refused(&onto_task).contains(own));
    assert!(refused(&copying("agent/coder")).contains(own));
    assert!(
        unit.service
            .store
            .load_item(&key("scene/pilot-copy"))
            .unwrap()
            .is_none()
    );
    // A command is the Project Agent's to copy, as it is to make.
    unit.service
        .save_item(&SaveItemArgs {
            fields: fields(
                json!({"title": "Run tests", "argv": ["cargo", "test"], "category": "check"}),
            ),
            ..saving("command", "test")
        })
        .unwrap();
    let said = unit.service.copy_item(&copying("command/test")).unwrap();
    assert!(
        said.starts_with("Copied command/test to command/test-copy"),
        "{said}"
    );
}

#[test]
fn copy_item_is_a_tool_the_project_agent_calls() {
    let rig = Rig::new(vec![
        calls(vec![call(
            "c",
            polywright_backend::tools::COPY_ITEM,
            json!({"from": "shot/opening", "set": {"title": "The opening, again"}}),
        )]),
        reply("Copied it."),
    ]);
    with_story(&rig);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Duplicate the opening shot");
    h.turn_finished();
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert!(
        !failed && said.starts_with("Copied shot/opening to shot/opening-copy: its fields title"),
        "{said}"
    );
}
