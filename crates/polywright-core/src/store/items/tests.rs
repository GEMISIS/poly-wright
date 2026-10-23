use serde_json::json;

use super::*;
use crate::ItemId;
use crate::item::PartRef;
use crate::manifest::ProjectManifest;
use crate::store::MAX_ADOPTED_BYTES;
use crate::store::{GITIGNORE_FILE, StateStore};
use leviath_core::mime::MimeRegistry;
use polywright_testkit::{TempProject, tracing_guard};

fn initialized() -> (TempProject, FsStateStore) {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    store.init(&ProjectManifest::named("story")).unwrap();
    (temp, store)
}

fn kind(text: &str) -> KindDef {
    toml::from_str(text).unwrap()
}

fn character() -> KindDef {
    kind(
        r#"
id = "character"
name = "Character"
fields = { type = "object", properties = { name = { type = "string" } } }
[[parts]]
name = "sheet"
accepts = ["image/*"]
"#,
    )
}

fn id(text: &str) -> KindId {
    KindId::new(text).unwrap()
}

fn item(kind_id: &str, item_id: &str) -> ItemRecord {
    let mut item = ItemRecord::new(id(kind_id), ItemId(item_id.to_string()));
    item.fields.insert("name".to_string(), json!(item_id));
    item
}

fn key(kind_id: &str, item_id: &str) -> ItemKey {
    ItemKey {
        kind: id(kind_id),
        id: ItemId(item_id.to_string()),
    }
}

fn variant(error: &StoreError) -> &'static str {
    match error {
        StoreError::NotInitialized => "NotInitialized",
        StoreError::Io { .. } => "Io",
        StoreError::Invalid { .. } => "Invalid",
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// `character`, as it reads back: with its fields' order set.
fn ordered() -> KindDef {
    let mut kind = character();
    kind.fields.as_mut().unwrap()["x-order"] = serde_json::json!(["name"]);
    kind
}

#[test]
fn a_kind_read_back_gets_the_order_its_file_lists_its_fields_in() {
    let (temp, store) = initialized();
    let dir = temp.path().join(".polywright/kinds");
    let file = "id = \"hero\"\nname = \"Hero\"\n[fields]\ntype = \"object\"\n\n[fields.properties.speed]\ntype = \"number\"\n\n[fields.properties.name]\ntype = \"string\"\n\n[fields.properties.alpha]\ntype = \"string\"\n";
    write(&dir.join("hero.toml"), file);
    let hero = store.load_kinds().unwrap().remove(0);
    assert_eq!(
        hero.fields.unwrap()["x-order"],
        serde_json::json!(["speed", "name", "alpha"])
    );
    // A choice the description spells out is read back as one.
    let roles = "id = \"npc\"\nname = \"Npc\"\n[fields]\ntype = \"object\"\n\n[fields.properties.role]\ntype = \"string\"\ndescription = \"player, enemy, boss or npc\"\n";
    write(&dir.join("npc.toml"), roles);
    let npc = store
        .load_kinds()
        .unwrap()
        .into_iter()
        .find(|kind| kind.id.as_str() == "npc")
        .unwrap();
    assert_eq!(
        npc.fields.unwrap()["properties"]["role"]["enum"],
        serde_json::json!(["player", "enemy", "boss", "npc"])
    );
    // But not when an item already holds a value that is not one of them, or
    // when the items can't be read: nothing a project holds is contradicted.
    let record = |role: &str| format!("id = \"x\"\nkind = \"npc\"\n[fields]\nrole = \"{role}\"\n");
    let items = temp.path().join(".polywright/items/npc");
    write(
        &items.join("a.toml"),
        &record("boss").replace("\"x\"", "\"a\""),
    );
    write(&items.join("b.toml"), "id = \"b\"\nkind = \"npc\"\n");
    let kept = |store: &FsStateStore| {
        let npc = store
            .load_kinds()
            .unwrap()
            .into_iter()
            .find(|k| k.id.as_str() == "npc");
        npc.unwrap().fields.unwrap()["properties"]["role"]
            .get("enum")
            .cloned()
    };
    assert!(kept(&store).is_some(), "every value is one of them");
    write(
        &items.join("c.toml"),
        &record("zombie").replace("\"x\"", "\"c\""),
    );
    assert_eq!(kept(&store), None);
    std::fs::remove_dir_all(&items).unwrap();
    write(&items, "a file, not a folder");
    assert_eq!(kept(&store), None);
}

#[test]
fn kinds_are_kept_one_file_each_and_read_back_by_id() {
    let (temp, store) = initialized();
    assert_eq!(store.load_kinds().unwrap(), vec![]);
    let scene = kind("id = \"scene\"\nname = \"Scene\"\nextends = \"file\"\n");
    store.save_kind(&scene).unwrap();
    store.save_kind(&character()).unwrap();
    let path = temp.path().join(".polywright/kinds/character.toml");
    assert!(path.is_file());
    assert_eq!(store.load_kinds().unwrap(), vec![ordered(), scene.clone()]);
    store.remove_kind(&id("character")).unwrap();
    store.remove_kind(&id("character")).unwrap();
    assert_eq!(store.load_kinds().unwrap(), vec![scene]);
}

#[test]
fn a_kind_file_that_does_not_parse_or_is_misnamed_is_skipped() {
    let _t = tracing_guard();
    let (temp, store) = initialized();
    let dir = temp.path().join(".polywright/kinds");
    write(&dir.join("broken.toml"), "id = ");
    write(
        &dir.join("other.toml"),
        "id = \"scene\"\nname = \"Scene\"\n",
    );
    write(&dir.join("notes.txt"), "ignored");
    store.save_kind(&character()).unwrap();
    assert_eq!(store.load_kinds().unwrap(), vec![ordered()]);
    std::fs::create_dir(dir.join("folder.toml")).unwrap();
    assert_eq!(variant(&store.load_kinds().unwrap_err()), "Io");
    std::fs::remove_dir_all(&dir).unwrap();
    write(&dir, "a file");
    assert_eq!(variant(&store.load_kinds().unwrap_err()), "Io");
}

#[test]
fn kinds_and_items_are_only_written_once_the_project_keeps_state() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    let refused = [
        store.save_kind(&character()),
        store.remove_kind(&id("character")),
        store.save_item(&item("character", "mira")),
        store.remove_item(&key("character", "mira")),
        store.put_blob(&sha256_hex(b"x"), b"x").map(drop),
        store.save_mime_rows(&toml::Table::new()),
    ];
    for result in refused {
        assert_eq!(variant(&result.unwrap_err()), "NotInitialized");
    }
    assert_eq!(store.load_all_items().unwrap(), vec![]);
    assert_eq!(store.load_mime_rows().unwrap(), toml::Table::new());
}

