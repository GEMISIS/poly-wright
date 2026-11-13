use std::path::PathBuf;

use leviath_core::mime::{Blob, MimeRegistry, MimeType, sha256_hex};
use panel_spec::yaml;
use polywright_testkit::TempProject;
use serde_json::json;

use super::*;
use crate::backend::MemoryItems;
use crate::kind::{self, KindDef};
use crate::testing::Seed;

fn kind(id: &str) -> KindId {
    KindId::new(id).unwrap()
}

fn path(text: &str) -> ProjectPath {
    ProjectPath::new(text).unwrap()
}

fn mime(text: &str) -> MimeType {
    MimeType::parse(text).unwrap()
}

/// The kinds of a small story project: characters with a sheet picture,
/// and shots with frames that name their cast and one location.
fn catalog() -> KindCatalog {
    let kinds: Vec<KindDef> = [
        r#"
id: character
name: Character
fields: { type: object, properties: { name: { type: string } }, required: [name] }
parts: [{ name: sheet, accepts: ["image/*"] }]
"#,
        r#"
id: location
name: Location
extends: file
"#,
        r#"
id: shot
name: Shot
parts:
  - { name: frame, accepts: ["image/*"] }
  - { name: takes, accepts: ["video/*"], many: true }
refs:
  - { name: cast, kind: character, many: true }
  - { name: place, kind: file }
"#,
    ]
    .iter()
    .map(|text| yaml::from_yaml(text).unwrap())
    .collect();
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert_eq!(problems, vec![]);
    catalog
}

fn part(slot: &str, file: &str, bytes: &[u8], mime_type: &str) -> PartRef {
    let blob = Blob::new(mime(mime_type), bytes.to_vec()).named(file);
    PartRef::describe(slot, path(file), &blob, &MimeRegistry::builtin())
}

fn link(name: &str, kind_id: &str, id: &str) -> ItemRef {
    ItemRef {
        name: name.to_string(),
        kind: kind(kind_id),
        id: ItemId(id.to_string()),
    }
}

fn shot() -> ItemRecord {
    let mut shot = ItemRecord::new(kind("shot"), ItemId("s1".to_string()));
    shot.parts = vec![
        part("frame", "art/s1.png", b"frame", "image/png"),
        part("takes", "clips/s1-a.mp4", b"take a", "video/mp4"),
        part("takes", "clips/s1-b.mp4", b"take b", "video/mp4"),
    ];
    shot.refs = vec![
        link("cast", "character", "mira"),
        link("cast", "character", "tomas"),
        link("place", "location", "harbor"),
    ];
    shot
}

#[test]
fn a_new_item_knows_only_its_kind_and_id() {
    let item = ItemRecord::new(kind("shot"), ItemId("s1".to_string()));
    assert_eq!(
        item.key(),
        ItemKey {
            kind: kind("shot"),
            id: ItemId("s1".to_string()),
        }
    );
    assert_eq!(item.fields, Map::new());
    assert_eq!(
        (item.created, item.updated, &item.provenance),
        (None, None, &None)
    );
    assert_eq!(item.version, FIRST_VERSION);
    assert_eq!(yaml::to_yaml(&item), "id: s1\nkind: shot\nversion: 1\n");
    let back: ItemRecord = yaml::from_yaml("id: s1\nkind: shot\n").unwrap();
    assert_eq!(back, item);
}

