use chrono::TimeZone;
use leviath_core::mime::{Blob, MimeRegistry, MimeType};
use pipeui_core::path::ProjectPath;
use polywright_context::testing::Seed;
use serde_json::json;

use super::*;
use crate::TaskId;
use crate::kind::KindDef;
use crate::store::{MemoryStateStore, StoreError};

/// Cards with a required title, one picture, and links to other cards.
fn catalog() -> KindCatalog {
    let card: KindDef = toml::from_str(
        r#"
id = "card"
name = "Card"
fields = { type = "object", properties = { title = { type = "string" }, n = { type = "integer" } }, required = ["title"] }
[[parts]]
name = "picture"
accepts = ["image/*"]
[[refs]]
name = "next"
kind = "card"
"#,
    )
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![card]);
    assert_eq!(problems, vec![]);
    catalog
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 20, 12, 0, 0).unwrap()
}

fn card(id: &str, title: &str) -> ItemRecord {
    let mut record = ItemRecord::new(KindId::new("card").unwrap(), ItemId(id.to_owned()));
    record.fields = json!({"title": title}).as_object().cloned().unwrap();
    record
}

fn picture(file: &str) -> PartRef {
    let blob = Blob::new(MimeType::parse("image/png").unwrap(), b"png".to_vec()).named(file);
    PartRef::describe(
        "picture",
        ProjectPath::new(file).unwrap(),
        &blob,
        &MimeRegistry::builtin(),
    )
}

/// Keep `catalog`'s project kinds in `store`, which checks what it saves
/// against its own kinds.
pub(super) fn with_kinds<S: Seed>(store: S, catalog: &KindCatalog) -> S {
    for kind in catalog.kinds() {
        if !KindCatalog::is_core(kind.id.as_str()) {
            store.save_kind(kind).unwrap();
        }
    }
    store
}

fn store() -> MemoryStateStore {
    let store = with_kinds(MemoryStateStore::default(), &catalog());
    let mut b = card("b", "Second");
    b.parts = vec![picture("art/b.png")];
    b.refs = vec![ItemRef {
        name: "next".to_owned(),
        kind: KindId::new("card").unwrap(),
        id: ItemId("a".to_owned()),
    }];
    b.provenance = Some(Provenance {
        agent: Some("painter".to_owned()),
        task: Some(TaskId("t1".to_owned())),
        from: vec![card("a", "").key()],
        prompt: Some("paint it".to_owned()),
        ..Provenance::default()
    });
    b.created = Some(now());
    store.save_item(&b).unwrap();
    store.save_item(&card("a", "First")).unwrap();
    store
}

fn present(_: &PartRef) -> PartStatus {
    PartStatus::Present
}

/// [`store`], failing the one operation it names.
struct Failing(MemoryStateStore, &'static str);

impl Failing {
    fn check(&self, op: &str) -> Result<(), StoreError> {
        match self.1 == op {
            true => Err(StoreError::NotInitialized),
            false => Ok(()),
        }
    }
}

impl ItemStore for Failing {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        self.0.load_kinds()
    }
    fn write_kind(
        &self,
        kind: &KindDef,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.0.write_kind(kind, token)
    }
    fn delete_kind(
        &self,
        id: &KindId,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.0.delete_kind(id, token)
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        self.check("load_item")?;
        self.0.load_item(key)
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        self.check("load_items")?;
        self.0.load_items(kind)
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        self.0.load_all_items()
    }
    fn write_item(
        &self,
        item: &ItemRecord,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.check("save_item")?;
        self.0.write_item(item, token)
    }
    fn delete_item(
        &self,
        key: &ItemKey,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.check("remove_item")?;
        self.0.delete_item(key, token)
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.0.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.0.load_blob(sha256)
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.0.load_mime_rows()
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.0.save_mime_rows(rows)
    }
}