#[test]
fn a_record_toml_can_not_hold_is_refused() {
    let (_temp, store) = initialized();
    let mut null_schema = character();
    null_schema.fields = Some(json!({"type": "object", "default": null}));
    assert_eq!(
        variant(&store.save_kind(&null_schema).unwrap_err()),
        "Invalid"
    );
    let mut null_field = item("character", "mira");
    null_field.fields.insert("age".to_string(), json!(null));
    assert_eq!(
        variant(&store.save_item(&null_field).unwrap_err()),
        "Invalid"
    );
}

#[test]
fn removing_a_kind_or_item_that_will_not_go_says_so() {
    let (temp, store) = initialized();
    let kind_dir = temp.path().join(".polywright/kinds/character.toml");
    write(&kind_dir.join("inside"), "x");
    assert_eq!(
        variant(&store.remove_kind(&id("character")).unwrap_err()),
        "Io"
    );
    let item_dir = temp.path().join(".polywright/items/character/mira.toml");
    write(&item_dir.join("inside"), "x");
    assert_eq!(
        variant(&store.remove_item(&key("character", "mira")).unwrap_err()),
        "Io"
    );
}

#[test]
fn items_are_kept_one_record_each_in_their_kind_s_folder() {
    let (temp, store) = initialized();
    assert_eq!(store.load_item(&key("character", "mira")).unwrap(), None);
    assert_eq!(store.load_items(&id("character")).unwrap(), vec![]);
    let mira = item("character", "mira");
    let tomas = item("character", "tomas");
    let harbor = item("location", "harbor");
    for item in [&tomas, &harbor, &mira] {
        store.save_item(item).unwrap();
    }
    let path = temp.path().join(".polywright/items/character/mira.toml");
    assert!(path.is_file());
    assert_eq!(store.load_item(&mira.key()).unwrap(), Some(mira.clone()));
    assert_eq!(
        store.load_items(&id("character")).unwrap(),
        vec![mira.clone(), tomas.clone()]
    );
    assert_eq!(
        store.load_all_items().unwrap(),
        vec![mira.clone(), tomas.clone(), harbor.clone()]
    );
    store.remove_item(&mira.key()).unwrap();
    store.remove_item(&mira.key()).unwrap();
    assert_eq!(store.load_item(&mira.key()).unwrap(), None);
}

