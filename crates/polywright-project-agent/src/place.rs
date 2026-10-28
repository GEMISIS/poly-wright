//! Placing a run's staged outputs once it is over and its files landed.
//!
//! Each staged change ([`Staged`]) goes through the store, by the run's
//! agent, from the run, guarded by the version the run was fed:
//!
//! - a proposal placed **directly** is applied where it says, and logged
//!   with the run;
//! - one whose place is a **judgment** becomes an entry in the outputs
//!   inbox, for the user to accept, retarget or reject;
//! - a create the store finds **may duplicate** an item is settled by the
//!   duplicate protocol: for a kind the user sees, a decision card (reuse
//!   it, link as a variant, or create it anyway) asks them; for an agent's
//!   internal kind, PolyWright decides (an exact duplicate is reused, a
//!   near one made anyway, the candidates in its provenance), unless the
//!   agent said what to do. The cards waiting on the user are kept in
//!   `.polywright/local/duplicates.json` ([`Duplicates`]), so an answer
//!   after a restart still makes what it chose;
//! - a change to an item that changed during the run is **held**
//!   ([`HeldPlacement`]), for the conflict resolver.
//!
//! A whole record PolyWright made of the run's files (a run's output kept
//! as an item, its files laid out where a kind keeps them) is saved whole,
//! guarded the same way. When the item changed meanwhile, the change is
//! merged field by field, slot by slot and link by link (three ways: what
//! the run was fed, what it made, what is there now); what both changed
//! differently is held.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::Utc;
use panel_spec::slice::{Mutation, Origin};
use polywright_context::backend::ItemStore;
use polywright_context::item::{ItemKey, ItemRecord};
use polywright_context::stage::{Placement, RunVersions, Staged, StagedRun};
use polywright_context::store::{OnDuplicate, Relation};
use polywright_context::{Envelope, HeldPlacement, Refusal, Store};
use polywright_core::conversation::{MessageContent, Question, QuestionOption, Role};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::files::write_atomic;
use polywright_core::inbox::{self, InboxEntry};
use polywright_core::task::TaskRecord;
use polywright_core::{ConversationId, MARKER_DIR, QuestionId};

use crate::service::Service;

/// Where the duplicate cards waiting on the user are kept, relative to
/// `.polywright/`.
pub(crate) const DUPLICATES_FILE: &str = "local/duplicates.json";

/// The decision cards asked about possible duplicates, by question, each
/// with the create it decides: kept in memory, and in [`DUPLICATES_FILE`]
/// so they outlive a restart.
#[derive(Debug)]
pub(crate) struct Duplicates {
    /// The file.
    path: PathBuf,
    /// The cards waiting, read from the file when the project opened.
    waiting: Mutex<BTreeMap<QuestionId, Envelope>>,
}

impl Duplicates {
    /// The cards waiting in the project at `root`; none when the file is
    /// missing or can't be read.
    pub(crate) fn new(root: &Path) -> Self {
        let path = root.join(MARKER_DIR).join(DUPLICATES_FILE);
        let waiting = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            path,
            waiting: Mutex::new(waiting),
        }
    }

    /// The cards, locked.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<QuestionId, Envelope>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `waiting` in the file. One that can't be written is said in
    /// the log: the cards still wait in memory until the app closes.
    fn save(&self, waiting: &BTreeMap<QuestionId, Envelope>) {
        let saved = serde_json::to_vec_pretty(waiting)
            .map_err(std::io::Error::other)
            .and_then(|text| write_atomic(&self.path, &text));
        if let Err(error) = saved {
            tracing::warn!(%error, "the duplicate cards couldn't be kept for a restart");
        }
    }

    /// Wait on the user's answer to `question`, which decides `envelope`.
    pub(crate) fn ask(&self, question: QuestionId, envelope: Envelope) {
        let mut waiting = self.lock();
        waiting.insert(question, envelope);
        self.save(&waiting);
    }

    /// The create `question` decides, taken out: it is answered once.
    fn take(&self, question: &QuestionId) -> Option<Envelope> {
        let mut waiting = self.lock();
        let envelope = waiting.remove(question)?;
        self.save(&waiting);
        Some(envelope)
    }

    /// Forget the cards `run`'s creates asked, its task undone: answering
    /// one makes nothing now.
    pub(crate) fn forget_run(&self, run: &str) {
        let mut waiting = self.lock();
        let before = waiting.len();
        waiting.retain(|_, envelope| !from_run(envelope, run));
        if waiting.len() != before {
            self.save(&waiting);
        }
    }

    /// Whether `question` is a duplicate's decision card.
    pub(crate) fn asks(&self, question: &QuestionId) -> bool {
        self.lock().contains_key(question)
    }
}

