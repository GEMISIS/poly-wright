//! Model conflicts: a working copy whose file changed under it (an
//! external edit, found by the watcher or before a commit), and an
//! agent's change held because its item changed since it was fed
//! ([`HeldPlacement`], from placement).
//!
//! Code settles what it safely can first ([`Store::settle_stale`],
//! [`Store::settle_held`]): deterministic, logged and undoable, so it runs
//! whenever a conflict is found. What is left stays open, kept in
//! `.polywright/local/conflicts.json`, and badged on its item with a
//! decision card ([`ConflictCard`]); nothing else waits for it. The
//! conflict resolver is asked only as part of something the user started
//! (a Save to file, a run they started being placed): it prepares the
//! choices, each with what it loses (rebase, fork into a `variant_of`
//! item, discard; for a held change, the agent's, a merge, or discard),
//! settles what it can, and asks the user the rest. PolyWright carries out
//! each choice through the store, after checking the conflict is still
//! the one the resolver was shown; one that changed is settled by code
//! again and goes round once more, up to [`MAX_ROUNDS`].

use std::sync::Arc;

use leviath_core::mime::sha256_hex;
use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_backend::tools::{DispatchArgs, FileResolved, Resolution};
use polywright_context::item::{ItemKey, ItemRecord};
use polywright_context::{Envelope, HeldPlacement, Settled, StaleWorkingCopy, Store};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{ConflictCard, SettleOption};
use polywright_core::{ConversationId, TaskId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{CONFLICT_RESOLVER, MAX_ROUNDS, Resolving, parse_answer};
use crate::context;
use crate::service::Service;
use crate::tasks::{Launch, plural};

/// Where the open model conflicts are kept, in `.polywright/`.
pub(crate) const PENDING_FILE: &str = "local/conflicts.json";

/// How a resolver run for model conflicts names the batch it settles.
pub(crate) const BATCH: &str = "conflicts_";

/// A stale working copy, as the `conflicts` input tags it.
pub(crate) const STALE: &str = "stale_working_copy";

/// A held placement, as the `conflicts` input tags it.
pub(crate) const HELD: &str = "held_placement";

/// Why a conflict stays open after the resolver chose: it changed again.
pub(crate) const CHANGED_AGAIN: &str = "It changed again while it was being settled.";

/// Why a conflict stays open: the choice doesn't settle one of its kind.
pub(crate) const NOT_A_CHOICE: &str = "That isn't a way to settle this conflict.";

/// Why a conflict stays open when the resolver said nothing about it.
pub(crate) const NOT_SAID: &str = "The conflict resolver didn't say how to settle it.";

/// A model conflict.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ModelConflict {
    /// A working copy whose file changed under it.
    StaleWorkingCopy(StaleWorkingCopy),
    /// An agent's change held because its item changed since.
    HeldPlacement(Box<HeldPlacement>),
}

/// An open model conflict, as it is kept.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Pending {
    /// Its id.
    pub(crate) id: String,
    /// The conflict.
    pub(crate) conflict: ModelConflict,
    /// Why code could not settle it, or why it is still open.
    pub(crate) why: String,
    /// The resolver run working on it, when one is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) batch: Option<String>,
    /// How many resolver runs have worked on it.
    #[serde(default)]
    pub(crate) rounds: usize,
}

impl ModelConflict {
    /// Its id: `stale:<item>#<slot>`, or `held:<item>@<fed version>:<n>`
    /// with `n` naming the proposal.
    pub(crate) fn id(&self) -> String {
        match self {
            ModelConflict::StaleWorkingCopy(stale) => {
                format!("stale:{}#{}", stale.item, stale.slot)
            }
            ModelConflict::HeldPlacement(held) => {
                let proposal = serde_json::to_vec(&held.proposal.mutation).unwrap_or_default();
                let short: String = sha256_hex(&proposal).chars().take(8).collect();
                format!("held:{}@{}:{short}", held.key, held.fed_version)
            }
        }
    }

    /// The item it is on.
    pub(crate) fn item(&self) -> &str {
        match self {
            ModelConflict::StaleWorkingCopy(stale) => &stale.item,
            ModelConflict::HeldPlacement(held) => &held.key,
        }
    }

