//! What a dispatch's items hand its task: attachments, the `items` context
//! and the plan its run's files land by.

use polywright_context::testing::Seed;
use polywright_core::store::{ItemStore, StateStore};
use serde_json::json;

use super::*;

use crate::tests::kinds::*;
use crate::tests::support::*;

fn rig() -> Rig {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig
}

fn names(handed: &Handed) -> Vec<(String, String, Option<String>)> {
    handed
        .attachments
        .iter()
        .map(|a| (a.name.clone(), a.mime.clone(), a.region.clone()))
        .collect()
}

#[test]
fn items_are_attached_and_described_with_what_they_link_to() {
    let unit = rig().unit();
    let args = handing(
        "storyboard-artist",
        &[
            "shot/opening",
            "attachment/drop",
            "character/mira",
            "shot/gone",
        ],
        Some("shot/opening"),
    );
    let handed = unit
        .service
        .hand_items(&args, &artist_graph(), &unit.rig.project.root)
        .unwrap();
    assert_eq!(
        names(&handed),
        vec![
            ("dropped".into(), "image/webp".into(), None),
            (
                "mira.png".into(),
                "image/png".into(),
                Some("character".into())
            ),
        ]
    );
    assert_eq!(
        handed.attachments[1].content,
        AttachmentContent::Path("art/mira.png".into())
    );
    // The shot links to her: her sheet is a reference for it.
    assert_eq!(
        handed.attachments[1].caption.as_deref(),
        Some("character/mira: its sheet")
    );
    assert_eq!(
        handed.attachments[0].content,
        AttachmentContent::Bytes(b"drop".to_vec())
    );
    let (name, text) = handed.context.clone().unwrap();
    assert_eq!(name, ITEMS);
    assert_eq!(
        text,
        "- shot/opening; fields {\"title\":\"The opening\"}; characters -> character/mira; \
         location -> location/dock\n  - through location: location/dock, which has no record\n\
         - attachment/drop; its content is .polywright/local/blobs/dropped (image/webp)\n\
         \x20 - through conversation: none linked\n\
         - character/mira; its sheet is art/mira.png (image/png)\n\
         - shot/gone, which has no record"
    );
    // An item it links to that it was not named is described, one hop out.
    let linked = unit
        .service
        .hand_items(
            &handing("coder", &["shot/opening"], None),
            &artist_graph(),
            &unit.rig.project.root,
        )
        .unwrap();
    assert!(linked.context.unwrap().1.contains(
        "\n  - through characters: character/mira; its sheet is art/mira.png (image/png)\n"
    ));
    assert_eq!(linked.attachments.len(), 1);
    // No agent but a hooked-up one has its run's files planned.
    assert_eq!(handed.landing(), None);
}

#[test]
fn an_item_s_empty_links_are_said_in_its_items_context() {
    let unit = rig().unit();
    let mut closing = item("shot/closing");
    closing.refs = vec![link("characters", "character/mira")];
    unit.rig.store.inner.save_item(&closing).unwrap();
    let args = handing("coder", &["shot/closing"], None);
    let handed = unit
        .service
        .hand_items(&args, &artist_graph(), &unit.rig.project.root)
        .unwrap();
    assert_eq!(
        handed.context.unwrap().1,
        "- shot/closing; characters -> character/mira\n  - through characters: \
         character/mira; its sheet is art/mira.png (image/png)\n  - through location: none \
         linked"
    );
}

#[test]
fn at_most_so_many_files_go_and_missing_ones_stay_behind() {
    let rig = rig();
    let root = rig.project.root.clone();
    let mut crowded = item("shot/crowded");
    for n in 0..=MAX_ATTACHED {
        let path = format!("art/b{n}.png");
        std::fs::write(root.join(&path), b"b").unwrap();
        crowded.parts.push(part("boards", &path, "image/png", b"b"));
    }
    crowded
        .parts
        .push(part("frame", "art/gone.png", "image/png", b"x"));
    // A kept-local file that can't be read is left out too.
    std::fs::create_dir_all(root.join(".polywright/local/blobs/dir")).unwrap();
    crowded.parts.push(part(
        "boards",
        ".polywright/local/blobs/dir",
        "image/png",
        b"x",
    ));
    rig.store.inner.save_item(&crowded).unwrap();
    let unit = rig.unit();
    let handed = unit
        .service
        .hand_items(
            &handing("coder", &["shot/crowded"], None),
            &json!({}),
            &unit.rig.project.root,
        )
        .unwrap();
    assert_eq!(handed.attachments.len(), MAX_ATTACHED);
    let text = handed.context.unwrap().1;
    // What doesn't fit in the task's copy is there to browse; what is kept
    // on this machine alone can't be, and is said so.
    assert!(
        text.ends_with(
            "Not attached, to read with your tools when the task needs them (at most 16 files \
             and 8 MB go with one task): art/b16.png\nNot attached, and not in this task's \
             copy of the project (kept on this machine alone, or left out by the project's \
             ignore files), so they can't be read: .polywright/local/blobs/dir"
        ),
        "{text}"
    );
}

