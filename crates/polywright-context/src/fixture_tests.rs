//! A small project for this crate's tests: characters with an identity, a
//! sheet picture and friends; shots that cast characters; a locked kind,
//! a derived one and an agent-internal one.

use std::sync::Arc;

use panel_spec::slice::{Actor, Mutation, Origin};
use panel_spec::yaml;
use serde_json::{Map, Value, json};

use crate::backend::{FsItems, ItemStore, MemoryItems};
use crate::kind::KindDef;
use crate::store::{Applied, Envelope, Refusal, Store};
use crate::testing::Seed;

/// The project's kinds, as YAML.
const KINDS: [&str; 5] = [
    r#"
id: character
name: Character
identity: [name]
fields:
  type: object
  properties:
    name: { type: string }
    role: { type: string }
    age: { type: integer, title: Age (years) }
    town: { type: string }
    score: { type: number }
parts:
  - { name: sheet, accepts: ["image/*"] }
  - { name: extras, accepts: ["*/*"], many: true }
refs:
  - { name: friends, kind: character, many: true }
  - { name: rival, kind: character }
"#,
    r#"
id: shot
name: Shot
fields:
  type: object
  properties:
    title: { type: string }
parts:
  - { name: frame, accepts: ["image/*"] }
refs:
  - { name: cast, kind: character, many: true }
"#,
    r#"
id: sealed
name: Sealed
policy: locked
fields: { type: object, properties: { name: { type: string } } }
"#,
    r#"
id: digest
name: Digest
policy: derived
fields: { type: object, properties: { text: { type: string } } }
"#,
    r#"
id: note
name: Note
internal: true
fields: { type: object, properties: { title: { type: string }, a: { type: string }, b: { type: string }, c: { type: string } } }
"#,
];

/// The fixture's kinds.
pub(crate) fn kinds() -> Vec<KindDef> {
    KINDS
        .iter()
        .map(|text| yaml::from_yaml(text).unwrap())
        .collect()
}

/// A project on disk with the fixture's kinds, and its store.
pub(crate) struct Project {
    /// Its folder, removed when dropped.
    pub temp: tempfile::TempDir,
    /// Its store.
    pub store: Store,
}

impl Project {
    /// The project's root.
    pub fn root(&self) -> &std::path::Path {
        self.temp.path()
    }

    /// Write `bytes` to the project file `path`.
    pub fn file(&self, path: &str, bytes: &[u8]) {
        let full = self.root().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, bytes).unwrap();
    }
}

/// A fresh project on disk with the fixture's kinds.
pub(crate) fn project() -> Project {
    let temp = tempfile::tempdir().unwrap();
    let items = FsItems::new(temp.path());
    std::fs::create_dir_all(items.dir()).unwrap();
    for kind in kinds() {
        items.save_kind(&kind).unwrap();
    }
    let store = Store::new(Arc::new(items));
    Project { temp, store }
}

/// A store in memory with the fixture's kinds.
pub(crate) fn memory() -> Store {
    let items = MemoryItems::default();
    for kind in kinds() {
        items.save_kind(&kind).unwrap();
    }
    Store::new(Arc::new(items))
}

/// `mutation` from the panel `p`, by the user.
pub(crate) fn env(mutation: Mutation) -> Envelope {
    Envelope::new(mutation, Actor::User, Origin::Panel { id: "p".to_owned() })
}

/// `value`'s object.
pub(crate) fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// Create `kind/id` with `value`'s fields.
pub(crate) fn create(
    store: &Store,
    kind: &str,
    id: &str,
    value: Value,
) -> Result<Applied, Refusal> {
    store.apply(env(Mutation::CreateItem {
        kind: kind.to_owned(),
        id: Some(id.to_owned()),
        fields: fields(value),
    }))
}

/// A character `id` named `name`.
pub(crate) fn character(store: &Store, id: &str, name: &str) -> Applied {
    create(store, "character", id, json!({"name": name})).unwrap()
}

/// The version of `key` now.
pub(crate) fn version(store: &dyn ItemStore, key: &str) -> u64 {
    let key = crate::item::ItemKey::parse(key).unwrap();
    store.load_item(&key).unwrap().unwrap().version
}

/// An agent in run `run`.
pub(crate) fn agent(run: &str) -> Actor {
    Actor::Agent {
        id: "maker".to_owned(),
        run: Some(run.to_owned()),
    }
}

/// Mira, whose sheet is a white 4 by 4 picture at `art/mira.png`, with a
/// red dot drawn on a working copy over it.
pub(crate) fn drawn(p: &Project) {
    use panel_spec::slice::{EditLayer, LayerKind};
    character(&p.store, "mira", "Mira");
    p.file("art/mira.png", &crate::working::tests::png(4, 4, [255; 4]));
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "art/mira.png".into(),
        }))
        .unwrap();
    p.store
        .apply(env(Mutation::AddEditLayer {
            item: "character/mira".into(),
            slot: "sheet".into(),
            layer: EditLayer {
                id: "s1".into(),
                kind: LayerKind::Strokes,
                payload: json!({"ops": [{"op": "set", "points": [[0, 0]], "color": "#ff0000"}]}),
                visible: true,
            },
        }))
        .unwrap();
}

/// The JSON of `value` (for comparing what has no `PartialEq` here).
pub(crate) fn as_json<T: serde::Serialize>(value: &T) -> Value {
    json!(value)
}
