//! The project's items as panels see them: what an `items` source emits
//! ([`ITEMS`]), and what the `item_update`, `item_create`, `item_delete`
//! and `dispatch` sinks take, read and applied against an
//! [`ItemStore`] with every change checked against the project's kinds
//! ([`ItemRecord::problems`]).
//!
//! An item is named in a panel by its key, `kind/id` (`shot/opening`). Its
//! parts read as file refs (`application/vnd.pipeui.file-ref+json`): a
//! part's `path`, `mime` and `size`, with its `slot`, `sha256`, what a
//! probe read of it, and whether its file is still as recorded, so an
//! `image` or `video` element takes one as its `src`.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use leviath_core::mime::{MimeRegistry, MimeType};
use pipeui_core::path::ProjectPath;

use crate::ItemId;
use crate::item::{ItemKey, ItemRecord, ItemRef, PartRef, PartStatus, Provenance};
use crate::kind::animation::files;
use crate::kind::animation::job::AnimationAsk;
use crate::kind::{AnimationSpec, DEFAULT_LAYOUT_FILE, KindCatalog, KindId, Layout};
use crate::store::ItemStore;
use polywright_context::{Actor, Envelope, Mutation, Origin};

/// What an `items` source emits: one kind's items ([`Items`]).
pub const ITEMS: &str = "application/vnd.polywright.items+json";

/// One item ([`ItemView`]): what `item_update`, `item_create` and
/// `item_delete` emit.
pub const ITEM: &str = "application/vnd.polywright.item+json";

/// One kind's items, by id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Items {
    /// The kind.
    pub kind: String,
    /// Its items that the query kept, by id.
    pub items: Vec<ItemView>,
}

/// One item as a panel reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemView {
    /// `kind/id`: what the sinks name it by.
    pub key: String,
    /// Its kind.
    pub kind: String,
    /// Its id.
    pub id: String,
    /// Its field values.
    pub fields: Map<String, Value>,
    /// Its files, as file refs.
    pub parts: Vec<PartView>,
    /// Its links to other items.
    pub refs: Vec<RefView>,
    /// The same links by the kind's ref they are made through, each the
    /// linked items' keys in order: `{"characters": ["character/lyra"]}`.
    /// What a panel reads them by: a template's
    /// `{{#links.characters}}{{.}}{{/links.characters}}`, where `refs` is a
    /// list no name reaches into. A ref with no links isn't there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub links: BTreeMap<String, Vec<String>>,
    /// What made it, when an agent or a task did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<ProvenanceView>,
    /// When it last changed (or was made), when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<DateTime<Utc>>,
    /// When it was made, when that is known: an order that never changes,
    /// as a list of pictures standing for tiles needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<DateTime<Utc>>,
}

/// One part: a file ref (`path`, `mime`, `size`) with what the record
/// knows of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartView {
    /// The file, relative to the project root.
    pub path: String,
    /// Its mime type, as recorded.
    pub mime: String,
    /// Its size in bytes, as recorded.
    pub size: u64,
    /// The kind's slot it fills.
    pub slot: String,
    /// Its SHA-256, as recorded.
    pub sha256: String,
    /// Whether its file is as recorded.
    pub status: PartState,
    /// Its pixel width, when a probe read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Its pixel height, when a probe read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Its duration in milliseconds, when a probe read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

/// How a part's file compares with its record ([`PartStatus`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PartState {
    /// The file is there, as recorded.
    Present,
    /// The file is there, changed since it was recorded.
    Changed,
    /// The file is gone: the part is orphaned until it comes back.
    Missing,
}

impl From<&PartStatus> for PartState {
    fn from(status: &PartStatus) -> Self {
        match status {
            PartStatus::Present => Self::Present,
            PartStatus::Changed { .. } => Self::Changed,
            PartStatus::Missing => Self::Missing,
        }
    }
}

/// One link to another item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefView {
    /// The kind's ref it is made through.
    pub name: String,
    /// The linked item's key, `kind/id`.
    pub key: String,
}

/// What made an item, in brief.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceView {
    /// The agent that made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The task it was made in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// The keys of the items it was made from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<String>,
    /// What it was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

