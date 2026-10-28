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
use pipeui_core::path::ProjectPath;
use serde_json::{Value, json};

use super::{ItemRecord, ItemRef, PartRef};
use crate::conversation::ConversationKind;
use crate::decision::DecisionRecord;
use crate::kind::{self, KindId};
use crate::panel::{self, PanelStorage};
use crate::specialist::ProjectSpecialist;
use crate::store::{AGENTS_DIR, StateStore, StoreError, TranscriptRecord};
use crate::task::TaskRecord;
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

/// The task `task` as a `task` item, linked to its agent and, when it has
/// them, its conversation and the task whose conflicts it settles.
pub fn task_item(task: &TaskRecord) -> ItemRecord {
    let mut record = item(
        kind::TASK,
        &task.id.0,
        json!({
            "title": task.title,
            "instructions": task.instructions,
            "status": task.status,
            "disposition": task.disposition,
        }),
    );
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

/// The conversation `id`, whose transcript is `records`, as a
/// `conversation` item: which conversation it is, how many messages it
/// has, and when the first and last were written.
pub fn conversation_item(id: &ConversationId, records: &[TranscriptRecord]) -> ItemRecord {
    let mut record = item(kind::CONVERSATION, &id.0, json!({}));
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

/// Everything `store` keeps, as items of the core kinds: panels, agents,
/// tasks, decisions (each at its latest record) and conversations, in that
/// order.
pub fn all(store: &dyn StateStore, registry: &MimeRegistry) -> Result<Vec<ItemRecord>, StoreError> {
    let mut items: Vec<ItemRecord> = store
        .load_workspace()?
        .views
        .iter()
        .map(|view| panel_item(view, registry))
        .collect();
    let specialists = store.load_specialists()?;
    items.extend(specialists.iter().map(|s| agent_item(s, registry)));
    items.extend(store.load_tasks()?.iter().map(task_item));
    let mut decisions: Vec<DecisionRecord> = Vec::new();
    for decision in store.load_decisions()? {
        match decisions.iter_mut().find(|d| d.id == decision.id) {
            Some(earlier) => *earlier = decision,
            None => decisions.push(decision),
        }
    }
    items.extend(decisions.iter().map(decision_item));
    for id in store.list_conversations()? {
        let records = store.load_transcript(&id)?;
        items.push(conversation_item(&id, &records));
    }
    Ok(items)
}

#[cfg(test)]
mod tests;