/// What placing a run came to.
#[derive(Debug, Default)]
pub(crate) struct Settled {
    /// The items it changed, by `kind/id`.
    pub(crate) applied: BTreeSet<String>,
    /// How many went to the inbox.
    pub(crate) inbox: usize,
    /// The duplicate questions it asked.
    pub(crate) asked: Vec<Question>,
    /// What was held, for the conflict resolver.
    pub(crate) held: Vec<HeldPlacement>,
    /// What went wrong, in words.
    pub(crate) notes: Vec<String>,
    /// The versions the run's own changes left its items at.
    versions: RunVersions,
}

/// Whether `envelope` is a change `run` made: by its agent in it, from it,
/// or placed from it.
pub(crate) fn from_run(envelope: &Envelope, run: &str) -> bool {
    let by = matches!(&envelope.actor, panel_spec::slice::Actor::Agent { run: Some(of), .. } if of == run);
    let from = matches!(&envelope.origin, Origin::Run { id: of } | Origin::Placement { run: of } if of == run);
    by || from
}

/// The card option an agent's `choice` for a possible duplicate names,
/// which the card recommends; `None` for asking.
fn hinted(choice: OnDuplicate) -> Option<usize> {
    match choice {
        OnDuplicate::Ask => None,
        OnDuplicate::Reuse => Some(0),
        OnDuplicate::Link { .. } => Some(1),
        OnDuplicate::CreateAnyway => Some(2),
    }
}

/// The decision card for `envelope`'s create, which may duplicate
/// `existing`.
pub(crate) fn duplicate_question(envelope: &Envelope, existing: &[String]) -> Question {
    let what = match &envelope.mutation {
        Mutation::CreateItem { kind, id, .. } => match id {
            Some(id) => format!("{kind}/{id}"),
            None => format!("a new {kind}"),
        },
        other => other.subject().to_owned(),
    };
    let best = existing.first().cloned().unwrap_or_default();
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "An agent made {what}, which may already exist as {}. Keep which?",
            existing.join(", ")
        ),
        options: vec![
            QuestionOption {
                label: format!("Use {best}"),
                description: "Keep the existing item; nothing new is made.".to_string(),
            },
            QuestionOption {
                label: format!("Make a variant of {best}"),
                description: "Make the new item, linked to the existing one as its variant."
                    .to_string(),
            },
            QuestionOption {
                label: "Make it anyway".to_string(),
                description: "Make the new item; the possible duplicates are noted on it."
                    .to_string(),
            },
        ],
        recommended: Some(hinted(envelope.on_duplicate).unwrap_or(0)),
        allow_free_text: false,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
    }
}

/// The duplicate choice option `index` of [`duplicate_question`] names.
fn choice_of(index: usize) -> OnDuplicate {
    match index {
        0 => OnDuplicate::Reuse,
        1 => OnDuplicate::Link {
            rel: Relation::VariantOf,
        },
        _ => OnDuplicate::CreateAnyway,
    }
}

/// What PolyWright decides for a possible duplicate of an internal kind:
/// reuse an exact one, make it anyway beside a near one.
fn decided(candidates: &[polywright_context::registry::Candidate]) -> OnDuplicate {
    match candidates.iter().any(|candidate| candidate.exact) {
        true => OnDuplicate::Reuse,
        false => OnDuplicate::CreateAnyway,
    }
}

/// Whether `kind` is an agent's internal kind, which the user never sees.
pub(crate) fn internal(store: &Store, kind: &str) -> bool {
    store
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(kind).map(|def| def.internal))
        .unwrap_or(false)
}

/// `envelope`'s change in a line, for an inbox entry.
fn diff(envelope: &Envelope) -> String {
    match &envelope.mutation {
        Mutation::CreateItem { kind, fields, .. } => {
            format!("new {kind}: {}", serde_json::Value::Object(fields.clone()))
        }
        Mutation::SetField { item, path, value } => format!("{item} {path}: {value}"),
        Mutation::SetAsset { item, slot, path } => format!("{item} {slot}: {path}"),
        Mutation::AddLink { from, link, to } => format!("{from} {link} -> {to}"),
        Mutation::RemoveLink { from, link, to } => format!("{from} {link} -/-> {to}"),
        Mutation::Annotate { item, note, .. } => format!("{item}: note \"{note}\""),
        other => format!("{:?} on {}", other.kind(), other.subject()),
    }
}