/// `kind/id`.
pub fn key_text(key: &ItemKey) -> String {
    format!("{}/{}", key.kind, key.id.0)
}

/// The item `text` names, `kind/id`; the message says why it names none.
pub fn parse_key(text: &str) -> Result<ItemKey, String> {
    let (kind, id) = text
        .split_once('/')
        .ok_or_else(|| format!("{text:?} is not an item key; write \"kind/id\""))?;
    let kind = KindId::new(kind)?;
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    match valid {
        true => Ok(ItemKey {
            kind,
            id: ItemId(id.to_owned()),
        }),
        false => Err(format!(
            "{id:?} is not an item id: use ASCII letters, digits, \"-\" and \"_\""
        )),
    }
}

impl ItemView {
    /// `record` as a panel reads it, each part's file compared by `status`.
    pub fn of(record: &ItemRecord, status: &dyn Fn(&PartRef) -> PartStatus) -> Self {
        let parts = record
            .parts
            .iter()
            .map(|part| PartView {
                path: part.path.to_string(),
                mime: part.blob.mime_type.to_string(),
                size: part.blob.size,
                slot: part.slot.clone(),
                sha256: part.blob.sha256.clone(),
                status: PartState::from(&status(part)),
                width: part.blob.width,
                height: part.blob.height,
                duration_ms: part.blob.duration_ms,
            })
            .collect();
        let refs: Vec<RefView> = record
            .refs
            .iter()
            .map(|link| RefView {
                name: link.name.clone(),
                key: key_text(&link.key()),
            })
            .collect();
        let mut links: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for link in &refs {
            let keys = links.entry(link.name.clone()).or_default();
            keys.push(link.key.clone());
        }
        Self {
            key: key_text(&record.key()),
            kind: record.kind.to_string(),
            id: record.id.0.clone(),
            fields: record.fields.clone(),
            parts,
            refs,
            links,
            provenance: record.provenance.as_ref().map(provenance),
            updated: record.updated.or(record.created),
            created: record.created,
        }
    }
}

/// `made` in brief.
fn provenance(made: &Provenance) -> ProvenanceView {
    ProvenanceView {
        agent: made.agent.clone(),
        task: made.task.as_ref().map(|task| task.0.clone()),
        from: made.from.iter().map(key_text).collect(),
        prompt: made.prompt.clone(),
    }
}

/// Whether `record` passes `query`: every field it names equals the value
/// it gives (`id` is the item's id). No query keeps every item.
pub fn matches(record: &ItemRecord, query: Option<&Map<String, Value>>) -> bool {
    query.is_none_or(|query| {
        query.iter().all(|(field, want)| match field.as_str() {
            "id" => want.as_str() == Some(record.id.0.as_str()),
            _ => record.fields.get(field) == Some(want),
        })
    })
}

/// The items of `kind` in `store` that pass `query`, by id, each part's
/// file compared by `status`.
pub fn read(
    store: &dyn ItemStore,
    kind: &str,
    query: Option<&Map<String, Value>>,
    status: &dyn Fn(&PartRef) -> PartStatus,
) -> Result<Items, String> {
    let id = KindId::new(kind)?;
    let mut records = store.load_items(&id).map_err(|e| e.to_string())?;
    records.sort_by(|a, b| a.id.cmp(&b.id));
    let items = records
        .iter()
        .filter(|record| matches(record, query))
        .map(|record| ItemView::of(record, status))
        .collect();
    Ok(Items {
        kind: kind.to_owned(),
        items,
    })
}

/// A link a panel sends: through the ref `name`, to the item `key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefInput {
    /// The kind's ref.
    pub name: String,
    /// The linked item, `kind/id`.
    pub key: String,
}

/// What `item_update` takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemPatch {
    /// The item, `kind/id`.
    pub key: String,
    /// Fields to set; a `null` removes one.
    #[serde(default)]
    pub fields: Map<String, Value>,
    /// Its links, replacing them all, when given.
    #[serde(default)]
    pub refs: Option<Vec<RefInput>>,
}

/// What `item_create` takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemNew {
    /// Its id; one is made when absent.
    #[serde(default)]
    pub id: Option<String>,
    /// Its field values.
    #[serde(default)]
    pub fields: Map<String, Value>,
    /// Its links.
    #[serde(default)]
    pub refs: Vec<RefInput>,
}

