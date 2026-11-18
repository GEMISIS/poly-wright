//! Rehearsing changes: judging them as [`super::Store::apply`] would, in
//! order, each on top of the last, without writing anything.
//!
//! An agent's proposals are checked the moment it makes them (its run's
//! scope, the kind's schema, links to items that exist), but placed only
//! when its run is over. A rehearsal answers "would this apply now?" for
//! the whole run so far: the project's kinds and items are copied into
//! memory, each proposal is applied there, and the copy is dropped. Files
//! are read from `files`, the run's copy of the project, where the files
//! it means are; whatever a change would write stays in memory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use panel_spec::path::ProjectPath;

use super::{Applied, Envelope, Refusal, ops};
use crate::backend::{ItemStore, MemoryItems, StoreError, WriteToken};
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};
use crate::log::Log;
use crate::working::{self, WorkingCopy};

/// A working copy key: the item and its slot.
type CopyKey = (ItemKey, String);

/// The project as a rehearsal sees it: a copy in memory over the real
/// one, which is only read.
struct Rehearsal<'a> {
    /// Kinds, items, blobs and mime rows, copied.
    copy: MemoryItems,
    /// The project rehearsed on, for blobs and working copies not copied.
    source: &'a dyn ItemStore,
    /// Where the files the changes name are read.
    files: Option<PathBuf>,
    /// Working copies the rehearsal changed (`None`: removed).
    working: Mutex<BTreeMap<CopyKey, Option<WorkingCopy>>>,
    /// Files the rehearsal wrote (`None`: removed).
    written: Mutex<BTreeMap<String, Option<Vec<u8>>>>,
}

impl<'a> Rehearsal<'a> {
    /// A copy of `source`, reading files from `files`.
    fn of(source: &'a dyn ItemStore, files: Option<&Path>) -> Result<Self, StoreError> {
        let copy = MemoryItems::seeded(
            source.load_kinds()?,
            source.load_all_items()?,
            source.load_mime_rows()?,
        );
        Ok(Self {
            copy,
            source,
            files: files.map(Path::to_path_buf),
            working: Mutex::default(),
            written: Mutex::default(),
        })
    }
}

impl ItemStore for Rehearsal<'_> {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        self.copy.load_kinds()
    }
    fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError> {
        self.copy.write_kind(kind, token)
    }
    fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError> {
        self.copy.delete_kind(id, token)
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        self.copy.load_item(key)
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        self.copy.load_items(kind)
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        self.copy.load_all_items()
    }
    fn write_item(&self, item: &ItemRecord, token: WriteToken) -> Result<(), StoreError> {
        self.copy.write_item(item, token)
    }
    fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError> {
        self.copy.delete_item(key, token)
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.copy.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        match self.copy.blob(sha256) {
            Some(bytes) => Ok(Some(bytes)),
            None => self.source.load_blob(sha256),
        }
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.copy.load_mime_rows()
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.copy.save_mime_rows(rows)
    }
    fn project_root(&self) -> Option<PathBuf> {
        self.files.clone()
    }
    fn load_working(&self, key: &ItemKey, slot: &str) -> Result<Option<WorkingCopy>, StoreError> {
        let changed = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        match changed.get(&(key.clone(), slot.to_owned())) {
            Some(copy) => Ok(copy.clone()),
            None => self.source.load_working(key, slot),
        }
    }
    fn write_working(
        &self,
        key: &ItemKey,
        slot: &str,
        copy: Option<&WorkingCopy>,
        _: WriteToken,
    ) -> Result<(), StoreError> {
        let mut changed = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        changed.insert((key.clone(), slot.to_owned()), copy.cloned());
        Ok(())
    }
    fn read_file(&self, path: &ProjectPath) -> Result<Option<Vec<u8>>, StoreError> {
        let written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(bytes) = written.get(path.as_str()) {
            return Ok(bytes.clone());
        }
        drop(written);
        match working::read_file(self.files.as_deref(), path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => self.source.read_file(path),
        }
    }
    fn write_file(
        &self,
        path: &ProjectPath,
        bytes: &[u8],
        _: WriteToken,
    ) -> Result<(), StoreError> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        written.insert(path.as_str().to_owned(), Some(bytes.to_vec()));
        Ok(())
    }
    // A file a change removes is gone in the rehearsal only: the run's
    // copy of the project keeps it.
    fn remove_file(&self, path: &ProjectPath, _: WriteToken) -> Result<(), StoreError> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        written.insert(path.as_str().to_owned(), None);
        Ok(())
    }
}