/// The three-way merge of a record PolyWright made, `ours`, over `fed`,
/// with the item as it is now, `theirs`: each field, slot and link both
/// changed differently is a conflict, as the change it would have made.
fn merged(fed: &ItemRecord, ours: &ItemRecord, theirs: &ItemRecord) -> (ItemRecord, Vec<Mutation>) {
    let mut out = theirs.clone();
    let mut conflicts = Vec::new();
    let effects = polywright_context::store::record_effects(Some(fed), ours);
    let names: BTreeSet<&String> = fed.fields.keys().chain(ours.fields.keys()).collect();
    for name in names {
        let (base, mine, now) = (
            fed.fields.get(name),
            ours.fields.get(name),
            theirs.fields.get(name),
        );
        if mine == base || mine == now {
            continue;
        }
        match (now == base, mine) {
            (true, Some(value)) => {
                out.fields.insert(name.clone(), value.clone());
            }
            (true, None) => {
                out.fields.remove(name);
            }
            (false, _) => conflicts.extend(effects.iter().find(|effect| {
                matches!(effect, Mutation::SetField { path, .. } if *path == panel_spec::pointer::push("", name))
            }).cloned()),
        }
    }
    let slots: BTreeSet<&String> = fed
        .parts
        .iter()
        .chain(&ours.parts)
        .map(|part| &part.slot)
        .collect();
    for slot in slots {
        let of = |record: &ItemRecord| -> Vec<_> {
            record
                .parts
                .iter()
                .filter(|part| part.slot == *slot)
                .cloned()
                .collect()
        };
        let (base, mine, now) = (of(fed), of(ours), of(theirs));
        if mine == base || mine == now {
            continue;
        }
        match now == base {
            true => {
                out.parts.retain(|part| part.slot != *slot);
                out.parts.extend(mine);
            }
            false => conflicts.extend(
                effects
                    .iter()
                    .find(
                        |effect| matches!(effect, Mutation::SetAsset { slot: s, .. } if s == slot),
                    )
                    .cloned(),
            ),
        }
    }
    let links: BTreeSet<&String> = fed
        .refs
        .iter()
        .chain(&ours.refs)
        .map(|link| &link.name)
        .collect();
    for name in links {
        let of = |record: &ItemRecord| -> Vec<_> {
            record
                .refs
                .iter()
                .filter(|link| link.name == *name)
                .cloned()
                .collect()
        };
        let (base, mine, now) = (of(fed), of(ours), of(theirs));
        if mine == base || mine == now {
            continue;
        }
        match now == base {
            true => {
                out.refs.retain(|link| link.name != *name);
                out.refs.extend(mine);
            }
            false => conflicts.extend(effects.iter().find(|effect| {
                matches!(effect, Mutation::AddLink { link, .. } | Mutation::RemoveLink { link, .. } if link == name)
            }).cloned()),
        }
    }
    (out, conflicts)
}

/// What a run made so far, over what it was fed: the items its
/// `workspace` holds, each as the `project`'s model has it now when it has
/// it, then the project's other items, each as `staged` has it when the run
/// staged a record for it, then the ones only `staged` holds. By key.
pub(crate) fn overlaid(
    project: &dyn ItemStore,
    workspace: &dyn ItemStore,
    staged: &StagedRun,
) -> Result<Vec<ItemRecord>, String> {
    let read = |items: Result<Vec<ItemRecord>, _>| {
        items.map_err(|error: polywright_context::StoreError| error.to_string())
    };
    let mut items: BTreeMap<ItemKey, ItemRecord> = BTreeMap::new();
    for item in read(workspace.load_all_items())?
        .into_iter()
        .chain(read(project.load_all_items())?)
    {
        items.insert(item.key(), item);
    }
    for record in staged.records().map_err(|error| error.to_string())? {
        items.insert(record.key(), record);
    }
    Ok(items.into_values().collect())
}