    /// Its tag in the `conflicts` input.
    fn kind(&self) -> &'static str {
        match self {
            ModelConflict::StaleWorkingCopy(_) => STALE,
            ModelConflict::HeldPlacement(_) => HELD,
        }
    }

    /// The ways the user can settle it, each with what it loses.
    fn options(&self) -> Vec<SettleOption> {
        let option = |choice: Resolution, label: &str, loses: &str| SettleOption {
            choice: json_name(choice),
            label: label.to_owned(),
            loses: loses.to_owned(),
        };
        let loss = |choice: Resolution| choice.loss().unwrap_or_default();
        match self {
            ModelConflict::StaleWorkingCopy(_) => vec![
                option(
                    Resolution::Rebase,
                    "Move my edits onto the new version",
                    loss(Resolution::Rebase),
                ),
                option(
                    Resolution::Fork,
                    "Keep my edits as a variant",
                    loss(Resolution::Fork),
                ),
                option(
                    Resolution::Discard,
                    "Drop my edits",
                    loss(Resolution::Discard),
                ),
            ],
            ModelConflict::HeldPlacement(_) => vec![
                option(
                    Resolution::Theirs,
                    "Use the agent's change",
                    "What changed since is replaced.",
                ),
                option(
                    Resolution::Discard,
                    "Keep it as it is",
                    "The agent's change is dropped.",
                ),
            ],
        }
    }

    /// What it is, in a short sentence.
    fn title(&self) -> String {
        match self {
            ModelConflict::StaleWorkingCopy(stale) => format!(
                "{}'s {} changed outside PolyWright under unsaved edits",
                stale.item, stale.slot
            ),
            ModelConflict::HeldPlacement(held) => format!(
                "An agent's change to {} was held: it changed since the agent saw it",
                held.key
            ),
        }
    }

    /// Its block in the resolver's `conflicts` input.
    fn block(&self, id: &str, why: &str, store: &Store) -> String {
        let head = format!(
            "--- conflict: {id} ---\nkind: {}\nitem: {}\nwhy code could not settle it: {why}\n",
            self.kind(),
            self.item()
        );
        let body = match self {
            ModelConflict::StaleWorkingCopy(stale) => {
                let layers: Vec<String> = stale
                    .layers
                    .iter()
                    .map(|layer| {
                        format!(
                            "{} | {:?} | by {} | {} | {}",
                            layer.id,
                            layer.kind,
                            polywright_context::log::actor_name(&layer.actor),
                            if layer.visible { "shown" } else { "hidden" },
                            layer.payload
                        )
                    })
                    .collect();
                format!(
                    "slot: {}\nfile: {}\nold version (the layers sit on it): {}\nnew version: {}\n\n\
                     [layers, bottom first: id | kind | by | shown | payload]\n{}\n",
                    stale.slot,
                    stale.path,
                    stale.old_base,
                    stale.new_sha256.as_deref().unwrap_or("(the file is gone)"),
                    layers.join("\n")
                )
            }
            ModelConflict::HeldPlacement(held) => {
                let fields = |record: Option<&ItemRecord>, missing: &str| {
                    record.map_or_else(
                        || missing.to_owned(),
                        |record| {
                            format!(
                                "version {}: {}",
                                record.version,
                                Value::Object(record.fields.clone())
                            )
                        },
                    )
                };
                let fed = held.fed(store);
                format!(
                    "fed at version {}\n\n[proposal: the agent's change]\n{}\n\n\
                     [fed: the item as the agent saw it]\n{}\n\n[current: the item now]\n{}\n",
                    held.fed_version,
                    serde_json::to_string(&held.proposal.mutation).unwrap_or_default(),
                    fields(fed.as_ref(), "(no longer known)"),
                    fields(held.current.as_ref(), "(removed)"),
                )
            }
        };
        format!("{head}{body}")
    }
}

