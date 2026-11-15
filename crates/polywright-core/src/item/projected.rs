//! What PolyWright already keeps, read as items of the core kinds.
//!
//! These are views: nothing here writes, and each object stays stored as
//! it always was. A panel reads as a `panel` whose `doc` part is its file;
//! a project specialist as an `agent` whose `definition` part is its file;
//! a task, a decision and a conversation as items whose fields are their
//! records' and whose refs link them to each other. A part's hash is of the
//! bytes PolyWright writes for the object, so a file edited by hand shows
//! as [changed](super::PartStatus::Changed).

use chrono::{DateTime, Utc};
use leviath_core::mime::{Blob, MimeRegistry, MimeType};
use panel_spec::path::ProjectPath;
use serde_json::{Value, json};

use std::path::PathBuf;
use std::sync::Arc;

use polywright_context::backend::{ItemStore, WriteToken};

use super::files::Files;
use super::{ItemKey, ItemRecord, ItemRef, PartRef};
use crate::conversation::{ConversationKind, Message, MessageContent, Role};
use crate::decision::DecisionRecord;
use crate::kind::{self, KindDef, KindId};
use crate::panel::{self, PanelStorage};
use crate::specialist::ProjectSpecialist;
use crate::store::{AGENTS_DIR, StateStore, StoreError, TranscriptRecord};
use crate::task::{TaskRecord, TaskStatus};
use crate::workspace::ViewSpec;
use crate::{ConversationId, ItemId, MARKER_DIR};

/// The mime type of a panel spec.
pub const PANEL_MIME: &str = "application/yaml";
/// The mime type of a TOML file.
pub const TOML_MIME: &str = "application/toml";

/// A core kind's id.
fn core(id: &str) -> KindId {
    KindId::new(id).expect("a core kind's id is a kind id")
}

/// An item of the core kind `kind`, called `id`, with `fields`.
fn item(kind: &str, id: &str, fields: Value) -> ItemRecord {
    let mut record = ItemRecord::new(core(kind), ItemId(id.to_owned()));
    record.fields = fields.as_object().cloned().unwrap_or_default();
    record
}

/// A link through `name` to the item `id` of the core kind `kind`.
fn link(name: &str, kind: &str, id: &str) -> ItemRef {
    ItemRef {
        name: name.to_owned(),
        kind: core(kind),
        id: ItemId(id.to_owned()),
    }
}

/// The part filling `slot` with `bytes` of type `mime`, kept at `path`;
/// `None` when `path` can't name a project file.
fn part(
    slot: &str,
    path: &str,
    mime: &str,
    bytes: Vec<u8>,
    registry: &MimeRegistry,
) -> Option<PartRef> {
    let path = ProjectPath::new(path).ok()?;
    let mime = MimeType::parse(mime).expect("a projected part's type is a mime type");
    let blob = Blob::new(mime, bytes).named(path.file_name());
    Some(PartRef::describe(slot, path, &blob, registry))
}

/// The panel `view` as a `panel` item. A panel whose file could not be
/// read has no `doc` part, and says why in its `error` field.
pub fn panel_item(view: &ViewSpec, registry: &MimeRegistry) -> ItemRecord {
    let storage = match view.storage {
        PanelStorage::Committed => "committed",
        PanelStorage::Local => "local",
    };
    let mut record = item(
        kind::PANEL,
        &view.id,
        json!({
            "title": view.title,
            "description": view.description,
            "accepted": view.accepted,
            "storage": storage,
        }),
    );
    match &view.error {
        Some(error) => {
            record.fields.insert("error".to_owned(), json!(error));
        }
        None => {
            let folder = match view.storage {
                PanelStorage::Committed => format!("{MARKER_DIR}/panels"),
                PanelStorage::Local => format!("{MARKER_DIR}/local/panels"),
            };
            let path = format!("{folder}/{}.{}", view.id, panel::PANEL_EXTENSION);
            let bytes = panel::to_text(&view.panel_file()).into_bytes();
            record
                .parts
                .extend(part("doc", &path, PANEL_MIME, bytes, registry));
        }
    }
    record
}

/// The project specialist `specialist` as an `agent` item.
pub fn agent_item(specialist: &ProjectSpecialist, registry: &MimeRegistry) -> ItemRecord {
    let mut record = item(
        kind::AGENT,
        &specialist.id,
        json!({
            "name": specialist.name,
            "description": specialist.description,
            "read_only": specialist.read_only,
            "model_reason": specialist.model_reason,
            "needs": specialist.needs,
            "consumes": specialist.consumes,
            "produces": specialist.produces,
        }),
    );
    record.created = Some(specialist.created_at);
    let path = format!("{MARKER_DIR}/{AGENTS_DIR}/{}.toml", specialist.id);
    // The store writes the same text; nothing in a specialist can fail.
    let text = toml::to_string_pretty(specialist)
        .expect("a project specialist holds only TOML-representable values");
    record.parts.extend(part(
        "definition",
        &path,
        TOML_MIME,
        text.into_bytes(),
        registry,
    ));
    record
}

