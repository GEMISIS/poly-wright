//! Spec-first dispatch: a part whose spec the item hasn't completed is
//! planned before it is made, never refused.
//!
//! A part's spec is the contract's defaults under the kind's values under
//! the item's own fields ([`polywright_core::kind::contracts`]). Live run
//! 2026-11-10: Draw sheet on a tile set with no tiles refused. The
//! `tileset` kind's `sheet` holds to `tile_sheet@1`, whose spec needs
//! `tiles`; the kind gave the tile size and columns, the user's "Forest
//! Temple" gave a theme and no tiles (the panel couldn't edit them), and
//! the press on "Draw/Redraw sheet" came back as a raw
//! `MutationNotPermitted` naming `/tiles`.
//!
//! Now a dispatch whose part ([`crate::pieces::prepare`],
//! [`crate::animate::prepare`]) meets an incomplete spec gets an
//! [`Unplanned::Gap`]. When every problem is in a value the item itself
//! gives ([`suppliable`]: one of the slot's item parameters, which the
//! kind leaves to the item or the item set), the task becomes a short
//! planning run instead ([`Service::plan_first`]): the agent's design kept
//! for its inputs, references and models, with one text stage on its plan
//! model (the open role's, when it declares none) that answers with JSON
//! for exactly the missing values ([`graph::build`]). What it answers is
//! checked against their schema and the contract with the kind's values,
//! and saved on the item through the store, as the agent, one version on
//! ([`answer`]). Then the dispatch it stood in for starts as it was asked
//! ([`ended`]): the same gesture, now with the item's values. A problem in
//! the kind's own spec, or an item with no record, stays a refusal, in
//! words that say which field to fill and where ([`words`]).
//!
//! ```mermaid
//! flowchart LR
//!   press["dispatch on item's part"] --> prepare["the part's job: pieces or frames"]
//!   prepare -->|spec complete| make["the part is made"]
//!   prepare -->|gap in the item's own values| plan["plan task: one text stage, JSON of the missing values"]
//!   prepare -->|gap in the kind's spec, or no item| refuse["refusal: which field, where to fill it"]
//!   plan --> check["schema and contract, with the kind's values"]
//!   check -->|holds| save["saved on the item: by the agent, one version on"]
//!   save --> make
//!   check -->|breaks, first answer| again["plan again, told what was wrong"]
//!   again --> check
//!   check -->|breaks again| report["report to whoever asked"]
//! ```
//!
//! In the chat and the task list it is one piece of work in two steps: the
//! plan task, titled for both ("Plan the sheet's tiles, then draw it"),
//! whose card says what it saved, then the task it stood in for, which a
//! panel's button follows on from as the same press ([`ended`]). What the
//! planning cost is on its own task, like any other run's.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use panel_spec::contract::{self, ContractError};
use polywright_backend::tools::DispatchArgs;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::contracts::item_params;
use polywright_core::kind::{KindCatalog, KindDef, PartSlot, spec_field};
use polywright_core::{ConversationId, TaskId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::items::Handed;
use crate::ledger::Ledger;
use crate::mend::{Failure, ledger_key};
use crate::retired::Retry;
use crate::service::Service;
use crate::tasks::Caller;

pub(crate) mod answer;
pub(crate) mod ended;
pub(crate) mod graph;
pub(crate) mod words;

pub(crate) use graph::Ask;
use words::Unfilled;

/// The input, and the region, a plan task is told what to plan in.
pub(crate) const SPEC: &str = "spec_needed";

/// The most plan tasks one dispatch sends: its first, and one repair of
/// an answer that broke the schema or the contract.
pub(crate) const MAX_PLANS: usize = 2;

/// Where the plans under way are kept, relative to `.polywright/`.
pub(crate) const PLANS_FILE: &str = "local/spec-plans.json";

/// What a dispatch whose part's spec isn't complete is told, in an
/// agent's words: each problem, and that the spec is the item's fields to
/// fill. It begins with [`INCOMPLETE`].
pub(crate) fn spec_problem(slot: &str, errors: &[ContractError]) -> String {
    format!(
        "the {slot} {INCOMPLETE}, so it can't be made: fill the item's spec fields first.\n{}",
        contract::lines(errors)
    )
}

/// What every [`spec_problem`] says after the slot's name.
pub(crate) const INCOMPLETE: &str = "part's spec isn't complete";

/// A part whose spec the item hasn't completed: the item, the slot and
/// every problem the contract found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpecGap {
    /// The item.
    pub(crate) item: ItemKey,
    /// The part's slot.
    pub(crate) slot: String,
    /// Every problem, with its pointer into the spec.
    pub(crate) errors: Vec<ContractError>,
}