#[test]
fn the_named_items_files_go_before_the_ones_they_link_to() {
    let rig = rig();
    let root = rig.project.root.clone();
    let mut shot = item("shot/linked");
    for n in 0..MAX_ATTACHED {
        let path = format!("art/s{n}.png");
        std::fs::write(root.join(&path), b"s").unwrap();
        shot.parts.push(part("boards", &path, "image/png", b"s"));
    }
    shot.refs.push(polywright_core::item::ItemRef {
        name: "characters".to_string(),
        kind: kind("character"),
        id: polywright_core::ItemId("mira".to_string()),
    });
    rig.store.inner.save_item(&shot).unwrap();
    let unit = rig.unit();
    // Mira's sheet is linked, and comes first in the list of what the shot
    // links to, but the shot's own files fill the attachments.
    let handed = unit
        .service
        .hand_items(
            &handing("coder", &["shot/linked"], None),
            &json!({}),
            &unit.rig.project.root,
        )
        .unwrap();
    assert_eq!(handed.attachments.len(), MAX_ATTACHED);
    assert!(
        handed
            .attachments
            .iter()
            .all(|file| file.name != "mira.png")
    );
    let text = handed.context.unwrap().1;
    assert!(text.ends_with("go with one task): art/mira.png"), "{text}");
    // Named themselves, Mira's files go too.
    let named = unit
        .service
        .hand_items(
            &handing("coder", &["character/mira", "shot/linked"], None),
            &json!({}),
            &unit.rig.project.root,
        )
        .unwrap();
    assert_eq!(named.attachments[0].name, "mira.png");
}

#[test]
fn files_the_task_s_copy_lacks_are_never_listed_to_browse_and_long_lists_are_cut() {
    let rig = rig();
    let root = rig.project.root.clone();
    let mut many = item("shot/many");
    let count = MAX_ATTACHED + MAX_LISTED + 3;
    for n in 0..count {
        let path = format!("art/m{n}.png");
        std::fs::write(root.join(&path), b"m").unwrap();
        many.parts.push(part("boards", &path, "image/png", b"m"));
    }
    rig.store.inner.save_item(&many).unwrap();
    let unit = rig.unit();
    let args = handing("coder", &["shot/many"], None);
    let browsed = unit
        .service
        .hand_items(&args, &json!({}), &unit.rig.project.root)
        .unwrap()
        .context
        .unwrap()
        .1;
    assert!(browsed.contains("art/m65.png, and 3 more"), "{browsed}");
    let line = browsed.lines().last().unwrap();
    assert!(!line.contains("art/m66.png"), "{line}");
    // A copy without them (the project ignores them): they can't be read.
    let empty = tempfile::tempdir().unwrap();
    let ignored = unit
        .service
        .hand_items(&args, &json!({}), empty.path())
        .unwrap()
        .context
        .unwrap()
        .1;
    assert!(!ignored.contains("to read with your tools"), "{ignored}");
    assert!(
        ignored.contains("so they can't be read: art/m16.png, art/m17.png"),
        "{ignored}"
    );
}