#[test]
fn a_store_that_fails_fails_the_change_saying_why() {
    let catalog = catalog();
    let failing = |op| Failing(store(), op);
    let patch: ItemPatch = serde_json::from_value(json!({"key": "card/a"})).unwrap();
    let new: ItemNew = serde_json::from_value(json!({"fields": {"title": "x"}})).unwrap();
    assert!(read(&failing("load_items"), "card", None, &present).is_err());
    assert!(update(&failing("load_item"), &catalog, &patch, None, now()).is_err());
    assert!(update(&failing("save_item"), &catalog, &patch, None, now()).is_err());
    assert!(create(&failing("load_item"), &catalog, "card", &new, now()).is_err());
    assert!(delete(&failing("load_item"), "card/a", None).is_err());
    assert!(delete(&failing("remove_item"), "card/a", None).is_err());
    let unkeyed: ItemPatch = serde_json::from_value(json!({"key": "bad"})).unwrap();
    assert!(update(&store(), &catalog, &unkeyed, None, now()).is_err());
    // The fakes that don't fail pass through.
    let passing = failing("none");
    passing
        .save_kind(&catalog.get("card").unwrap().clone())
        .unwrap();
    assert_eq!(passing.load_kinds().unwrap().len(), 1);
    passing.remove_kind(&KindId::new("card").unwrap()).unwrap();
    assert_eq!(passing.load_all_items().unwrap().len(), 2);
    let sha = leviath_core::mime::sha256_hex(b"x");
    passing.put_blob(&sha, b"x").unwrap();
    assert!(passing.load_blob(&sha).unwrap().is_some());
    passing.save_mime_rows(&toml::Table::new()).unwrap();
    assert!(passing.load_mime_rows().unwrap().is_empty());
}

#[test]
fn keys_name_items_by_kind_and_id() {
    let key = parse_key("card/opening-1").unwrap();
    assert_eq!(key_text(&key), "card/opening-1");
    assert!(parse_key("card").unwrap_err().contains("kind/id"));
    assert!(
        parse_key("Card/a")
            .unwrap_err()
            .contains("can't name a kind")
    );
    assert!(parse_key("card/").unwrap_err().contains("not an item id"));
    assert!(parse_key("card/a b").is_err());
}

#[test]
fn items_read_as_panels_see_them() {
    let store = store();
    let items = read(&store, "card", None, &present).unwrap();
    assert_eq!(items.kind, "card");
    let ids: Vec<&str> = items.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
    let b = serde_json::to_value(&items.items[1]).unwrap();
    assert_eq!(b["key"], json!("card/b"));
    assert_eq!(b["refs"], json!([{"name": "next", "key": "card/a"}]));
    // The same links by name, for a template to read as links.next; an
    // item with none has none.
    assert_eq!(b["links"], json!({"next": ["card/a"]}));
    let a = serde_json::to_value(&items.items[0]).unwrap();
    assert!(a.get("links").is_none(), "{a}");
    assert_eq!(
        b["provenance"],
        json!({"agent": "painter", "task": "t1", "from": ["card/a"], "prompt": "paint it"})
    );
    assert_eq!(b["updated"], json!("2026-10-20T12:00:00Z"));
    let part = &b["parts"][0];
    assert_eq!(part["path"], json!("art/b.png"));
    assert_eq!(part["mime"], json!("image/png"));
    assert_eq!(part["size"], json!(3));
    assert_eq!(part["slot"], json!("picture"));
    assert_eq!(part["status"], json!("present"));
    // The query keeps the items whose fields (or id) match.
    let query = json!({"title": "First"}).as_object().cloned();
    let only = read(&store, "card", query.as_ref(), &present).unwrap();
    assert_eq!(only.items.len(), 1);
    let by_id = json!({"id": "b"}).as_object().cloned();
    assert_eq!(
        read(&store, "card", by_id.as_ref(), &present)
            .unwrap()
            .items[0]
            .id,
        "b"
    );
    assert!(read(&store, "Card", None, &present).is_err());
    // How a part's file compares shows.
    let changed = |_: &PartRef| PartStatus::Changed {
        sha256: "x".to_owned(),
    };
    let view = ItemView::of(
        &store.load_items(&KindId::new("card").unwrap()).unwrap()[1],
        &changed,
    );
    assert_eq!(view.parts[0].status, PartState::Changed);
    assert_eq!(PartState::from(&PartStatus::Missing), PartState::Missing);
}