/// Judge each of `envelopes` on `backend` as [`super::Store::apply`] would,
/// in order and each on top of the ones before that apply, reading files
/// from `files`; nothing is written, logged or announced. They are one
/// run's changes: one guarded by a version, about an item an earlier one
/// changed, is guarded by the version that left
/// ([`crate::stage::RunVersions`]). When the project can't be read, every
/// change is [`Refusal::Failed`].
pub fn rehearse(
    backend: &dyn ItemStore,
    files: Option<&Path>,
    envelopes: &[Envelope],
) -> Vec<Result<Applied, Refusal>> {
    match Rehearsal::of(backend, files) {
        Ok(rehearsal) => applied(&rehearsal, envelopes),
        Err(error) => {
            let refusal = Refusal::from(error);
            envelopes.iter().map(|_| Err(refusal.clone())).collect()
        }
    }
}

/// The item `key` as `envelopes`, rehearsed on `backend` ([`rehearse`]),
/// leave it: what a run's proposals make of it before they are placed (a
/// proposed item with its fields, a field change applied). A change that
/// would be refused changes nothing. `None` when it has no record then.
///
/// # Errors
///
/// The project can't be read.
pub fn rehearsed_item(
    backend: &dyn ItemStore,
    files: Option<&Path>,
    envelopes: &[Envelope],
    key: &ItemKey,
) -> Result<Option<ItemRecord>, StoreError> {
    let rehearsal = Rehearsal::of(backend, files)?;
    applied(&rehearsal, envelopes);
    rehearsal.load_item(key)
}

/// Apply each of `envelopes` to `rehearsal`, in order, each guarded by the
/// version the ones before left: what each came to.
fn applied(rehearsal: &Rehearsal<'_>, envelopes: &[Envelope]) -> Vec<Result<Applied, Refusal>> {
    let log = Log::for_root(None);
    let mut versions = crate::stage::RunVersions::default();
    envelopes
        .iter()
        .map(|envelope| {
            let mut envelope = envelope.clone();
            versions.guard(&mut envelope);
            let result = ops::apply(rehearsal, &log, &envelope).map(|(applied, _)| applied);
            if let Ok(applied) = &result {
                versions.applied(applied);
            }
            result
        })
        .collect()
}

impl super::Store {
    /// [`rehearse`] on this store.
    pub fn rehearse(
        &self,
        files: Option<&Path>,
        envelopes: &[Envelope],
    ) -> Vec<Result<Applied, Refusal>> {
        rehearse(self.backend(), files, envelopes)
    }

    /// [`rehearsed_item`] on this store.
    ///
    /// # Errors
    ///
    /// The project can't be read.
    pub fn rehearsed_item(
        &self,
        files: Option<&Path>,
        envelopes: &[Envelope],
        key: &ItemKey,
    ) -> Result<Option<ItemRecord>, StoreError> {
        rehearsed_item(self.backend(), files, envelopes, key)
    }
}

#[cfg(test)]
mod tests {
    use panel_spec::error::ErrorCode;
    use panel_spec::slice::{EditLayer, LayerKind, Mutation};
    use serde_json::json;

    use super::*;
    use crate::fixture_tests::{create, env, fields, project};
    use crate::store::RunScope;

    fn make(kind: &str, id: &str) -> Envelope {
        env(Mutation::CreateItem {
            kind: kind.to_owned(),
            id: Some(id.to_owned()),
            fields: fields(json!({})),
        })
    }