impl Service {
    /// Place every change `run` staged, as its run's outputs (see the
    /// module), then clear its staged folder. A duplicate's decision card
    /// goes in `conversation`, the inbox when there is none. Nothing that
    /// goes wrong stops the rest: it is a note.
    pub(crate) fn place_run(&self, run: &str, conversation: Option<&ConversationId>) -> Settled {
        let mut settled = Settled::default();
        let staged = StagedRun::new(&self.project.root, run);
        let entries = match staged.entries() {
            Ok(entries) => entries,
            Err(error) => {
                settled.notes.push(format!(
                    "PolyWright couldn't read what the run staged: {error}"
                ));
                return settled;
            }
        };
        // Each change leaves the staged file once it is placed, so placing
        // again after a crash never places it twice; one the project
        // couldn't be read or written for stays, to be placed again.
        let mut rest: std::collections::VecDeque<Staged> = entries.into();
        let mut kept: Vec<Staged> = Vec::new();
        while let Some(entry) = rest.pop_front() {
            let placed = match entry.clone() {
                Staged::Proposal {
                    envelope,
                    placement,
                    note,
                    ..
                } => self.place_proposal(
                    run,
                    *envelope,
                    placement,
                    &note,
                    conversation,
                    &mut settled,
                ),
                Staged::Record {
                    record,
                    fed,
                    actor,
                    origin,
                } => self.place_record(*record, fed.map(|fed| *fed), (actor, origin), &mut settled),
            };
            if !placed {
                kept.push(entry);
            }
            let left: Vec<Staged> = kept.iter().chain(&rest).cloned().collect();
            if let Err(error) = staged.replace(&left) {
                tracing::warn!(%error, %run, "a placed change could not be taken off the run's staged list");
            }
        }
        let cleared = match kept.is_empty() {
            true => staged.clear(),
            false => Ok(()),
        };
        if let Err(error) = cleared {
            tracing::warn!(%error, %run, "a placed run's staged folder could not be removed");
        }
        settled
    }

    /// Place one proposal of `run`'s: whether it was settled (placed,
    /// parked, asked about, held or refused for good), not left for another
    /// try because the project couldn't be read or written.
    fn place_proposal(
        &self,
        run: &str,
        envelope: Envelope,
        placement: Placement,
        note: &str,
        conversation: Option<&ConversationId>,
        settled: &mut Settled,
    ) -> bool {
        if placement == Placement::Review {
            return self.to_inbox(run, envelope, note, settled);
        }
        let store = self.model();
        let mut envelope = envelope;
        settled.versions.guard(&mut envelope);
        // For a kind the user sees, a possible duplicate is theirs to
        // settle: what the agent chose is only the card's recommendation.
        let what = match &envelope.mutation {
            Mutation::CreateItem { kind, .. } => Some((kind.clone(), envelope.on_duplicate)),
            _ => None,
        };
        let hint = match what {
            Some((kind, choice)) if choice != OnDuplicate::Ask && !internal(store, &kind) => {
                Some(choice)
            }
            _ => None,
        };
        let applied = match hint {
            Some(_) => store.apply(envelope.clone().on_duplicate(OnDuplicate::Ask)),
            None => store.apply(envelope.clone()),
        };
        match applied {
            Ok(applied) => {
                settled.versions.applied(&applied);
                settled.applied.extend(applied.keys);
            }
            Err(Refusal::PossibleDuplicate { candidates }) => {
                let kind = envelope.mutation.subject().to_owned();
                match (envelope.on_duplicate, internal(store, &kind)) {
                    (OnDuplicate::Ask, true) => {
                        let decided = envelope.clone().on_duplicate(decided(&candidates));
                        return self.place_proposal(
                            run,
                            decided,
                            placement,
                            note,
                            conversation,
                            settled,
                        );
                    }
                    (_, _) if conversation.is_none() => {
                        return self.to_inbox(run, envelope, note, settled);
                    }
                    _ => {
                        let keys: Vec<String> =
                            candidates.into_iter().map(|c| c.existing).collect();
                        let question = duplicate_question(&envelope, &keys);
                        // Kept, then asked at once: the change leaves the
                        // run's staged list only once both are done.
                        self.duplicates().ask(question.id.clone(), envelope);
                        if let Some(conversation) = conversation {
                            self.ask_duplicate(conversation, &question);
                        }
                        settled.asked.push(question);
                    }
                }
            }
            Err(Refusal::Held { item, base, .. }) => {
                let current = ItemKey::parse(&item)
                    .ok()
                    .and_then(|key| store.backend().load_item(&key).ok().flatten());
                settled.held.push(HeldPlacement {
                    key: item,
                    fed_version: base,
                    proposal: envelope,
                    current,
                });
            }
            Err(Refusal::Failed { message }) => {
                settled.notes.push(format!(
                    "A change to {} wasn't placed yet: {message}. It is placed when the task \
                     lands again.",
                    envelope.mutation.subject(),
                ));
                return false;
            }
            Err(refusal) => settled.notes.push(format!(
                "A change to {} wasn't placed: {}",
                envelope.mutation.subject(),
                refusal.panel_error().message
            )),
        }
        true
    }

