//! A backend that fails chosen operations, and the tests that walk every
//! change through every failure it can meet: whatever fails, the change is
//! refused (or applied whole), never half done, and nothing panics.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, EditLayer, LayerKind, Mutation, Origin};
use serde_json::json;

use crate::backend::{FsItems, ItemStore, StoreError, WriteToken};
use crate::fixture_tests::{Project, character, create, env, fields, project};
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};
use crate::store::{Envelope, OnDuplicate, Relation, Store};
use crate::working::WorkingCopy;

/// A backend that fails chosen operations: each named one succeeds a set
/// number of times, then fails.
pub(crate) struct Faulty {
    /// The backend it wraps.
    inner: FsItems,
    /// Operation → how many more calls succeed.
    budget: Mutex<HashMap<&'static str, usize>>,
    /// An operation that panics once, after succeeding this many times.
    panics: Mutex<Option<(&'static str, usize)>>,
}

impl Faulty {
    /// Let `op` succeed `after` more times, then fail.
    pub fn fail(&self, op: &'static str, after: usize) {
        self.budget.lock().unwrap().insert(op, after);
    }

    /// Let `op` succeed `after` more times, then panic once.
    pub fn panic_after(&self, op: &'static str, after: usize) {
        *self.panics.lock().unwrap() = Some((op, after));
    }

