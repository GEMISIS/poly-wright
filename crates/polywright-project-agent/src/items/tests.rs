//! What a dispatch's items hand its task: attachments, the `items` context
//! and the plan its run's files land by.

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
    let handed = unit.service.hand_items(&args, &artist_graph()).unwrap();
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
         - character/mira; its sheet is art/mira.png (image/png)\n\
         - shot/gone, which has no record"
    );
    // An item it links to that it was not named is described, one hop out.
    let linked = unit
        .service
        .hand_items(&handing("coder", &["shot/opening"], None), &artist_graph())
        .unwrap();
    assert!(linked.context.unwrap().1.contains(
        "\n  - through characters: character/mira; its sheet is art/mira.png (image/png)\n"
    ));
    assert_eq!(linked.attachments.len(), 1);
    let plan = handed.plan.clone().unwrap();
    assert_eq!(plan.agent, "storyboard-artist");
    assert_eq!(plan.target, Some(key("shot/opening")));
    assert_eq!(plan.from.len(), 4);
    assert_eq!(plan.prompt, "Draw the opening shot's frame");
    assert_eq!(handed.landing().unwrap().items, Some(plan));
}

#[test]
fn a_dispatch_without_items_hands_only_its_plan() {
    let unit = rig().unit();
    let handed = unit
        .service
        .hand_items(&handing("storyboard-artist", &[], None), &json!({}))
        .unwrap();
    assert_eq!((handed.attachments.len(), handed.context), (0, None));
    assert_eq!(handed.guide, None, "no picture rules to draw by");
    assert_eq!(handed.plan.unwrap().target, None);
    let coder = unit
        .service
        .hand_items(&handing("coder", &[], None), &json!({}))
        .unwrap();
    assert_eq!(coder.plan, None);
    assert_eq!(coder.landing(), None);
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
        .hand_items(&handing("coder", &["shot/crowded"], None), &json!({}))
        .unwrap();
    assert_eq!(handed.attachments.len(), MAX_ATTACHED);
    let text = handed.context.unwrap().1;
    // What doesn't fit in the project is there to browse; what is kept on
    // this machine alone can't be, and is counted.
    assert!(
        text.ends_with(
            "Not attached, to read with your tools when the task needs them (at most 16 files \
             and 8 MB go with one task): art/b16.png\n1 more of their files, kept on this \
             machine alone, did not fit and were not attached."
        ),
        "{text}"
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
        .hand_items(&handing("coder", &["shot/big"], None), &json!({}))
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
    let unit = rig.unit();
    let problem = |items: &[&str], target: Option<&str>, specialist: &str| {
        unit.service
            .items_problem(&handing(specialist, items, target))
    };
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
        .hand_items(&args, &json!({}))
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
    assert!(unit.service.hand_items(&bad, &json!({})).is_err());
    let bad_target = handing("storyboard-artist", &[], Some("nope"));
    assert!(unit.service.hand_items(&bad_target, &json!({})).is_err());
    let bad_item = handing("storyboard-artist", &["nope"], None);
    assert!(unit.service.hand_items(&bad_item, &json!({})).is_err());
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
fn an_agent_that_makes_pictures_with_rules_is_told_how_to_draw_them() {
    let rig = rig();
    rig.store
        .inner
        .save_kind(
            &toml::from_str(
                "id = \"sprite\"\nname = \"Sprite\"\n[[parts]]\nname = \"frame\"\n\
                 accepts = [\"image/*\"]\n\
                 image = { size = \"64x64\", alpha = true, pixel_art = true }\n\
                 [[parts]]\nname = \"sheet\"\naccepts = [\"image/*\"]\n",
            )
            .unwrap(),
        )
        .unwrap();
    let mut spriter = artist();
    spriter.id = "spriter".to_string();
    spriter.produces = vec![KindRef {
        kind: kind("sprite"),
        slot: None,
    }];
    rig.store.inner.save_specialist(&spriter).unwrap();
    let unit = rig.unit();
    let handed = unit
        .service
        .hand_items(&handing("spriter", &[], None), &json!({}))
        .unwrap();
    let (name, text) = handed.guide.unwrap();
    assert_eq!(name, "drawing");
    assert!(
        text.starts_with(
            "- sprite's frame is kept as a picture of 64x64 pixels, pixel art, transparent \
             background.\nDraw each picture as one subject"
        ),
        "{text}"
    );
    // Asked for a cast, an image model drew six sprites in one 32x32 picture.
    assert!(
        text.contains("Never a sheet, grid or set of several in one picture"),
        "{text}"
    );
    let kinds = unit.service.kinds_text();
    assert!(
        kinds.contains(
            "slot frame takes image/* (kept as 64x64 pixels, pixel art, transparent \
             background); slot sheet takes image/*\n"
        ),
        "{kinds}"
    );
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(unit.service.drawing_guide(&spriter.produces), None);
}