#[test]
fn updates_merge_fields_replace_refs_and_are_checked() {
    let store = store();
    let catalog = catalog();
    let patch: ItemPatch = serde_json::from_value(json!({
        "key": "card/a", "fields": {"n": 3}, "refs": [{"name": "next", "key": "card/b"}]
    }))
    .unwrap();
    let saved = update(&store, &catalog, &patch, Some("card"), now()).unwrap();
    assert_eq!(saved.fields["n"], json!(3));
    assert_eq!(saved.fields["title"], json!("First"));
    assert_eq!(saved.refs[0].id.0, "b");
    assert_eq!(saved.updated, Some(now()));
    assert_eq!(store.load_item(&saved.key()).unwrap(), Some(saved));
    // A null removes a field; the kind still needs its title.
    let remove: ItemPatch =
        serde_json::from_value(json!({"key": "card/a", "fields": {"title": null}})).unwrap();
    let refused = update(&store, &catalog, &remove, None, now()).unwrap_err();
    assert!(
        refused.starts_with("card/a doesn't fit its kind"),
        "{refused}"
    );
    let gone: ItemPatch = serde_json::from_value(json!({"key": "card/zzz"})).unwrap();
    assert_eq!(
        update(&store, &catalog, &gone, None, now()).unwrap_err(),
        "there is no item card/zzz"
    );
    let elsewhere: ItemPatch = serde_json::from_value(json!({"key": "note/a"})).unwrap();
    assert!(
        update(&store, &catalog, &elsewhere, Some("card"), now())
            .unwrap_err()
            .contains("only card items")
    );
    let bad_ref: ItemPatch = serde_json::from_value(json!({
        "key": "card/a", "refs": [{"name": "next", "key": "nope"}]
    }))
    .unwrap();
    assert!(update(&store, &catalog, &bad_ref, None, now()).is_err());
    assert!(serde_json::from_value::<ItemPatch>(json!({"key": "card/a", "x": 1})).is_err());
}

#[test]
fn creates_make_checked_items_with_an_id() {
    let store = store();
    let catalog = catalog();
    let new: ItemNew =
        serde_json::from_value(json!({"id": "c", "fields": {"title": "Third"}})).unwrap();
    let made = create(&store, &catalog, "card", &new, now()).unwrap();
    assert_eq!((made.id.0.as_str(), made.created), ("c", Some(now())));
    assert_eq!(
        create(&store, &catalog, "card", &new, now()).unwrap_err(),
        "there is already an item card/c"
    );
    let unnamed: ItemNew = serde_json::from_value(json!({"fields": {"title": "Fourth"}})).unwrap();
    let made = create(&store, &catalog, "card", &unnamed, now()).unwrap();
    assert!(made.id.0.starts_with("item_"));
    let untitled: ItemNew = serde_json::from_value(json!({})).unwrap();
    assert!(create(&store, &catalog, "card", &untitled, now()).is_err());
    let linked: ItemNew = serde_json::from_value(json!({
        "fields": {"title": "x"}, "refs": [{"name": "next", "key": "bad"}]
    }))
    .unwrap();
    assert!(create(&store, &catalog, "card", &linked, now()).is_err());
    assert!(create(&store, &catalog, "Card", &unnamed, now()).is_err());
}

#[test]
fn deletes_remove_the_record_and_say_what_it_was() {
    let store = store();
    assert_eq!(delete_key(&json!({"key": "card/a"})).unwrap(), "card/a");
    assert_eq!(delete_key(&json!(" card/a ")).unwrap(), "card/a");
    assert!(delete_key(&json!({})).is_err());
    assert!(delete_key(&json!(1)).is_err());
    let gone = delete(&store, "card/a", Some("card")).unwrap();
    assert_eq!(gone.fields["title"], json!("First"));
    assert_eq!(store.load_item(&gone.key()).unwrap(), None);
    assert_eq!(
        delete(&store, "card/a", None).unwrap_err(),
        "there is no item card/a"
    );
    assert!(delete(&store, "card/b", Some("note")).is_err());
    assert!(delete(&store, "x", None).is_err());
}