#[test]
fn an_item_id_that_could_leave_its_folder_is_refused() {
    let (_temp, store) = initialized();
    for bad in ["../x", "", "a/b", "a.b"] {
        let key = key("character", bad);
        assert_eq!(variant(&store.load_item(&key).unwrap_err()), "Invalid");
        assert_eq!(variant(&store.remove_item(&key).unwrap_err()), "Invalid");
        let item = item("character", bad);
        assert_eq!(variant(&store.save_item(&item).unwrap_err()), "Invalid");
    }
}

#[test]
fn item_records_that_do_not_parse_or_are_misplaced_are_skipped() {
    let _t = tracing_guard();
    let (temp, store) = initialized();
    let items = temp.path().join(".polywright/items");
    store.save_item(&item("character", "mira")).unwrap();
    write(&items.join("character/broken.toml"), "id = ");
    write(
        &items.join("character/other.toml"),
        "id = \"x\"\nkind = \"character\"\n",
    );
    write(
        &items.join("character/elsewhere.toml"),
        "id = \"elsewhere\"\nkind = \"shot\"\n",
    );
    write(
        &items.join("Bad Name/x.toml"),
        "id = \"x\"\nkind = \"character\"\n",
    );
    write(&items.join("stray.toml"), "id = \"x\"\n");
    let found = vec![item("character", "mira")];
    assert_eq!(store.load_items(&id("character")).unwrap(), found);
    assert_eq!(store.load_all_items().unwrap(), found);
    let broken = key("character", "broken");
    assert_eq!(variant(&store.load_item(&broken).unwrap_err()), "Invalid");
    std::fs::create_dir(items.join("character/folder.toml")).unwrap();
    assert_eq!(variant(&store.load_all_items().unwrap_err()), "Io");
    let folder = key("character", "folder");
    assert_eq!(variant(&store.load_item(&folder).unwrap_err()), "Io");
    std::fs::remove_dir_all(&items).unwrap();
    write(&items, "a file");
    assert_eq!(variant(&store.load_all_items().unwrap_err()), "Io");
}

#[test]
fn the_blob_cache_keeps_bytes_under_their_hash() {
    let (temp, store) = initialized();
    let sha = sha256_hex(b"a picture");
    assert_eq!(store.load_blob(&sha).unwrap(), None);
    let path = store.put_blob(&sha, b"a picture").unwrap();
    assert_eq!(path.as_str(), format!(".polywright/local/blobs/{sha}"));
    assert_eq!(Some(path), blob_path(&sha));
    let file = temp.path().join(path_str(&sha));
    let written = std::fs::metadata(&file).unwrap().modified().unwrap();
    store.put_blob(&sha, b"a picture").unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        written
    );
    assert_eq!(store.load_blob(&sha).unwrap(), Some(b"a picture".to_vec()));
    std::fs::write(&file, b"tampered").unwrap();
    assert_eq!(variant(&store.load_blob(&sha).unwrap_err()), "Invalid");
}

fn path_str(sha: &str) -> String {
    format!(".polywright/local/blobs/{sha}")
}

#[test]
fn the_blob_cache_refuses_a_name_that_is_not_the_bytes_hash() {
    let (_temp, store) = initialized();
    assert_eq!(blob_path("nope"), None);
    let wrong = sha256_hex(b"other");
    let error = store.put_blob(&wrong, b"a picture").unwrap_err();
    assert!(
        error.to_string().contains("the bytes' SHA-256 is"),
        "{error}"
    );
    for bad in ["nope", "../x", &sha256_hex(b"x").to_uppercase()] {
        assert_eq!(variant(&store.put_blob(bad, b"x").unwrap_err()), "Invalid");
        assert_eq!(variant(&store.load_blob(bad).unwrap_err()), "Invalid");
    }
}

