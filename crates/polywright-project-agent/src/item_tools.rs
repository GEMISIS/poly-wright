//! save_item: the Project Agent makes or changes an item of one of the
//! project's kinds itself: its fields, its links to other items, and a text
//! part it writes whole, such as an episode's script, kept as a normal
//! project file where the kind keeps its items' files. Pictures, clips and
//! other files come from agents and attachments.
//!
//! What it saves goes through the store as mutations, by the Project
//! Agent: a new item is a `CreateItem` (under the duplicate protocol: one
//! that may exist already is refused, with what it may duplicate), its
//! fields a `SetField`, its links `AddLink` and `RemoveLink`, its text a
//! `SetAsset` once the file is written. Nothing is written when the item
//! wouldn't fit its kind ([`ItemRecord::problems`]), links to an item that
//! isn't there, may duplicate one, or its text would replace a file the
//! item doesn't own.
//!
//! Beside it: find_items searches the items, merge_items merges a
//! duplicate into its survivor, and place_output says where an output
//! waiting in the inbox belongs.

use polywright_context::{Actor, Origin};
use std::collections::BTreeSet;

use leviath_core::mime::{Blob, MimeType};
use panel_spec::slice::Mutation;
use polywright_backend::tools::{
    CopyItemArgs, FindItemsArgs, ItemText, MergeItemsArgs, PlaceOutputArgs, SaveItemArgs,
};
use polywright_context::registry::FindQuery;
use polywright_context::{Envelope, Refusal};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{Question, QuestionOption};
use polywright_core::decision::{DecisionCategory, Door, Impact};
use polywright_core::files;
use polywright_core::inbox;
use polywright_core::item::{ItemKey, ItemRecord, ItemRef, PartRef};
use polywright_core::kind::{COMMAND, KindCatalog};
use polywright_core::{ConversationId, QuestionId};

use crate::service::Service;

/// The mutations saving `record` over `before` (none: a new item) makes,
/// by the Project Agent: the create or the fields set whole, then its
/// links and its text part. The first is guarded by the version read.
fn save_envelopes(before: Option<&ItemRecord>, record: &ItemRecord) -> Vec<Envelope> {
    let key = record.key().to_string();
    let effects = polywright_context::store::record_effects(before, record);
    let mut mutations: Vec<Mutation> = Vec::new();
    match before {
        None => mutations.push(Mutation::CreateItem {
            kind: record.kind.to_string(),
            id: Some(record.id.0.clone()),
            fields: record.fields.clone(),
        }),
        Some(before) if before.fields != record.fields => mutations.push(Mutation::SetField {
            item: key,
            path: String::new(),
            value: serde_json::Value::Object(record.fields.clone()),
        }),
        Some(_) => {}
    }
    mutations.extend(
        effects
            .into_iter()
            .filter(|effect| !matches!(effect, Mutation::SetField { .. })),
    );
    let mut envelopes: Vec<Envelope> = mutations
        .into_iter()
        .map(|mutation| Envelope::new(mutation, project_agent(), Origin::System))
        .collect();
    if let (Some(before), Some(first)) = (before, envelopes.first_mut()) {
        first.base_version = Some(before.version);
    }
    envelopes
}

/// What a tool says when the outputs inbox can't be written.
fn unwritten_inbox(error: std::io::Error) -> String {
    format!("PolyWright couldn't update the inbox: {error}")
}

/// A folder in `temp` holding `written`'s file at its path, for a
/// rehearsal to read it before the project has it; removed when dropped.
fn rehearsal_copy(
    written: Option<&(PartRef, Vec<u8>)>,
    temp: &std::path::Path,
) -> Result<Rehearsed, String> {
    let dir = temp.join(polywright_context::ids::new_id("polywright-save"));
    let made = Rehearsed(dir);
    if let Some((part, bytes)) = written {
        let full = made.0.join(part.path.as_str());
        let parent = full.parent().unwrap_or(&made.0);
        std::fs::create_dir_all(parent)
            .and_then(|()| std::fs::write(&full, bytes))
            .map_err(|error| format!("PolyWright couldn't check {}: {error}", part.path))?;
    }
    Ok(made)
}

