use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use leviath_core::mime::{MimeRegistry, sha256_hex};
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Mutation, Origin};
use serde_json::json;

use super::*;
use crate::backend::{FsItems, ItemStore, StoreError, WriteToken};
use crate::fixture_tests::{env, kinds};
use crate::ids::ItemId;
use crate::item::ItemRecord;
use crate::kind::{KindDef, KindId};
use crate::log::{Entry, Prior};
use crate::store::{Envelope, Store};
use crate::testing::Seed;
use crate::working::WorkingCopy;

/// A project's records, with its files read in as `file/<path>` items
/// the way PolyWright's own view of a project reads them: a file under
/// `ignored/` is not one; one named `big*` carries only the start of its
/// text; one that is not UTF-8 carries none; `gone.txt` is an item whose
/// file went away.
struct WithFiles(FsItems, PathBuf, Mutex<Vec<&'static str>>);

/// A read that fails, for the test that asks for it.
fn broken() -> StoreError {
    StoreError::Invalid {
        path: PathBuf::from("x"),
        message: "broken".to_owned(),
    }
}

impl WithFiles {
    /// Make the reads `what` names fail from now on.
    fn fail(&self, what: &'static str) {
        self.2.lock().unwrap().push(what);
    }

    /// Fails when `what` was asked to.
    fn check(&self, what: &str) -> Result<(), StoreError> {
        match self.2.lock().unwrap().contains(&what) {
            true => Err(broken()),
            false => Ok(()),
        }
    }

    fn file(&self, key: &ItemKey) -> Option<ItemRecord> {
        let path = &key.id.0;
        if key.kind.as_str() != crate::kind::FILE || path.starts_with("ignored/") {
            return None;
        }
        let bytes = match path.as_str() {
            "gone.txt" => b"was here".to_vec(),
            _ => std::fs::read(self.1.join(path)).ok()?,
        };
        let mut record = ItemRecord::new(key.kind.clone(), key.id.clone());
        if path == "merged.txt" {
            record.tombstone = Some(ItemKey::parse("file/scripts/player.gd").unwrap());
        }
        let project = ProjectPath::new(path).unwrap();
        let registry = MimeRegistry::builtin();
        record.parts.push(PartRef::detect(
            "content",
            project,
            bytes.clone(),
            &registry,
        ));
        if let Ok(text) = String::from_utf8(bytes) {
            record.fields.insert("text".into(), json!(text));
            if path.starts_with("big") {
                record.fields.insert("truncated".into(), json!(true));
            }
        }
        Some(record)
    }
}

impl ItemStore for WithFiles {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        self.0.load_kinds()
    }
    fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError> {
        self.0.write_kind(kind, token)
    }
    fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError> {
        self.0.delete_kind(id, token)
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        if key.id.0 == "unreadable.txt" {
            return Err(broken());
        }
        match self.file(key) {
            Some(file) => Ok(Some(file)),
            None if key.kind.as_str() == crate::kind::FILE => Ok(None),
            None => self.0.load_item(key),
        }
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        self.0.load_items(kind)
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        self.check("load_all_items")?;
        // The file's own item listed too, as a view that lists them does.
        let mut items = self.0.load_all_items()?;
        let own = ItemKey::parse("file/scripts/player.gd").unwrap();
        items.extend(self.file(&own));
        Ok(items)
    }
    fn write_item(&self, item: &ItemRecord, token: WriteToken) -> Result<(), StoreError> {
        self.0.write_item(item, token)
    }
    fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError> {
        self.0.delete_item(key, token)
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.0.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.0.load_blob(sha256)
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.check("mime")?;
        self.0.load_mime_rows()
    }
    fn read_file(&self, path: &ProjectPath) -> Result<Option<Vec<u8>>, StoreError> {
        self.check("read_file")?;
        crate::working::read_file(Some(&self.1), path)
    }
    fn load_working(&self, key: &ItemKey, slot: &str) -> Result<Option<WorkingCopy>, StoreError> {
        self.check("load_working")?;
        crate::working::load(Some(&self.1), key, slot)
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.0.save_mime_rows(rows)
    }
    fn project_root(&self) -> Option<PathBuf> {
        Some(self.1.clone())
    }
}