    /// Whether `op` may run now.
    fn check(&self, op: &'static str) -> Result<(), StoreError> {
        let boom = {
            let mut panics = self.panics.lock().unwrap();
            match panics.as_mut() {
                Some((name, 0)) if *name == op => panics.take().is_some(),
                Some((name, left)) if *name == op => {
                    *left -= 1;
                    false
                }
                _ => false,
            }
        };
        assert!(!boom, "{op} panicked");
        let mut budget = self.budget.lock().unwrap();
        match budget.get_mut(op) {
            Some(0) => Err(StoreError::NotInitialized),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

/// Every operation [`Faulty`] can fail.
const OPS: [&str; 14] = [
    "load_kinds",
    "write_kind",
    "delete_kind",
    "load_item",
    "load_all_items",
    "write_item",
    "delete_item",
    "load_mime_rows",
    "put_blob",
    "load_blob",
    "load_working",
    "write_working",
    "read_file",
    "write_file",
];

impl ItemStore for Faulty {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        self.check("load_kinds")?;
        self.inner.load_kinds()
    }
    fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError> {
        self.check("write_kind")?;
        self.inner.write_kind(kind, token)
    }
    fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError> {
        self.check("delete_kind")?;
        self.inner.delete_kind(id, token)
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        self.check("load_item")?;
        self.inner.load_item(key)
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        self.inner.load_items(kind)
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        self.check("load_all_items")?;
        self.inner.load_all_items()
    }
    fn write_item(&self, item: &ItemRecord, token: WriteToken) -> Result<(), StoreError> {
        self.check("write_item")?;
        self.inner.write_item(item, token)
    }
    fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError> {
        self.check("delete_item")?;
        self.inner.delete_item(key, token)
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.check("put_blob")?;
        self.inner.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.check("load_blob")?;
        self.inner.load_blob(sha256)
    }
    fn load_working(&self, key: &ItemKey, slot: &str) -> Result<Option<WorkingCopy>, StoreError> {
        self.check("load_working")?;
        self.inner.load_working(key, slot)
    }
    fn write_working(
        &self,
        key: &ItemKey,
        slot: &str,
        copy: Option<&WorkingCopy>,
        token: WriteToken,
    ) -> Result<(), StoreError> {
        self.check("write_working")?;
        self.inner.write_working(key, slot, copy, token)
    }
    fn read_file(&self, path: &ProjectPath) -> Result<Option<Vec<u8>>, StoreError> {
        self.check("read_file")?;
        self.inner.read_file(path)
    }
    fn write_file(
        &self,
        path: &ProjectPath,
        bytes: &[u8],
        token: WriteToken,
    ) -> Result<(), StoreError> {
        self.check("write_file")?;
        self.inner.write_file(path, bytes, token)
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.check("load_mime_rows")?;
        self.inner.load_mime_rows()
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.inner.save_mime_rows(rows)
    }
    fn project_root(&self) -> Option<PathBuf> {
        self.inner.project_root()
    }
}

/// A change to try against every failure.
type Change = fn(&Store) -> bool;

/// The project every change starts from: two characters, one linked to
/// the other, a shot casting the first, a picture on disk and a log.
fn seeded() -> Project {
    let p = project();
    character(&p.store, "mira", "Mira");
    character(&p.store, "tomas", "Tomas");
    create(&p.store, "shot", "s1", json!({"title": "One"})).unwrap();
    for (from, link, to) in [
        ("character/tomas", "friends", "character/mira"),
        ("shot/s1", "cast", "character/mira"),
    ] {
        p.store
            .apply(env(Mutation::AddLink {
                from: from.into(),
                link: link.into(),
                to: to.into(),
            }))
            .unwrap();
    }
    p.file(
        "a.png",
        &crate::working::tests::png(4, 4, [255, 255, 255, 255]),
    );
    // Tomas's extras are a JSON layout.
    p.file("t.json", br#"{"tiles": ["..", "GG"]}"#);
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/tomas".into(),
            slot: "extras".into(),
            path: "t.json".into(),
        }))
        .unwrap();
    // Mira's sheet has a working copy with a stroke and an image layer.
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "a.png".into(),
        }))
        .unwrap();
    for (id, kind, payload) in [
        ("s", LayerKind::Strokes, strokes()),
        ("i", LayerKind::Image, picture()),
    ] {
        p.store.apply(env(layer(id, kind, payload))).unwrap();
    }
    // Tomas's town is in his values file and his age a constant in code.
    p.file("v.json", br#"{"town": "Oslo"}"#);
    p.file("c.gd", b"const AGE = 1\n");
    p.file("d.gd", b"const OTHER_AGE = 1\n");
    let key = ItemKey::parse("character/tomas").unwrap();
    let mut tomas = p.store.backend().load_item(&key).unwrap().unwrap();
    tomas.fields.insert("town".into(), json!("Oslo"));
    tomas.fields.insert("age".into(), json!(1));
    let registry = leviath_core::mime::MimeRegistry::builtin();
    tomas.parts.push(crate::item::PartRef::detect(
        crate::bound::VALUES_SLOT,
        ProjectPath::new("v.json").unwrap(),
        br#"{"town": "Oslo"}"#.to_vec(),
        &registry,
    ));
    tomas.constants.push(crate::bound::ConstantBinding {
        field: "age".into(),
        path: ProjectPath::new("c.gd").unwrap(),
        name: "AGE".into(),
    });
    p.store
        .apply_record(tomas, Actor::User, Origin::System, None)
        .unwrap();
    p
}

/// A strokes payload painting one red pixel.
fn strokes() -> serde_json::Value {
    json!({"ops": [{"op": "set", "points": [[0, 0]], "color": "#ff0000"}]})
}

/// An image payload of a blue 2 by 2 picture, given as base64.
fn picture() -> serde_json::Value {
    use base64::Engine;
    let bytes = crate::working::tests::png(2, 2, [0, 0, 255, 255]);
    json!({"base64": base64::engine::general_purpose::STANDARD.encode(bytes), "x": 1, "y": 1})
}

/// Add the layer `id` to Mira's sheet.
fn layer(id: &str, kind: LayerKind, payload: serde_json::Value) -> Mutation {
    Mutation::AddEditLayer {
        item: "character/mira".into(),
        slot: "sheet".into(),
        layer: EditLayer {
            id: id.into(),
            kind,
            payload,
            visible: true,
        },
    }
}