    /// Put `envelope` in the outputs inbox, as `run`'s, guarded by the
    /// version its item is at now when the run didn't pin one, so
    /// accepting it later never writes over what changed since. Whether
    /// it went in.
    fn to_inbox(
        &self,
        run: &str,
        mut envelope: Envelope,
        note: &str,
        settled: &mut Settled,
    ) -> bool {
        let target = match &envelope.mutation {
            Mutation::CreateItem { .. } | Mutation::RegisterType { .. } => None,
            other => Some(other.subject().to_owned()),
        };
        if envelope.base_version.is_none() {
            envelope.base_version = target
                .as_deref()
                .and_then(|target| ItemKey::parse(target).ok())
                .and_then(|key| self.model().backend().load_item(&key).ok().flatten())
                .map(|record| record.version);
        }
        let mut diff = diff(&envelope);
        if !note.is_empty() {
            diff = format!("{note}\n{diff}");
        }
        let entry = InboxEntry {
            id: polywright_context::ids::new_id("inbox"),
            run: run.to_owned(),
            proposal: envelope,
            target,
            diff,
            created: Utc::now(),
        };
        match inbox::append(&self.project.root, &entry) {
            Ok(()) => {
                settled.inbox += 1;
                true
            }
            Err(error) => {
                settled
                    .notes
                    .push(format!("PolyWright couldn't add to the inbox: {error}"));
                false
            }
        }
    }

    /// Save a whole record PolyWright made over `fed`, merging it with the
    /// item's changes since when there are any. Whether it was settled,
    /// as for a proposal.
    fn place_record(
        &self,
        record: ItemRecord,
        fed: Option<ItemRecord>,
        (actor, origin): (panel_spec::slice::Actor, Origin),
        settled: &mut Settled,
    ) -> bool {
        let store = self.model();
        let key = record.key().to_string();
        // A new item is made only if nothing took its key meanwhile.
        let base = Some(fed.as_ref().map_or(0, |fed| fed.version));
        let saved = store.apply_record(record.clone(), actor.clone(), origin.clone(), base);
        match saved {
            Ok(applied) => {
                settled.applied.extend(applied.keys);
                return true;
            }
            Err(Refusal::Held { .. }) => {}
            Err(refusal) => {
                settled.notes.push(format!(
                    "{key} wasn't recorded: {}",
                    refusal.panel_error().message
                ));
                return !matches!(refusal, Refusal::Failed { .. });
            }
        }
        let current = ItemKey::parse(&key)
            .ok()
            .and_then(|parsed| store.backend().load_item(&parsed).ok().flatten());
        let (Some(fed), Some(theirs)) = (fed, current.clone()) else {
            // Made by someone else meanwhile, or gone: the resolver decides.
            let mutation = Mutation::CreateItem {
                kind: record.kind.to_string(),
                id: Some(record.id.0.clone()),
                fields: record.fields.clone(),
            };
            settled.held.push(HeldPlacement {
                key,
                fed_version: 0,
                proposal: Envelope::new(mutation, actor, origin),
                current,
            });
            return true;
        };
        let (merged, conflicts) = merged(&fed, &record, &theirs);
        if merged != theirs {
            let version = theirs.version;
            match store.apply_record(merged, actor.clone(), origin.clone(), Some(version)) {
                Ok(applied) => settled.applied.extend(applied.keys),
                Err(refusal) => settled.notes.push(format!(
                    "{key} wasn't recorded: {}",
                    refusal.panel_error().message
                )),
            }
        }
        for mutation in conflicts {
            settled.held.push(HeldPlacement {
                key: key.clone(),
                fed_version: fed.version,
                proposal: Envelope::new(mutation, actor.clone(), origin.clone()).base(fed.version),
                current: Some(theirs.clone()),
            });
        }
        true
    }