const SCRIPT: &str = "extends CharacterBody2D\nvar speed := 120\n";

/// A project with a script, its store, and the items that keep it.
fn project() -> (tempfile::TempDir, Store, Arc<WithFiles>) {
    let temp = tempfile::tempdir().unwrap();
    let items = FsItems::new(temp.path());
    std::fs::create_dir_all(items.dir()).unwrap();
    for kind in kinds() {
        items.save_kind(&kind).unwrap();
    }
    let file = |path: &str, bytes: &[u8]| {
        let full = temp.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, bytes).unwrap();
    };
    file("scripts/player.gd", SCRIPT.as_bytes());
    file("ignored/notes.txt", b"x");
    file("big.txt", b"start");
    file("merged.txt", b"merged");
    file("art/hero.png", &[0x89, b'P', b'N', b'G', 0xff, 0xfe]);
    let backend = Arc::new(WithFiles(
        items,
        temp.path().to_path_buf(),
        Mutex::default(),
    ));
    let store = Store::new(Arc::clone(&backend) as Arc<dyn ItemStore>);
    (temp, store, backend)
}

fn edit(text: &str, base: &str) -> Envelope {
    env(Mutation::SetFileText {
        item: "file/scripts/player.gd".into(),
        text: text.into(),
        base_sha256: base.into(),
    })
}

fn refused(store: &Store, envelope: Envelope) -> String {
    store.apply(envelope).unwrap_err().to_string()
}

#[test]
fn a_file_s_text_is_written_logged_and_undone() {
    let (temp, store, _) = project();
    let changes = store.subscribe();
    let base = sha256_hex(SCRIPT.as_bytes());
    let mine = format!("{SCRIPT}# hop higher\n");
    let applied = store.apply(edit(&mine, &base)).unwrap();
    let on_disk = std::fs::read_to_string(temp.path().join("scripts/player.gd")).unwrap();
    assert_eq!(on_disk, mine);
    // Its views hear of the file's item.
    assert_eq!(applied.keys, ["file/scripts/player.gd"]);
    let changed = changes.try_recv().unwrap();
    assert_eq!(changed.keys, ["file/scripts/player.gd"]);
    assert_eq!(changed.kinds, ["file"]);
    // The entry names both versions; the old bytes are in the blob cache.
    let seq = applied.seq.unwrap();
    let Some(Entry::Mutation(entry)) = store.log().get(seq).unwrap() else {
        panic!("no entry {seq}");
    };
    assert_eq!(
        entry.inverse,
        [Prior::File {
            path: "scripts/player.gd".into(),
            sha256: base.clone(),
            after_sha256: sha256_hex(mine.as_bytes()),
            existed: true,
        }]
    );
    assert_eq!(
        store.backend().load_blob(&base).unwrap().unwrap(),
        SCRIPT.as_bytes()
    );
    // The same text again writes nothing.
    let same = store
        .apply(edit(&mine, &sha256_hex(mine.as_bytes())))
        .unwrap();
    assert_eq!(same.seq, None);
    // Undo puts the file back, logged as its text put back.
    let undone = store.undo(seq, Actor::User, false).unwrap();
    let on_disk = std::fs::read_to_string(temp.path().join("scripts/player.gd")).unwrap();
    assert_eq!(on_disk, SCRIPT);
    let Some(Entry::Mutation(entry)) = store.log().get(undone.seq.unwrap()).unwrap() else {
        panic!("no undo entry");
    };
    assert_eq!(
        entry.mutation,
        Mutation::SetFileText {
            item: "file/scripts/player.gd".into(),
            text: SCRIPT.into(),
            base_sha256: sha256_hex(mine.as_bytes()),
        }
    );
}