#[test]
fn an_item_round_trips_through_yaml_with_leviath_s_blob_metadata() {
    let mut item = shot();
    item.created = Some(DateTime::from_timestamp(1_700_000_000, 0).unwrap());
    item.updated = item.created;
    item.fields
        .insert("note".to_string(), json!("wide, at dusk"));
    item.fields.insert("order".to_string(), json!(3));
    item.parts[0].blob.width = Some(1024);
    item.parts[0].blob.height = Some(768);
    item.parts[1].blob.duration_ms = Some(2_500);
    item.provenance = Some(Provenance {
        agent: Some("storyboard-artist".to_string()),
        task: Some(TaskId("task_1".to_string())),
        from: vec![link("cast", "character", "mira").key()],
        prompt: Some("Mira at the harbor".to_string()),
        created_by: Some(Actor::User),
        modified_by: Some(Actor::Agent {
            id: "storyboard-artist".to_string(),
            run: None,
        }),
        overrode: vec![link("cast", "character", "tomas").key()],
        duplicate_of: None,
    });
    item.version = 4;
    item.annotations.push(Annotation {
        note: "too dark".to_string(),
        region: Some(Region::Rect {
            x: 1.0,
            y: 2.0,
            w: 3.0,
            h: 4.0,
        }),
        by: Actor::User,
        at: item.created.unwrap(),
    });
    item.derivation = Some(Derivation {
        transform: "tf.thumbnail".to_string(),
        inputs: vec![DerivationInput {
            item: link("cast", "character", "mira").key(),
            version: 2,
        }],
        config: Default::default(),
    });
    item.tombstone = Some(link("cast", "shot", "s2").key());
    let text = yaml::to_yaml(&item);
    assert!(text.contains("mime_type: image/png"), "{text}");
    assert!(text.contains("width: 1024"), "{text}");
    assert!(text.contains("provenance:"), "{text}");
    let back: ItemRecord = yaml::from_yaml(&text).unwrap();
    assert_eq!(back, item);
    let json: ItemRecord = serde_json::from_str(&serde_json::to_string(&item).unwrap()).unwrap();
    assert_eq!(json, item);
    assert_eq!(item.parts[0].blob.sha256, sha256_hex(b"frame"));
    assert_eq!(item.parts[0].blob.size, 5);
    assert!(
        item.parts[0].blob.stand_in.contains("art/s1.png"),
        "{:?}",
        item.parts[0].blob
    );
}

#[test]
fn an_item_that_fits_its_kind_has_no_problems() {
    let catalog = catalog();
    assert_eq!(shot().problems(&catalog), Vec::<String>::new());
    let mut mira = ItemRecord::new(kind("character"), ItemId("mira".to_string()));
    mira.fields.insert("name".to_string(), json!("Mira"));
    assert_eq!(mira.problems(&catalog), Vec::<String>::new());
    let mut group = ItemRecord::new(kind(kind::COLLECTION), ItemId("act-one".to_string()));
    group.refs = vec![
        link("members", "shot", "s1"),
        link("members", "character", "mira"),
    ];
    assert_eq!(group.problems(&catalog), Vec::<String>::new());
}

#[test]
fn an_item_that_breaks_its_kind_says_how() {
    let catalog = catalog();
    let unknown = ItemRecord::new(kind("nope"), ItemId("x".to_string()));
    assert_eq!(unknown.problems(&catalog), ["there is no kind \"nope\""]);

    let mut mira = ItemRecord::new(kind("character"), ItemId("mira".to_string()));
    mira.fields.insert("name".to_string(), json!(7));
    mira.parts = vec![
        part("sheet", "art/mira.png", b"one", "image/png"),
        part("sheet", "art/mira-2.png", b"two", "image/png"),
        part("voice", "audio/mira.wav", b"hi", "audio/wav"),
    ];
    let problems = mira.problems(&catalog);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(
        problems[0].starts_with("its field at \"/name\""),
        "{problems:?}"
    );
    assert_eq!(problems[1], "a character has no part \"voice\"");
    assert_eq!(
        problems[2],
        "its part \"sheet\" holds 2 files but takes one"
    );

    // A part's type is never a problem: it records what its file is.
    let mut odd = shot();
    odd.parts[0] = part("frame", "art/s1.mp4", b"clip", "video/mp4");
    assert_eq!(odd.problems(&catalog), Vec::<String>::new());

    let mut wrong = shot();
    wrong.refs.push(link("place", "location", "market"));
    wrong.refs.push(link("cast", "location", "harbor"));
    wrong.refs.push(link("lens", "file", "x"));
    assert_eq!(
        wrong.problems(&catalog),
        [
            "its ref \"cast\" must link to a character, not a location",
            "a shot has no ref \"lens\"",
            "its ref \"place\" links 2 items but takes one",
        ]
    );
}