#[test]
fn files_past_the_byte_budget_are_listed_to_browse() {
    let rig = rig();
    let root = rig.project.root.clone();
    let mut big = item("shot/big");
    // A kept-local file that fits but can't be read is left out.
    std::fs::create_dir_all(root.join(".polywright/local/blobs/dir")).unwrap();
    big.parts.push(part(
        "boards",
        ".polywright/local/blobs/dir",
        "image/png",
        b"x",
    ));
    let half = vec![b'x'; (MAX_ATTACHED_BYTES / 2) as usize];
    for name in ["art/a.png", "art/b.png", "art/c.png"] {
        std::fs::write(root.join(name), &half).unwrap();
        big.parts.push(part("boards", name, "image/png", &half));
    }
    rig.store.inner.save_item(&big).unwrap();
    let unit = rig.unit();
    let handed = unit
        .service
        .hand_items(
            &handing("coder", &["shot/big"], None),
            &json!({}),
            &unit.rig.project.root,
        )
        .unwrap();
    // Two halves fill the budget; the third is the agent's to read.
    assert_eq!(handed.attachments.len(), 2);
    let text = handed.context.unwrap().1;
    assert!(text.ends_with("go with one task): art/c.png"), "{text}");
    assert!(!text.contains("kept on this machine"), "{text}");
}

#[test]
fn items_that_cannot_be_handed_say_why() {
    let rig = rig();
    rig.store
        .inner
        .save_specialist(&{
            let mut plain = artist();
            plain.id = "plain".to_string();
            plain.produces.clear();
            plain
        })
        .unwrap();
    rig.store.inner.save_item(&item("shot/second")).unwrap();
    let unit = rig.unit();
    let problem = |items: &[&str], target: Option<&str>, specialist: &str| {
        unit.service
            .items_problem(&handing(specialist, items, target))
    };
    // Several items of a kind it makes need one named to fill; a name, one
    // item, or items of kinds it doesn't make are fine.
    let both = ["shot/opening", "shot/second", "character/mira"];
    assert_eq!(
        problem(&both, None, "storyboard-artist"),
        Some(
            "A task of the storyboard-artist specialist fills one item, and this one hands \
             it 2 it makes (shot/opening, shot/second) with no target. Name the ones to fill \
             in targets, and one task starts for each; the others can stay in items for it \
             to look at."
                .to_string()
        )
    );
    assert_eq!(
        problem(&both, Some("shot/second"), "storyboard-artist"),
        None
    );
    assert_eq!(problem(&both[1..], None, "storyboard-artist"), None);
    assert_eq!(problem(&both, None, "plain"), None);
    assert_eq!(
        problem(&["shot/opening"], Some("shot/new"), "storyboard-artist"),
        None
    );
    assert!(
        problem(&["shot"], None, "coder")
            .unwrap()
            .contains("kind/id")
    );
    assert_eq!(
        problem(&["shot/nope"], None, "coder"),
        Some("There is no item shot/nope in this project.".to_string())
    );
    assert!(
        problem(&[], Some("bad"), "coder")
            .unwrap()
            .contains("kind/id")
    );
    assert_eq!(
        problem(&[], Some("character/mira"), "storyboard-artist"),
        Some(
            "The storyboard-artist specialist doesn't make character items, so its output \
             can't fill character/mira. Leave target out, or dispatch a specialist that \
             produces them."
                .to_string()
        )
    );
    assert!(problem(&[], Some("shot/x"), "plain").is_some());
    assert!(problem(&[], Some("shot/x"), "coder").is_some());
    unit.rig.store.fail.set("load_item");
    let failed = problem(&["shot/opening"], None, "coder").unwrap();
    assert!(
        failed.starts_with("PolyWright couldn't read the item shot/opening"),
        "{failed}"
    );
    let args = handing("coder", &["shot/opening"], None);
    let text = unit
        .service
        .hand_items(&args, &json!({}), &unit.rig.project.root)
        .unwrap()
        .context
        .unwrap()
        .1;
    assert!(
        text.starts_with("- shot/opening: PolyWright couldn't read the item"),
        "{text}"
    );
    unit.rig.store.fail.clear("load_item");
    let bad = handing("coder", &["nope"], None);
    assert!(
        unit.service
            .hand_items(&bad, &json!({}), &unit.rig.project.root)
            .is_err()
    );
    let bad_item = handing("storyboard-artist", &["nope"], None);
    assert!(
        unit.service
            .hand_items(&bad_item, &json!({}), &unit.rig.project.root)
            .is_err()
    );
}