#[test]
fn a_file_changed_on_disk_since_the_edit_started_is_not_overwritten() {
    let (temp, store, _) = project();
    let base = sha256_hex(SCRIPT.as_bytes());
    let theirs = format!("{SCRIPT}# from the editor\n");
    std::fs::write(temp.path().join("scripts/player.gd"), &theirs).unwrap();
    let error = store.apply(edit("mine", &base)).unwrap_err();
    assert_eq!(error.code(), ErrorCode::StaleWorkingCopy);
    assert!(error.to_string().contains("changed on disk"), "{error}");
    let on_disk = std::fs::read_to_string(temp.path().join("scripts/player.gd")).unwrap();
    assert_eq!(on_disk, theirs);
    // From the version it is now, it saves.
    let now = sha256_hex(theirs.as_bytes());
    store.apply(edit("mine", &now)).unwrap();
}

#[test]
fn records_whose_part_is_the_file_take_its_new_version_in_the_same_entry() {
    let (temp, store, backend) = project();
    let path = ProjectPath::new("scripts/player.gd").unwrap();
    let registry = MimeRegistry::builtin();
    let part = PartRef::detect("extras", path, SCRIPT.as_bytes().to_vec(), &registry);
    let record = |id: &str, parts: Vec<PartRef>| {
        let mut record = ItemRecord::new(KindId::new("character").unwrap(), ItemId(id.into()));
        record.fields = crate::fixture_tests::fields(json!({"name": id}));
        record.parts = parts;
        record
    };
    backend
        .0
        .save_item(&record("mira", vec![part.clone()]))
        .unwrap();
    backend
        .0
        .save_item(&record("odo", vec![part.clone()]))
        .unwrap();
    backend.0.save_item(&record("kira", Vec::new())).unwrap();
    let mut gone = record("old", vec![part.clone()]);
    gone.tombstone = Some(ItemKey::parse("character/mira").unwrap());
    backend.0.save_item(&gone).unwrap();
    // Mira has edits staged over the version before.
    let mira = ItemKey::parse("character/mira").unwrap();
    let mut copy = WorkingCopy::over(&sha256_hex(SCRIPT.as_bytes()));
    copy.rev = 1;
    backend
        .0
        .write_working(&mira, "extras", Some(&copy), WriteToken::new())
        .unwrap();
    let mine = "extends Node\n";
    let applied = store
        .apply(edit(mine, &sha256_hex(SCRIPT.as_bytes())))
        .unwrap();
    assert_eq!(
        applied.keys,
        ["file/scripts/player.gd", "character/mira", "character/odo"]
    );
    let sha = sha256_hex(mine.as_bytes());
    for id in ["mira", "odo"] {
        let key = ItemKey::parse(&format!("character/{id}")).unwrap();
        let now = backend.load_item(&key).unwrap().unwrap();
        assert_eq!(now.parts[0].blob.sha256, sha, "{id}");
        assert_eq!(now.version, 2, "{id}");
    }
    let old = backend.0.load_item(&gone.key()).unwrap().unwrap();
    assert_eq!(old.version, gone.version);
    let copy = backend.load_working(&mira, "extras").unwrap().unwrap();
    assert!(copy.stale);
    // The watcher finds nothing to explain.
    assert!(store.check_files().is_empty());
    // Undo puts them all back.
    store
        .undo(applied.seq.unwrap(), Actor::User, false)
        .unwrap();
    let back = backend.load_item(&mira).unwrap().unwrap();
    assert_eq!(back.parts[0].blob.sha256, sha256_hex(SCRIPT.as_bytes()));
    let on_disk = std::fs::read_to_string(temp.path().join("scripts/player.gd")).unwrap();
    assert_eq!(on_disk, SCRIPT);
}