#[test]
fn the_blob_cache_reports_what_it_could_not_write_or_read() {
    let (temp, store) = initialized();
    let sha = sha256_hex(b"x");
    let polywright = temp.path().join(".polywright");
    std::fs::remove_file(polywright.join(GITIGNORE_FILE)).unwrap();
    std::fs::create_dir(polywright.join(GITIGNORE_FILE)).unwrap();
    assert_eq!(variant(&store.put_blob(&sha, b"x").unwrap_err()), "Io");
    std::fs::remove_dir(polywright.join(GITIGNORE_FILE)).unwrap();
    write(&polywright.join("local/blobs"), "a file");
    assert_eq!(variant(&store.put_blob(&sha, b"x").unwrap_err()), "Io");
    std::fs::remove_file(polywright.join("local/blobs")).unwrap();
    std::fs::create_dir_all(polywright.join("local/blobs").join(&sha)).unwrap();
    assert_eq!(variant(&store.load_blob(&sha).unwrap_err()), "Io");
    let gitignore = std::fs::read_to_string(polywright.join(GITIGNORE_FILE)).unwrap();
    assert!(gitignore.contains("local/"), "{gitignore}");
}

#[test]
fn mime_rows_are_kept_as_a_mime_types_table() {
    let (temp, store) = initialized();
    assert_eq!(store.load_mime_rows().unwrap(), toml::Table::new());
    let rows: toml::Table = toml::from_str(
        "[\"application/x-level+json\"]\nfamily = \"document\"\nextensions = [\"level\"]\n",
    )
    .unwrap();
    store.save_mime_rows(&rows).unwrap();
    let file = temp.path().join(".polywright/mime_types.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("[mime_types.\"application/x-level+json\"]"),
        "{text}"
    );
    assert_eq!(store.load_mime_rows().unwrap(), rows);
    std::fs::write(&file, "other = 1\n").unwrap();
    assert_eq!(store.load_mime_rows().unwrap(), toml::Table::new());
    std::fs::write(&file, "mime_types = 3\n").unwrap();
    let error = store.load_mime_rows().unwrap_err();
    assert!(error.to_string().contains("must be a table"), "{error}");
    std::fs::write(&file, "mime_types = ").unwrap();
    assert_eq!(variant(&store.load_mime_rows().unwrap_err()), "Invalid");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert_eq!(variant(&store.load_mime_rows().unwrap_err()), "Io");
}

#[test]
fn a_store_in_memory_keeps_kinds_items_blobs_and_mime_rows() {
    let store = MemoryStateStore::default();
    store.save_kind(&character()).unwrap();
    assert_eq!(store.load_kinds().unwrap(), vec![character()]);
    store.remove_kind(&id("character")).unwrap();
    assert_eq!(store.load_kinds().unwrap(), vec![]);

    let mira = item("character", "mira");
    let harbor = item("location", "harbor");
    store.save_item(&mira).unwrap();
    store.save_item(&harbor).unwrap();
    assert_eq!(store.load_item(&mira.key()).unwrap(), Some(mira.clone()));
    assert_eq!(
        store.load_items(&id("character")).unwrap(),
        vec![mira.clone()]
    );
    assert_eq!(store.load_all_items().unwrap(), vec![mira.clone(), harbor]);
    store.remove_item(&mira.key()).unwrap();
    assert_eq!(store.load_item(&mira.key()).unwrap(), None);

    let sha = sha256_hex(b"clip");
    assert_eq!(store.load_blob(&sha).unwrap(), None);
    assert_eq!(
        store.put_blob(&sha, b"clip").unwrap().as_str(),
        path_str(&sha)
    );
    assert_eq!(store.load_blob(&sha).unwrap(), Some(b"clip".to_vec()));
    assert_eq!(
        variant(&store.put_blob(&sha, b"other").unwrap_err()),
        "Invalid"
    );
    assert_eq!(
        variant(&store.put_blob("nope", b"other").unwrap_err()),
        "Invalid"
    );

    let rows: toml::Table = toml::from_str("[\"model/x-mesh\"]\nfamily = \"model\"\n").unwrap();
    store.save_mime_rows(&rows).unwrap();
    assert_eq!(store.load_mime_rows().unwrap(), rows);
    assert!(!store.exists());
}

/// A Rust workspace whose crates are adopted in place as items of a
/// `crate` kind.
fn workspace_with_crates() -> (TempProject, FsStateStore) {
    let (temp, store) = initialized();
    polywright_testkit::projects::rust_workspace(temp.path());
    let crate_kind = kind(
        r#"
id = "crate"
name = "Crate"
[[parts]]
name = "manifest"
accepts = ["text/x-toml", "application/toml"]
[[parts]]
name = "source"
accepts = ["text/*"]
many = true
[[parts]]
name = "tests"
accepts = ["image/*"]
many = true
[layout]
folder = "crates"
file = "{id}/{slot}.{ext}"
discover = "crates/*/Cargo.toml"
parts = { manifest = "Cargo.toml", source = "src/**/*.rs", tests = "tests/*.rs" }
"#,
    );
    store.save_kind(&crate_kind).unwrap();
    store.save_kind(&character()).unwrap();
    (temp, store)
}