#[test]
fn the_kinds_are_the_project_s_with_its_mime_rows_or_why_not() {
    let unit = rig().unit();
    let (catalog, registry) = unit.service.kinds().unwrap();
    assert!(catalog.get("shot").is_some());
    assert!(registry.from_extension("png").is_some());
    let text = unit.service.kinds_text();
    assert!(
        text.starts_with(
            "- character (Character): Someone in the story; slot sheet takes image/*\n\
             - location (Location); slot plate takes image/*\n\
             - shot (Shot); slot frame takes image/*; slot boards takes image/*, many; links \
             characters to character, many; links location to location; files go in \
             art/shots/{id}-{slot}.{ext}\n"
        ),
        "{text}"
    );
    assert!(text.contains("- collection (Collection): A named group of other items, of any kinds.; links members to any kind, many"), "{text}");
    unit.rig.store.fail.set("load_kinds");
    let failed = unit.service.kinds().unwrap_err();
    assert!(
        failed.starts_with("PolyWright couldn't read this project's kinds"),
        "{failed}"
    );
    assert_eq!(unit.service.kinds_text(), failed);
    unit.rig.store.fail.clear("load_kinds");
    unit.rig.store.fail.set("load_mime_rows");
    let failed = unit.service.kinds().unwrap_err();
    assert!(
        failed.starts_with("PolyWright couldn't read this project's mime types"),
        "{failed}"
    );
    unit.rig.store.fail.clear("load_mime_rows");
    let bad: toml::Table = toml::from_str("[png]\nfamily = \"image\"\n").unwrap();
    unit.rig.store.inner.save_mime_rows(&bad).unwrap();
    let failed = unit.service.kinds().unwrap_err();
    assert!(
        failed.starts_with("This project's mime types don't load"),
        "{failed}"
    );
}

#[test]
fn a_project_without_kinds_of_its_own_says_so() {
    let unit = Rig::new(Vec::new()).unit();
    let text = unit.service.kinds_text();
    assert!(
        text.starts_with("This project has no kinds of its own yet.\n- "),
        "{text}"
    );
    assert!(unit.rig.store.exists());
}

#[test]
fn a_file_goes_in_the_region_named_after_its_kind_when_it_takes_it() {
    let png = MimeType::parse("image/png").unwrap();
    let graph = json!({"layout": {"regions": [
        {"name": "character", "accepts": ["image/*"]},
        {"name": "shot", "accepts": ["text/*"]},
        {"name": "location"}
    ]}});
    assert_eq!(
        region_for(&graph, "character", &png),
        Some("character".into())
    );
    assert_eq!(region_for(&graph, "shot", &png), None);
    assert_eq!(
        region_for(&graph, "location", &png),
        Some("location".into())
    );
    assert_eq!(region_for(&graph, "prop", &png), None);
    assert_eq!(region_for(&json!({}), "character", &png), None);
    // A graph's attachments region takes what no kind's region does.
    let general = json!({"layout": {"regions": [
        {"name": "shot", "accepts": ["text/*"]},
        {"name": "attachments", "accepts": ["image/*"]},
    ]}});
    assert_eq!(
        region_for(&general, "shot", &png),
        Some("attachments".into())
    );
    assert_eq!(
        region_for(&general, "prop", &png),
        Some("attachments".into())
    );
    let text = MimeType::parse("text/plain").unwrap();
    assert_eq!(region_for(&general, "prop", &text), None);
    assert_eq!(file_name("a/b/c.png"), "c.png");
    assert_eq!(file_name("c.png"), "c.png");
}

#[test]
fn an_untargeted_dispatch_fills_the_single_handed_item_it_produces() {
    let artist = artist();
    let target = |items: &[&str], target: Option<&str>| {
        plan(&artist, &handing("storyboard-artist", items, target))
            .unwrap()
            .target
            .map(|key| key.to_string())
    };
    // One candidate among the handed items: the output fills it.
    assert_eq!(
        target(&["character/mira", "shot/opening"], None).as_deref(),
        Some("shot/opening")
    );
    // None: a new item. Two: a new item too, never a guess at which to overwrite.
    assert_eq!(target(&["character/mira"], None), None);
    assert_eq!(target(&["shot/a", "shot/b"], None), None);
    // An explicit target wins.
    assert_eq!(
        target(&["shot/a", "shot/b"], Some("shot/b")).as_deref(),
        Some("shot/b")
    );
}