#[test]
fn dispatches_name_items_by_key_or_by_item() {
    let both = dispatch(&json!({
        "items": ["card/a", {"key": "card/b"}, "card/a"], "prompt": "again"
    }))
    .unwrap();
    let keys: Vec<String> = both.items.iter().map(key_text).collect();
    assert_eq!(keys, ["card/a", "card/b"]);
    assert_eq!(both.prompt.as_deref(), Some("again"));
    let items =
        dispatch(&json!({"kind": "card", "items": [{"key": "card/a", "id": "a"}]})).unwrap();
    assert_eq!(items.items.len(), 1);
    assert_eq!(dispatch(&json!("card/a")).unwrap().items.len(), 1);
    assert_eq!(dispatch(&json!({"key": "card/b"})).unwrap().items.len(), 1);
    let click = dispatch(&json!({"type": "click"})).unwrap();
    assert_eq!(
        click,
        Dispatch {
            items: Vec::new(),
            prompt: None,
            target: None,
            animation: None,
        }
    );
    let again = dispatch(&json!({"items": ["card/a"], "target": "card/a"})).unwrap();
    assert_eq!(
        again.target.as_ref().map(key_text).as_deref(),
        Some("card/a")
    );
    assert!(dispatch(&json!({"target": 1})).is_err());
    assert!(dispatch(&json!({"items": "card/a"})).is_err());
    assert!(dispatch(&json!({"items": [1]})).is_err());
    assert!(dispatch(&json!({"items": ["nope"]})).is_err());
}

/// Levels kept in `levels/`, each a map and a tileset picture; and notes,
/// kept nowhere in particular.
fn maps() -> KindCatalog {
    let level: KindDef = toml::from_str(
        r#"
id = "level"
name = "Level"
[[parts]]
name = "map"
accepts = ["application/json"]
[[parts]]
name = "tileset"
accepts = ["image/*"]
[layout]
folder = "levels"
"#,
    )
    .unwrap();
    let note: KindDef = toml::from_str(
        "id = \"note\"\nname = \"Note\"\n[[parts]]\nname = \"text\"\naccepts = [\"text/plain\"]\n",
    )
    .unwrap();
    // Titled boards.
    let board: KindDef = toml::from_str(
        r#"
id = "board"
name = "Board"
fields = { type = "object", properties = { title = { type = "string" } }, required = ["title"] }
[[parts]]
name = "plan"
accepts = ["application/json"]
[layout]
folder = "boards"
"#,
    )
    .unwrap();
    let blank: KindDef = toml::from_str("id = \"blank\"\nname = \"Blank\"\n").unwrap();
    KindCatalog::with_project(vec![level, note, board, blank]).0
}

#[test]
fn a_part_holds_text_when_its_slot_takes_only_text() {
    let catalog = maps();
    let part = |value| part_target(&value).unwrap();
    assert!(part_is_text(
        &catalog,
        &part(json!({"key": "note/a", "slot": "text"}))
    ));
    // The kind's first slot, when none is named.
    assert!(part_is_text(&catalog, &part(json!({"key": "note/a"}))));
    assert!(!part_is_text(
        &catalog,
        &part(json!({"key": "level/a", "slot": "map"}))
    ));
    assert!(!part_is_text(
        &catalog,
        &part(json!({"key": "level/a", "slot": "nope"}))
    ));
    assert!(!part_is_text(&catalog, &part(json!({"key": "blank/a"}))));
}

