//! Items: instances of [kinds](crate::kind).
//!
//! An item's record is `.polywright/items/<kind>/<id>.yaml`, committed with
//! the project. It holds the item's field values, its parts, its refs to
//! other items, and where it came from. A part is a normal project file:
//! the record names it by path and keeps Leviath's [`BlobRef`] for it (its
//! SHA-256, mime type, size and, when a probe read them, its dimensions or
//! duration), so the file itself stays wherever the project keeps files.
//!
//! A part follows its file when the file watcher reports a rename
//! ([`follow`]), and when the file is deleted the part is orphaned, not
//! dropped: the record keeps it, [`orphaned`] lists it, and it is whole
//! again when the file comes back.
//!
//! Every record carries a `version`, 1 when made and one more for each
//! mutation [`crate::Store::apply`] applies to it, which is what a version
//! guard compares. A derived item says how it was computed
//! ([`Derivation`]); a merged-away item is a tombstone naming its survivor.

use std::collections::BTreeSet;
use std::path::Path;

use chrono::{DateTime, Utc};
use leviath_core::mime::{Blob, BlobRef, MimeRegistry, MimeType, sha256_hex};
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Region};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::backend::{ItemStore, StoreError, WriteToken};
use crate::bound::ConstantBinding;
use crate::ids::{ItemId, TaskId};
use crate::kind::{KindCatalog, KindId};

/// Which item: its kind and its id among that kind's items.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ItemKey {
    /// The item's kind.
    pub kind: KindId,
    /// Its id.
    pub id: ItemId,
}

impl ItemKey {
    /// The item `text` names as `kind/id`, such as `shot/opening`; the
    /// message says why it names none. A project file is the item
    /// `file/<its path>`, such as `file/scripts/player.gd`: its id is its
    /// [project path](ProjectPath).
    pub fn parse(text: &str) -> Result<Self, String> {
        let named = text.trim().split_once('/').and_then(|(kind, id)| {
            let kind = KindId::new(kind).ok()?;
            let file = kind.as_str() == crate::kind::FILE && ProjectPath::new(id).is_ok();
            (file || crate::backend::is_record_id(id)).then(|| Self {
                kind,
                id: ItemId(id.to_owned()),
            })
        });
        named.ok_or_else(|| {
            format!(
                "{text:?} doesn't name an item: write its kind and id as kind/id, such as \
                 \"shot/opening\""
            )
        })
    }
}

impl std::fmt::Display for ItemKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.kind, self.id.0)
    }
}

/// One item, as its record holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemRecord {
    /// Its id, unique among its kind's items, which names its record.
    pub id: ItemId,
    /// What it is.
    pub kind: KindId,
    /// When it was made, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<DateTime<Utc>>,
    /// When it last changed, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<DateTime<Utc>>,
    /// Its field values, which its kind's fields schema describes.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub fields: Map<String, Value>,
    /// Its files, each in one of its kind's slots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartRef>,
    /// Its links to other items, each through one of its kind's refs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<ItemRef>,
    /// What made it, when an agent or a task did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    /// Its version: 1 when made, one more for every mutation applied to it.
    #[serde(default = "first_version")]
    pub version: u64,
    /// The notes people and agents attached to it, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<Annotation>,
    /// How it is computed from other items, when it is derived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derivation: Option<Derivation>,
    /// The item it was merged into, when it is a tombstone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tombstone: Option<ItemKey>,
    /// Its fields bound to named constants in the project's code, which a
    /// change of the field rewrites ([`crate::bound`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constants: Vec<ConstantBinding>,
}

/// The links every item may have, whatever its kind declares: to a near
/// duplicate it was made beside (see [`crate::store::Relation`]).
pub const RELATIONS: [&str; 3] = ["variant_of", "derived_from", "related_to"];

/// The version a new record starts at.
pub const FIRST_VERSION: u64 = 1;

/// [`FIRST_VERSION`], for serde.
fn first_version() -> u64 {
    FIRST_VERSION
}

/// A note attached to an item, optionally about one region of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    /// The note.
    pub note: String,
    /// The region it is about, if it is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<Region>,
    /// Who wrote it.
    pub by: Actor,
    /// When.
    pub at: DateTime<Utc>,
}

/// How a derived item is computed: a transform over input items, at the
/// versions they had when it last ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Derivation {
    /// The catalogued transform's id, such as `tf.thumbnail`.
    pub transform: String,
    /// Its inputs, in order.
    #[serde(default)]
    pub inputs: Vec<DerivationInput>,
    /// The params it ran with (`{"size": 64}`); empty when it took none.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub config: Map<String, Value>,
}