#[test]
fn a_kind_line_says_which_items_a_link_takes() {
    let meeting: KindDef = serde_json::from_value(json!({
        "id": "meeting",
        "name": "Meeting",
        "refs": [{"name": "reviewers", "kind": "person", "many": true,
                  "where": {"role": ["reviewer", "lead"]}}]
    }))
    .unwrap();
    let person: KindDef = serde_json::from_value(json!({
        "id": "person",
        "name": "Person",
        "fields": {"type": "object", "properties": {
            "role": {"type": "string", "enum": ["author", "reviewer", "lead"]}
        }}
    }))
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![person, meeting.clone()]);
    assert!(problems.is_empty(), "{problems:?}");
    let mut text = String::new();
    kind_line(&mut text, &meeting, &catalog);
    assert_eq!(
        text,
        "- meeting (Meeting); links reviewers to person, many whose role is reviewer or lead\n"
    );
}

#[test]
fn a_kind_line_says_which_field_sets_a_spec_value_and_which_kept_field_sets_nothing() {
    // Live run 9: a music kind kept a `length` field beside an audio part
    // of a fixed 60 s, and the Project Agent, asked for a 30 s theme, sent
    // the user to edit the kind by hand. Its line says the item's own
    // `seconds` sets the length, and that `length` sets nothing; the kind
    // kept is not rewritten.
    let song: KindDef = serde_json::from_value(json!({
        "id": "song",
        "name": "Song",
        "fields": {"type": "object", "properties": {
            "length": {"type": "number", "default": 60},
            "title": {"type": "string"}
        }},
        "parts": [{"name": "music", "accepts": ["audio/*"], "contract": "audio@1",
                   "spec": {"seconds": 60}}]
    }))
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![song]);
    assert!(problems.is_empty(), "{problems:?}");
    let kept = catalog.get("song").unwrap();
    assert!(kept.fields.as_ref().unwrap()["properties"]["length"].is_object());
    let mut text = String::new();
    kind_line(&mut text, kept, &catalog);
    assert_eq!(
        text,
        "- song (Song); slot music takes audio/* (audio@1: seconds 60; each item sets seconds by \
         its field `seconds`); its field `length` sets nothing: the music part's spec reads its \
         seconds from `seconds`\n"
    );
}

#[test]
fn a_kind_line_says_a_kept_field_sets_nothing_when_the_spec_gives_no_such_value() {
    // A music part whose spec gives no length: a `length` field sets
    // nothing, and the line says the spec gives no seconds. The kind kept
    // is not rewritten or refused.
    let song: KindDef = serde_json::from_value(json!({
        "id": "song",
        "name": "Song",
        "fields": {"type": "object", "properties": {"length": {"type": "number"}}},
        "parts": [{"name": "music", "accepts": ["audio/*"], "contract": "audio@1",
                   "spec": {"loop": true}}]
    }))
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![song]);
    assert!(problems.is_empty(), "{problems:?}");
    let mut text = String::new();
    kind_line(&mut text, catalog.get("song").unwrap(), &catalog);
    assert_eq!(
        text,
        "- song (Song); slot music takes audio/* (audio@1: loop true; each item sets loop by its \
         field `loop`); its field `length` sets nothing: the music part's spec gives no seconds\n"
    );
}

#[test]
fn a_kind_line_with_a_contract_and_no_spec_names_the_contract_alone() {
    let song: KindDef = serde_json::from_value(json!({
        "id": "song",
        "name": "Song",
        "parts": [{"name": "music", "accepts": ["audio/*"], "contract": "audio@1"}]
    }))
    .unwrap();
    let (catalog, _) = KindCatalog::with_project(vec![song]);
    let mut text = String::new();
    kind_line(&mut text, catalog.get("song").unwrap(), &catalog);
    assert_eq!(text, "- song (Song); slot music takes audio/* (audio@1)\n");
}

#[test]
fn a_plan_names_its_target_s_part_and_count_and_refuses_an_item_it_can_t_read() {
    let agent = artist();
    let mut args = handing("storyboard-artist", &["shot/opening"], Some("shot/opening"));
    args.slot = Some("frame".to_owned());
    args.count = Some(2);
    let planned = plan(&agent, &args).unwrap();
    assert_eq!(
        (planned.slot.as_deref(), planned.count),
        (Some("frame"), Some(2))
    );
    let bad = handing("storyboard-artist", &["nope"], None);
    assert!(plan(&agent, &bad).is_err());
}