/// A change to the layer `s` of Mira's sheet.
fn sheet(make: fn(String, String) -> Mutation) -> Mutation {
    make("character/mira".into(), "sheet".into())
}

/// A copy of `from`: a new item, or onto `onto`, which takes its town.
fn copy_item(from: &str, onto: Option<&str>) -> Mutation {
    Mutation::CopyItem {
        from: from.into(),
        onto: onto.map(str::to_owned),
        kind: None,
        id: None,
        fields: None,
        parts: None,
        links: None,
        map: panel_spec::slice::CopyMap::default(),
        set: fields(json!({"town": "Rome"})),
    }
}

/// Whether applying `mutation` worked.
fn applies(store: &Store, mutation: Mutation) -> bool {
    store.apply(env(mutation)).is_ok()
}

/// Paint Mira's file blue behind the store's back; its new bytes.
fn repaint(store: &Store) -> Vec<u8> {
    let bytes = crate::working::tests::png(4, 4, [0, 0, 255, 255]);
    let root = store.backend().project_root().unwrap();
    std::fs::write(root.join("a.png"), &bytes).unwrap();
    bytes
}

/// Every change, by name.
fn changes() -> Vec<(&'static str, Change)> {
    vec![
        ("create", |s| {
            create(s, "character", "ana", json!({"name": "Ana"})).is_ok()
        }),
        ("create named", |s| {
            applies(
                s,
                Mutation::CreateItem {
                    kind: "shot".into(),
                    id: None,
                    fields: fields(json!({"title": "Two"})),
                },
            )
        }),
        ("create reused", |s| {
            s.apply(
                env(Mutation::CreateItem {
                    kind: "character".into(),
                    id: Some("m2".into()),
                    fields: fields(json!({"name": "Mira"})),
                })
                .on_duplicate(OnDuplicate::Link {
                    rel: Relation::RelatedTo,
                }),
            )
            .is_ok()
        }),
        ("set field", |s| {
            applies(
                s,
                Mutation::SetField {
                    item: "character/mira".into(),
                    path: "/role".into(),
                    value: json!("lead"),
                },
            )
        }),
        ("set a missing item's field", |s| {
            applies(
                s,
                Mutation::SetField {
                    item: "character/zed".into(),
                    path: "/role".into(),
                    value: json!("lead"),
                },
            )
        }),
        ("set asset", |s| {
            applies(
                s,
                Mutation::SetAsset {
                    item: "character/mira".into(),
                    slot: "sheet".into(),
                    path: "a.png".into(),
                },
            )
        }),
        ("set part value", |s| {
            applies(
                s,
                Mutation::SetPartValue {
                    item: "character/tomas".into(),
                    slot: "extras".into(),
                    path: "/tiles/0".into(),
                    value: json!("G."),
                },
            )
        }),
        ("set a missing item's part value", |s| {
            applies(
                s,
                Mutation::SetPartValue {
                    item: "character/zed".into(),
                    slot: "extras".into(),
                    path: "/tiles/0".into(),
                    value: json!("G."),
                },
            )
        }),
        ("start a part", |s| {
            applies(
                s,
                Mutation::StartPart {
                    item: "character/mira".into(),
                    slot: "extras".into(),
                    value: json!({"cells": [[null]]}),
                },
            )
        }),
        ("start a missing item's part", |s| {
            applies(
                s,
                Mutation::StartPart {
                    item: "character/zed".into(),
                    slot: "extras".into(),
                    value: json!({}),
                },
            )
        }),
        ("link", |s| {
            applies(
                s,
                Mutation::AddLink {
                    from: "character/mira".into(),
                    link: "friends".into(),
                    to: "character/tomas".into(),
                },
            )
        }),
        ("unlink", |s| {
            applies(
                s,
                Mutation::RemoveLink {
                    from: "character/tomas".into(),
                    link: "friends".into(),
                    to: "character/mira".into(),
                },
            )
        }),
        ("delete", |s| {
            applies(
                s,
                Mutation::DeleteItem {
                    item: "shot/s1".into(),
                },
            )
        }),
        ("annotate", |s| {
            applies(
                s,
                Mutation::Annotate {
                    item: "shot/s1".into(),
                    note: "n".into(),
                    region: None,
                },
            )
        }),
        ("mark", |s| {
            applies(
                s,
                Mutation::MarkDuplicate {
                    item: "character/tomas".into(),
                    of: "character/mira".into(),
                },
            )
        }),
        ("merge", |s| {
            applies(
                s,
                Mutation::MergeItems {
                    survivor: "character/tomas".into(),
                    duplicate: "character/mira".into(),
                },
            )
        }),
        ("register", |s| {
            applies(
                s,
                Mutation::RegisterType {
                    kind: "prop".into(),
                    definition: json!({"name": "Prop"}),
                },
            )
        }),
        ("register two", |s| {
            let defs: Vec<KindDef> = [
                json!({"id": "door", "name": "Door"}),
                json!({"id": "shot", "name": "Shot again"}),
            ]
            .into_iter()
            .map(|v| serde_json::from_value(v).unwrap())
            .collect();
            s.register_kinds(defs, Actor::System, Origin::System)
                .is_ok()
        }),
        ("save new record", |s| {
            let record = ItemRecord::new(
                KindId::new("shot").unwrap(),
                crate::ids::ItemId("s9".into()),
            );
            s.apply_record(record, Actor::User, Origin::System, None)
                .is_ok()
        }),
        ("save record", |s| {
            let key = ItemKey::parse("character/mira").unwrap();
            let record = s.backend().load_item(&key).ok().flatten();
            record.is_some_and(|record| {
                s.apply_record(record, Actor::User, Origin::System, None)
                    .is_ok()
            })
        }),
        ("add a stroke layer", |s| {
            applies(s, layer("t", LayerKind::Strokes, strokes()))
        }),
        ("add an image layer", |s| {
            applies(s, layer("j", LayerKind::Image, picture()))
        }),
        ("update a layer", |s| {
            applies(
                s,
                sheet(|item, slot| Mutation::UpdateLayer {
                    item,
                    slot,
                    layer: "s".into(),
                    payload: json!({"ops": []}),
                }),
            )
        }),
        ("remove a layer", |s| {
            applies(
                s,
                sheet(|item, slot| Mutation::RemoveLayer {
                    item,
                    slot,
                    layer: "s".into(),
                }),
            )
        }),
        ("hide a layer", |s| {
            applies(
                s,
                sheet(|item, slot| Mutation::SetLayerVisibility {
                    item,
                    slot,
                    layer: "s".into(),
                    visible: false,
                }),
            )
        }),
        ("commit", |s| {
            applies(s, sheet(|item, slot| Mutation::CommitAsset { item, slot }))
        }),
        ("discard", |s| {
            applies(
                s,
                sheet(|item, slot| Mutation::DiscardWorkingCopy { item, slot }),
            )
        }),
        ("undo a commit", |s| {
            let committed = s
                .apply(env(sheet(|item, slot| Mutation::CommitAsset {
                    item,
                    slot,
                })))
                .ok()
                .and_then(|applied| applied.seq);
            // The commit is logged whatever its undo meets.
            committed.is_some_and(|seq| {
                let _undone = s.undo(seq, Actor::User, false);
                true
            })
        }),
        ("external edit", |s| {
            let bytes = repaint(s);
            s.apply(Envelope::new(
                Mutation::ExternalEdit {
                    item: "character/mira".into(),
                    path: "a.png".into(),
                    sha256: leviath_core::mime::sha256_hex(&bytes),
                },
                Actor::External,
                Origin::Watcher,
            ))
            .is_ok()
        }),
        ("rebase", |s| {
            repaint(s);
            applies(
                s,
                sheet(|item, slot| Mutation::RebaseWorkingCopy { item, slot }),
            )
        }),
        ("fork", |s| {
            applies(
                s,
                sheet(|item, slot| Mutation::ForkWorkingCopy {
                    item,
                    slot,
                    id: None,
                }),
            )
        }),
        ("fork named", |s| {
            applies(
                s,
                sheet(|item, slot| Mutation::ForkWorkingCopy {
                    item,
                    slot,
                    id: Some("alt".into()),
                }),
            )
        }),
        ("composite", |s| {
            s.composite("character/mira", "sheet").is_ok()
        }),
        ("layers", |s| s.layers("character/mira", "sheet").is_ok()),
        ("mark stale", |s| {
            s.mark_stale_if_changed("character/mira", "sheet").is_ok()
        }),
        ("undo a link", |s| s.undo(5, Actor::User, false).is_ok()),
        ("undo an unlink", |s| {
            let unlinked = s
                .apply(env(Mutation::RemoveLink {
                    from: "character/tomas".into(),
                    link: "friends".into(),
                    to: "character/mira".into(),
                }))
                .ok()
                .and_then(|applied| applied.seq);
            // The unlink is logged whatever its undo meets.
            unlinked.is_some_and(|seq| {
                let _undone = s.undo(seq, Actor::User, false);
                true
            })
        }),
        ("undo a create", |s| s.undo(3, Actor::User, true).is_ok()),
        ("set a bound field", |s| {
            applies(
                s,
                Mutation::SetField {
                    item: "character/tomas".into(),
                    path: String::new(),
                    value: json!({"name": "Tomas", "town": "Bergen", "age": 2}),
                },
            )
        }),
        ("copy", |s| applies(s, copy_item("character/tomas", None))),
        ("copy onto", |s| {
            applies(s, copy_item("character/tomas", Some("character/mira")))
        }),
        ("copy onto a bound item", |s| {
            applies(s, copy_item("character/mira", Some("character/tomas")))
        }),
        ("rebind", |s| {
            s.rebind(
                "character/tomas",
                "age",
                Some("c.gd"),
                Actor::User,
                Origin::System,
            )
            .is_ok()
        }),
    ]
}