    /// Place what `record`'s task staged, now that it landed: what went
    /// wrong joins its notes, the inbox is shown again when it gained
    /// entries, and what was held goes to the conflict resolver
    /// ([`Service::held_placements`]).
    pub(crate) fn place_task(self: &Arc<Self>, record: &mut TaskRecord) {
        let settled = self.place_run(&record.id.0, record.conversation.as_ref());
        if settled.inbox > 0 {
            self.emit_inbox();
        }
        let result = record.result.get_or_insert_with(Default::default);
        result.notes.extend(settled.notes);
        self.held_placements(record, settled.held);
    }

    /// Undo what placing `record`'s task changed, newest first, as the
    /// user undoing it: its files are undone, so its items go back too. A
    /// change undone already, or changed again since, stays, and the
    /// task's notes say so.
    pub(crate) fn unplace_task(&self, record: &mut TaskRecord) {
        let store = self.model();
        let entries = store.log().entries().unwrap_or_default();
        let undone = polywright_core::timeline::undone(&entries);
        let run = &record.id.0;
        // What still waits to be placed goes with it: its outputs in the
        // inbox, its duplicate cards and its held changes.
        let root = &self.project.root;
        let forgotten = inbox::forget_run(root, run);
        crate::panel_host::logged("taking an undone task's outputs from the inbox", forgotten);
        self.duplicates().forget_run(run);
        self.forget_held(run);
        let placed = entries.iter().rev().filter_map(|entry| match entry {
            polywright_context::log::Entry::Mutation(entry) if !undone.contains(&entry.seq) => {
                match &entry.origin {
                    Origin::Placement { run: of } | Origin::Run { id: of } if of == run => {
                        Some(entry.seq)
                    }
                    _ => None,
                }
            }
            _ => None,
        });
        let mut kept = Vec::new();
        for seq in placed.collect::<Vec<_>>() {
            if let Err(refusal) = store.undo(seq, panel_spec::slice::Actor::User, false) {
                kept.push(refusal.panel_error().message);
            }
        }
        if !kept.is_empty() {
            let result = record.result.get_or_insert_with(Default::default);
            result.notes.push(format!(
                "Some of what it made for its items stayed: {}",
                kept.join("; ")
            ));
        }
    }

    /// `held`, placements of `record`'s the version guard held: code
    /// settles what it safely can and the conflict resolver works on the
    /// rest, since the task was the user's to start. The task's notes say
    /// which items still wait on a decision.
    pub(crate) fn held_placements(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        held: Vec<HeldPlacement>,
    ) {
        if held.is_empty() {
            return;
        }
        let keys: BTreeSet<String> = held.iter().map(|held| held.key.clone()).collect();
        let open = self.resolve_held(held);
        if open.is_empty() {
            return;
        }
        let keys: Vec<String> = keys.into_iter().collect();
        let result = record.result.get_or_insert_with(Default::default);
        result.notes.push(format!(
            "{} changed while the task ran, so some of what it made for them waits on a \
             decision.",
            keys.join(", ")
        ));
    }

    /// The duplicate decision cards waiting on the user.
    pub(crate) fn duplicates(&self) -> &Duplicates {
        &self.panels.duplicates
    }

    /// Ask `question` in `conversation`.
    pub(crate) fn ask_duplicate(&self, id: &ConversationId, question: &Question) {
        let mut state = self.state();
        let conversation = crate::turn::conversation(&mut state, id);
        self.post(
            id,
            conversation,
            Role::Agent,
            MessageContent::Question(question.clone()),
        );
    }

    /// The user answered the duplicate card `question` in `id`: apply its
    /// create as they chose, and record their choice.
    pub(crate) fn duplicate_answered(
        self: &Arc<Self>,
        id: &ConversationId,
        question: &Question,
        index: usize,
        choice: &str,
    ) {
        self.decided(id, question, choice, DecisionStatus::Accepted);
        let Some(envelope) = self.duplicates().take(&question.id) else {
            return;
        };
        // A merge the Project Agent asked about is made only on "Merge
        // them"; a create is made as the user chose.
        let envelope = match (&envelope.mutation, index) {
            (Mutation::MergeItems { .. }, 0) => envelope,
            (Mutation::MergeItems { .. }, _) => return,
            _ => envelope.on_duplicate(choice_of(index)),
        };
        if let Err(refusal) = self.model().apply(envelope) {
            self.warn(format!(
                "That item couldn't be made: {}",
                refusal.panel_error().message
            ));
        }
    }
}

#[cfg(test)]
mod tests;