/// One input of a [`Derivation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivationInput {
    /// The input item.
    pub item: ItemKey,
    /// Its version when the transform last ran.
    pub version: u64,
}

impl Derivation {
    /// Whether any input is now at another version than `current` says
    /// (`None` for one that is gone): the item needs computing again.
    pub fn is_stale(&self, current: &dyn Fn(&ItemKey) -> Option<u64>) -> bool {
        self.inputs
            .iter()
            .any(|input| current(&input.item) != Some(input.version))
    }
}

/// One of an item's files: the slot it fills, where it is in the project,
/// and Leviath's reference to its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartRef {
    /// The kind's slot it fills.
    pub slot: String,
    /// The file, relative to the project root.
    pub path: ProjectPath,
    /// Its SHA-256, mime type, size, and what probes read of it, as they
    /// were when the part was recorded.
    #[serde(flatten)]
    pub blob: BlobRef,
}

/// One of an item's links to another item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRef {
    /// The kind's ref it is made through.
    pub name: String,
    /// The linked item's kind.
    pub kind: KindId,
    /// The linked item's id.
    pub id: ItemId,
}

/// What made an item.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// The agent that made it, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The task it was made in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    /// The items it was made from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<ItemKey>,
    /// What it was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Who made it, when it was made through the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<Actor>,
    /// Who changed it last, when that went through the store. Its time is
    /// the record's `updated`, as `created_by`'s is its `created`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_by: Option<Actor>,
    /// The possible duplicates it was made despite ("create anyway").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrode: Vec<ItemKey>,
    /// The item someone judged it a duplicate of, without merging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<ItemKey>,
}

/// How a part's file compares with what its record says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartStatus {
    /// The file is there, with the recorded content.
    Present,
    /// The file is there, but its content changed.
    Changed {
        /// The file's SHA-256 now.
        sha256: String,
    },
    /// The file is gone, or can't be read: the part is orphaned.
    Missing,
}

impl ItemRecord {
    /// An item of `kind` called `id`, with nothing else known yet.
    pub fn new(kind: KindId, id: ItemId) -> Self {
        Self {
            id,
            kind,
            created: None,
            updated: None,
            fields: Map::new(),
            parts: Vec::new(),
            refs: Vec::new(),
            provenance: None,
            version: FIRST_VERSION,
            annotations: Vec::new(),
            derivation: None,
            tombstone: None,
            constants: Vec::new(),
        }
    }

    /// Whether it is a project file read as an item (`file/<path>`, its
    /// part the file at that path), and then whether it carries the
    /// file's whole text, which is what can be edited of it: `None` for
    /// any other item, `Some(false)` for a file that is not text or whose
    /// text was cut short.
    pub fn file_text(&self) -> Option<bool> {
        let file = self.kind.as_str() == crate::kind::FILE
            && self
                .parts
                .iter()
                .any(|part| part.path.as_str() == self.id.0);
        file.then(|| {
            self.fields.get("text").is_some_and(Value::is_string)
                && self.fields.get("truncated") != Some(&Value::Bool(true))
        })
    }

    /// Its provenance, made empty first when it has none.
    pub fn provenance_mut(&mut self) -> &mut Provenance {
        self.provenance.get_or_insert_with(Provenance::default)
    }

    /// Which item it is.
    pub fn key(&self) -> ItemKey {
        ItemKey {
            kind: self.kind.clone(),
            id: self.id.clone(),
        }
    }

    /// Every way the item breaks its kind in `catalog`, as sentences: an
    /// unknown kind, fields that do not fit its schema, a part in no slot
    /// a ref the kind does not have or to the wrong kind, and more than one
    /// part or link where the kind takes one. Empty when it fits. What a
    /// part's file really is does not count: a part records what its file
    /// is ([`PartRef::detect`]) and never fails for it. Whether linked
    /// items exist is not checked here.
    pub fn problems(&self, catalog: &KindCatalog) -> Vec<String> {
        self.problems_said(catalog, false)
    }

    /// [`Self::problems`] as the person who made the change is told
    /// them: what is wrong with its fields in a form's own words
    /// ([`KindCatalog::plain_field_errors`]), never a pointer into them or
    /// a pattern; the rest as they are.
    pub fn plain_problems(&self, catalog: &KindCatalog) -> Vec<String> {
        self.problems_said(catalog, true)
    }