/// Where `status` stands, as a word (`running`), and what it says beside
/// that (the stage, what it waits for, what went wrong), when it says
/// anything.
fn status_words(status: &TaskStatus) -> (Value, Option<&str>) {
    let detail = match status {
        TaskStatus::Running { stage } => stage.as_deref(),
        TaskStatus::NeedsAttention { reason } => Some(reason.as_str()),
        TaskStatus::Failed { message } => Some(message.as_str()),
        TaskStatus::Queued
        | TaskStatus::Starting
        | TaskStatus::Succeeded
        | TaskStatus::Cancelled => None,
    };
    let word = json!(status).get("state").cloned().unwrap_or(Value::Null);
    (word, detail)
}

/// The task `task` as a `task` item, linked to its agent and, when it has
/// them, its conversation and the task whose conflicts it settles. Its
/// status is a word a table shows as is, with its detail beside it.
pub fn task_item(task: &TaskRecord) -> ItemRecord {
    let (status, detail) = status_words(&task.status);
    let mut record = item(
        kind::TASK,
        &task.id.0,
        json!({
            "title": task.title,
            "instructions": task.instructions,
            "status": status,
            "disposition": task.disposition,
        }),
    );
    if let Some(detail) = detail {
        record
            .fields
            .insert("status_detail".to_owned(), json!(detail));
    }
    record.created = Some(task.created_at);
    record
        .refs
        .push(link("agent", kind::AGENT, &task.specialist));
    if let Some(conversation) = &task.conversation {
        let id = &conversation.0;
        record
            .refs
            .push(link("conversation", kind::CONVERSATION, id));
    }
    if let Some(resolves) = &task.resolves {
        record.refs.push(link("resolves", kind::TASK, &resolves.0));
    }
    record
}

/// The decision `decision` as a `decision` item, linked to the
/// conversation and the task it came from, when it has them.
pub fn decision_item(decision: &DecisionRecord) -> ItemRecord {
    let mut record = item(
        kind::DECISION,
        &decision.id.0,
        json!({
            "summary": decision.summary,
            "choice": decision.choice,
            "rationale": decision.rationale,
            "door": decision.door,
            "category": decision.category,
            "impact": decision.impact,
            "decided_by": decision.decided_by,
            "status": decision.status,
        }),
    );
    record.created = Some(decision.at);
    if let Some(revert) = &decision.revert {
        record.fields.insert("revert".to_owned(), json!(revert));
    }
    if let Some(conversation) = &decision.conversation {
        let id = &conversation.0;
        record
            .refs
            .push(link("conversation", kind::CONVERSATION, id));
    }
    if let Some(task) = &decision.task {
        record.refs.push(link("task", kind::TASK, &task.0));
    }
    record
}

/// What a Project Creator interview with no message from the user yet is
/// called.
pub const CREATOR_TITLE: &str = "Project Creator interview";
/// What a conversation with the Project Agent with no message from the
/// user yet is called.
pub const AGENT_TITLE: &str = "Conversation with the Project Agent";
/// The most characters of its first message a conversation's title keeps.
pub const TITLE_CHARS: usize = 60;

/// `text` cut to about `max` characters at a word boundary (the last
/// whole word that fits; one longer than `max` is cut where it stands),
/// with an ellipsis when it was cut.
pub fn cut(text: &str, max: usize) -> String {
    let Some((at, _)) = text.char_indices().nth(max) else {
        return text.to_string();
    };
    let head = text.get(..at).unwrap_or_default();
    let whole = text
        .get(at..)
        .is_some_and(|rest| rest.starts_with(char::is_whitespace));
    let words = match whole {
        true => head,
        false => head
            .rsplit_once(char::is_whitespace)
            .map_or(head, |(words, _)| words),
    };
    format!("{}\u{2026}", words.trim_end())
}

/// The first line of the first message from the user in `records`.
fn opening(records: &[TranscriptRecord]) -> Option<&str> {
    records.iter().find_map(|record| match record {
        TranscriptRecord::Message {
            message:
                Message {
                    role: Role::User,
                    content: MessageContent::Text { text },
                    ..
                },
        } => text
            .lines()
            .next()
            .map(str::trim)
            .filter(|line| !line.is_empty()),
        _ => None,
    })
}