fn part_paths(item: &ItemRecord) -> Vec<(&str, &str)> {
    item.parts
        .iter()
        .map(|part| (part.slot.as_str(), part.path.as_str()))
        .collect()
}

#[test]
fn a_kind_that_adopts_reads_its_items_in_place() {
    let (_temp, store) = workspace_with_crates();
    let crates = store.load_items(&id("crate")).unwrap();
    let ids: Vec<&str> = crates.iter().map(|item| item.id.0.as_str()).collect();
    assert_eq!(ids, ["gears-cli", "gears-core"]);
    // The tests are Rust sources, which the `tests` slot does not take.
    assert_eq!(
        part_paths(&crates[1]),
        [
            ("manifest", "crates/gears-core/Cargo.toml"),
            ("source", "crates/gears-core/src/lib.rs"),
            ("source", "crates/gears-core/src/wheel.rs"),
        ]
    );
    assert_eq!(crates[1].parts[0].blob.mime_type.as_str(), "text/x-toml");
    // Nothing was written for them.
    assert!(!store.dir().join(ITEMS_DIR).join("crate").exists());
    assert_eq!(
        store
            .load_item(&key("crate", "gears-cli"))
            .unwrap()
            .unwrap()
            .id
            .0,
        "gears-cli"
    );
    assert_eq!(store.load_item(&key("crate", "gears-web")).unwrap(), None);
    assert_eq!(store.load_all_items().unwrap().len(), 2);
}

#[test]
fn a_saved_record_of_an_adopted_item_keeps_its_fields_and_takes_its_files_from_disk() {
    let (temp, store) = workspace_with_crates();
    let mut saved = item("crate", "gears-core");
    saved.parts = Vec::new();
    store.save_item(&saved).unwrap();
    // A record for a crate that is gone keeps what it had.
    let mut gone = item("crate", "gears-old");
    gone.parts = store.load_items(&id("crate")).unwrap()[0].parts.clone();
    store.save_item(&gone).unwrap();
    store.save_item(&item("character", "mira")).unwrap();
    let crates = store.load_items(&id("crate")).unwrap();
    let ids: Vec<&str> = crates.iter().map(|item| item.id.0.as_str()).collect();
    assert_eq!(ids, ["gears-cli", "gears-core", "gears-old"]);
    assert_eq!(crates[1].fields["name"], json!("gears-core"));
    assert_eq!(crates[1].parts.len(), 3);
    assert_eq!(crates[2].parts, gone.parts);
    let loaded = store
        .load_item(&key("crate", "gears-core"))
        .unwrap()
        .unwrap();
    assert_eq!(loaded, crates[1]);
    let old = store
        .load_item(&key("crate", "gears-old"))
        .unwrap()
        .unwrap();
    assert_eq!(old, gone);
    assert_eq!(store.load_all_items().unwrap().len(), 4);
    // A kind that adopts nothing reads only its records.
    assert_eq!(store.load_items(&id("character")).unwrap().len(), 1);
    // A big file stays a project file the item does not list.
    let big = vec![b'a'; usize::try_from(MAX_ADOPTED_BYTES).unwrap() + 1];
    std::fs::write(temp.path().join("crates/gears-cli/src/big.rs"), big).unwrap();
    let cli = store
        .load_item(&key("crate", "gears-cli"))
        .unwrap()
        .unwrap();
    assert_eq!(
        part_paths(&cli),
        [
            ("manifest", "crates/gears-cli/Cargo.toml"),
            ("source", "crates/gears-cli/src/main.rs"),
        ]
    );
}

#[test]
fn adopted_items_are_read_with_the_project_s_own_mime_rows() {
    let (_temp, store) = workspace_with_crates();
    let rows: toml::Table =
        toml::from_str("[\"text/x-rust\"]\nfamily = \"text\"\nextensions = [\"rs\"]\n").unwrap();
    store.save_mime_rows(&rows).unwrap();
    let crates = store.load_items(&id("crate")).unwrap();
    assert_eq!(crates[1].parts[1].blob.mime_type.as_str(), "text/x-rust");
    // Rows that don't load leave the built-in ones.
    let broken: toml::Table = toml::from_str("\"not a type\" = 1\n").unwrap();
    store.save_mime_rows(&broken).unwrap();
    assert_eq!(store.load_items(&id("crate")).unwrap().len(), 2);
}