/// Why a dispatch's item plan couldn't be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unplanned {
    /// A part it fills has a spec its item hasn't completed.
    Gap(SpecGap),
    /// Anything else, in words.
    Said(String),
}

impl Unplanned {
    /// The gap in `item`'s `slot`, `errors` its problems.
    pub(crate) fn gap(item: &ItemKey, slot: &str, errors: Vec<ContractError>) -> Self {
        Self::Gap(SpecGap {
            item: item.clone(),
            slot: slot.to_owned(),
            errors,
        })
    }

    /// [`Unplanned::gap`] when the dispatch aims at an item; aimed at
    /// none, there is no item to plan for, and it is said.
    pub(crate) fn gap_of(item: Option<&ItemKey>, slot: &str, errors: Vec<ContractError>) -> Self {
        match item {
            Some(item) => Self::gap(item, slot, errors),
            None => Self::Said(spec_problem(slot, &errors)),
        }
    }
}

impl From<String> for Unplanned {
    fn from(text: String) -> Self {
        Self::Said(text)
    }
}

/// Why a dispatch's items couldn't be handed: a part to plan first, or
/// anything else, in words.
#[derive(Debug)]
pub(crate) enum Unmade {
    /// A part whose spec the item can complete: the plan that asks for it.
    Plan(Box<Ask>),
    /// Why it can't start.
    Said(String),
}

impl From<String> for Unmade {
    fn from(text: String) -> Self {
        Self::Said(text)
    }
}

impl fmt::Display for Unplanned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gap(gap) => f.write_str(&spec_problem(&gap.slot, &gap.errors)),
            Self::Said(text) => f.write_str(text),
        }
    }
}

/// The parameters `errors` are about, each once, when every one is the
/// item's own to give: one of `slot`'s item parameters ([`item_params`])
/// whose value the item gives in its field ([`spec_field`]) among
/// `fields` (an empty one too: it stands over the kind's), or lacks while
/// `def` (the kind) gives none; and whether the item lacks every one (no
/// value, or an empty one). `None` when any is
/// the kind's own value, the whole spec, or no parameter: that is the
/// kind's to fix.
pub(crate) fn item_level(
    def: &KindDef,
    slot: &PartSlot,
    fields: &Map<String, Value>,
    errors: &[ContractError],
) -> Option<(Vec<String>, bool)> {
    let params = item_params(slot);
    let empty = [Value::Null, json!([]), json!(""), json!({})];
    let (mut found, mut lacking): (Vec<String>, bool) = (Vec::new(), true);
    for error in errors {
        let rest = error.pointer.strip_prefix('/')?;
        let name = rest.split('/').next().unwrap_or_default();
        let value = fields.get(&spec_field(def, &slot.name, name));
        let lacks = value.is_none_or(|value| empty.contains(value));
        // A null is left out of the spec, so the kind's value stands; any
        // other value, empty or not, is the item's own.
        let own = value.is_some_and(|value| !value.is_null());
        let item_gives = own | !slot.spec.contains_key(name);
        if !(params.iter().any(|param| param == name) & item_gives) {
            return None;
        }
        lacking &= lacks;
        if !found.iter().any(|known| known == name) {
            found.push(name.to_owned());
        }
    }
    (!found.is_empty()).then_some((found, lacking))
}

/// The parameters `errors` are about when the item lacks every one and
/// the kind leaves each to it ([`item_level`]): what a plan may propose.
/// A value the item gives that is wrong is never planned over: the
/// user's own list (25 pieces where a task draws 24) is theirs to fix.
pub(crate) fn suppliable(
    def: &KindDef,
    slot: &PartSlot,
    fields: &Map<String, Value>,
    errors: &[ContractError],
) -> Option<Vec<String>> {
    item_level(def, slot, fields, errors)
        .filter(|(_, lacking)| *lacking)
        .map(|(params, _)| params)
}

/// How a plan task's answer came out, once it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Outcome {
    /// It held and was saved on the item; what its card says.
    Saved(String),
    /// It broke the schema or the contract; what was wrong.
    Refused(String),
    /// It held but couldn't be saved; why.
    Unsaved(String),
}

/// A dispatch waiting on its plan: what it was asked, to start it once
/// the item has its values, and how planning has gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pending {
    /// The item.
    pub(crate) item: ItemKey,
    /// The part's slot.
    pub(crate) slot: String,
    /// The parameters planned, by their contract names.
    pub(crate) params: Vec<String>,
    /// The dispatch, as it was asked.
    pub(crate) args: DispatchArgs,
    /// Its named context, as it was given before PolyWright added its own.
    pub(crate) context: Vec<(String, String)>,
    /// The tools it may call without asking.
    pub(crate) allow: Vec<String>,
    /// The conversation it belongs to.
    pub(crate) conversation: ConversationId,
    /// The plan tasks sent, oldest first.
    pub(crate) plans: Vec<TaskId>,
    /// Each answer refused, with what it was told was wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) failures: Vec<Failure>,
    /// How the last plan's answer came out, once read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) outcome: Option<Outcome>,
}