/// A folder a rehearsal reads from, removed when dropped.
struct Rehearsed(std::path::PathBuf);

impl Rehearsed {
    /// The folder.
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Rehearsed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What saving `key` refused, as the Project Agent reads it.
fn refused(key: &str, refusal: &Refusal) -> String {
    match refusal {
        Refusal::PossibleDuplicate { candidates } => {
            let keys: Vec<&str> = candidates.iter().map(|c| c.existing.as_str()).collect();
            format!(
                "{key} may already be in the project as {}: change that one instead, or ask the \
                 user whether these are the same (merge_items merges them).",
                keys.join(", ")
            )
        }
        other => format!(
            "PolyWright couldn't save {key}: {}",
            other.panel_error().message
        ),
    }
}

/// Put the file at `full` back to `before`; gone when it was not there.
/// One that can't be put back is logged.
fn put_back(full: &std::path::Path, before: Option<&[u8]>) {
    let restored = match before {
        Some(bytes) => files::write_atomic(full, bytes),
        None => std::fs::remove_file(full),
    };
    if let Err(error) = restored {
        let file = full.display();
        tracing::warn!(%error, %file, "a refused save's file could not be put back");
    }
}

/// The decision card asking the user whether `args.duplicate` is the
/// same item as `args.survivor`, as the Project Agent thinks.
fn merge_question(args: &MergeItemsArgs) -> Question {
    let (survivor, duplicate) = (&args.survivor, &args.duplicate);
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "The Project Agent thinks {duplicate} is the same as {survivor}. Merge {duplicate} \
             into {survivor}?"
        ),
        options: vec![
            QuestionOption {
                label: "Merge them".to_owned(),
                description: format!(
                    "Links to {duplicate} move to {survivor}, fields only it has join it, and it \
                     is left a tombstone. History can undo it."
                ),
            },
            QuestionOption {
                label: "Keep both".to_owned(),
                description: "Nothing changes.".to_owned(),
            },
        ],
        recommended: Some(0),
        allow_free_text: false,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
    }
}

/// The text types a text part is written as, best first, when its slot
/// names no text type of its own.
pub(crate) const TEXT_TYPES: [&str; 2] = ["text/markdown", "text/plain"];

/// The application types PolyWright's editor edits as text.
pub(crate) const APP_TEXT_TYPES: [&str; 6] = [
    "application/json",
    "application/toml",
    "application/xml",
    "application/yaml",
    "application/x-yaml",
    "application/javascript",
];

/// The Project Agent, as the actor of the changes its tools make.
pub(crate) fn project_agent() -> Actor {
    Actor::Agent {
        id: "project-agent".to_owned(),
        run: None,
    }
}

impl Service {
    /// save_item: make or change the item `args` names, and say what was
    /// saved, or why not.
    pub(crate) fn save_item(&self, args: &SaveItemArgs) -> Result<String, String> {
        self.save_item_in(args, &std::env::temp_dir())
    }