#[test]
fn an_adopted_item_keeps_the_files_recorded_for_it_besides_its_globs() {
    let (temp, store) = workspace_with_crates();
    let mut core = store
        .load_item(&key("crate", "gears-core"))
        .unwrap()
        .unwrap();
    // A file attached by hand, outside its globs, and one since removed.
    write(&temp.path().join("crates/gears-core/notes.txt"), "notes");
    write(&temp.path().join("crates/gears-core/gone.txt"), "gone");
    let registry = MimeRegistry::builtin();
    for name in ["notes.txt", "gone.txt"] {
        let path = ProjectPath::new(&format!("crates/gears-core/{name}")).unwrap();
        let bytes = std::fs::read(temp.path().join(path.as_str())).unwrap();
        core.parts
            .push(PartRef::detect("source", path, bytes, &registry));
    }
    store.save_item(&core).unwrap();
    std::fs::remove_file(temp.path().join("crates/gears-core/gone.txt")).unwrap();
    let loaded = store
        .load_item(&key("crate", "gears-core"))
        .unwrap()
        .unwrap();
    let paths: Vec<&str> = loaded.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "crates/gears-core/Cargo.toml",
            "crates/gears-core/src/lib.rs",
            "crates/gears-core/src/wheel.rs",
            "crates/gears-core/notes.txt",
        ]
    );
    // Read again, nothing changed: the same parts, from what was hashed.
    assert_eq!(
        store
            .load_item(&key("crate", "gears-core"))
            .unwrap()
            .unwrap(),
        loaded
    );
    // A changed file is hashed again.
    write(
        &temp.path().join("crates/gears-core/src/lib.rs"),
        "pub fn spin() {}\n",
    );
    let changed = store
        .load_item(&key("crate", "gears-core"))
        .unwrap()
        .unwrap();
    assert_ne!(changed.parts[1].blob.sha256, loaded.parts[1].blob.sha256);
}

#[test]
fn an_adopted_item_is_not_removed_its_files_are_the_user_s() {
    let (temp, store) = workspace_with_crates();
    let problem = store.remove_item(&key("crate", "gears-cli")).unwrap_err();
    assert_eq!(variant(&problem), "Invalid");
    assert!(
        problem
            .to_string()
            .contains("crates/gears-cli/, which stay yours")
    );
    assert_eq!(store.load_items(&id("crate")).unwrap().len(), 2);
    // An item of the kind it no longer finds goes.
    store.save_item(&item("crate", "gears-old")).unwrap();
    store.remove_item(&key("crate", "gears-old")).unwrap();
    assert_eq!(store.load_item(&key("crate", "gears-old")).unwrap(), None);
    // So does an item of a kind that adopts nothing.
    store.save_item(&item("character", "mira")).unwrap();
    store.remove_item(&key("character", "mira")).unwrap();
    // A kind whose items are files at the root says so.
    let edits = kind(
        r#"
id = "edit"
name = "Edit"
[layout]
folder = "edits"
discover = "*.toml"
"#,
    );
    store.save_kind(&edits).unwrap();
    let problem = store.remove_item(&key("edit", "Cargo")).unwrap_err();
    assert!(
        problem.to_string().contains("the project's root"),
        "{problem}"
    );
    drop(temp);
}

#[test]
fn an_adopting_kind_whose_mime_rows_are_unreadable_fails_to_read_its_items() {
    let (_temp, store) = workspace_with_crates();
    write(&store.file(MIME_TYPES_FILE), "= not toml");
    let key = key("crate", "gears-core");
    assert_eq!(variant(&store.load_item(&key).unwrap_err()), "Invalid");
    assert_eq!(
        variant(&store.load_items(&id("crate")).unwrap_err()),
        "Invalid"
    );
    assert_eq!(variant(&store.load_all_items().unwrap_err()), "Invalid");
}

#[test]
fn items_cannot_be_read_while_the_kinds_cannot() {
    let (_temp, store) = workspace_with_crates();
    let kinds = store.file(KINDS_DIR);
    std::fs::remove_dir_all(&kinds).unwrap();
    write(&kinds, "a file where the kinds are");
    assert_eq!(
        variant(&store.load_item(&key("crate", "gears-core")).unwrap_err()),
        "Io"
    );
    assert_eq!(variant(&store.load_items(&id("crate")).unwrap_err()), "Io");
    assert_eq!(variant(&store.load_all_items().unwrap_err()), "Io");
}