    #[test]
    fn changes_are_judged_in_order_and_nothing_is_written() {
        let p = project();
        create(&p.store, "character", "mira", json!({"name": "Mira"})).unwrap();
        let before = p.store.log().entries().unwrap().len();
        let link = env(Mutation::AddLink {
            from: "shot/a".to_owned(),
            link: "cast".to_owned(),
            to: "character/mira".to_owned(),
        });
        let results = p
            .store
            .rehearse(None, &[link.clone(), make("shot", "a"), link]);
        assert_eq!(
            results[0].as_ref().unwrap_err().code(),
            ErrorCode::BindingUnresolvable
        );
        assert_eq!(
            results[1].as_ref().unwrap().created.as_deref(),
            Some("shot/a")
        );
        // Once the shot is made, in the rehearsal, it links.
        results[2].as_ref().unwrap();
        assert_eq!(p.store.log().entries().unwrap().len(), before);
        assert!(
            p.store
                .backend()
                .load_item(&ItemKey::parse("shot/a").unwrap())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_run_changes_one_item_twice_on_its_own_changes_version() {
        let p = project();
        create(&p.store, "character", "mira", json!({"name": "Mira"})).unwrap();
        let set = |value: &str| {
            env(Mutation::SetField {
                item: "character/mira".to_owned(),
                path: "/role".to_owned(),
                value: json!(value),
            })
            .base(1)
        };
        let results = p.store.rehearse(None, &[set("a"), set("b")]);
        assert!(results.iter().all(Result::is_ok), "{results:?}");
        // Fed an older version, both are held.
        let old = |value: &str| set(value).base(0);
        let held = p.store.rehearse(None, &[old("a"), old("b")]);
        assert!(held.iter().all(|r| matches!(r, Err(Refusal::Held { .. }))));
        // Unguarded, they stay unguarded.
        let free = env(Mutation::SetField {
            item: "character/mira".to_owned(),
            path: "/role".to_owned(),
            value: json!("c"),
        });
        assert!(
            p.store
                .rehearse(None, &[set("a"), free])
                .iter()
                .all(Result::is_ok)
        );
    }

    #[test]
    fn a_run_out_of_scope_is_refused_as_it_would_be() {
        let p = project();
        let scope = RunScope {
            create_kinds: ["shot".to_owned()].into(),
            ..RunScope::default()
        };
        let results = p.store.rehearse(
            None,
            &[
                make("character", "x").scope(scope.clone()),
                make("shot", "b").scope(scope),
            ],
        );
        assert_eq!(
            results[0].as_ref().unwrap_err().code(),
            ErrorCode::OutOfScope
        );
        assert!(results[1].is_ok());
    }

    #[test]
    fn files_are_read_from_the_runs_copy_and_layers_stay_in_memory() {
        let p = project();
        create(&p.store, "character", "mira", json!({"name": "Mira"})).unwrap();
        let copy = tempfile::tempdir().unwrap();
        let png = image_png();
        std::fs::create_dir_all(copy.path().join("art")).unwrap();
        std::fs::write(copy.path().join("art/mira.png"), &png).unwrap();
        let set = env(Mutation::SetAsset {
            item: "character/mira".to_owned(),
            slot: "sheet".to_owned(),
            path: "art/mira.png".to_owned(),
        });
        let layer = |id: &str| {
            env(Mutation::AddEditLayer {
                item: "character/mira".to_owned(),
                slot: "sheet".to_owned(),
                layer: EditLayer {
                    id: id.to_owned(),
                    kind: LayerKind::Strokes,
                    payload: json!({"ops": []}),
                    visible: true,
                },
            })
        };
        let commit = env(Mutation::CommitAsset {
            item: "character/mira".to_owned(),
            slot: "sheet".to_owned(),
        });
        let discard = env(Mutation::DiscardWorkingCopy {
            item: "character/mira".to_owned(),
            slot: "sheet".to_owned(),
        });
        let results = p.store.rehearse(
            Some(copy.path()),
            &[set, layer("a"), layer("a"), commit, layer("b"), discard],
        );
        results[0].as_ref().unwrap();
        results[1].as_ref().unwrap();
        // The rehearsal remembers its own layer.
        assert_eq!(
            results[2].as_ref().unwrap_err().code(),
            ErrorCode::SchemaViolation
        );
        results[3].as_ref().unwrap();
        results[4].as_ref().unwrap();
        results[5].as_ref().unwrap();
        // The project has none of it: no file, no copy.
        assert!(!p.root().join("art/mira.png").exists());
        let key = ItemKey::parse("character/mira").unwrap();
        assert_eq!(p.store.backend().load_working(&key, "sheet").unwrap(), None);
        assert!(
            p.store
                .backend()
                .load_item(&key)
                .unwrap()
                .unwrap()
                .parts
                .is_empty()
        );
    }

    #[test]
    fn blobs_and_files_fall_back_to_the_project() {
        let p = project();
        p.file("art/a.png", &image_png());
        let sha = leviath_core::mime::sha256_hex(b"kept");
        p.store.backend().put_blob(&sha, b"kept").unwrap();
        let rehearsal = Rehearsal::of(p.store.backend(), None).unwrap();
        assert_eq!(
            rehearsal.load_blob(&sha).unwrap().as_deref(),
            Some(&b"kept"[..])
        );
        assert_eq!(rehearsal.project_root(), None);
        let path = ProjectPath::new("art/a.png").unwrap();
        // With no copy of its own, a file is the project's.
        assert_eq!(rehearsal.read_file(&path).unwrap(), Some(image_png()));
        let mine = leviath_core::mime::sha256_hex(b"mine");
        rehearsal.put_blob(&mine, b"mine").unwrap();
        assert_eq!(
            rehearsal.load_blob(&mine).unwrap().as_deref(),
            Some(&b"mine"[..])
        );
        rehearsal.save_mime_rows(&toml::Table::new()).unwrap();
        let memo = env(Mutation::RegisterType {
            kind: "memo".to_owned(),
            definition: json!({"id": "memo", "name": "Memo"}),
        });
        assert!(rehearse(p.store.backend(), None, &[memo])[0].is_ok());
        let id = KindId::new("shot").unwrap();
        assert!(rehearsal.load_items(&id).unwrap().is_empty());
        rehearsal.delete_kind(&id, WriteToken::new()).unwrap();
        let key = ItemKey::parse("shot/x").unwrap();
        rehearsal.delete_item(&key, WriteToken::new()).unwrap();
        assert!(p.store.catalog().unwrap().get("shot").is_some());
    }

    #[test]
    fn a_project_that_cant_be_read_fails_every_change() {
        let temp = tempfile::tempdir().unwrap();
        let items = crate::backend::FsItems::new(temp.path());
        std::fs::create_dir_all(items.dir()).unwrap();
        std::fs::write(items.dir().join("mime_types.toml"), "not = [toml").unwrap();
        let results = rehearse(&items, None, &[make("shot", "a"), make("shot", "b")]);
        assert!(
            results
                .iter()
                .all(|r| matches!(r, Err(Refusal::Failed { .. })))
        );
        let key = ItemKey::parse("shot/a").unwrap();
        assert!(rehearsed_item(&items, None, &[make("shot", "a")], &key).is_err());
    }

    #[test]
    fn an_item_is_read_as_a_run_s_changes_leave_it() {
        // A run that proposed an item, then a change to its fields, sees it
        // as its changes leave it; a change that would be refused changes
        // nothing; the project itself is untouched.
        let p = project();
        create(&p.store, "character", "mira", json!({"name": "Mira"})).unwrap();
        let shot = ItemKey::parse("shot/a").unwrap();
        let made = env(Mutation::CreateItem {
            kind: "shot".to_owned(),
            id: Some("a".to_owned()),
            fields: fields(json!({"title": "Opening"})),
        });
        let retitled = env(Mutation::SetField {
            item: "shot/a".to_owned(),
            path: "/title".to_owned(),
            value: json!("Close"),
        });
        let refused = env(Mutation::SetField {
            item: "shot/gone".to_owned(),
            path: "/title".to_owned(),
            value: json!("Nowhere"),
        });
        let changes = [made, refused, retitled];
        let seen = p.store.rehearsed_item(None, &changes, &shot).unwrap();
        assert_eq!(seen.unwrap().fields["title"], "Close");
        assert!(p.store.backend().load_item(&shot).unwrap().is_none());
        let mira = ItemKey::parse("character/mira").unwrap();
        let kept = p.store.rehearsed_item(None, &[], &mira).unwrap().unwrap();
        assert_eq!(kept.fields["name"], "Mira");
        let gone = ItemKey::parse("shot/gone").unwrap();
        assert_eq!(p.store.rehearsed_item(None, &changes, &gone).unwrap(), None);
    }

    #[test]
    fn a_source_that_fails_midway_fails_every_change() {
        let p = project();
        for op in ["load_kinds", "load_all_items"] {
            let (faulty, _) = crate::faulty_tests::faulty(&p);
            faulty.fail(op, 0);
            let results = rehearse(faulty.as_ref(), None, &[make("shot", "a")]);
            results[0].as_ref().unwrap_err();
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error() {
        let p = project();
        std::fs::create_dir_all(p.root().join("art/dir.png")).unwrap();
        let rehearsal = Rehearsal::of(p.store.backend(), Some(p.root())).unwrap();
        let path = ProjectPath::new("art/dir.png").unwrap();
        assert!(rehearsal.read_file(&path).is_err());
    }

    fn image_png() -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        let mut bytes = Vec::new();
        picture
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }
}