/// `inputs` as links.
fn links(inputs: &[RefInput]) -> Result<Vec<ItemRef>, String> {
    inputs
        .iter()
        .map(|input| {
            let key = parse_key(&input.key)?;
            Ok(ItemRef {
                name: input.name.clone(),
                kind: key.kind,
                id: key.id,
            })
        })
        .collect()
}

/// Refuse `key` when the sink is held to the kind `of` and it is another.
fn held_to(key: &ItemKey, of: Option<&str>) -> Result<(), String> {
    match of {
        Some(of) if key.kind.as_str() != of => Err(format!(
            "this sink changes only {of} items, not {}",
            key_text(key)
        )),
        _ => Ok(()),
    }
}

/// `record` when it fits its kind in `catalog`; why not otherwise.
fn fits(record: ItemRecord, catalog: &KindCatalog) -> Result<ItemRecord, String> {
    let problems = record.problems(catalog);
    match problems.is_empty() {
        true => Ok(record),
        false => Err(format!(
            "{} doesn't fit its kind, so nothing was saved: {}",
            key_text(&record.key()),
            problems.join("; ")
        )),
    }
}

/// Save `record` in `store` through the model store, as the user's (a
/// panel's sink acts for the person using it); the record as saved.
fn save(store: &dyn ItemStore, record: ItemRecord) -> Result<ItemRecord, String> {
    let key = record.key();
    polywright_context::store::apply_record(
        store,
        record.clone(),
        Actor::User,
        Origin::System,
        None,
    )
    .map_err(|e| e.to_string())?;
    // As the store saved it: stamped and one version on.
    Ok(store.load_item(&key).ok().flatten().unwrap_or(record))
}

/// Apply `patch` to its item in `store`, checked against `catalog`, at
/// `now`; the item as saved. A sink held to the kind `of` changes no other.
pub fn update(
    store: &dyn ItemStore,
    catalog: &KindCatalog,
    patch: &ItemPatch,
    of: Option<&str>,
    now: DateTime<Utc>,
) -> Result<ItemRecord, String> {
    let key = parse_key(&patch.key)?;
    held_to(&key, of)?;
    let mut record = store
        .load_item(&key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("there is no item {}", patch.key))?;
    for (field, value) in &patch.fields {
        match value {
            Value::Null => record.fields.remove(field),
            value => record.fields.insert(field.clone(), value.clone()),
        };
    }
    if let Some(refs) = &patch.refs {
        record.refs = links(refs)?;
    }
    record.updated = Some(now);
    save(store, fits(record, catalog)?)
}

/// Make `new`, an item of `kind`, in `store`, checked against `catalog`,
/// at `now`; the item as saved. An item that is already there is refused.
pub fn create(
    store: &dyn ItemStore,
    catalog: &KindCatalog,
    kind: &str,
    new: &ItemNew,
    now: DateTime<Utc>,
) -> Result<ItemRecord, String> {
    let id = new.id.clone().map_or_else(ItemId::generate, ItemId);
    let key = parse_key(&format!("{kind}/{}", id.0))?;
    if store.load_item(&key).map_err(|e| e.to_string())?.is_some() {
        return Err(format!("there is already an item {}", key_text(&key)));
    }
    let mut record = ItemRecord::new(key.kind, key.id);
    record.fields = new.fields.clone();
    record.refs = links(&new.refs)?;
    record.created = Some(now);
    save(store, fits(record, catalog)?)
}

/// Whether a sink bound to the panel's open item (`subject`: `None` when
/// the sink is bound to none, `Some(None)` while nothing is open) may
/// change the item `key`: only that item. An editor's save names the item
/// it was opened with, so another key means it would land on the wrong
/// item.
pub fn for_subject(subject: Option<Option<&str>>, key: &str) -> Result<(), String> {
    match subject {
        None => Ok(()),
        Some(Some(open)) if open == key => Ok(()),
        Some(Some(open)) => Err(format!(
            "this is for {key}, but {open} is the item open in the panel, so nothing was saved"
        )),
        Some(None) => Err(format!(
            "this is for {key}, but no item is open in the panel, so nothing was saved"
        )),
    }
}