/// `choice` as serde writes it.
fn json_name(choice: Resolution) -> String {
    serde_json::to_value(choice)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Whether the resolver task `resolves` names a batch of model conflicts.
pub(crate) fn is_batch(resolves: &TaskId) -> bool {
    resolves.0.starts_with(BATCH)
}

impl Service {
    /// Where the open model conflicts are kept.
    fn pending_path(&self) -> std::path::PathBuf {
        self.project
            .root
            .join(polywright_context::MARKER_DIR)
            .join(PENDING_FILE)
    }

    /// The open model conflicts; one settled since (a stale copy the user
    /// moved, dropped or forked from a panel) is no longer listed.
    pub(crate) fn pending_conflicts(&self) -> Vec<Pending> {
        let path = self.pending_path();
        let text = polywright_context::files::read_if_exists(&path)
            .ok()
            .flatten();
        let all: Vec<Pending> = text
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        all.into_iter()
            .filter(|pending| match &pending.conflict {
                ModelConflict::StaleWorkingCopy(stale) => self
                    .model()
                    .stale_conflict(&stale.item, &stale.slot)
                    .is_some(),
                ModelConflict::HeldPlacement(_) => true,
            })
            .collect()
    }

    /// The open model conflicts' lock: held across reading, changing and
    /// writing them.
    pub(crate) fn pending_locked(&self) -> std::sync::MutexGuard<'_, ()> {
        self.pending_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Conflicts a resolver run was working on when PolyWright closed, a
    /// run that is no longer `resolving`, wait for the user.
    pub(crate) fn release_batches(&self, resolving: &[&TaskId]) {
        let _locked = self.pending_locked();
        let mut pending = self.pending_conflicts();
        let mut changed = false;
        for open in &mut pending {
            let gone = open
                .batch
                .as_ref()
                .is_some_and(|batch| !resolving.iter().any(|task| task.0 == *batch));
            if gone {
                open.batch = None;
                open.why = crate::restart::INTERRUPTED.to_owned();
                changed = true;
            }
        }
        if changed {
            self.save_pending(&pending);
        }
    }

    /// Drop the held changes `run` made, its task undone: choosing "Use
    /// the agent's change" on one would put back what was undone.
    pub(crate) fn forget_held(&self, run: &str) {
        let _locked = self.pending_locked();
        let mut pending = self.pending_conflicts();
        let before = pending.len();
        pending.retain(|open| match &open.conflict {
            ModelConflict::HeldPlacement(held) => !crate::place::from_run(&held.proposal, run),
            ModelConflict::StaleWorkingCopy(_) => true,
        });
        if pending.len() != before {
            self.save_pending(&pending);
        }
    }

    /// Keep `pending` as the open model conflicts.
    fn save_pending(&self, pending: &[Pending]) {
        let text = serde_json::to_string_pretty(pending).unwrap_or_default();
        let written =
            polywright_context::files::write_atomic(&self.pending_path(), text.as_bytes());
        crate::panel_host::logged("keeping the open conflicts", written);
    }

    /// The open model conflicts, as their items' decision cards.
    pub(crate) fn conflict_cards(&self) -> Vec<ConflictCard> {
        self.pending_conflicts()
            .into_iter()
            .map(|pending| ConflictCard {
                item: pending.conflict.item().to_owned(),
                title: pending.conflict.title(),
                options: pending.conflict.options(),
                id: pending.id,
                why: pending.why,
            })
            .collect()
    }

    /// Settle `conflicts`: by code where it is safe; the rest stay open,
    /// badged. With `asked` (part of something the user started), the
    /// conflict resolver is asked to prepare and settle the rest. The ids
    /// still open.
    pub(crate) fn settle_conflicts(
        self: &Arc<Self>,
        conflicts: Vec<ModelConflict>,
        asked: bool,
    ) -> Vec<String> {
        let locked = self.pending_locked();
        let mut pending = self.pending_conflicts();
        let before = serde_json::to_value(&pending).ok();
        let mut open = Vec::new();
        for conflict in conflicts {
            let id = conflict.id();
            let settled = match conflict {
                ModelConflict::StaleWorkingCopy(stale) => {
                    match self.model().settle_stale(&stale.item, &stale.slot) {
                        Settled::Open { why, conflict } => {
                            Some((why, ModelConflict::StaleWorkingCopy(conflict)))
                        }
                        Settled::Applied(_) | Settled::Done => None,
                    }
                }
                ModelConflict::HeldPlacement(held) => match self.model().settle_held(*held) {
                    Settled::Open { why, conflict } => {
                        Some((why, ModelConflict::HeldPlacement(Box::new(conflict))))
                    }
                    Settled::Applied(_) | Settled::Done => None,
                },
            };
            // One looked at again keeps the rounds it had.
            let rounds = pending
                .iter()
                .find(|known| known.id == id)
                .map_or(0, |known| known.rounds);
            pending.retain(|known| known.id != id);
            if let Some((why, conflict)) = settled {
                open.push(id.clone());
                pending.push(Pending {
                    id,
                    conflict,
                    why,
                    batch: None,
                    rounds,
                });
            }
        }
        // Nothing settled and nothing new: no write, and views are not
        // sent the same model again.
        let changed = serde_json::to_value(&pending).ok() != before;
        if changed {
            self.save_pending(&pending);
        }
        drop(locked);
        let resolving = asked && !open.is_empty();
        if resolving {
            self.start_model_resolver(&open);
        }
        if changed || resolving {
            self.emit_model();
        }
        open
    }

    /// The held placements a settled run left (see
    /// [`polywright_context::held`]), from placement: what code merges
    /// safely lands, and the conflict resolver works on the rest, since
    /// placing the run is part of what the user started. The ids still
    /// open.
    pub(crate) fn resolve_held(self: &Arc<Self>, held: Vec<HeldPlacement>) -> Vec<String> {
        let conflicts = held
            .into_iter()
            .map(|held| ModelConflict::HeldPlacement(Box::new(held)))
            .collect();
        self.settle_conflicts(conflicts, true)
    }

    /// The working copy of `item`'s `slot` went stale: moved by code when
    /// it is safe, else badged; with `asked`, the resolver works on it.
    pub(crate) fn resolve_stale(self: &Arc<Self>, item: &str, slot: &str, asked: bool) {
        if let Some(stale) = self.model().stale_conflict(item, slot) {
            self.settle_conflicts(vec![ModelConflict::StaleWorkingCopy(stale)], asked);
        }
    }

    /// Start a resolver run for each kind among the open conflicts `ids`
    /// (one kind per run), unless one already works on them or they have
    /// had their rounds. When no run can start, they stay open for the
    /// user.
    fn start_model_resolver(self: &Arc<Self>, ids: &[String]) {
        if let Some(problem) = self.run_problem() {
            tracing::info!(%problem, "the conflict resolver could not start");
            return;
        }
        // Chosen and kept under the lock; launched without it, since a run
        // may end (and settle) before its launch returns.
        let locked = self.pending_locked();
        let mut pending = self.pending_conflicts();
        let mut batches = Vec::new();
        for kind in [STALE, HELD] {
            let batch = format!("{BATCH}{}", uuid_like());
            let mut chosen = Vec::new();
            for open in pending.iter_mut().filter(|open| {
                ids.contains(&open.id)
                    && open.conflict.kind() == kind
                    && open.batch.is_none()
                    && open.rounds < MAX_ROUNDS
            }) {
                open.batch = Some(batch.clone());
                open.rounds += 1;
                chosen.push(open.clone());
            }
            if !chosen.is_empty() {
                batches.push((batch, chosen));
            }
        }
        self.save_pending(&pending);
        drop(locked);
        for (batch, chosen) in batches {
            if let Err(problem) = self.launch(self.model_launch(&batch, &chosen)) {
                tracing::info!(%problem, "the conflict resolver could not start");
                // A run that never started used none of their rounds.
                let _locked = self.pending_locked();
                let mut pending = self.pending_conflicts();
                for open in pending
                    .iter_mut()
                    .filter(|o| o.batch.as_ref() == Some(&batch))
                {
                    open.batch = None;
                    open.rounds = open.rounds.saturating_sub(1);
                }
                self.save_pending(&pending);
            }
        }
    }

    /// The resolver run `batch` for `chosen`.
    fn model_launch(&self, batch: &str, chosen: &[Pending]) -> Launch {
        let count = chosen.len();
        let ids: Vec<&str> = chosen.iter().map(|open| open.id.as_str()).collect();
        let blocks: Vec<String> = chosen
            .iter()
            .map(|open| open.conflict.block(&open.id, &open.why, self.model()))
            .collect();
        let task = format!(
            "{count} {} in the project's model could not be settled safely by code: {}. \
             Prepare how to settle each one, saying what each choice loses, as the conflicts \
             input shows them.",
            plural(count, "conflict", "conflicts"),
            ids.join(", ")
        );
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        Launch {
            args: DispatchArgs {
                copy: Vec::new(),
                repairing: None,
                specialist: CONFLICT_RESOLVER.to_string(),
                title: format!("Settle {count} {}", plural(count, "conflict", "conflicts")),
                task,
                constraints: Vec::new(),
                acceptance: Vec::new(),
                live_view: false,
                items: Vec::new(),
                target: None,
                new_panels: Vec::new(),
                focus: None,
                ambiguous: false,
                animation: None,
                slot: None,
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
            },
            definition: self.catalog.conflict_resolver.clone(),
            conversation: ConversationId::generate(),
            caller: None,
            scout: None,
            context: vec![
                ("conflicts".to_string(), blocks.join("\n")),
                ("project".to_string(), project),
            ],
            allow: Vec::new(),
            filing: false,
            resolving: Some(Resolving {
                task: TaskId(batch.to_owned()),
                files: Vec::new(),
            }),
        }
    }

    /// The resolver run `resolver` for a batch of model conflicts ended
    /// with `result`: carry out what it chose, settle again by code what
    /// changed meanwhile (and go round again while rounds are left), and
    /// leave the rest open for the user.
    pub(crate) fn model_resolver_finished(
        self: &Arc<Self>,
        mut resolver: TaskRecord,
        result: &TaskResult,
    ) {
        let batch = resolver
            .resolves
            .clone()
            .map(|task| task.0)
            .unwrap_or_default();
        let answer = match resolver.status {
            TaskStatus::Succeeded => parse_answer(&result.summary),
            _ => None,
        }
        .unwrap_or_default();
        let actor = Actor::Agent {
            id: CONFLICT_RESOLVER.to_owned(),
            run: Some(resolver.id.0.clone()),
        };
        let origin = Origin::Run {
            id: resolver.id.0.clone(),
        };
        // It wrote nothing: its workspace only goes.
        if let Some(workspace) = self.lander.find(&resolver.id)
            && let Err(error) = self.lander.close(&workspace)
        {
            tracing::warn!(%error, "the conflict resolver's workspace could not be removed");
        }
        let locked = self.pending_locked();
        let mut pending = self.pending_conflicts();
        let mut again = Vec::new();
        let mut settled = Vec::new();
        for open in pending
            .iter_mut()
            .filter(|o| o.batch.as_deref() == Some(&batch))
        {
            open.batch = None;
            let said = answer.files.iter().find(|file| file.path == open.id);
            // Only a merge, which keeps what both sides changed, is the
            // resolver's to carry out; any other choice loses someone's
            // work, so it is the user's, on the card, recommended.
            if let Some(said) = said.filter(|said| !automatic(said.outcome)) {
                open.why = recommended(&open.conflict, said);
                continue;
            }
            match self.carry_out(open, said, &actor, &origin) {
                Ok(()) => settled.push(open.id.clone()),
                Err(why) if why == CHANGED_AGAIN => again.push(open.id.clone()),
                Err(why) => open.why = why,
            }
        }
        pending.retain(|open| !settled.contains(&open.id));
        let rechecked: Vec<ModelConflict> = pending
            .iter()
            .filter(|open| again.contains(&open.id))
            .map(|open| open.conflict.clone())
            .collect();
        self.save_pending(&pending);
        drop(locked);
        resolver.landing = Some(polywright_core::task::TaskLanding {
            files: settled,
            ..polywright_core::task::TaskLanding::default()
        });
        resolver.disposition = TaskDisposition::Landed;
        self.save_and_show(&resolver);
        // What changed meanwhile is looked at afresh, and goes round again
        // while it has rounds left.
        let open = self.settle_conflicts(rechecked, false);
        self.start_model_resolver(&open);
    }

    /// The user chose `choice` for the open conflict `id` on its card.
    pub(crate) fn settle_by_user(self: &Arc<Self>, id: &str, choice: &str) {
        let locked = self.pending_locked();
        let mut pending = self.pending_conflicts();
        let Some(open) = pending.iter_mut().find(|open| open.id == id) else {
            return;
        };
        let outcome = serde_json::from_value::<Resolution>(Value::String(choice.to_owned()));
        let said = outcome.ok().map(|outcome| FileResolved {
            path: id.to_owned(),
            outcome,
            why: String::new(),
            loses: String::new(),
            value: None,
        });
        match self.carry_out(open, said.as_ref(), &Actor::User, &Origin::System) {
            Ok(()) => pending.retain(|open| open.id != id),
            Err(why) => open.why = why,
        }
        self.save_pending(&pending);
        drop(locked);
        self.emit_model();
    }

    /// Carry out `said` for `open` as `actor` from `origin`, once the
    /// conflict is checked to be the one it was shown: `Err` with why it
    /// stays open ([`CHANGED_AGAIN`] when it changed).
    fn carry_out(
        &self,
        open: &Pending,
        said: Option<&FileResolved>,
        actor: &Actor,
        origin: &Origin,
    ) -> Result<(), String> {
        let Some(said) = said else {
            return Err(NOT_SAID.to_owned());
        };
        let store = self.model();
        let apply = |mutation: Mutation| {
            store
                .apply(Envelope::new(mutation, actor.clone(), origin.clone()))
                .map(drop)
                .map_err(|refusal| refusal.to_string())
        };
        match &open.conflict {
            ModelConflict::StaleWorkingCopy(stale) => {
                let Some(now) = store.stale_conflict(&stale.item, &stale.slot) else {
                    return Ok(());
                };
                if now.new_sha256 != stale.new_sha256 {
                    return Err(CHANGED_AGAIN.to_owned());
                }
                let (item, slot) = (stale.item.clone(), stale.slot.clone());
                match said.outcome {
                    Resolution::Rebase => apply(Mutation::RebaseWorkingCopy { item, slot }),
                    Resolution::Fork => apply(Mutation::ForkWorkingCopy {
                        item,
                        slot,
                        id: None,
                    }),
                    Resolution::Discard => apply(Mutation::DiscardWorkingCopy { item, slot }),
                    other => Err(unsettled(other, &said.why)),
                }
            }
            ModelConflict::HeldPlacement(held) => {
                let now = ItemKey::parse(&held.key)
                    .ok()
                    .and_then(|key| store.backend().load_item(&key).ok().flatten());
                let version = |record: Option<&ItemRecord>| record.map(|r| r.version);
                if version(now.as_ref()) != version(held.current.as_ref()) {
                    return Err(CHANGED_AGAIN.to_owned());
                }
                match (said.outcome, &held.proposal.mutation, &said.value) {
                    (Resolution::Theirs, _, _) => store
                        .force_held(held)
                        .map(drop)
                        .map_err(|refusal| refusal.to_string()),
                    (Resolution::Discard | Resolution::Ours, _, _) => Ok(()),
                    (Resolution::Merged, Mutation::SetField { item, path, .. }, Some(value)) => {
                        let mutation = Mutation::SetField {
                            item: item.clone(),
                            path: path.clone(),
                            value: value.clone(),
                        };
                        let base = version(now.as_ref()).unwrap_or_default();
                        let envelope =
                            Envelope::new(mutation, actor.clone(), origin.clone()).base(base);
                        store
                            .apply(envelope)
                            .map(drop)
                            .map_err(|refusal| refusal.to_string())
                    }
                    (other, _, _) => Err(unsettled(other, &said.why)),
                }
            }
        }
    }
}

/// Why a conflict stays open after `outcome`, which the resolver gave
/// with `why`.
fn unsettled(outcome: Resolution, why: &str) -> String {
    match (outcome, why.trim()) {
        (Resolution::Unresolved, "") => NOT_SAID.to_owned(),
        (Resolution::Unresolved, why) => why.to_owned(),
        _ => NOT_A_CHOICE.to_owned(),
    }
}

/// Whether the resolver may carry out `outcome` by itself: a merge, or
/// leaving it open. Every other choice drops or overrides someone's work.
fn automatic(outcome: Resolution) -> bool {
    matches!(outcome, Resolution::Merged | Resolution::Unresolved)
}

/// Why `conflict` waits for the user after the resolver chose `said`,
/// which only the user may carry out: its recommendation, by the card's
/// label for it.
fn recommended(conflict: &ModelConflict, said: &FileResolved) -> String {
    let choice = json_name(said.outcome);
    let Some(option) = conflict
        .options()
        .into_iter()
        .find(|option| option.choice == choice)
    else {
        return NOT_A_CHOICE.to_owned();
    };
    match said.why.trim() {
        "" => format!("The conflict resolver suggests \"{}\".", option.label),
        why => format!("The conflict resolver suggests \"{}\": {why}", option.label),
    }
}

/// A fresh id for a batch.
fn uuid_like() -> String {
    TaskId::generate().0
}

#[cfg(test)]
pub(crate) mod tests;