/// A conversation's name, from its transcript `records`: the first line
/// of its first message from the user, quoted and cut to about `max`
/// characters at a word boundary; else what kind of conversation it is.
pub fn conversation_title(records: &[TranscriptRecord], max: usize) -> String {
    let first = opening(records);
    let creator = records
        .iter()
        .find_map(TranscriptRecord::kind)
        .is_some_and(ConversationKind::is_creator);
    match first {
        Some(text) => format!("\u{201c}{}\u{201d}", cut(text, max)),
        None if creator => CREATOR_TITLE.to_owned(),
        None => AGENT_TITLE.to_owned(),
    }
}

/// The conversation `id`, whose transcript is `records`, as a
/// `conversation` item: what it is called ([`conversation_title`]), which
/// conversation it is, how many messages it has, and when the first and
/// last were written.
pub fn conversation_item(id: &ConversationId, records: &[TranscriptRecord]) -> ItemRecord {
    let title = conversation_title(records, TITLE_CHARS);
    let mut record = item(kind::CONVERSATION, &id.0, json!({ "title": title }));
    // The whole line a long title cut short, for a view to show on hover.
    if let Some(line) = opening(records).filter(|line| cut(line, TITLE_CHARS) != *line) {
        record.fields.insert("opening".to_owned(), json!(line));
    }
    match records.iter().find_map(TranscriptRecord::kind) {
        Some(ConversationKind::ProjectAgent) => {
            record
                .fields
                .insert("kind".to_owned(), json!("project_agent"));
        }
        Some(ConversationKind::Creator(mode)) => {
            record.fields.insert("kind".to_owned(), json!("creator"));
            record.fields.insert("mode".to_owned(), json!(mode));
        }
        Some(ConversationKind::PanelProposal) => {
            record
                .fields
                .insert("kind".to_owned(), json!("panel_proposal"));
        }
        None => {}
    }
    let times: Vec<DateTime<Utc>> = records
        .iter()
        .filter_map(|record| match record {
            TranscriptRecord::Message { message } => Some(message.at),
            TranscriptRecord::Opened { .. } | TranscriptRecord::ModelItems { .. } => None,
        })
        .collect();
    record
        .fields
        .insert("messages".to_owned(), json!(times.len()));
    record.created = times.first().copied();
    record.updated = times.last().copied();
    record
}

/// The core kinds read from what PolyWright already keeps, in the order
/// [`all`] lists them.
pub const PROJECTED: [&str; 5] = kind::KEPT_BY_POLYWRIGHT;

/// What `store` keeps of the core kind `kind`, as items: `None` for a
/// kind that is not [projected](PROJECTED). Decisions are each at their
/// latest record.
pub fn of_kind(
    store: &dyn StateStore,
    registry: &MimeRegistry,
    kind: &str,
) -> Result<Option<Vec<ItemRecord>>, StoreError> {
    let items = match kind {
        kind::PANEL => store
            .load_workspace()?
            .views
            .iter()
            .map(|view| panel_item(view, registry))
            .collect(),
        kind::AGENT => store
            .load_specialists()?
            .iter()
            .map(|s| agent_item(s, registry))
            .collect(),
        kind::TASK => store.load_tasks()?.iter().map(task_item).collect(),
        kind::DECISION => {
            let mut decisions: Vec<DecisionRecord> = Vec::new();
            for decision in store.load_decisions()? {
                match decisions.iter_mut().find(|d| d.id == decision.id) {
                    Some(earlier) => *earlier = decision,
                    None => decisions.push(decision),
                }
            }
            decisions.iter().map(decision_item).collect()
        }
        kind::CONVERSATION => {
            let mut items = Vec::new();
            for id in store.list_conversations()? {
                let records = store.load_transcript(&id)?;
                items.push(conversation_item(&id, &records));
            }
            items
        }
        _ => return Ok(None),
    };
    Ok(Some(items))
}

/// Everything `store` keeps, as items of the core kinds: panels, agents,
/// tasks, decisions (each at its latest record) and conversations, in that
/// order.
pub fn all(store: &dyn StateStore, registry: &MimeRegistry) -> Result<Vec<ItemRecord>, StoreError> {
    let mut items = Vec::new();
    for kind in PROJECTED {
        items.extend(of_kind(store, registry, kind)?.unwrap_or_default());
    }
    Ok(items)
}

