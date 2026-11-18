//! Staging what the user attaches, sending it as attachment items, and
//! keeping one as part of the project.

use polywright_context::testing::Seed;
use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use panel_spec::path::ProjectPath;
use polywright_backend::TurnItem;
use polywright_backend::tools::{ASK_USER, KEEP_ATTACHMENT};
use polywright_core::Command;
use polywright_core::conversation::{MessageContent, Role};
use polywright_core::store::{ItemStore, blob_path};

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn png(width: u32, height: u32) -> Vec<u8> {
    let picture = RgbaImage::from_pixel(width, height, Rgba([10, 20, 30, 255]));
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// What the service answered to staging `source` as `id`: the staged
/// attachment, and the picture when it sent one.
fn staged(
    unit: &Unit,
    source: AttachmentSource,
) -> (Result<StagedAttachment, String>, Option<PictureLoad>) {
    unit.service.stage_attachment(7, source);
    let events = unit.events();
    let mut picture = None;
    let mut attachment = None;
    for event in events {
        match event {
            Event::AttachmentPicture { picture: p, .. } => picture = Some(p),
            Event::AttachmentStaged { id, attachment: a } => {
                assert_eq!(id, 7);
                attachment = Some(a);
            }
            _ => {}
        }
    }
    (attachment.expect("an answer"), picture)
}

fn file(unit: &Unit, name: &str, bytes: &[u8]) -> PathBuf {
    let path = unit.rig.project.root.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_dropped_picture_is_kept_in_the_blob_cache_and_decoded() {
    let unit = Rig::new(Vec::new()).unit();
    let bytes = png(3, 2);
    let path = file(&unit, "cat.png", &bytes);
    let (attachment, picture) = staged(&unit, AttachmentSource::File(path));
    let attachment = attachment.unwrap();
    assert_eq!(attachment.name, "cat.png");
    assert_eq!(attachment.blob.mime_type.as_str(), "image/png");
    assert_eq!(attachment.blob.dims(), Some((3, 2)));
    assert_eq!(
        Some(attachment.path.clone()),
        blob_path(&attachment.blob.sha256)
    );
    let kept = unit
        .service
        .store
        .load_blob(&attachment.blob.sha256)
        .unwrap();
    assert_eq!(kept, Some(bytes));
    let Some(PictureLoad::Ready(picture)) = picture else {
        panic!("a picture");
    };
    assert_eq!((picture.width, picture.height), (3, 2));
}

#[test]
fn a_pasted_picture_is_kept_as_a_png() {
    let unit = Rig::new(Vec::new()).unit();
    let source = AttachmentSource::Pixels {
        width: 2,
        height: 1,
        rgba: Arc::from(&[255u8; 8][..]),
    };
    let (attachment, picture) = staged(&unit, source);
    let attachment = attachment.unwrap();
    assert_eq!(attachment.name, PASTED);
    assert_eq!(attachment.blob.mime_type.as_str(), "image/png");
    assert!(matches!(picture, Some(PictureLoad::Ready(_))));
    let short = AttachmentSource::Pixels {
        width: 2,
        height: 2,
        rgba: Arc::from(&[0u8; 3][..]),
    };
    let (refused, _) = staged(&unit, short);
    assert!(refused.unwrap_err().contains("don't fill it"));
}

#[test]
fn other_files_are_kept_by_their_type_with_no_picture() {
    let unit = Rig::new(Vec::new()).unit();
    let rows: toml::Table =
        toml::from_str("[\"image/x-sketch\"]\nextensions = [\"sketch\"]").unwrap();
    unit.service.store.save_mime_rows(&rows).unwrap();
    let sketch = AttachmentSource::Bytes {
        name: "hero.sketch".to_string(),
        bytes: Arc::from(&[0xffu8, 0xfe, 0x00][..]),
    };
    let (attachment, picture) = staged(&unit, sketch);
    assert_eq!(
        attachment.unwrap().blob.mime_type.as_str(),
        "image/x-sketch"
    );
    assert_eq!(picture, None, "a picture PolyWright doesn't decode");
    // The project's kinds can't be read: Leviath's own types still name it.
    unit.rig.store.fail.set("load_kinds");
    let notes = AttachmentSource::Bytes {
        name: "notes.md".to_string(),
        bytes: Arc::from(&b"# Notes"[..]),
    };
    let (attachment, picture) = staged(&unit, notes);
    assert_eq!(attachment.unwrap().blob.mime_type.as_str(), "text/markdown");
    assert_eq!(picture, None);
}

#[test]
fn what_cant_be_read_or_kept_says_why() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    let (missing, _) = staged(&unit, AttachmentSource::File(root.join("gone.png")));
    assert!(missing.unwrap_err().contains("couldn't read gone.png"));
    let (folder, _) = staged(&unit, AttachmentSource::File(root.join("src")));
    assert!(folder.unwrap_err().contains("couldn't read src"));
    let (nameless, _) = staged(&unit, AttachmentSource::File(PathBuf::from("/")));
    assert!(nameless.unwrap_err().contains("couldn't read /"));
    let huge = std::fs::File::create(root.join("huge.bin")).unwrap();
    huge.set_len(MAX_ATTACHMENT_BYTES + 1).unwrap();
    let (large, _) = staged(&unit, AttachmentSource::File(root.join("huge.bin")));
    assert!(
        large
            .unwrap_err()
            .contains("huge.bin is more than the 200 MB")
    );
    let big = vec![0u8; MAX_ATTACHMENT_BYTES as usize + 1];
    let bytes = AttachmentSource::Bytes {
        name: "big.bin".to_string(),
        bytes: Arc::from(big),
    };
    let (large, _) = staged(&unit, bytes);
    assert!(large.unwrap_err().contains("big.bin is more than"));
    unit.rig.store.fail.set("put_blob");
    let small = AttachmentSource::Bytes {
        name: "a.txt".to_string(),
        bytes: Arc::from(&b"a"[..]),
    };
    assert_eq!(staged(&unit, small).0, Err(NO_STATE.to_string()));
}

fn picture_of(unit: &Unit, sha256: &str, path: &str) -> PictureLoad {
    unit.service
        .load_attachment_picture(sha256.to_string(), path.to_string());
    unit.events()
        .into_iter()
        .find_map(|event| match event {
            Event::AttachmentPicture { sha256: s, picture } if s == sha256 => Some(picture),
            _ => None,
        })
        .unwrap()
}

#[test]
fn an_attachments_picture_comes_from_the_cache_or_the_file_that_holds_it() {
    let unit = Rig::new(Vec::new()).unit();
    let bytes = png(4, 4);
    let sha = sha256_hex(&bytes);
    file(&unit, "shot.png", &bytes);
    assert!(matches!(
        picture_of(&unit, &sha, "shot.png"),
        PictureLoad::Ready(_)
    ));
    file(&unit, "shot.png", b"changed");
    assert_eq!(picture_of(&unit, &sha, "shot.png"), PictureLoad::Missing);
    assert_eq!(picture_of(&unit, &sha, "nowhere.png"), PictureLoad::Missing);
    assert!(matches!(
        picture_of(&unit, &sha, "../outside.png"),
        PictureLoad::Failed(_)
    ));
    unit.service.store.put_blob(&sha, &bytes).unwrap();
    assert!(matches!(
        picture_of(&unit, &sha, "nowhere.png"),
        PictureLoad::Ready(_)
    ));
    let text = b"not a picture";
    let text_sha = sha256_hex(text);
    unit.service.store.put_blob(&text_sha, text).unwrap();
    assert!(matches!(
        picture_of(&unit, &text_sha, "notes.png"),
        PictureLoad::Failed(_)
    ));
}

fn staged_png(unit: &Unit) -> StagedAttachment {
    let path = file(unit, "mira.png", &png(2, 2));
    staged(unit, AttachmentSource::File(path)).0.unwrap()
}

#[test]
fn a_message_with_attachments_names_them_as_items_and_sends_them_by_reference() {
    let mut h = Rig::new(vec![reply("A cat.")]).start();
    let conversation = h.open();
    let bytes = png(2, 2);
    std::fs::write(h.rig.project.root.join("cat.png"), &bytes).unwrap();
    h.send(Command::StageAttachment {
        id: 1,
        source: AttachmentSource::File(h.rig.project.root.join("cat.png")),
    });
    let Event::AttachmentStaged { attachment, .. } =
        h.next("staged", &|e| matches!(e, Event::AttachmentStaged { .. }))
    else {
        unreachable!()
    };
    let staged = attachment.unwrap();
    h.send(Command::LoadAttachmentPicture {
        sha256: staged.blob.sha256.clone(),
        path: staged.path.to_string(),
    });
    h.next("the picture", &|e| {
        matches!(
            e,
            Event::AttachmentPicture {
                picture: PictureLoad::Ready(_),
                ..
            }
        )
    });
    h.send(Command::SendMessage {
        conversation: conversation.clone(),
        text: "What is this?".to_string(),
        panel: None,
        attachments: vec![staged.clone()],
    });
    let message = h.message(
        "the user's message",
        &|c| matches!(c, MessageContent::Text { text } if text == "What is this?"),
    );
    assert_eq!(message.role, Role::User);
    let [attached] = message.attachments.as_slice() else {
        panic!("one attachment");
    };
    assert_eq!(attached.blob, staged.blob);
    h.turn_finished();
    let request = &h.requests(1)[0];
    assert_eq!(
        last_item(request),
        TurnItem::User {
            text: "What is this?".to_string(),
            parts: vec![attached.part()],
        }
    );
    let key = ItemKey {
        kind: attachment_kind(),
        id: attached.item.clone(),
    };
    let item = h.rig.store.inner.load_item(&key).unwrap().unwrap();
    assert_eq!(item.parts[0].slot, CONTENT);
    assert_eq!(item.refs[0].id.0, conversation.0);
    assert_eq!(item.fields["name"], "cat.png");
    let (catalog, _) = KindCatalog::with_project(Vec::new());
    assert!(
        item.problems(&catalog).is_empty(),
        "{:?}",
        item.problems(&catalog)
    );
}

#[test]
fn attachments_that_cant_be_kept_refuse_the_message() {
    let unit = Rig::new(Vec::new()).unit();
    let staged = staged_png(&unit);
    unit.rig.store.fail.set("save_item");
    let refused = unit
        .service
        .attachment_items(&ConversationId("conv".to_string()), vec![staged]);
    assert!(
        refused
            .unwrap_err()
            .starts_with("PolyWright couldn't keep mira.png")
    );
    let mut h = Rig::new(Vec::new()).start();
    let conversation = h.open();
    h.rig.store.fail.set("save_item");
    let blob = part("content", "x.png", "image/png", b"x").blob;
    h.send(Command::SendMessage {
        conversation,
        text: "this".to_string(),
        panel: None,
        attachments: vec![StagedAttachment {
            name: "x.png".to_string(),
            path: blob_path(&blob.sha256).unwrap(),
            blob,
        }],
    });
    h.next(
        "the refusal",
        &|e| matches!(e, Event::Refused { message, .. } if message.contains("couldn't keep x.png")),
    );
}

fn attached_message(
    conversation: &ConversationId,
    text: &str,
    panel: Option<&str>,
    staged: &StagedAttachment,
) -> Command {
    Command::SendMessage {
        conversation: conversation.clone(),
        text: text.to_string(),
        panel: panel.map(str::to_string),
        attachments: vec![staged.clone()],
    }
}

fn some_attachment() -> StagedAttachment {
    let blob = part("content", "x.png", "image/png", b"x").blob;
    StagedAttachment {
        name: "x.png".to_string(),
        path: blob_path(&blob.sha256).unwrap(),
        blob,
    }
}

#[test]
fn what_is_attached_while_a_question_waits_still_reaches_the_model() {
    let mut h = Rig::new(vec![
        calls(vec![call("q", ASK_USER, ask_args("Which colour?"))]),
        reply("Like that one."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Make it pretty");
    h.question();
    h.turn_finished();
    let staged = some_attachment();
    h.send(attached_message(&conversation, "like this", None, &staged));
    h.turn_finished();
    let second = &h.requests(2)[1];
    let TurnItem::User { text, parts } = last_item(second) else {
        panic!("the attachment");
    };
    assert_eq!(text, crate::turn::ATTACHED_WITH_IT);
    assert_eq!(parts[0].blob(), Some(&staged.blob));
}

#[test]
fn what_is_attached_from_another_panel_goes_with_its_own_message() {
    let mut h = Rig::new(vec![
        calls(vec![call("q", ASK_USER, ask_args("Live or mock?"))]),
        reply("Adding it."),
    ])
    .start();
    let conversation = h.open();
    h.say_from(&conversation, "Redo the preview", "app-preview");
    h.question();
    h.turn_finished();
    let staged = some_attachment();
    h.send(attached_message(
        &conversation,
        "use this",
        Some("build"),
        &staged,
    ));
    h.turn_finished();
    let TurnItem::User { text, parts } = last_item(&h.requests(2)[1]) else {
        panic!("the message");
    };
    assert_eq!(text, "[from panel build] use this");
    assert_eq!(parts.len(), 1);
}

fn keeping(attachment: &str, kind: &str, item: &str, slot: Option<&str>) -> KeepAttachmentArgs {
    KeepAttachmentArgs {
        attachment: attachment.to_string(),
        kind: kind.to_string(),
        item: item.to_string(),
        slot: slot.map(str::to_string),
    }
}

fn story() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.unit()
}

#[test]
fn an_attachment_is_kept_where_its_kind_keeps_files_with_where_it_came_from() {
    let unit = story();
    let said = unit
        .service
        .keep_attachment(&keeping("drop", "shot", "storm", None))
        .unwrap();
    assert_eq!(
        said,
        "Kept attachment/drop as shot/storm's frame: art/shots/storm-frame.webp. Its record \
         says it came from attachment/drop."
    );
    let root = &unit.rig.project.root;
    assert_eq!(
        std::fs::read(root.join("art/shots/storm-frame.webp")).unwrap(),
        b"drop"
    );
    let storm = unit
        .service
        .store
        .load_item(&key("shot/storm"))
        .unwrap()
        .unwrap();
    assert_eq!(storm.parts[0].path.as_str(), "art/shots/storm-frame.webp");
    assert_eq!(storm.provenance.unwrap().from, vec![key("attachment/drop")]);
    assert!(storm.created.is_some() && storm.updated.is_some());
    // Kept again into the same one-file part, it replaces its own file.
    unit.service
        .keep_attachment(&keeping("attachment/drop", "shot", "storm", Some("frame")))
        .unwrap();
    let again = unit
        .service
        .store
        .load_item(&key("shot/storm"))
        .unwrap()
        .unwrap();
    assert_eq!(again.parts.len(), 1);
    assert_eq!(again.provenance.unwrap().from.len(), 1);
}

#[test]
fn keeping_an_attachment_as_a_new_item_names_the_choice_fields_it_has_no_value_for() {
    let unit = story();
    let kind: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "take"
name = "Take"
fields = { type = "object", properties = { mood = { type = "string", enum = ["calm", "tense"] } } }
[[parts]]
name = "frame"
accepts = ["*/*"]
[layout]
folder = "takes"
"#,
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&kind).unwrap();
    let said = unit
        .service
        .keep_attachment(&keeping("drop", "take", "one", None))
        .unwrap();
    assert!(
        said.ends_with(
            "\nLeft empty: mood (calm or tense). Set any the request already answers with \
             save_item."
        ),
        "{said}"
    );
    // Added to an item that exists, it says nothing new.
    let said = unit
        .service
        .keep_attachment(&keeping("drop", "take", "one", None))
        .unwrap();
    assert!(!said.contains("Left empty"), "{said}");
    // A kind with no such field says nothing either.
    let said = unit
        .service
        .keep_attachment(&keeping("drop", "shot", "storm", None))
        .unwrap();
    assert!(!said.contains("Left empty"), "{said}");
}

/// Save an attachment item `id` called `name` whose file holds `bytes` of
/// type `mime`.
fn attachment(unit: &Unit, id: &str, name: Option<&str>, mime: &str, bytes: &[u8]) {
    let blob = part("content", "x", mime, bytes).blob;
    let path = unit.service.store.put_blob(&blob.sha256, bytes).unwrap();
    let mut record = ItemRecord::new(attachment_kind(), ItemId(id.to_string()));
    if let Some(name) = name {
        record.fields.insert("name".into(), json!(name));
    }
    record.parts.push(PartRef {
        slot: CONTENT.to_string(),
        path,
        blob,
    });
    unit.service.store.save_item(&record).unwrap();
}

#[test]
fn a_part_that_holds_many_takes_another_file_and_never_overwrites_someone_elses() {
    let unit = story();
    attachment(&unit, "sketch", Some("Sketch.PNG"), "image/png", b"sketch");
    let said = unit
        .service
        .keep_attachment(&keeping("sketch", "shot", "opening", Some("boards")))
        .unwrap();
    assert!(said.contains("art/shots/opening-boards.png"), "{said}");
    // The second file of the slot has a name of its own, though the
    // layout numbers nothing; someone else's file there is never
    // overwritten.
    let foreign = unit.rig.project.root.join("art/shots/opening-boards-2.png");
    std::fs::write(&foreign, b"someone else's").unwrap();
    attachment(&unit, "other", Some("Other.png"), "image/png", b"other");
    let keep_other = || {
        unit.service
            .keep_attachment(&keeping("other", "shot", "opening", Some("boards")))
    };
    assert_eq!(
        keep_other(),
        Err(
            "art/shots/opening-boards-2.png is already there with other content; keep it \
             under another item id."
                .to_string()
        )
    );
    let parts = || {
        let opening = unit.service.store.load_item(&key("shot/opening"));
        opening.unwrap().unwrap().parts.len()
    };
    assert_eq!(parts(), 1, "nothing changed");
    std::fs::remove_file(&foreign).unwrap();
    let said = keep_other().unwrap();
    assert!(said.contains("art/shots/opening-boards-2.png"), "{said}");
    assert_eq!(parts(), 2);
}

#[test]
fn an_extension_comes_from_the_name_or_else_the_type() {
    let record = |name: Option<&str>| {
        let mut record = item("attachment/a");
        if let Some(name) = name {
            record.fields.insert("name".into(), json!(name));
        }
        record
    };
    let json_part = part("content", "x", "application/vnd.pipeui+json", b"{}");
    assert_eq!(extension(&record(None), &json_part), "json");
    assert_eq!(extension(&record(Some("Board.JSON")), &json_part), "json");
    assert_eq!(extension(&record(Some("board")), &json_part), "json");
    let png_part = part("content", "x", "image/png", b"x");
    assert_eq!(extension(&record(None), &png_part), "png");
    assert_eq!(extension(&record(Some("odd.p-n g")), &png_part), "png");
    assert_eq!(extension(&record(Some("odd.\u{e9}")), &png_part), "bin");
}

#[test]
fn what_cant_be_kept_says_why_and_writes_nothing() {
    let unit = story();
    let keep = |args: KeepAttachmentArgs| unit.service.keep_attachment(&args).unwrap_err();
    assert!(keep(keeping("shot/opening", "shot", "x", None)).contains("isn't an attachment"));
    assert!(keep(keeping("Not An Id", "shot", "x", None)).contains("doesn't name an item"));
    assert!(keep(keeping("a/b/c", "shot", "x", None)).contains("doesn't name an item"));
    assert_eq!(
        keep(keeping("nope", "shot", "x", None)),
        "There is no attachment attachment/nope in this project."
    );
    let mut empty = ItemRecord::new(attachment_kind(), ItemId("empty".to_string()));
    empty.fields.insert("name".into(), json!("e"));
    unit.service.store.save_item(&empty).unwrap();
    assert_eq!(
        keep(keeping("empty", "shot", "x", None)),
        "The attachment attachment/empty has no file."
    );
    assert!(keep(keeping("drop", "Shot", "x", None)).contains("doesn't name an item"));
    assert_eq!(
        keep(keeping("drop", "prop", "x", None)),
        "There is no kind \"prop\"; the kinds context lists them."
    );
    assert!(keep(keeping("drop", "character", "mira", None)).contains("doesn't say where"));
    assert_eq!(
        keep(keeping("drop", "shot", "x", Some("poster"))),
        "A shot has no part \"poster\"."
    );
    let mut odd = item("shot/odd");
    odd.fields.insert("title".into(), json!(5));
    unit.service.store.save_item(&odd).unwrap();
    assert!(keep(keeping("drop", "shot", "odd", None)).starts_with("shot/odd wouldn't fit"));
    attachment(&unit, "lost", Some("lost.png"), "image/png", b"lost");
    let lost = part("content", "x", "image/png", b"lost").blob.sha256;
    std::fs::remove_file(
        unit.rig
            .project
            .root
            .join(blob_path(&lost).unwrap().as_str()),
    )
    .ok();
    unit.rig.store.fail.set("load_blob");
    assert!(keep(keeping("lost", "shot", "lost", None)).contains("are gone"));
    unit.rig.store.fail.clear("load_blob");
    let root = &unit.rig.project.root;
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/shots"), b"a file where a folder goes").unwrap();
    assert!(keep(keeping("drop", "shot", "blocked", None)).contains("couldn't make"));
    std::fs::remove_file(root.join("art/shots")).unwrap();
    std::fs::create_dir_all(root.join("art/shots/dir-frame.webp")).unwrap();
    std::fs::write(root.join("art/shots/dir-frame.webp/x"), b"x").unwrap();
    assert!(keep(keeping("drop", "shot", "dir", None)).contains("couldn't write"));
    unit.rig.store.fail.set("save_item");
    assert!(keep(keeping("drop", "shot", "saved", None)).contains("couldn't save shot/saved"));
    unit.rig.store.fail.clear("save_item");
    unit.rig.store.fail.set("load_kinds");
    assert!(
        keep(keeping("drop", "shot", "x", None)).contains("couldn't read this project's kinds")
    );
    assert!(
        unit.service
            .store
            .load_item(&key("shot/x"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_slot_is_never_refused_a_file_for_its_type() {
    let unit = story();
    attachment(&unit, "notes", Some("notes.txt"), "text/plain", b"hi");
    // A kind with no slot at all keeps nothing.
    let bare: polywright_core::kind::KindDef =
        toml::from_str("id = \"bare\"\nname = \"Bare\"\n[layout]\nfolder = \"bare\"\n").unwrap();
    unit.rig.store.inner.save_kind(&bare).unwrap();
    let nothing = unit
        .service
        .keep_attachment(&keeping("notes", "bare", "b", None))
        .unwrap_err();
    assert_eq!(
        nothing,
        "A bare keeps no files, so nothing can be kept as one."
    );
    let keep = |args: KeepAttachmentArgs| unit.service.keep_attachment(&args).unwrap();
    assert!(keep(keeping("notes", "shot", "note-a", None)).contains("shot/note-a's frame"));
    assert!(
        keep(keeping("notes", "shot", "note-b", Some("frame"))).contains("shot/note-b's frame")
    );
    let said = unit
        .service
        .store
        .load_item(&ItemKey::parse("shot/note-b").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(said.parts[0].blob.mime_type.as_str(), "text/plain");
}

#[test]
fn a_directory_in_the_way_of_a_kept_file_fails_the_write() {
    let unit = story();
    let root = &unit.rig.project.root;
    // The file it would replace is the item's own, but a folder sits there.
    let blob = part("frame", "x", "image/webp", b"drop").blob;
    let mut owned = item("shot/owned");
    owned.parts.push(PartRef {
        slot: "frame".to_string(),
        path: ProjectPath::new("art/shots/owned-frame.webp").unwrap(),
        blob,
    });
    unit.service.store.save_item(&owned).unwrap();
    std::fs::create_dir_all(root.join("art/shots/owned-frame.webp")).unwrap();
    let error = unit
        .service
        .keep_attachment(&keeping("drop", "shot", "owned", None))
        .unwrap_err();
    assert!(
        error.starts_with("PolyWright couldn't write art/shots/owned-frame.webp"),
        "{error}"
    );
}

#[test]
fn keep_attachment_is_a_tool_the_project_agent_calls() {
    let h = Rig::new(vec![
        calls(vec![call(
            "k",
            KEEP_ATTACHMENT,
            json!({"attachment": "attachment/drop", "kind": "shot", "item": "storm"}),
        )]),
        reply("Kept it."),
    ]);
    with_story(&h);
    let mut h = h.start();
    let conversation = h.open();
    h.say(&conversation, "Keep that as the storm shot");
    h.turn_finished();
    let (said, failed) = result_of(&h.requests(2)[1], "k");
    assert!(
        !failed && said.starts_with("Kept attachment/drop as shot/storm"),
        "{said}"
    );
}

#[test]
fn an_animated_part_never_takes_one_file_in_place_of_its_frames() {
    let unit = story();
    for kind in crate::tests::animation::animated_kinds() {
        unit.service.store.save_kind(&kind).unwrap();
    }
    let refused = unit
        .service
        .keep_attachment(&keeping("drop", "hero", "knight", None))
        .unwrap_err();
    assert!(
        refused.starts_with("hero/knight's sprite is an animation"),
        "{refused}"
    );
    assert_eq!(
        unit.service.store.load_item(&key("hero/knight")).unwrap(),
        None
    );
}