#[test]
fn a_part_compares_its_file_with_its_record() {
    let temp = TempProject::new()
        .with_file("art/s1.png", "frame")
        .with_file("art/s2.png", "edited");
    let root = temp.path();
    let same = part("frame", "art/s1.png", b"frame", "image/png");
    assert_eq!(same.status(root), PartStatus::Present);
    assert!(!same.is_orphaned(root));
    let edited = part("frame", "art/s2.png", b"frame", "image/png");
    assert_eq!(
        edited.status(root),
        PartStatus::Changed {
            sha256: sha256_hex(b"edited"),
        }
    );
    let gone = part("frame", "art/s3.png", b"frame", "image/png");
    assert_eq!(gone.status(root), PartStatus::Missing);
    assert!(gone.is_orphaned(root));
    let mut items = vec![shot()];
    items[0].parts[0] = same;
    items[0].parts.push(gone.clone());
    let orphans = orphaned(root, &items);
    let paths: Vec<&str> = orphans.iter().map(|(_, p)| p.path.as_str()).collect();
    assert_eq!(paths, ["clips/s1-a.mp4", "clips/s1-b.mp4", "art/s3.png"]);
    assert_eq!(orphans[2], (items[0].key(), gone));
}

fn renamed(from: &str, to: &str) -> Move {
    Move {
        from: path(from),
        to: path(to),
    }
}

#[test]
fn parts_follow_their_files_and_folders_when_they_move() {
    let mut other = ItemRecord::new(kind("character"), ItemId("mira".to_string()));
    other.parts = vec![part("sheet", "art/mira.png", b"m", "image/png")];
    let mut items = vec![shot(), other];
    let changes = [
        renamed("art/s1.png", "art/opening.png"),
        renamed("clips", "media/clips"),
        renamed("art/mira.pn", "art/x.png"),
        renamed("art/opening.png", "art/first.png"),
    ];
    let changed = follow(&mut items, &changes);
    assert_eq!(changed, [items[0].key()]);
    let paths: Vec<&str> = items[0].parts.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "art/first.png",
            "media/clips/s1-a.mp4",
            "media/clips/s1-b.mp4"
        ]
    );
    assert_eq!(items[1].parts[0].path.as_str(), "art/mira.png");
}

#[test]
fn a_move_into_a_place_no_part_may_be_leaves_the_part_where_it_was() {
    let mut item = shot();
    item.parts = vec![part("frame", "a/worktrees/s1.png", b"f", "image/png")];
    let mut items = vec![item];
    assert_eq!(follow(&mut items, &[renamed("a", ".polywright")]), vec![]);
    assert_eq!(items[0].parts[0].path.as_str(), "a/worktrees/s1.png");
}

#[test]
fn records_in_a_store_follow_renames_and_are_saved_a_version_on() {
    let store = MemoryItems::default();
    let shot = shot();
    store.save_item(&shot).unwrap();
    let mut mira = ItemRecord::new(kind("character"), ItemId("mira".to_string()));
    mira.parts = vec![part("sheet", "art/mira.png", b"m", "image/png")];
    store.save_item(&mira).unwrap();
    assert_eq!(follow_in(&store, &[]).unwrap(), vec![]);
    let changed = follow_in(&store, &[renamed("art/mira.png", "art/m.png")]).unwrap();
    assert_eq!(changed, [mira.key()]);
    let saved = store.load_item(&mira.key()).unwrap().unwrap();
    assert_eq!(saved.parts[0].path.as_str(), "art/m.png");
    assert_eq!(saved.version, 2);
    assert_eq!(store.load_item(&shot.key()).unwrap(), Some(shot));
}

#[test]
fn following_in_a_store_that_cannot_be_read_says_so() {
    let temp = TempProject::new();
    let store = crate::backend::FsItems::new(temp.path());
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.dir().join("items"), "a file").unwrap();
    let change = [renamed("art/s1.png", "art/a.png")];
    assert!(follow_in(&store, &change).is_err());
    std::fs::remove_file(store.dir().join("items")).unwrap();
    std::fs::create_dir_all(store.dir().join("items/shot/s1.yaml")).unwrap();
    assert!(follow_in(&store, &change).is_err());
    let _unused = PathBuf::new();
}

#[test]
fn a_derivation_is_stale_once_an_input_moves_on() {
    let input = link("cast", "character", "mira").key();
    let derivation = Derivation {
        transform: "tf.ocr".to_string(),
        inputs: vec![DerivationInput {
            item: input.clone(),
            version: 2,
        }],
        config: Default::default(),
    };
    assert!(!derivation.is_stale(&|_| Some(2)));
    assert!(derivation.is_stale(&|_| Some(3)));
    assert!(derivation.is_stale(&|_| None));
    let mut item = shot();
    item.provenance_mut().prompt = Some("x".to_string());
    assert_eq!(item.provenance.unwrap().prompt.as_deref(), Some("x"));
}