/// The item `delete` names: `{"key": "kind/id"}`, or the key alone.
pub fn delete_key(delete: &Value) -> Result<String, String> {
    match delete {
        Value::String(key) => Ok(key.trim().to_owned()),
        Value::Object(fields) => fields
            .get("key")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| "say which item to delete: {\"key\": \"kind/id\"}".to_owned()),
        _ => Err("say which item to delete: {\"key\": \"kind/id\"}".to_owned()),
    }
}

/// Remove the record of the item `key` from `store` (its files stay); the
/// item as it was. A sink held to the kind `of` removes no other.
pub fn delete(store: &dyn ItemStore, key: &str, of: Option<&str>) -> Result<ItemRecord, String> {
    let parsed = parse_key(key)?;
    held_to(&parsed, of)?;
    let record = store
        .load_item(&parsed)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("there is no item {key}"))?;
    let delete = Mutation::DeleteItem {
        item: key_text(&parsed),
    };
    polywright_context::store::apply(store, Envelope::new(delete, Actor::User, Origin::System))
        .map_err(|e| e.to_string())?;
    Ok(record)
}

/// What a `dispatch` sink was sent: the items to start its agent on, and
/// what to ask besides the sink's own prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch {
    /// The items, in order, each once.
    pub items: Vec<ItemKey>,
    /// What to ask the agent this time.
    pub prompt: Option<String>,
    /// The item the agent's output fills (replacing its files of the same
    /// slot), for an agent that makes that kind; a new item when absent.
    pub target: Option<ItemKey>,
    /// For an agent that makes an animated part: which of its states or
    /// frames to draw, and how much to spend; all of it when absent.
    pub animation: Option<AnimationAsk>,
}

/// The dispatch `value` asks for: `{"items": [...], "prompt": "...",
/// "target": "kind/id", "animation": {"state", "frame", "budget"}}`, where each item is a key or an item with one (so
/// an items value fits); one item alone; or anything else (a click) for
/// none, so the agent makes new items from the prompt.
pub fn dispatch(value: &Value) -> Result<Dispatch, String> {
    let picked = match value.get("items") {
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err("items is a list of item keys".to_owned()),
        None if value.is_string() || value.get("key").is_some() => vec![value.clone()],
        None => Vec::new(),
    };
    let mut items: Vec<ItemKey> = Vec::new();
    for pick in &picked {
        let key = match pick {
            Value::String(key) => key.as_str(),
            other => other.get("key").and_then(Value::as_str).ok_or_else(|| {
                "say which items to work on: {\"items\": [\"kind/id\", ...]}".to_owned()
            })?,
        };
        let key = parse_key(key)?;
        if !items.contains(&key) {
            items.push(key);
        }
    }
    let prompt = value
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let target = match value.get("target") {
        None => None,
        Some(target) => Some(parse_key(target.as_str().unwrap_or_default())?),
    };
    let animation = match value.get("animation") {
        None | Some(Value::Null) => None,
        Some(asked) => Some(serde_json::from_value(asked.clone()).map_err(|error| {
            format!(
                "animation is {{\"state\": \"walk\", \"frame\": 2, \"budget\": \"cheap\" or \
                 \"full\"}}, each optional: {error}"
            )
        })?),
    };
    Ok(Dispatch {
        items,
        prompt,
        target,
        animation,
    })
}

/// The part an `item_part` sink reads and writes: an item, and one of its
/// kind's slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartTarget {
    /// The item.
    pub key: ItemKey,
    /// The slot; the kind's first that takes the file when absent.
    pub slot: Option<String>,
    /// Which of the slot's files, by path, for a slot that holds many (an
    /// adopted crate's sources); its first when absent.
    pub path: Option<ProjectPath>,
}