impl Pending {
    /// Its key: the item's part, as the repairs ledger keys one.
    pub(crate) fn key(&self) -> String {
        ledger_key(&self.item, &self.slot)
    }
}

/// The dispatches waiting on their plans: kept by plan task in
/// [`PLANS_FILE`], so a plan that ends after a restart still starts what
/// it stood in for; the calls waiting with them, in memory; and the plans
/// being sent again, or the dispatches being started, by part, for the
/// launch they go through.
#[derive(Debug)]
pub(crate) struct Plans {
    /// The plans under way, by task id.
    ledger: Ledger<BTreeMap<String, Pending>>,
    /// The call each plan's dispatch had, by plan task.
    callers: Mutex<BTreeMap<TaskId, Caller>>,
    /// A plan being sent again, by part, until its task takes it.
    retrying: Mutex<BTreeMap<String, Pending>>,
    /// The parts whose dispatch is starting after its plan: never planned
    /// again on that start.
    following: Mutex<BTreeSet<String>>,
    /// The fields the last refusal of each part asked to fill, by part,
    /// for the panel whose press it was ([`words`]).
    unfilled: Mutex<BTreeMap<String, Unfilled>>,
}

/// `mutex`, locked.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Plans {
    /// The plans of the project at `root`; none when the file is missing
    /// or can't be read.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            ledger: Ledger::new(root, PLANS_FILE, "the spec plans"),
            callers: Mutex::default(),
            retrying: Mutex::default(),
            following: Mutex::default(),
            unfilled: Mutex::default(),
        }
    }

    /// The plan `task` is, if it is one.
    pub(crate) fn get(&self, task: &TaskId) -> Option<Pending> {
        self.ledger.lock().get(&task.0).cloned()
    }

    /// Keep `pending` as the plan `task`.
    pub(crate) fn put(&self, task: &TaskId, pending: Pending) {
        let mut held = self.ledger.lock();
        held.insert(task.0.clone(), pending);
        self.ledger.save(&held);
    }

    /// Take the plan `task` out, with its call.
    pub(crate) fn take(&self, task: &TaskId) -> Option<(Pending, Option<Caller>)> {
        let mut held = self.ledger.lock();
        let pending = held.remove(&task.0)?;
        self.ledger.save(&held);
        Some((pending, lock(&self.callers).remove(task)))
    }

    /// What `task`'s plan came to for its run's status: `None` when it is
    /// no plan or its answer wasn't read; else `None` inside when the
    /// answer was saved, and what went wrong when it wasn't.
    pub(crate) fn verdict(&self, task: &TaskId) -> Option<Option<String>> {
        let pending = self.get(task)?;
        Some(match pending.outcome? {
            Outcome::Saved(_) => None,
            Outcome::Refused(why) | Outcome::Unsaved(why) => Some(why),
        })
    }

    /// Hold `pending` for its sending again, until a plan task takes it.
    pub(crate) fn retry(&self, pending: Pending) {
        lock(&self.retrying).insert(pending.key(), pending);
    }

    /// The plan being sent again for the part `key`, taken.
    pub(crate) fn take_retry(&self, key: &str) -> Option<Pending> {
        lock(&self.retrying).remove(key)
    }

    /// Mark the part `key` as starting after its plan, or (`false`) as
    /// started.
    pub(crate) fn following(&self, key: &str, starting: bool) {
        let mut following = lock(&self.following);
        match starting {
            true => following.insert(key.to_owned()),
            false => following.remove(key),
        };
    }

    /// Whether the part `key`'s dispatch is starting after its plan.
    pub(crate) fn is_following(&self, key: &str) -> bool {
        lock(&self.following).contains(key)
    }

    /// Note what the part `key`'s refusal asked to fill: `None` when it
    /// asked for no field.
    pub(crate) fn refused(&self, key: &str, unfilled: Option<Unfilled>) {
        let mut kept = lock(&self.unfilled);
        match unfilled {
            Some(unfilled) => kept.insert(key.to_owned(), unfilled),
            None => kept.remove(key),
        };
    }

    /// What the part `key`'s last refusal asked to fill, taken.
    pub(crate) fn take_unfilled(&self, key: &str) -> Option<Unfilled> {
        lock(&self.unfilled).remove(key)
    }

    /// Keep the call `caller`, the plan `task`'s dispatch's.
    fn hold_caller(&self, task: &TaskId, caller: Option<Caller>) {
        if let Some(caller) = caller {
            lock(&self.callers).insert(task.clone(), caller);
        }
    }
}