#[test]
fn an_item_ref_names_the_item_it_links_to() {
    let link = link("cast", "character", "mira");
    assert_eq!(
        link.key(),
        ItemKey {
            kind: kind("character"),
            id: ItemId("mira".to_string()),
        }
    );
    assert_eq!(Provenance::default().from, vec![]);
}

#[test]
fn an_item_key_reads_and_writes_as_kind_slash_id() {
    let key = ItemKey::parse(" shot/opening_1 ").unwrap();
    assert_eq!(
        key,
        ItemKey {
            kind: kind("shot"),
            id: ItemId("opening_1".to_string()),
        }
    );
    assert_eq!(key.to_string(), "shot/opening_1");
    for bad in ["shot", "Shot/x", "shot/", "shot/a/b", "shot/../x", "/x"] {
        let error = ItemKey::parse(bad).unwrap_err();
        assert!(error.contains("kind/id"), "{bad}: {error}");
    }
}

#[test]
fn a_project_file_is_the_item_file_slash_its_path() {
    let key = ItemKey::parse("file/scripts/player.gd").unwrap();
    assert_eq!(key.kind, kind("file"));
    assert_eq!(key.id, ItemId("scripts/player.gd".to_string()));
    assert_eq!(key.to_string(), "file/scripts/player.gd");
    for bad in ["file/../x", "file/a/./b", "file/.git/config", "file/"] {
        assert!(ItemKey::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_part_records_what_its_bytes_are() {
    let registry = MimeRegistry::builtin();
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    let kind_of = |bytes: &[u8], name: &str| detect_mime(bytes, name, &registry).to_string();
    assert_eq!(kind_of(&png, "art/x.txt"), "image/png");
    // A name with a signature to check doesn't vouch for bytes without it.
    assert_eq!(kind_of(b"@@@@\n@..@\n", "art/x.png"), "text/plain");
    assert_eq!(
        kind_of(&[0xff, 0xfe, 0x00, 0x80], "art/x.png"),
        "application/octet-stream"
    );
    // A name with no signature does: JSON and markdown are only text.
    assert_eq!(kind_of(b"{}", "levels/one.json"), "application/json");
    let part = PartRef::detect("frame", path("art/s1.png"), b"@@".to_vec(), &registry);
    assert_eq!(part.blob.mime_type.as_str(), "text/plain");
    assert_eq!(part.blob.size, 2);
}

#[test]
fn an_unknown_type_is_text_but_binary_bytes_and_media_stay_binary() {
    let registry = MimeRegistry::builtin();
    let text = |name: &str| registry.info(&mime(name)).text;
    for name in [
        "application/toml",
        "application/yaml",
        "application/vnd.foo+json",
        "application/x-never-heard-of",
    ] {
        assert!(text(name), "{name}");
    }
    for name in [
        "image/png",
        "audio/wav",
        "video/mp4",
        "model/gltf-binary",
        "font/woff2",
        "application/octet-stream",
    ] {
        assert!(!text(name), "{name}");
    }
    // Bytes that aren't text, under a name nothing knows, are still binary.
    let found = detect_mime(&[0xff, 0xfe, 0x00, 0x80], "data/blob.weird", &registry);
    assert_eq!(found.as_str(), "application/octet-stream");
    assert!(!registry.info(&found).text);
}

#[test]
fn a_closed_schema_and_the_unknown_field_check_say_it_once() {
    let closed: KindDef = yaml::from_yaml(
        r#"
id: tag
name: Tag
fields: { type: object, properties: { label: { type: string } }, additionalProperties: false }
"#,
    )
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![closed]);
    assert_eq!(problems, vec![]);
    let mut tag = ItemRecord::new(kind("tag"), ItemId("t".to_string()));
    tag.fields.insert("title".to_string(), json!("A"));
    // The schema alone says it once, and so does the written check.
    assert_eq!(tag.problems(&catalog).len(), 1);
    assert_eq!(
        tag.problems_written(&catalog, None),
        [
            "its field \"title\" is not a field of a tag, which calls it \"label\" \
          (its fields are label)"
        ]
    );
    // A held one is the schema's to say, as before.
    assert_eq!(tag.problems_written(&catalog, Some(&tag)).len(), 1);
}