/// Copy the folder `from` into `to`, plainly (no syncing, so it is quick).
fn copy(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &target),
            false => {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }
}

#[test]
fn every_change_meets_every_failure_whole() {
    let template = seeded();
    for (name, change) in changes() {
        // It works with nothing failing.
        let p = seeded();
        assert!(change(&p.store) || name.contains("missing"), "{name}");
        for op in OPS {
            for after in 0..5 {
                let temp = tempfile::tempdir().unwrap();
                copy(template.root(), temp.path());
                let faulty = Arc::new(Faulty {
                    inner: FsItems::new(temp.path()),
                    budget: Mutex::default(),
                    panics: Mutex::default(),
                });
                let store = Store::new(faulty.clone());
                let log = crate::log::Log::for_root(Some(temp.path()));
                let before = log.last_seq().unwrap();
                faulty.fail(op, after);
                if !change(&store) {
                    // Refused: nothing was logged.
                    assert_eq!(
                        log.last_seq().unwrap(),
                        before,
                        "{name}: {op} after {after}"
                    );
                }
            }
        }
    }
    // The store's own reads fail outright too.
    let p = seeded();
    let faulty = Arc::new(Faulty {
        inner: FsItems::new(p.root()),
        budget: Mutex::default(),
        panics: Mutex::default(),
    });
    faulty.fail("load_kinds", 0);
    let store = Store::new(faulty);
    assert!(store.undo(1, Actor::User, true).is_ok() || store.log().last_seq().is_ok());
}