    /// [`Self::save_item`], judged from a copy made in the folder `temp`.
    fn save_item_in(&self, args: &SaveItemArgs, temp: &std::path::Path) -> Result<String, String> {
        let (catalog, registry) = self.kinds()?;
        let key = ItemKey::parse(&format!("{}/{}", args.kind, args.item))?;
        // Of the core kinds only commands are the Project Agent's to make: a
        // button that runs something is a command item first.
        let core = KindCatalog::is_core(key.kind.as_str()) && key.kind.as_str() != COMMAND;
        if core || catalog.get(key.kind.as_str()).is_none() {
            return Err(format!(
                "There is no project kind {:?}; the kinds context lists them.",
                args.kind
            ));
        }
        let existing = self
            .store
            .load_item(&key)
            .map_err(|error| format!("PolyWright couldn't read {key}: {error}"))?;
        let made = existing.is_none();
        let before = existing.clone();
        let mut record = existing.unwrap_or_else(|| {
            let mut fresh = ItemRecord::new(key.kind.clone(), key.id.clone());
            fresh.created = Some(Timestamp::now());
            fresh
        });
        for (name, value) in &args.fields {
            match value.is_null() {
                true => record.fields.remove(name),
                false => record.fields.insert(name.clone(), value.clone()),
            };
        }
        let named: BTreeSet<&str> = args.links.iter().map(|links| links.name.as_str()).collect();
        record
            .refs
            .retain(|link| !named.contains(link.name.as_str()));
        for links in &args.links {
            for text in &links.items {
                let target = ItemKey::parse(text)?;
                if !matches!(self.store.load_item(&target), Ok(Some(_))) {
                    return Err(format!(
                        "There is no item {target} to link {key}'s {} to; link items that \
                         exist, by kind/id.",
                        links.name
                    ));
                }
                record.refs.push(ItemRef {
                    name: links.name.clone(),
                    kind: target.kind,
                    id: target.id,
                });
            }
        }
        let written = match &args.text {
            Some(text) => Some(self.text_part(&catalog, &registry, &record, text)?),
            None => None,
        };
        if let Some((part, _)) = &written {
            record.parts.retain(|kept| kept.slot != part.slot);
            record.parts.push(part.clone());
        }
        record.updated = Some(Timestamp::now());
        let problems = record.problems_written(&catalog, before.as_ref());
        if !problems.is_empty() {
            return Err(format!(
                "{key} wouldn't fit its kind: {}.",
                problems.join("; ")
            ));
        }
        let envelopes = save_envelopes(before.as_ref(), &record);
        // All of it is judged first, its text read from a copy of its own,
        // so a refusal (a possible duplicate, a slot that takes no text)
        // writes nothing.
        let store = self.model();
        let copy = rehearsal_copy(written.as_ref(), temp)?;
        let judged = store.rehearse(Some(copy.path()), &envelopes);
        if let Some(refusal) = judged.into_iter().find_map(Result::err) {
            return Err(refused(&key.to_string(), &refusal));
        }
        // The file is written for its part to read, and put back as it
        // was when the item's change is refused before the part takes it
        // (the item changed meanwhile), so a refused save changes nothing.
        let mut was: Option<(std::path::PathBuf, Option<Vec<u8>>)> = None;
        if let Some((part, bytes)) = &written {
            let full = self.project.root.join(part.path.as_str());
            let parent = full.parent().unwrap_or(&self.project.root);
            let before = std::fs::read(&full).ok();
            std::fs::create_dir_all(parent)
                .and_then(|()| files::write_atomic(&full, bytes))
                .map_err(|error| format!("PolyWright couldn't write {}: {error}", part.path))?;
            was = Some((full, before));
        }
        for envelope in envelopes {
            let part = matches!(envelope.mutation, Mutation::SetAsset { .. });
            if let Err(refusal) = store.apply(envelope) {
                if let Some((full, before)) = was.take() {
                    put_back(&full, before.as_deref());
                }
                return Err(refused(&key.to_string(), &refusal));
            }
            if part {
                was = None;
            }
        }
        let verb = if made { "Made" } else { "Saved" };
        let file = written.map_or(String::new(), |(part, _)| {
            format!(" Its {} is {}.", part.slot, part.path)
        });
        let empty = left_empty::left_empty(
            &catalog,
            key.kind.as_str(),
            before.as_ref().map(|before| &before.fields),
            &record.fields,
        );
        let said = left_empty::line(&empty).map_or_else(String::new, |line| format!("\n{line}"));
        Ok(format!("{verb} {key}.{file}{said}"))
    }