#[test]
fn a_part_s_file_is_named_read_and_written_and_recorded() {
    let root = tempfile::tempdir().unwrap();
    let catalog = maps();
    let store = with_kinds(MemoryStateStore::default(), &catalog);
    let level = ItemRecord::new(KindId::new("level").unwrap(), ItemId("one".to_owned()));
    store.save_item(&level).unwrap();
    // A part is named by key and slot, or by an item.
    let target = part_target(&json!({"key": "level/one", "slot": "map"})).unwrap();
    assert_eq!(target.slot.as_deref(), Some("map"));
    let item = part_target(&json!({"key": "level/one", "fields": {}})).unwrap();
    assert_eq!(item.slot, None);
    assert!(part_target(&json!({"slot": "map"})).is_err());
    assert!(part_target(&json!({"key": "nope"})).is_err());
    // Nothing to read yet.
    assert_eq!(read_part(&store, &catalog, root.path(), &target), Ok(None));
    let item_less = part_target(&json!({"key": "level/one"})).unwrap();
    // A file no slot takes still fills the kind's first, as what it is.
    let sound = write_part(
        &store,
        &catalog,
        root.path(),
        write(&item_less, "audio/wav", b"RIFF"),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(sound.parts[0].slot, "map");
    assert_eq!(sound.parts[0].blob.mime_type.as_str(), "text/plain");
    // The first write goes where the kind keeps it, and is recorded.
    let map = br#"{"tiles": []}"#;
    fn write<'a>(target: &'a PartTarget, mime: &'a str, bytes: &'a [u8]) -> PartWrite<'a> {
        PartWrite {
            target,
            mime,
            bytes,
        }
    }
    let saved = write_part(
        &store,
        &catalog,
        root.path(),
        write(&item, "application/json", map),
        Some("level"),
        now(),
    )
    .unwrap();
    assert_eq!(saved.parts[0].path.as_str(), "levels/one-map.json");
    assert_eq!(saved.updated, Some(now()));
    assert_eq!(
        read_part(&store, &catalog, root.path(), &target)
            .unwrap()
            .as_deref(),
        Some(&map[..])
    );
    // The next goes where the part's file is.
    let edited = br#"{"tiles": [1]}"#;
    let again = write_part(
        &store,
        &catalog,
        root.path(),
        write(&target, "application/json", edited),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(again.parts.len(), 1);
    assert_eq!(
        std::fs::read(root.path().join("levels/one-map.json")).unwrap(),
        edited
    );
    // A picture fills the tileset, the kind's first slot taking it.
    let tiles = write_part(
        &store,
        &catalog,
        root.path(),
        write(&item, "image/png", b"png"),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(tiles.parts[1].slot, "tileset");
    // A picture of another type takes its extension and replaces the file
    // it was; one of the same type, or of a type with no extension, stays.
    let webp = write_part(
        &store,
        &catalog,
        root.path(),
        write(&item, "image/webp", b"webp"),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(webp.parts[1].path.as_str(), "levels/one-tileset.webp");
    assert!(!root.path().join("levels/one-tileset.png").exists());
    let png = write_part(
        &store,
        &catalog,
        root.path(),
        write(&item, "image/png", b"png"),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(png.parts[1].path.as_str(), "levels/one-tileset.png");
    // The part records what the bytes are: these aren't a PNG.
    assert_eq!(png.parts[1].blob.mime_type.as_str(), "text/plain");
    let real = write_part(
        &store,
        &catalog,
        root.path(),
        write(
            &item,
            "image/png",
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0],
        ),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(real.parts[1].blob.mime_type.as_str(), "image/png");
    assert!(!root.path().join("levels/one-tileset.webp").exists());
    let odd = write_part(
        &store,
        &catalog,
        root.path(),
        write(&item, "image/x-odd", b"odd"),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(odd.parts[1].path.as_str(), "levels/one-tileset.png");
    // A file gone reads as nothing.
    std::fs::remove_file(root.path().join("levels/one-map.json")).unwrap();
    assert_eq!(read_part(&store, &catalog, root.path(), &target), Ok(None));
}

#[test]
fn a_part_that_can_t_be_written_says_why() {
    let root = tempfile::tempdir().unwrap();
    let catalog = maps();
    let store = with_kinds(MemoryStateStore::default(), &catalog);
    for (kind, id) in [("level", "one"), ("note", "n"), ("blank", "b")] {
        let record = ItemRecord::new(KindId::new(kind).unwrap(), ItemId(id.to_owned()));
        store.save_item(&record).unwrap();
    }
    let attempt = |named: &str, mime: &str, of: Option<&str>| {
        let (key, slot) = named.split_once('#').unwrap_or((named, ""));
        let target = PartTarget {
            key: parse_key(key).unwrap(),
            slot: (!slot.is_empty()).then(|| slot.to_owned()),
            path: None,
        };
        let write = PartWrite {
            target: &target,
            mime,
            bytes: b"x",
        };
        write_part(&store, &catalog, root.path(), write, of, now()).unwrap_err()
    };
    assert!(attempt("level/one", "application/json", Some("note")).contains("only note"));
    assert!(attempt("level/one", "not a type", None).contains("is not a file type"));
    assert!(attempt("level/zzz", "application/json", None).contains("no item level/zzz"));
    assert!(attempt("blank/b", "audio/wav", None).contains("has no slot"));
    assert!(attempt("level/one#nope", "image/png", None).contains("has no slot"));
    assert!(attempt("note/n", "text/plain", None).contains("keeps no folder"));
    // A board with no title doesn't fit its kind.
    let board = ItemRecord::new(KindId::new("board").unwrap(), ItemId("b".to_owned()));
    store.save_item(&board).unwrap();
    assert!(attempt("board/b", "application/json", None).contains("doesn't fit"));
    let unslotted = PartTarget {
        key: parse_key("board/b").unwrap(),
        slot: Some("nope".to_owned()),
        path: None,
    };
    assert!(read_part(&store, &catalog, root.path(), &unslotted).is_err());
    // A folder that can't be made.
    std::fs::write(root.path().join("levels"), "in the way").unwrap();
    assert!(attempt("level/one", "application/json", None).contains("couldn't write"));
    // A store that can't be read, or written.
    let target = part_target(&json!({"key": "level/one"})).unwrap();
    let unreadable = Failing(MemoryStateStore::default(), "load_item");
    assert!(read_part(&unreadable, &catalog, root.path(), &target).is_err());
    std::fs::remove_file(root.path().join("levels")).unwrap();
    let unsaved = Failing(MemoryStateStore::default(), "save_item");
    let level = ItemRecord::new(KindId::new("level").unwrap(), ItemId("one".to_owned()));
    unsaved.0.save_item(&level).unwrap();
    let write = PartWrite {
        target: &target,
        mime: "application/json",
        bytes: b"{}",
    };
    assert!(write_part(&unsaved, &catalog, root.path(), write, None, now()).is_err());
}

#[test]
fn a_path_takes_another_extension_in_place_of_its_own() {
    let path = |text: &str| ProjectPath::new(text).unwrap();
    assert_eq!(
        with_extension(&path("art/b.c.webp"), "png").as_str(),
        "art/b.c.png"
    );
    assert_eq!(
        with_extension(&path("art/noext"), "png").as_str(),
        "art/noext.png"
    );
    assert_eq!(
        with_extension(&path("a.dir/.hidden"), "png").as_str(),
        "a.dir/.hidden.png"
    );
    assert_eq!(with_extension(&path("top.webp"), "png").as_str(), "top.png");
}

#[test]
fn a_sink_bound_to_the_open_item_changes_only_that_item() {
    assert_eq!(for_subject(None, "card/a"), Ok(()));
    assert_eq!(for_subject(Some(Some("card/a")), "card/a"), Ok(()));
    assert_eq!(
        for_subject(Some(Some("card/b")), "card/a").unwrap_err(),
        "this is for card/a, but card/b is the item open in the panel, so nothing was saved"
    );
    assert_eq!(
        for_subject(Some(None), "card/a").unwrap_err(),
        "this is for card/a, but no item is open in the panel, so nothing was saved"
    );
}

#[test]
fn an_adopted_part_is_written_where_it_is_by_its_path_and_never_renamed() {
    use crate::manifest::ProjectManifest;
    use crate::store::{FsStateStore, StateStore};
    let root = tempfile::tempdir().unwrap();
    polywright_testkit::projects::rust_workspace(root.path());
    let store = FsStateStore::new(root.path());
    store.init(&ProjectManifest::named("gears")).unwrap();
    let crate_kind: KindDef = toml::from_str(
        r#"
id = "crate"
name = "Crate"
[[parts]]
name = "source"
accepts = ["text/*"]
many = true
[layout]
folder = "crates"
file = "{id}/{slot}.{ext}"
discover = "crates/*/Cargo.toml"
parts = { source = "src/**/*.rs" }
"#,
    )
    .unwrap();
    store.save_kind(&crate_kind).unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![crate_kind]);
    assert_eq!(problems, vec![]);
    // The second of the slot's files, by its path, as plain text.
    let wheel = "crates/gears-core/src/wheel.rs";
    let target =
        part_target(&json!({"key": "crate/gears-core", "slot": "source", "path": wheel})).unwrap();
    assert_eq!(
        read_part(&store, &catalog, root.path(), &target).unwrap(),
        Some(b"pub struct Wheel;\n".to_vec())
    );
    let write = PartWrite {
        target: &target,
        mime: "text/plain",
        bytes: b"pub struct Wheel(u8);\n",
    };
    write_part(&store, &catalog, root.path(), write, None, now()).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.path().join(wheel)).unwrap(),
        "pub struct Wheel(u8);\n"
    );
    let lib = root.path().join("crates/gears-core/src/lib.rs");
    assert_eq!(std::fs::read_to_string(lib).unwrap(), "pub fn turn() {}\n");
    assert!(!root.path().join("crates/gears-core/src/wheel.txt").exists());
    assert!(part_target(&json!({"key": "crate/gears-core", "path": "../x"})).is_err());
}