/// The part `value` names: `{"key": "kind/id", "slot", "path"}`, or an item
/// (its key, and the slot and file it says).
pub fn part_target(value: &Value) -> Result<PartTarget, String> {
    let key = value.get("key").and_then(Value::as_str).ok_or_else(|| {
        "say which item's file: {\"key\": \"kind/id\", \"slot\": \"slot\"}".to_owned()
    })?;
    let path = value.get("path").and_then(Value::as_str);
    Ok(PartTarget {
        key: parse_key(key)?,
        slot: value.get("slot").and_then(Value::as_str).map(str::to_owned),
        path: path.map(ProjectPath::new).transpose()?,
    })
}

/// Where `record`'s part of `slot` that `target` names is: the file it
/// names, or the slot's first.
fn part_at(record: &ItemRecord, slot: &str, target: &PartTarget) -> Option<usize> {
    record.parts.iter().position(|part| {
        part.slot == slot && target.path.as_ref().is_none_or(|path| part.path == *path)
    })
}

/// The slot `target` fills in `catalog`: the one it names, or its kind's
/// first that takes `mime`, else its first (and with no `mime`, its first).
/// A slot is never refused a file for its type: the part records what the
/// file is.
fn slot_of(
    target: &PartTarget,
    catalog: &KindCatalog,
    mime: Option<&MimeType>,
) -> Result<String, String> {
    let kind = target.key.kind.as_str();
    let slots = catalog
        .get(kind)
        .map(|def| def.parts.as_slice())
        .unwrap_or_default();
    let fits =
        |slot: &&crate::kind::PartSlot| mime.is_none_or(|mime| mime.matches_any(&slot.accepts));
    let found = match &target.slot {
        Some(named) => slots.iter().find(|slot| slot.name == *named),
        None => slots.iter().find(fits).or(slots.first()),
    };
    let slot = found.ok_or_else(|| format!("{kind} has no slot for this file"))?;
    Ok(slot.name.clone())
}

/// The animation `catalog` says the part `slot` of `key`'s kind holds.
fn animated<'a>(catalog: &'a KindCatalog, key: &ItemKey, slot: &str) -> Option<&'a AnimationSpec> {
    catalog
        .slot(key.kind.as_str(), slot)
        .and_then(|slot| slot.animation.as_ref())
}

/// The bytes of the file of the part `target` names, in the project at
/// `root`; `None` while the item has no such part, or its file is gone. An
/// animated part reads as the document its editor takes
/// ([`files::editor_doc`]), even before it has files.
pub fn read_part(
    store: &dyn ItemStore,
    catalog: &KindCatalog,
    root: &std::path::Path,
    target: &PartTarget,
) -> Result<Option<Vec<u8>>, String> {
    let record = load(store, &target.key)?;
    record_part(&record, catalog, root, target)
}

/// Whether the part `target` names holds text, such as a chapter's
/// `text/markdown` script: every type its slot takes is `text/*`. Its file
/// is then sent to an editor as text, never parsed as JSON. A slot that
/// isn't there holds no text.
pub fn part_is_text(catalog: &KindCatalog, target: &PartTarget) -> bool {
    let Ok(slot) = slot_of(target, catalog, None) else {
        return false;
    };
    catalog
        .slot(target.key.kind.as_str(), &slot)
        .is_some_and(|slot| {
            !slot.accepts.is_empty() && slot.accepts.iter().all(|mime| mime.starts_with("text/"))
        })
}

/// [`read_part`] of `record`, the item `target` names, as already loaded.
pub fn record_part(
    record: &ItemRecord,
    catalog: &KindCatalog,
    root: &std::path::Path,
    target: &PartTarget,
) -> Result<Option<Vec<u8>>, String> {
    let slot = slot_of(target, catalog, None)?;
    if let Some(spec) = animated(catalog, &target.key, &slot) {
        let doc = files::editor_doc(root, record, &slot, spec);
        return Ok(Some(doc.to_string().into_bytes()));
    }
    let part = part_at(record, &slot, target).map(|at| &record.parts[at]);
    Ok(part.and_then(|part| std::fs::read(root.join(part.path.as_str())).ok()))
}

/// A file to write as one of an item's parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartWrite<'a> {
    /// The part.
    pub target: &'a PartTarget,
    /// The file's type.
    pub mime: &'a str,
    /// Its bytes.
    pub bytes: &'a [u8],
}