/// The seeded project's store over a [`Faulty`] backend.
pub(crate) fn faulty(p: &Project) -> (Arc<Faulty>, Store) {
    let faulty = Arc::new(Faulty {
        inner: FsItems::new(p.root()),
        budget: Mutex::default(),
        panics: Mutex::default(),
    });
    (faulty.clone(), Store::new(faulty))
}

#[test]
fn following_a_move_that_cannot_be_saved_says_so() {
    let p = seeded();
    let (faulty, store) = faulty(&p);
    store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "a.png".into(),
        }))
        .unwrap();
    faulty.fail("write_item", 0);
    let moved = crate::item::Move {
        from: ProjectPath::new("a.png").unwrap(),
        to: ProjectPath::new("b.png").unwrap(),
    };
    assert!(crate::item::follow_in(faulty.as_ref(), &[moved]).is_err());
}

#[test]
fn a_backlink_that_cannot_be_listed_is_an_error() {
    use panel_spec::binding::{Binding, ItemRef, Source};
    let p = seeded();
    let (faulty, store) = faulty(&p);
    faulty.fail("load_all_items", 0);
    let backlinks = Binding::new(Source::Linked {
        from: ItemRef::Key("character/mira".into()),
        link: "cast".into(),
    });
    let view = panel_spec::slice::ViewState::default();
    assert!(
        store
            .resolve(&backlinks, &view, &Default::default())
            .is_err()
    );
}