    /// What it is called to people: its title or name, else its key.
    pub fn label(&self) -> String {
        panel_spec::schema::start::NAME_FIELDS
            .iter()
            .find_map(|field| self.fields.get(*field)?.as_str())
            .filter(|name| !name.trim().is_empty())
            .map_or_else(|| self.key().to_string(), str::to_owned)
    }

    /// [`Self::problems`], its fields' said for a person when `plain`.
    fn problems_said(&self, catalog: &KindCatalog, plain: bool) -> Vec<String> {
        let kind = self.kind.as_str();
        if catalog.get(kind).is_none() {
            return vec![format!("there is no kind {kind:?}")];
        }
        let fields = Value::Object(self.fields.clone());
        let mut out: Vec<String> = match plain {
            true => catalog.plain_field_errors(kind, &fields),
            false => catalog
                .field_errors(kind, &fields)
                .into_iter()
                .map(|e| format!("its field at {:?} {}", e.pointer, e.message))
                .collect(),
        };
        for part in &self.parts {
            let name = &part.slot;
            if catalog.slot(kind, name).is_none() {
                out.push(format!("a {kind} has no part {name:?}"));
            }
        }
        let slots: Vec<&str> = self.parts.iter().map(|p| p.slot.as_str()).collect();
        // An animated part keeps its index, its frames and its key pose.
        let one_file = |name: &str| {
            catalog
                .slot(kind, name)
                .is_some_and(|s| !s.many && s.animation().is_none())
        };
        for (name, held) in crowded(&slots, &one_file) {
            out.push(format!(
                "its part {name:?} holds {held} files but takes one"
            ));
        }
        for link in &self.refs {
            let name = &link.name;
            let want = match catalog.reference(kind, name) {
                None if RELATIONS.contains(&name.as_str()) => continue,
                None => {
                    out.push(format!("a {kind} has no ref {name:?}"));
                    continue;
                }
                Some(def) => def.kind.as_ref(),
            };
            if let Some(want) = want.filter(|want| !catalog.is_a(link.kind.as_str(), want.as_str()))
            {
                let got = &link.kind;
                out.push(format!(
                    "its ref {name:?} must link to a {want}, not a {got}"
                ));
            }
        }
        let names: Vec<&str> = self.refs.iter().map(|r| r.name.as_str()).collect();
        let one_item = |name: &str| catalog.reference(kind, name).is_some_and(|r| !r.many);
        // A relation links any number of items.
        for (name, held) in crowded(&names, &one_item) {
            out.push(format!("its ref {name:?} links {held} items but takes one"));
        }
        out
    }
}

impl ItemRecord {
    /// [`Self::problems`], and a sentence for each field the kind does not
    /// name that the item adds or changes over `before` (the item as it was
    /// held, if it was): [`KindCatalog::unknown_fields`]. For a write from
    /// someone's words; an item read from disk is judged by
    /// [`Self::problems`], so an older record holding such a field still
    /// loads and still saves with its other fields changed.
    pub fn problems_written(
        &self,
        catalog: &KindCatalog,
        before: Option<&ItemRecord>,
    ) -> Vec<String> {
        let held = before.map(|held| &held.fields);
        let unknown = catalog.refused_fields(self.kind.as_str(), &self.fields, held);
        // A schema that closes its fields already says so of such a field:
        // the sentence naming the kind's fields stands for it.
        let mut out: Vec<String> = self.problems(catalog);
        out.retain(|problem| {
            !unknown
                .iter()
                .any(|refused| problem.starts_with(&format!("its field at \"/{}\" ", refused.name)))
        });
        out.extend(
            unknown
                .iter()
                .map(|r| format!("its field {:?} {}", r.name, r.said)),
        );
        out
    }
}

impl PartRef {
    /// The part filling `slot` with the file at `path`, whose bytes are
    /// `blob`, described by `registry` as Leviath describes a stored part.
    pub fn describe(slot: &str, path: ProjectPath, blob: &Blob, registry: &MimeRegistry) -> Self {
        Self {
            slot: slot.to_owned(),
            path,
            blob: blob.describe(registry),
        }
    }

    /// The part filling `slot` with the file at `path`, described as what
    /// `bytes` really are ([`detect_mime`]), not as what the file was meant
    /// to be: its type, size, hash and probes are the file's own.
    pub fn detect(slot: &str, path: ProjectPath, bytes: Vec<u8>, registry: &MimeRegistry) -> Self {
        let mime = detect_mime(&bytes, path.file_name(), registry);
        let blob = Blob::new(mime, bytes).named(path.file_name());
        Self::describe(slot, path, &blob, registry)
    }