impl Service {
    /// The plans under way.
    pub(crate) fn spec_plans(&self) -> &Plans {
        &self.panels.spec_plans
    }

    /// What the items `args` names give its task ([`Service::hand_items`]),
    /// with no plan; or, when a part it fills has a spec the item can
    /// complete, nothing handed and the plan that asks for the values. Err
    /// says why it can't start.
    pub(crate) fn hand_or_plan(
        &self,
        args: &DispatchArgs,
        graph: &Value,
        copy: &Path,
    ) -> Result<(Handed, Option<Ask>), String> {
        match self.hand_items(args, graph, copy) {
            Ok(handed) => Ok((handed, None)),
            Err(Unmade::Plan(ask)) => Ok((Handed::default(), Some(*ask))),
            Err(Unmade::Said(problem)) => Err(problem),
        }
    }

    /// What `unplanned` comes to for a dispatch on `catalog`'s kinds whose
    /// target's record is `target`: a gap is planned when the item has a
    /// record, every problem is a value it gives ([`suppliable`]) and its
    /// part isn't starting after a plan already; otherwise it is refused
    /// in words that say what to fill ([`words::refusal`]).
    pub(crate) fn planned(
        &self,
        catalog: &KindCatalog,
        target: Option<&ItemRecord>,
        unplanned: Unplanned,
    ) -> Unmade {
        let gap = match unplanned {
            Unplanned::Gap(gap) => gap,
            Unplanned::Said(text) => return Unmade::Said(text),
        };
        let kind = gap.item.kind.as_str();
        let key = ledger_key(&gap.item, &gap.slot);
        let following = self.spec_plans().is_following(&key);
        let found = (target, catalog.get(kind), catalog.slot(kind, &gap.slot));
        let ask = match found {
            (Some(item), Some(def), Some(slot)) if !following => {
                let params = suppliable(def, slot, &item.fields, &gap.errors);
                params.zip(slot.contract).map(|(params, contract)| {
                    Ask::new((item, def), (slot, contract), params, &gap.errors)
                })
            }
            _ => None,
        };
        match ask {
            Some(ask) => Unmade::Plan(Box::new(ask)),
            None => {
                let (refusal, unfilled) = words::refusal(catalog, &gap, target);
                self.spec_plans().refused(&key, unfilled);
                Unmade::Said(refusal)
            }
        }
    }

    /// Make the task `task` the plan `ask` asks for: its dispatch (`args`,
    /// `context` and `allow`, as `retry` kept them from before PolyWright
    /// added its inputs, from `owner` for `caller`) is kept until the plan
    /// ends, the run is sent what to plan in [`SPEC`] and none of the
    /// scope or selection the part's own run would read, and `graph`
    /// becomes the plan's. A plan sent again carries on its part's
    /// earlier ones. The task's own args: the dispatch's, titled for
    /// both steps.
    pub(crate) fn plan_first(
        &self,
        task: &TaskId,
        (ask, graph): (Ask, &mut Value),
        (args, context, allow, retry): (
            DispatchArgs,
            &mut Vec<(String, String)>,
            &[String],
            &Retry,
        ),
        (owner, caller): (&ConversationId, Option<Caller>),
    ) -> DispatchArgs {
        let plans = self.spec_plans();
        let key = ledger_key(&ask.item.key(), &ask.slot.name);
        let began = match retry {
            Retry::Once(again) => (
                again.args.clone(),
                again.context.clone(),
                again.allow.clone(),
            ),
            _ => (args.clone(), context.clone(), allow.to_vec()),
        };
        let mut pending = plans.take_retry(&key).unwrap_or_else(|| Pending {
            item: ask.item.key(),
            slot: ask.slot.name.clone(),
            params: ask.params.clone(),
            args: began.0,
            context: began.1,
            allow: began.2,
            conversation: owner.clone(),
            plans: Vec::new(),
            failures: Vec::new(),
            outcome: None,
        });
        pending.plans.push(task.clone());
        let told = pending
            .failures
            .last()
            .map(|failure| failure.diffs.as_slice());
        context
            .retain(|(name, _)| name != crate::feed::SCOPE && name != crate::panel_host::SELECTION);
        context.push((SPEC.to_owned(), ask.text(told.unwrap_or_default())));
        plans.put(task, pending);
        plans.hold_caller(task, caller);
        *graph = graph::build(graph, &ask);
        crate::declared::declare_context(graph, context);
        crate::declared::declare_brief(graph, &args.constraints, &args.acceptance);
        DispatchArgs {
            title: ask.title(),
            ..args
        }
    }
}

#[cfg(test)]
mod tests;