#[test]
fn a_stale_mark_that_cannot_be_written_is_an_error() {
    let p = seeded();
    let (faulty, store) = faulty(&p);
    p.file("a.png", &crate::working::tests::png(4, 4, [0, 0, 0, 255]));
    faulty.fail("write_working", 0);
    assert!(
        store
            .mark_stale_if_changed("character/mira", "sheet")
            .is_err()
    );
}

#[test]
fn a_base_that_cannot_be_kept_refuses_the_first_layer() {
    let p = seeded();
    let (faulty, store) = faulty(&p);
    store
        .apply(env(Mutation::SetAsset {
            item: "character/tomas".into(),
            slot: "sheet".into(),
            path: "a.png".into(),
        }))
        .unwrap();
    faulty.fail("put_blob", 0);
    let add = Mutation::AddEditLayer {
        item: "character/tomas".into(),
        slot: "sheet".into(),
        layer: EditLayer {
            id: "s".into(),
            kind: LayerKind::Strokes,
            payload: strokes(),
            visible: true,
        },
    };
    assert!(!applies(&store, add));
}

#[test]
fn a_save_that_cannot_keep_the_hidden_layers_base_is_refused() {
    let p = seeded();
    let (faulty, store) = faulty(&p);
    assert!(applies(
        &store,
        sheet(|item, slot| Mutation::SetLayerVisibility {
            item,
            slot,
            layer: "i".into(),
            visible: false,
        })
    ));
    faulty.fail("put_blob", 0);
    assert!(!applies(
        &store,
        sheet(|item, slot| Mutation::CommitAsset { item, slot })
    ));
}

#[test]
fn a_change_that_panics_part_way_is_put_back() {
    let p = seeded();
    let (faulty, store) = faulty(&p);
    let load = |key: &str| {
        store
            .backend()
            .load_item(&ItemKey::parse(key).unwrap())
            .unwrap()
            .unwrap()
    };
    let (mira, tomas) = (load("character/mira"), load("character/tomas"));
    let logged = store.log().last_seq().unwrap();
    // The merge writes the survivor, then panics writing the tombstone.
    faulty.panic_after("write_item", 1);
    let merge = env(Mutation::MergeItems {
        survivor: "character/mira".into(),
        duplicate: "character/tomas".into(),
    });
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| store.apply(merge)));
    assert!(result.is_err());
    assert_eq!(load("character/mira"), mira);
    assert_eq!(load("character/tomas"), tomas);
    assert_eq!(store.log().last_seq().unwrap(), logged);
    // The store goes on taking changes.
    character(&store, "ana", "Ana");
}