/// Write `write`'s bytes as the file of the part it names, in the project
/// at `root`: where that part's file is, or where its kind keeps it; then
/// record it on the item, checked against `catalog`, at `now`. A sink held
/// to the kind `of` writes no other.
pub fn write_part(
    store: &dyn ItemStore,
    catalog: &KindCatalog,
    root: &std::path::Path,
    write: PartWrite<'_>,
    of: Option<&str>,
    now: DateTime<Utc>,
) -> Result<ItemRecord, String> {
    let PartWrite {
        target,
        mime,
        bytes,
    } = write;
    held_to(&target.key, of)?;
    let mime: MimeType = mime
        .parse()
        .map_err(|_| format!("{mime:?} is not a file type"))?;
    let mut record = load(store, &target.key)?;
    let slot = slot_of(target, catalog, Some(&mime))?;
    let registry = MimeRegistry::builtin();
    if let Some(spec) = animated(catalog, &target.key, &slot) {
        // An animated part is saved whole, from its editor's bundle; the
        // key pose it was drawn from stays.
        let bundle: Value = serde_json::from_slice(bytes)
            .map_err(|error| format!("an animation is saved as its editor's JSON: {error}"))?;
        let mut animation = files::from_bundle(&bundle, spec)?;
        animation.key = files::read(root, &record, &slot, spec).key;
        let kind = target.key.kind.as_str();
        let layout = catalog.get(kind).and_then(|def| def.layout.clone());
        let layout = layout.unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
        files::write(
            root,
            &mut record,
            (&slot, spec),
            &layout,
            &animation,
            &registry,
        )?;
        record.updated = Some(now);
        return save(store, fits(record, catalog)?);
    }
    let at = part_at(&record, &slot, target);
    let info = registry.info(&mime);
    let ext = info.extensions.first().map_or("bin", String::as_str);
    let layout = catalog
        .get(target.key.kind.as_str())
        .and_then(|def| def.layout.as_ref());
    // An adopted item's files are the user's own, where they keep them: a
    // write never renames or removes one.
    let adopted = layout.is_some_and(crate::kind::Layout::adopts);
    let (path, was) = match at {
        Some(at) => {
            // A file of another type than the part's (a picture a model
            // made as WebP, saved by an editor as PNG) takes its type's
            // extension, and replaces the file it was.
            let was = record.parts[at].path.clone();
            let named = registry.from_name(was.as_str());
            let same = named.is_some_and(|named| named.as_str() == mime.as_str());
            match same || adopted || info.extensions.is_empty() {
                true => (was, None),
                false => (with_extension(&was, ext), Some(was)),
            }
        }
        None => {
            let kind = target.key.kind.as_str();
            // A kind the catalog took always names a project path.
            let placed =
                layout.and_then(|layout| layout.path_for(&target.key.id.0, &slot, 1, ext).ok());
            let placed = placed.ok_or_else(|| format!("{kind} keeps no folder for its files"))?;
            (placed, None)
        }
    };
    let file = root.join(path.as_str());
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, bytes));
    written.map_err(|error| format!("couldn't write {}: {error}", path.as_str()))?;
    if let Some(was) = was.filter(|was| *was != path) {
        // Gone already is as good as removed.
        let _ = std::fs::remove_file(root.join(was.as_str()));
    }
    let part = PartRef::detect(&slot, path, bytes.to_vec(), &registry);
    match at {
        Some(at) => record.parts[at] = part,
        None => record.parts.push(part),
    }
    record.updated = Some(now);
    save(store, fits(record, catalog)?)
}

/// `path` with its extension `ext`, in place of the one it has.
fn with_extension(path: &ProjectPath, ext: &str) -> ProjectPath {
    let text = path.as_str();
    let (folder, name) = text.rsplit_once('/').unwrap_or(("", text));
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    let stem = match folder.is_empty() {
        true => stem.to_owned(),
        false => format!("{folder}/{stem}"),
    };
    // A project path with its extension swapped is still one.
    ProjectPath::new(&format!("{stem}.{ext}")).unwrap_or(path.clone())
}

/// The item `key` in `store`.
fn load(store: &dyn ItemStore, key: &ItemKey) -> Result<ItemRecord, String> {
    store
        .load_item(key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("there is no item {}", key_text(key)))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod animation_tests;