#[test]
fn only_a_person_edits_only_the_project_s_own_text_files() {
    let (_temp, store, _) = project();
    let base = sha256_hex(SCRIPT.as_bytes());
    let by = |actor: Actor| Envelope::new(edit("x", &base).mutation, actor, Origin::System);
    let agent = refused(
        &store,
        by(Actor::Agent {
            id: "a".into(),
            run: None,
        }),
    );
    assert!(agent.contains("land with its task"), "{agent}");
    let set = |item: &str| {
        env(Mutation::SetFileText {
            item: item.into(),
            text: "x".into(),
            base_sha256: base.clone(),
        })
    };
    let cases = [
        ("character/mira", "is not a project file"),
        ("file/.polywright/project.toml", "PolyWright keeps"),
        (
            "file/ignored/notes.txt",
            "is not one of the project's files",
        ),
        ("file/nowhere.txt", "there is no file nowhere.txt"),
        ("file/big.txt", "too large to edit"),
        ("file/art/hero.png", "is not text"),
        ("file/gone.txt", "gone.txt is not there"),
        ("nonsense", "doesn't name an item"),
        ("file/unreadable.txt", "broken"),
        ("file/merged.txt", "was merged into"),
    ];
    for (item, says) in cases {
        let error = refused(&store, set(item));
        assert!(error.contains(says), "{item}: {error}");
    }
    let huge = "x".repeat(MAX_FILE_TEXT_BYTES + 1);
    let error = refused(&store, edit(&huge, &base));
    assert!(error.contains("over the"), "{error}");
    // Its fields are what it is: a panel changes its text, nothing else.
    let field = refused(
        &store,
        env(Mutation::SetField {
            item: "file/scripts/player.gd".into(),
            path: "/text".into(),
            value: json!("x"),
        }),
    );
    assert!(field.contains("changes its text, nothing else"), "{field}");
}

#[test]
fn a_run_s_scope_and_reads_that_fail_refuse_it_whole() {
    let (temp, store, backend) = project();
    let base = sha256_hex(SCRIPT.as_bytes());
    let scoped = edit("x", &base).scope(crate::store::RunScope::default());
    let error = refused(&store, scoped);
    assert!(error.contains("may not change"), "{error}");
    // A record naming the file, so the followers are read.
    let path = ProjectPath::new("scripts/player.gd").unwrap();
    let part = PartRef::detect(
        "extras",
        path,
        SCRIPT.as_bytes().to_vec(),
        &MimeRegistry::builtin(),
    );
    let mut mira = ItemRecord::new(KindId::new("character").unwrap(), ItemId("mira".into()));
    mira.fields = crate::fixture_tests::fields(json!({"name": "Mira"}));
    mira.parts = vec![part];
    backend.0.save_item(&mira).unwrap();
    for what in ["load_working", "load_all_items", "mime", "read_file"] {
        backend.fail(what);
        let error = refused(&store, edit("x", &base));
        assert!(error.contains("broken"), "{what}: {error}");
        let on_disk = std::fs::read_to_string(temp.path().join("scripts/player.gd")).unwrap();
        assert_eq!(on_disk, SCRIPT, "{what}");
    }
}

#[test]
fn a_values_file_edited_as_text_takes_its_item_s_fields_with_it() {
    let (temp, store, _) = project();
    std::fs::create_dir_all(temp.path().join("data")).unwrap();
    std::fs::write(temp.path().join("data/mira.json"), "{\"age\": 30}").unwrap();
    store
        .apply(env(Mutation::CreateItem {
            kind: "character".into(),
            id: Some("mira".into()),
            fields: json!({"name": "Mira", "age": 30})
                .as_object()
                .cloned()
                .unwrap(),
        }))
        .unwrap();
    store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: crate::bound::VALUES_SLOT.into(),
            path: "data/mira.json".into(),
        }))
        .unwrap();
    let save = |text: &str, was: &str| {
        store.apply(env(Mutation::SetFileText {
            item: "file/data/mira.json".into(),
            text: text.into(),
            base_sha256: sha256_hex(was.as_bytes()),
        }))
    };
    save("{\"age\": 31}", "{\"age\": 30}").unwrap();
    let key = ItemKey::parse("character/mira").unwrap();
    let mira = store.backend().load_item(&key).unwrap().unwrap();
    assert_eq!(mira.fields["age"], 31);
    let refused = save("{\"age\": \"x\"}", "{\"age\": 31}").unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("holds character/mira's values"),
        "{refused}"
    );
}