    /// copy_item: copy the item `args` names into a new item or onto one
    /// that is there, and say what was copied and what was left out, or
    /// why nothing was.
    pub(crate) fn copy_item(&self, args: &CopyItemArgs) -> Result<String, String> {
        let from = ItemKey::parse(&args.from)?;
        // What the copy is of: the item copied onto, else the kind named,
        // else the copied item's. Of the core kinds only commands are the
        // Project Agent's to make or change.
        let onto = args.onto.as_deref().map(ItemKey::parse).transpose()?;
        let kind = match (&onto, &args.kind) {
            (Some(onto), _) => onto.kind.to_string(),
            (None, Some(kind)) => kind.clone(),
            (None, None) => from.kind.to_string(),
        };
        if KindCatalog::is_core(&kind) && kind != COMMAND {
            return Err(format!(
                "A {kind} is PolyWright's own, not an item to copy into; the kinds context \
                 lists the project's kinds."
            ));
        }
        let mutation = Mutation::CopyItem {
            from: from.to_string(),
            onto: onto.map(|onto| onto.to_string()),
            kind: args.kind.clone(),
            id: args.id.clone(),
            fields: args.fields.clone(),
            parts: args.parts.clone(),
            links: args.links.clone(),
            map: panel_spec::slice::CopyMap {
                fields: args.map.fields.clone(),
                parts: args.map.parts.clone(),
                links: args.map.links.clone(),
            },
            set: args.set.clone(),
        };
        let envelope = Envelope::new(mutation, project_agent(), Origin::System);
        match self.model().apply(envelope) {
            Ok(applied) => Ok(applied.copied.unwrap_or_default().said()),
            Err(refusal) => Err(format!(
                "PolyWright couldn't copy {from}: {}",
                refusal.panel_error().message
            )),
        }
    }

    /// find_items: the items `args` finds, best first, one a line.
    pub(crate) fn find_items_call(&self, args: &FindItemsArgs) -> Result<String, String> {
        let query = FindQuery {
            kind: args.kind.clone(),
            identity: args.identity.clone(),
            name_like: args.name_like.clone(),
            sha256: args.sha256.clone(),
            limit: args.limit,
        };
        let found = self
            .model()
            .find_items(&query)
            .map_err(|error| format!("PolyWright couldn't read the items: {error}"))?;
        if found.is_empty() {
            return Ok("No item matches.".to_owned());
        }
        let lines: Vec<String> = found
            .iter()
            .map(|found| match &found.name {
                Some(name) => format!("- {} \"{name}\" (version {})", found.key, found.version),
                None => format!("- {} (version {})", found.key, found.version),
            })
            .collect();
        Ok(lines.join("\n"))
    }

    /// merge_items: merge `args.duplicate` into `args.survivor`, guarded by
    /// the survivor's version now. Items of a kind the user sees are the
    /// user's to merge: a decision card in `conversation` asks them, and
    /// the merge is made only when they say so. An agent's internal items
    /// are merged at once.
    pub(crate) fn merge_items_call(
        &self,
        conversation: &ConversationId,
        args: &MergeItemsArgs,
    ) -> Result<String, String> {
        let read = |text: &str| -> Result<ItemRecord, String> {
            let key = ItemKey::parse(text)?;
            match self.store.load_item(&key) {
                Ok(Some(record)) => Ok(record),
                _ => Err(format!(
                    "There is no item {key}; name items that exist, by kind/id."
                )),
            }
        };
        let (survivor, duplicate) = (read(&args.survivor)?, read(&args.duplicate)?);
        let mutation = Mutation::MergeItems {
            survivor: args.survivor.clone(),
            duplicate: args.duplicate.clone(),
        };
        let envelope =
            Envelope::new(mutation, project_agent(), Origin::System).base(survivor.version);
        let store = self.model();
        let seen = [&survivor, &duplicate]
            .iter()
            .any(|record| !crate::place::internal(store, record.kind.as_str()));
        if seen {
            let question = merge_question(args);
            self.duplicates().ask(question.id.clone(), envelope);
            self.ask_duplicate(conversation, &question);
            return Ok(format!(
                "Asked the user whether {} and {} are the same item, on a card. Nothing is \
                 merged unless they choose to merge them.",
                args.duplicate, args.survivor
            ));
        }
        let applied = self
            .model()
            .apply(envelope)
            .map_err(|refusal| refused(&args.duplicate, &refusal))?;
        let mut said = format!(
            "Merged {} into {}; {} is a tombstone now.",
            args.duplicate, args.survivor, args.duplicate
        );
        for conflict in &applied.conflicts {
            said.push_str(&format!(
                "\nBoth had {}: {} kept {}, not {}.",
                conflict.field, args.survivor, conflict.survivor, conflict.duplicate
            ));
        }
        Ok(said)
    }