    /// How the part's file in the project at `root` compares with the
    /// record. Reads the whole file to hash it.
    pub fn status(&self, root: &Path) -> PartStatus {
        match std::fs::read(root.join(self.path.as_str())) {
            Ok(bytes) => {
                let sha256 = sha256_hex(&bytes);
                if sha256 == self.blob.sha256 {
                    PartStatus::Present
                } else {
                    PartStatus::Changed { sha256 }
                }
            }
            Err(_) => PartStatus::Missing,
        }
    }

    /// Whether the part's file is gone from the project at `root`, the
    /// check made for attached state: nothing is at its path, not
    /// even a broken link.
    pub fn is_orphaned(&self, root: &Path) -> bool {
        root.join(self.path.as_str()).symlink_metadata().is_err()
    }
}

/// What `bytes` really are, whatever `name` says: the type their leading
/// bytes identify; else the type of the name when it has no signature to
/// check; else text when they are UTF-8; else opaque data. A `.png` that
/// isn't a PNG is text or data, not `image/png`.
pub fn detect_mime(bytes: &[u8], name: &str, registry: &MimeRegistry) -> MimeType {
    if let Some(found) = registry.sniff(bytes) {
        return found;
    }
    let named = registry.from_name(name).filter(|mime| {
        registry
            .row(mime.as_str())
            .is_none_or(|row| row.magic.is_none())
    });
    named.unwrap_or_else(|| registry.resolve(None, None, bytes))
}

impl ItemRef {
    /// Which item it links to.
    pub fn key(&self) -> ItemKey {
        ItemKey {
            kind: self.kind.clone(),
            id: self.id.clone(),
        }
    }
}

/// Each of `names` that appears more than once where `single` says it
/// takes one, with how many times, in the order they first appear.
fn crowded<'a>(names: &[&'a str], single: &dyn Fn(&str) -> bool) -> Vec<(&'a str, usize)> {
    let mut seen = BTreeSet::new();
    names
        .iter()
        .filter(|name| seen.insert(**name))
        .map(|name| (*name, names.iter().filter(|other| *other == name).count()))
        .filter(|(name, held)| *held > 1 && single(name))
        .collect()
}

/// Where `path` is after its file, or a folder holding it, moved from
/// `from` to `to`; `None` when the move did not touch it.
fn moved(path: &ProjectPath, from: &ProjectPath, to: &ProjectPath) -> Option<ProjectPath> {
    if path == from {
        return Some(to.clone());
    }
    let rest = path
        .as_str()
        .strip_prefix(from.as_str())?
        .strip_prefix('/')?;
    ProjectPath::new(&format!("{to}/{rest}")).ok()
}

/// One file or folder that moved: from where, to where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    /// Where it was.
    pub from: ProjectPath,
    /// Where it is now.
    pub to: ProjectPath,
}

/// Apply `moves` to `items`, in order: a part whose file was renamed, or
/// whose folder was, now names where it went. The items that changed, each
/// once, in the order they did.
pub fn follow(items: &mut [ItemRecord], moves: &[Move]) -> Vec<ItemKey> {
    let mut changed: Vec<ItemKey> = Vec::new();
    for change in moves {
        for item in items.iter_mut() {
            let mut touched = false;
            for part in &mut item.parts {
                if let Some(path) = moved(&part.path, &change.from, &change.to) {
                    part.path = path;
                    touched = true;
                }
            }
            let key = item.key();
            if touched && !changed.contains(&key) {
                changed.push(key);
            }
        }
    }
    changed
}

/// [`follow`] `moves` in the records `store` keeps, and save the ones that
/// changed, each one version on. Which items changed.
pub fn follow_in(store: &dyn ItemStore, moves: &[Move]) -> Result<Vec<ItemKey>, StoreError> {
    if moves.is_empty() {
        return Ok(Vec::new());
    }
    let mut items = store.load_all_items()?;
    let changed = follow(&mut items, moves);
    for item in items
        .iter_mut()
        .filter(|item| changed.contains(&item.key()))
    {
        item.version += 1;
        store.write_item(item, WriteToken::new())?;
    }
    Ok(changed)
}

/// Every part of `items` whose file is gone from the project at `root`,
/// with the item it belongs to.
pub fn orphaned(root: &Path, items: &[ItemRecord]) -> Vec<(ItemKey, PartRef)> {
    items
        .iter()
        .flat_map(|item| {
            item.parts
                .iter()
                .filter(|part| part.is_orphaned(root))
                .map(|part| (item.key(), part.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests;