/// A store's items with the [projected](PROJECTED) core kinds read in: an
/// item or the items of one of those kinds are what PolyWright keeps of
/// it, so a panel can list tasks or show an agent. They only read: writing
/// or removing one is refused (PolyWright changes them its own way), and
/// listing every item ([`ItemStore::load_all_items`]) is the store's own,
/// so what is projected is never checked as a project file, unless it is
/// made [`WithCore::listing_core`].
///
/// The project's own files read in too, as items of the core `file` kind
/// ([`super::files`]): `file/scripts/player.gd` is that script, after any
/// `file` record the store keeps under that id.
pub struct WithCore {
    /// The store read and written.
    store: Arc<dyn StateStore>,
    /// The mime types projected parts are described with.
    registry: MimeRegistry,
    /// Whether listing every item lists the projected ones too.
    listing: bool,
    /// The project's files, each described once per change.
    files: Arc<Files>,
}

impl WithCore {
    /// `store`'s items with the core kinds read in, parts described with
    /// `registry`.
    pub fn new(store: Arc<dyn StateStore>, registry: MimeRegistry) -> Self {
        Self {
            store,
            registry,
            listing: false,
            files: Arc::default(),
        }
    }

    /// The project's files as items, when the store is on disk.
    fn files(&self) -> Vec<ItemRecord> {
        self.store
            .project_root()
            .map(|root| self.files.list(&root, &self.registry))
            .unwrap_or_default()
    }

    /// This view, with listing every item listing the projected ones after
    /// the store's own: an agent's reading tools see an `agent/<id>` or a
    /// task as any other item (a registry's counts, a search, a check of a
    /// panel spec), and nothing checks them as project files.
    pub fn listing_core(self) -> Self {
        Self {
            listing: true,
            ..self
        }
    }
}

/// Refuse to write `key` when its kind is [projected](PROJECTED).
fn read_only(key: &ItemKey) -> Result<(), StoreError> {
    match PROJECTED.contains(&key.kind.as_str()) {
        true => Err(StoreError::Invalid {
            path: PathBuf::from(key.to_string()),
            message: format!(
                "PolyWright keeps each {} itself; a panel can show it, not change it",
                key.kind
            ),
        }),
        false => Ok(()),
    }
}

impl ItemStore for WithCore {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        self.store.load_kinds()
    }
    fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError> {
        self.store.write_kind(kind, token)
    }
    fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError> {
        self.store.delete_kind(id, token)
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        if key.kind.as_str() == kind::FILE {
            // A record the store keeps under that id, else the file.
            let kept = match crate::store::is_record_id(&key.id.0) {
                true => self.store.load_item(key)?,
                false => None,
            };
            let root = self.store.project_root();
            let file = || {
                let root = root.as_deref()?;
                self.files.load(root, &self.registry, &key.id.0)
            };
            return Ok(kept.or_else(file));
        }
        match of_kind(self.store.as_ref(), &self.registry, key.kind.as_str())? {
            Some(items) => Ok(items.into_iter().find(|item| item.id == key.id)),
            None => self.store.load_item(key),
        }
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        if kind.as_str() == kind::FILE {
            let mut items = self.store.load_items(kind)?;
            items.extend(self.files());
            return Ok(items);
        }
        match of_kind(self.store.as_ref(), &self.registry, kind.as_str())? {
            Some(items) => Ok(items),
            None => self.store.load_items(kind),
        }
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        let mut items = self.store.load_all_items()?;
        if self.listing {
            items.extend(all(self.store.as_ref(), &self.registry)?);
            items.extend(self.files());
        }
        Ok(items)
    }
    fn write_item(&self, item: &ItemRecord, token: WriteToken) -> Result<(), StoreError> {
        let key = item.key();
        read_only(&key)?;
        // A project file read as an item is the file: writing a record
        // under its id would hide it.
        let file = key.kind.as_str() == kind::FILE;
        let kept =
            file && crate::store::is_record_id(&key.id.0) && self.store.load_item(&key)?.is_some();
        let root = self.store.project_root().filter(|_| file && !kept);
        let read = root.and_then(|root| self.files.load(&root, &self.registry, &key.id.0));
        if read.is_some() {
            return Err(StoreError::Invalid {
                path: PathBuf::from(key.to_string()),
                message: format!(
                    "{key} is the project file {}: only its text is changed",
                    key.id.0
                ),
            });
        }
        self.store.write_item(item, token)
    }
    fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError> {
        read_only(key)?;
        self.store.delete_item(key, token)
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.store.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.store.load_blob(sha256)
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.store.load_mime_rows()
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.store.save_mime_rows(rows)
    }
    fn project_root(&self) -> Option<PathBuf> {
        self.store.project_root()
    }
}

#[cfg(test)]
mod tests;