    /// place_output: point the inbox entry `args.entry` at `args.target`,
    /// saying why, for the user to accept.
    pub(crate) fn place_output_call(&self, args: &PlaceOutputArgs) -> Result<String, String> {
        let target = ItemKey::parse(&args.target)?;
        let Ok(Some(record)) = self.store.load_item(&target) else {
            return Err(format!(
                "There is no item {target}; name one that exists, by kind/id."
            ));
        };
        let root = &self.project.root;
        let aimed = (args.target.as_str(), Some(record.version));
        let moved =
            inbox::retarget(root, &args.entry, aimed, &args.why).map_err(unwritten_inbox)?;
        if moved.is_none() {
            return Err(format!("There is no inbox entry {:?}.", args.entry));
        }
        self.emit_inbox();
        Ok(format!(
            "The output waits in the inbox for {}, for the user to accept.",
            args.target
        ))
    }

    /// The part `text` makes for `record`, and its bytes: where the kind
    /// keeps the slot's file, as the first text type the slot names, else
    /// markdown. Refused when the kind keeps no files, the file is there
    /// already and isn't the item's own, or it is a data part that breaks
    /// its contract ([`crate::data_parts`]).
    fn text_part(
        &self,
        catalog: &KindCatalog,
        registry: &leviath_core::mime::MimeRegistry,
        record: &ItemRecord,
        text: &ItemText,
    ) -> Result<(PartRef, Vec<u8>), String> {
        let kind = record.kind.as_str();
        let Some(slot) = catalog.slot(kind, &text.slot) else {
            return Err(format!("A {kind} has no part {:?}.", text.slot));
        };
        let own = slot.accepts.iter().filter(|pattern| {
            let text = pattern.starts_with("text/") || APP_TEXT_TYPES.contains(&pattern.as_str());
            text && !pattern.ends_with('*')
        });
        // The slot's own text type (a data format such as JSON is one),
        // else markdown: text is saved as text whatever the slot takes, and
        // the part records that.
        let mime = own
            .map(String::as_str)
            .chain(TEXT_TYPES)
            .find_map(|candidate| MimeType::parse(candidate).ok())
            .expect("a text type parses");
        let layout = catalog
            .get(kind)
            .and_then(|def| def.layout.clone())
            .ok_or_else(|| format!("The kind {kind} doesn't say where its files go."))?;
        let info = registry.info(&mime);
        let ext = info.extensions.first().map_or("txt", String::as_str);
        let path = layout.path_for(&record.id.0, &slot.name, 1, ext)?;
        let owned = record.parts.iter().any(|part| part.path == path);
        if !owned && self.project.root.join(path.as_str()).exists() {
            return Err(format!(
                "{path} is already there and isn't {}'s; save it under another item id.",
                record.key()
            ));
        }
        let bytes = text.content.clone().into_bytes();
        // A data part holds to its contract or is not saved: a tile map
        // with its size alone is a stub no panel draws and no code loads.
        if let Some(Err(errors)) = self.check_part(catalog, record, &slot.name, &bytes) {
            return Err(format!(
                "{}'s {} breaks its contract; write it whole as its contract says, or leave \
                 the part out for the agent that makes it:\n{}",
                record.key(),
                slot.name,
                panel_spec::contract::lines(&errors)
            ));
        }
        let blob = Blob::new(mime, bytes.clone());
        Ok((PartRef::describe(&slot.name, path, &blob, registry), bytes))
    }
}

pub(crate) mod left_empty;

#[cfg(test)]
mod tests;
