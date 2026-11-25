//! Mending a part whose output breaks its contract, so a failed check
//! closes a loop instead of ending in a panel.
//!
//! Landing holds every file a run hands back to its part's contract
//! ([`crate::outputs`]). One that breaks it is a [`Finding`]: the item,
//! the slot and every [`ContractError`] the check found. A finding is kept
//! in the repairs ledger ([`Repairs`], `.polywright/local/repairs.json`)
//! and sent back to the agent that made the part as a repair task carrying
//! the exact shortfall, a [`RepairDiff`] per problem (`check`, `expected`,
//! `found`, `repair_hint`). A sprite's index short of states is told which
//! states and how many frames each has ([`diffs`]). The repair's output
//! lands through the same path and is checked the same way; one that still
//! breaks the contract is sent again with the new diff, up to
//! [`MAX_REPAIRS`] times, unless it changed nothing ([`stalled`]).
//!
//! ```mermaid
//! flowchart LR
//!   run["run ends"] --> check["landing checks the part"]
//!   check -->|holds| made["made; ledger entry released"]
//!   check -->|breaks| ledger["ledger: failures, repairs sent"]
//!   ledger -->|under the cap| repair["repair task: the diff, to the same agent"]
//!   repair --> run
//!   ledger -->|at the cap| report["report to whoever asked"]
//! ```
//!
//! While an item's part is being repaired it reads as being made, never
//! as made; once repairing has stopped it reads as breaking its contract
//! ([`Service::with_holds`]). A repeated failure says the request is
//! wrong, not the run: so the loop ends with a report to whoever asked
//! ([`Service::report`]), never a fourth try. In a conversation, the report
//! is posted and the Project Agent is given a turn on it. The report says
//! who sets each spec value the part is held to (the item, by a field of
//! its own, or the kind, for every item) and offers only what PolyWright
//! carries out from a reply ([`answers`]): the value changed on the item,
//! the part asked for differently, or left as it is. A fresh task on the
//! same part (one that is no repair) starts a fresh loop.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, MutexGuard};

use panel_spec::contract::{Contract, ContractError, ContractRef, Off};
use panel_spec::slice::{ModelSlice, PartStatus, SliceItem, SlicePart};
use polywright_context::bus::Changed;
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::animation::files as animation;
use polywright_core::kind::animation::job::AnimationAsk;
use polywright_core::kind::contracts::feeds::{self, Reader};
use polywright_core::kind::{AnimationSpec, KindDef};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::{ConversationId, TaskId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::conversation::Queued;
use crate::designing::Ready;
use crate::ledger::Ledger;
use crate::mend::stalled::{same_diff, same_shortfall};
use crate::service::Service;
use crate::setup_flow::setup_args;
use crate::tasks::Launch;
use crate::turn::conversation;

/// The most repair tasks one part is sent before whoever asked for it
/// hears that it can't be made as asked.
pub(crate) const MAX_REPAIRS: u32 = 3;

/// Where the repairs ledger is kept, relative to `.polywright/`.
pub(crate) const REPAIRS_FILE: &str = "local/repairs.json";

/// How a repair task's instructions begin.
pub(crate) const REPAIR_LEAD: &str = "Repair";

/// How the report the Project Agent is given a turn on begins.
pub(crate) const REPORT_LEAD: &str =
    "[PolyWright] A part could not be made to its contract, and repairing it has stopped.";

/// Why repairing stopped when the user stopped the repair.
pub(crate) const STOPPED: &str = "its repair was stopped";

/// Why a repair couldn't start, and the spec values that reason is held
/// to (a length no model connected makes is `seconds`): the report says
/// who sets each, once, beside the rest it is held to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stop {
    /// Why, in words: a clause, which the report ends with its own full
    /// stop.
    pub(crate) why: String,
    /// The spec values it is held to.
    pub(crate) held: Vec<String>,
}

impl From<String> for Stop {
    /// `why`, a reason said as a sentence or not: its own full stop goes,
    /// so the report's is the only one.
    fn from(why: String) -> Self {
        Self {
            why: why.trim_end().trim_end_matches('.').to_owned(),
            held: Vec::new(),
        }
    }
}

/// What a repair is told when a problem says nothing of its own fix.
const MAKE_AS_EXPECTED: &str = "make it exactly as expected";

/// One problem a part's repair is told, in the one shape every repair
/// reads: which check, what it expected, what it found, and how to fix it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RepairDiff {
    /// The contract and where in the part: `sprite_animation@1 /states`.
    pub(crate) check: String,
    /// What the contract expects there.
    pub(crate) expected: String,
    /// What was there.
    pub(crate) found: String,
    /// How to fix it, in a sentence.
    pub(crate) repair_hint: String,
    /// The file it was found in, when the part holds several and the
    /// problem is one file's; `None` for the part as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<String>,
    /// The spec's values it is held to, when one is the reason
    /// ([`ContractError::params`]): the report says who sets each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) params: Vec<String>,
    /// Which way what was measured was off, when it was ([`Off`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) off: Option<Off>,
}

/// A part landing found breaking its contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding {
    /// The item.
    pub(crate) item: ItemKey,
    /// The slot.
    pub(crate) slot: String,
    /// Every problem the check found.
    pub(crate) errors: Vec<ContractError>,
    /// The name of the file the run handed back that was refused, `None`
    /// for a part kept as an index.
    pub(crate) file: Option<String>,
    /// The fingerprint of the file kept despite them (a sprite's index),
    /// `None` when the file was not kept.
    pub(crate) sha256: Option<String>,
}

/// One task whose output broke the part's contract, with what it was
/// found to lack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Failure {
    /// The task.
    pub(crate) task: TaskId,
    /// The problems, as the repair after it was told them.
    pub(crate) diffs: Vec<RepairDiff>,
    /// Whether it landed while another repair was out: no repair followed
    /// it, so none is compared with it ([`stalled`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) late: bool,
}

/// One part being repaired, or that could not be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Repair {
    /// The item.
    pub(crate) item: ItemKey,
    /// The slot.
    pub(crate) slot: String,
    /// The agent that makes the part, which every repair goes to.
    pub(crate) agent: String,
    /// What the part was asked for, by the task that first made it.
    pub(crate) asked: String,
    /// Each task whose output broke the contract, oldest first: the first
    /// task, then each repair.
    pub(crate) failures: Vec<Failure>,
    /// The repair tasks sent, oldest first.
    pub(crate) repairs: Vec<TaskId>,
    /// Whether the last repair sent is still running.
    #[serde(default)]
    pub(crate) running: bool,
    /// The fingerprint of the part's file as it was kept breaking its
    /// contract; `None` when nothing was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sha256: Option<String>,
    /// Whether repairing has stopped and whoever asked was told.
    #[serde(default)]
    pub(crate) exhausted: bool,
    /// The conversation the part was asked in, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) conversation: Option<ConversationId>,
}

impl Repair {
    /// Its key in the ledger.
    fn key(&self) -> String {
        ledger_key(&self.item, &self.slot)
    }

    /// Whether `task` is one of the repairs it sent.
    fn sent(&self, task: &TaskId) -> bool {
        self.repairs.contains(task)
    }

    /// The problems its last failure found.
    pub(crate) fn last_diffs(&self) -> Vec<RepairDiff> {
        self.failures
            .last()
            .map(|failure| failure.diffs.clone())
            .unwrap_or_default()
    }
}

/// The ledger's key for `item`'s part `slot`.
pub(crate) fn ledger_key(item: &ItemKey, slot: &str) -> String {
    format!("{item}#{slot}")
}

/// The parts being repaired or that could not be, by item and slot: kept
/// in memory, and in [`REPAIRS_FILE`] so a repair under way outlives a
/// restart and a cap is never reset by one.
#[derive(Debug)]
pub(crate) struct Repairs {
    /// The entries, by [`ledger_key`] ([`crate::ledger`]).
    ledger: Ledger<BTreeMap<String, Repair>>,
}

impl Repairs {
    /// The ledger of the project at `root`; empty when the file is missing
    /// or can't be read.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            ledger: Ledger::new(root, REPAIRS_FILE, "the repairs"),
        }
    }

    /// The entries, locked.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Repair>> {
        self.ledger.lock()
    }

    /// Keep `held` in the file.
    fn save(&self, held: &BTreeMap<String, Repair>) {
        self.ledger.save(held);
    }

    /// The entry for `item`'s part `slot`.
    pub(crate) fn get(&self, item: &ItemKey, slot: &str) -> Option<Repair> {
        self.lock().get(&ledger_key(item, slot)).cloned()
    }

    /// Whether repairing stopped on a part `task` was the last to fail.
    pub(crate) fn gave_up(&self, task: &TaskId) -> bool {
        self.lock().values().any(|repair| {
            let last = repair.failures.last();
            repair.exhausted && last.is_some_and(|failure| failure.task == *task)
        })
    }

    /// Every entry of `item`, by slot.
    pub(crate) fn of_item(&self, item: &ItemKey) -> Vec<Repair> {
        let prefix = format!("{item}#");
        self.lock()
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(_, repair)| repair.clone())
            .collect()
    }

    /// The entry whose running repair is `task`.
    pub(crate) fn repairing(&self, task: &TaskId) -> Option<Repair> {
        self.lock()
            .values()
            .find(|repair| repair.running && repair.repairs.last() == Some(task))
            .cloned()
    }

    /// Keep `repair`, over the entry it replaces.
    pub(crate) fn put(&self, repair: Repair) {
        let mut held = self.lock();
        held.insert(repair.key(), repair);
        self.save(&held);
    }

    /// Take the entry for `item`'s part `slot` out: the part holds now.
    pub(crate) fn release(&self, item: &ItemKey, slot: &str) -> Option<Repair> {
        let mut held = self.lock();
        let taken = held.remove(&ledger_key(item, slot))?;
        self.save(&held);
        Some(taken)
    }

    /// Forget every entry the task `run` made or repaired, its task undone.
    pub(crate) fn forget_run(&self, run: &str) {
        let mut held = self.lock();
        let before = held.len();
        let task = TaskId(run.to_owned());
        held.retain(|_, repair| {
            !repair.sent(&task) && !repair.failures.iter().any(|f| f.task == task)
        });
        if held.len() != before {
            self.save(&held);
        }
    }
}

/// `errors`, found checking `record`'s part `slot` (of `contract`), as the
/// repair is told them. A sprite's index short of states is told which
/// states its spec lists that it lacks, with their frame counts, and a
/// state short of frames which frames it lacks, from `index` when the
/// index could be read; any other problem is told its own fix, or to make
/// it as expected.
pub(crate) fn diffs(
    contract: Option<ContractRef>,
    spec: Option<&AnimationSpec>,
    index: Option<&animation::Index>,
    errors: &[ContractError],
) -> Vec<RepairDiff> {
    let named = contract.map(|contract| contract.to_string());
    errors
        .iter()
        .map(|error| {
            let at = match error.pointer.is_empty() {
                true => "the whole file".to_owned(),
                false => error.pointer.clone(),
            };
            let check = match &named {
                Some(contract) => format!("{contract} {at}"),
                None => at,
            };
            let sprite = contract.is_some_and(|c| c.contract == Contract::SpriteAnimation);
            let hint = sprite
                .then(|| sprite_hint(spec, index, error))
                .flatten()
                .or_else(|| (!error.fix.is_empty()).then(|| error.fix.clone()))
                .unwrap_or_else(|| MAKE_AS_EXPECTED.to_owned());
            RepairDiff {
                check,
                expected: error.expected.clone(),
                found: error.actual.clone(),
                repair_hint: hint,
                file: None,
                params: error.params.clone(),
                off: error.off,
            }
        })
        .collect()
}

/// What a sprite's repair is told of `error`, when the problem is its
/// states: the states missing with their frame counts (and any the spec
/// doesn't list, to drop), or the frames a state lacks. `None` for any
/// other problem, or when the spec can't say.
fn sprite_hint(
    spec: Option<&AnimationSpec>,
    index: Option<&animation::Index>,
    error: &ContractError,
) -> Option<String> {
    let spec = spec?;
    if error.pointer == "/states" {
        let found: Vec<&str> = error
            .actual
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        let missing: Vec<String> = spec
            .states
            .iter()
            .filter(|state| !found.contains(&state.name.as_str()))
            .map(|state| format!("{} ({} frames)", state.name, state.frames))
            .collect();
        let extra: Vec<&str> = found
            .iter()
            .copied()
            .filter(|name| spec.state(name).is_none())
            .collect();
        let mut hint = String::new();
        if !missing.is_empty() {
            hint.push_str(&format!("draw the missing states {}", missing.join(", ")));
        }
        if !extra.is_empty() {
            let drop = format!(
                "drop the states {}, which the spec doesn't list",
                extra.join(", ")
            );
            hint = match hint.is_empty() {
                true => drop,
                false => format!("{hint}; {drop}"),
            };
        }
        let kept: Vec<&str> = found
            .iter()
            .copied()
            .filter(|name| spec.state(name).is_some())
            .collect();
        if !kept.is_empty() {
            hint.push_str(&format!("; keep {} as they are", kept.join(", ")));
        }
        hint.push_str("; the states in the spec's order, a row each");
        return Some(hint.trim_start_matches("; ").to_owned());
    }
    let at = error
        .pointer
        .strip_prefix("/states/")?
        .strip_suffix("/frames")?
        .parse::<usize>()
        .ok()?;
    let state = index?.states.get(at)?;
    let declared = spec.state(&state.name)?;
    let has = state.frames.len();
    Some(format!(
        "draw {}'s frames {} to {}, keeping the {has} it has",
        state.name,
        has + 1,
        declared.frames
    ))
}

/// The instructions of the repair of `item`'s part `slot` (of
/// `contract`), told `diffs` and what the part was first asked for
/// (`asked`).
pub(crate) fn repair_prompt(
    item: &ItemKey,
    slot: &str,
    contract: Option<ContractRef>,
    diffs: &[RepairDiff],
    asked: &str,
) -> String {
    let contract = contract.map_or_else(String::new, |contract| format!(" {contract}"));
    let diffs = serde_json::to_string_pretty(diffs).unwrap_or_default();
    format!(
        "{REPAIR_LEAD} {item}'s {slot}: what the last run made breaks its contract{contract}. \
         Fix exactly what the checks below say, and nothing else; keep what already holds.\n\n\
         {diffs}\n\nThe part was asked for as:\n{}",
        asked.trim()
    )
}

/// What `repair`'s failures say of each other: whether every attempt
/// came back the same, whether later ones fixed part of it, whether the
/// same checks fail each time with different findings, or whether each
/// came back different. `None` with one failure.
fn pattern(repair: &Repair) -> Option<String> {
    let [first, .., last] = repair.failures.as_slice() else {
        return None;
    };
    if repair.failures.iter().all(|f| same_shortfall(f, first)) {
        return Some("Every attempt came back with the same shortfall.".to_owned());
    }
    fn checks(failure: &Failure) -> BTreeSet<&str> {
        failure
            .diffs
            .iter()
            .map(|diff| diff.check.as_str())
            .collect()
    }
    let (before, after) = (checks(first), checks(last));
    let fewer = last.diffs.len() < first.diffs.len()
        && last
            .diffs
            .iter()
            .all(|diff| first.diffs.iter().any(|before| same_diff(before, diff)));
    if fewer {
        let left: Vec<&str> = after.into_iter().collect();
        return Some(format!(
            "Later attempts fixed part of it; {} remains.",
            left.join(", ")
        ));
    }
    if before == after {
        let same: Vec<&str> = before.into_iter().collect();
        return Some(format!(
            "Every attempt fails the same checks ({}), each with a different finding.",
            same.join(", ")
        ));
    }
    Some("Each attempt came back with a different shortfall.".to_owned())
}

/// The report whoever asked for `repair`'s part is given when repairing
/// it stops: what was asked, what it is held to (`context`, the part's
/// contract and spec), what each attempt came back lacking, the pattern
/// they make, and that nothing more is sent unless the ask changes. `why`
/// says why it stopped short of the cap, when it did. Who sets each spec
/// value the last attempt was held to is said from `def`, the item's kind
/// ([`feeds::set_by`]), with `also`, the values `why` names (said here and
/// not in `why`, so once), and then what can be done, each answer one
/// PolyWright carries out from a reply ([`answers`]).
/// The media editor's report says nothing of the spec's values and offers
/// its own answers instead, first `maker`, what the part's agent can do
/// with the change, when one makes it ([`crate::media_edit::editor_answers`]).
pub(crate) fn report_text(
    repair: &Repair,
    context: Option<&Value>,
    why: Option<&str>,
    (def, also): (Option<&KindDef>, &[String]),
    maker: Option<&str>,
) -> String {
    let editor = repair.agent == polywright_agents::MEDIA_EDITOR_ID;
    let def = def.filter(|_| !editor);
    let (item, slot, agent) = (&repair.item, &repair.slot, &repair.agent);
    // A hooked-up agent's run is continued, where another agent is sent
    // repair tasks ([`crate::run::shortfall`]).
    let continued = crate::run::shortfall::continued(repair);
    let tried = match (continued, repair.repairs.len()) {
        (true, n) => crate::run::shortfall::tried(n),
        (false, 0) => "no repair could be sent".to_owned(),
        (false, 1) => "one repair was sent".to_owned(),
        (false, n) => format!("{n} repairs were sent"),
    };
    let stopped = match why {
        Some(why) => format!("repairing stopped: {why}."),
        None => "it still breaks it, so repairing stopped.".to_owned(),
    };
    let mut parts = vec![format!(
        "{item}'s {slot} could not be made to its contract by {agent}: {tried}, and {stopped}"
    )];
    parts.push(format!("What was asked:\n{}", repair.asked.trim()));
    if let Some(context) = context {
        let context = serde_json::to_string_pretty(context).unwrap_or_default();
        parts.push(format!("What it is held to:\n{context}"));
    }
    for (n, failure) in repair.failures.iter().enumerate() {
        let what = match (continued, n) {
            (true, n) => crate::run::shortfall::attempt(n, &failure.task),
            (false, 0) => format!("The first task ({}) came back lacking:", failure.task.0),
            (false, n) => format!("Repair {n} ({}) came back lacking:", failure.task.0),
        };
        let lines = crate::run::shortfall::diff_lines(&failure.diffs);
        parts.push(format!("{what}\n{lines}"));
    }
    if let Some(pattern) = pattern(repair) {
        parts.push(pattern);
    }
    parts.push(format!(
        "The part now shows as breaking its contract, and nothing more is sent to {agent} for \
         it. Sending the same request again would come back the same."
    ));
    // The values the last attempt was held to, and any the stop itself
    // names (a length no model makes), each said once.
    let last = repair.failures.last();
    let lists = last
        .into_iter()
        .flat_map(|failure| failure.diffs.iter().map(|diff| diff.params.as_slice()))
        .chain(std::iter::once(also));
    let params = feeds::held_params(lists);
    let item = item.to_string();
    let fields: Vec<String> = def
        .into_iter()
        .flat_map(|def| params.iter().filter_map(|p| feeds::setter(def, slot, p)))
        .collect();
    let set_by = def.map_or_else(Vec::new, |def| {
        feeds::set_by(def, (&item, slot), &params, Reader::Asker)
    });
    if !set_by.is_empty() {
        parts.push(format!(
            "What sets the values it is held to:\n- {}",
            set_by.join("\n- ")
        ));
    }
    parts.push(match editor {
        true => crate::media_edit::editor_answers(&item, slot, maker),
        false => answers(&item, slot, agent, &fields),
    });
    parts.join("\n\n")
}

/// What can be done about `item`'s `slot` once repairing it by `agent`
/// stopped, each something PolyWright carries out from a reply: the
/// value changed on the item, when `fields` of it set what the part is
/// held to (saved, then the part made again); the part asked for again,
/// differently; or left as it is. Nothing that only a person editing a
/// file could do.
pub(crate) fn answers(item: &str, slot: &str, agent: &str, fields: &[String]) -> String {
    let mut offered = Vec::new();
    if !fields.is_empty() {
        let named: Vec<String> = fields.iter().map(|field| format!("`{field}`")).collect();
        let (noun, value) = match named.len() {
            1 => ("field", "the value"),
            _ => ("fields", "the values"),
        };
        offered.push(format!(
            "Change the value on {item}: save its {noun} {} with {value} wanted, then have \
             {agent} make its {slot} again.",
            feeds::in_words(&named)
        ));
    }
    offered.push(format!(
        "Ask for it differently: have {agent} make {item}'s {slot} again with a changed request."
    ));
    offered.push(format!(
        "Leave it: nothing more is done, and {item}'s {slot} stays as it is."
    ));
    format!(
        "What can be done, each carried out from a reply, and nothing else:\n- {}",
        offered.join("\n- ")
    )
}

/// The parts a task's landing checked: those it found breaking their
/// contract, and those it kept that hold.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Checked {
    /// The parts that break their contract.
    pub(crate) findings: Vec<Finding>,
    /// The parts kept that hold to it, by item and slot.
    pub(crate) sound: Vec<(ItemKey, String)>,
}

impl Service {
    /// The repairs ledger.
    pub(crate) fn repairs(&self) -> &Repairs {
        &self.panels.repairs
    }

    /// Push the slices that show `item` again: its parts' status changed.
    fn holds_changed(&self, item: &ItemKey) {
        self.refresh_slices(&Changed {
            keys: vec![item.to_string()],
            kinds: vec![item.kind.to_string()],
            seq: None,
        });
    }

    /// `record` ended, its landing having `checked` its parts: release
    /// what holds now, send each part that breaks its contract to its agent
    /// for repair (or report it, at the cap), and, for a repair that ended
    /// without landing its part, send it again with the last shortfall
    /// (or report it, when the user stopped it).
    pub(crate) fn mend(self: &Arc<Self>, record: &mut TaskRecord, checked: Checked) {
        let refused: BTreeSet<String> = checked
            .findings
            .iter()
            .map(|finding| ledger_key(&finding.item, &finding.slot))
            .collect();
        // A part that keeps one file and holds a file that passes holds:
        // the extra file refused is no shortfall. A part that keeps many
        // is still short of the file refused, so its entry stays.
        let mut holds = BTreeSet::new();
        for (item, slot) in &checked.sound {
            let key = ledger_key(item, slot);
            if refused.contains(&key) {
                if self.keeps_many(item, slot) {
                    continue;
                }
                holds.insert(key);
            }
            if self.repairs().release(item, slot).is_some() {
                self.holds_changed(item);
            }
        }
        let repairing = self.repairs().repairing(&record.id);
        // Every file refused for one part is one finding of it: a landing
        // starts one repair per part, however many files broke it.
        let mut parts: BTreeMap<String, (ItemKey, String, Vec<Finding>)> = BTreeMap::new();
        for finding in checked.findings {
            let key = ledger_key(&finding.item, &finding.slot);
            if holds.contains(&key) {
                continue;
            }
            let part = (finding.item.clone(), finding.slot.clone(), Vec::new());
            parts.entry(key).or_insert(part).2.push(finding);
        }
        let mut seen = BTreeSet::new();
        for (key, (item, slot, findings)) in parts {
            seen.insert(key);
            self.found(record, (&item, &slot), findings);
        }
        // A repair whose part holds now was released above; one whose part
        // was found again was handled with the finding.
        let Some(mut repair) = repairing else {
            return;
        };
        if seen.contains(&repair.key()) {
            return;
        }
        // The repair landed nothing for its part: what it lacked, it
        // still lacks.
        repair.running = false;
        let diffs = repair.last_diffs();
        repair.failures.push(Failure {
            late: false,
            task: record.id.clone(),
            diffs,
        });
        match record.status {
            TaskStatus::Cancelled => self.report(record, repair, (Some(STOPPED.to_owned()), &[])),
            _ => self.next(record, repair),
        }
    }

    /// `findings`, every one found landing `record` for one part: kept on
    /// that part's ledger entry as one failure, and sent for repair or
    /// reported. A task that is a repair of the part (its plan says so, or
    /// the entry lists it) is counted on the entry whatever the entry says
    /// of which task was sent last; any other task starts a fresh loop.
    fn found(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        (item, slot): (&ItemKey, &str),
        findings: Vec<Finding>,
    ) {
        let plan = record
            .landing
            .as_ref()
            .and_then(|landing| landing.items.clone());
        // What the part was first asked for, when this task repairs it.
        let first_ask = plan
            .as_ref()
            .filter(|plan| plan.target.as_ref() == Some(item))
            .filter(|plan| plan.slot.as_deref() == Some(slot))
            .and_then(|plan| plan.repairing.clone());
        let fresh = |asked: Option<String>| -> Result<Repair, String> {
            let agent = plan
                .as_ref()
                .map(|plan| plan.agent.clone())
                .or_else(|| self.maker_of(item))
                .ok_or_else(|| format!("no agent is known to make {item}'s {slot}"))?;
            let asked = asked
                .or_else(|| plan.as_ref().map(|plan| plan.prompt.clone()))
                .unwrap_or_default();
            Ok(Repair {
                item: item.clone(),
                slot: slot.to_owned(),
                agent,
                asked,
                failures: Vec::new(),
                repairs: Vec::new(),
                running: false,
                sha256: None,
                exhausted: false,
                conversation: record.conversation.clone(),
            })
        };
        let held = self.repairs().get(item, slot);
        let listed = held.as_ref().is_some_and(|held| held.sent(&record.id));
        // A repair of an ask since replaced is no repair of the part as it
        // is asked now: it changes nothing and starts nothing.
        let replaced = held.as_ref().is_some_and(|held| {
            first_ask
                .as_deref()
                .is_some_and(|ask| !listed && ask != held.asked)
        });
        if replaced {
            let result = record.result.get_or_insert_with(Default::default);
            result.notes.push(format!(
                "{item}'s {slot} was asked for again since this repair began, so nothing more \
                 is sent for this one."
            ));
            self.save_and_show(record);
            return;
        }
        let repair = match held {
            Some(mut held) if listed || first_ask.is_some() => {
                // Repairing stopped and whoever asked was told: a repair
                // that lands late adds nothing to say.
                if held.exhausted {
                    return;
                }
                if !listed {
                    held.repairs.insert(0, record.id.clone());
                }
                Ok(held)
            }
            // A repair whose entry is gone starts from what was asked
            // first, itself the first of the repairs sent.
            None if first_ask.is_some() => fresh(first_ask).map(|mut repair| {
                repair.repairs.push(record.id.clone());
                repair
            }),
            // A task that is no repair of it asks afresh: a fresh loop.
            _ => fresh(None),
        };
        let mut repair = match repair {
            Ok(repair) => repair,
            Err(why) => {
                let result = record.result.get_or_insert_with(Default::default);
                result.notes.push(format!(
                    "{item}'s {slot} breaks its contract and can't be repaired: {why}."
                ));
                self.save_and_show(record);
                return;
            }
        };
        let (contract, spec, index) = self.part_shape(item, slot);
        let mut told = Vec::new();
        // The fingerprint of the file kept, whichever finding gives it.
        repair.sha256 = findings.iter().find_map(|finding| finding.sha256.clone());
        for finding in findings {
            let mut diffs = diffs(contract, spec.as_ref(), index.as_ref(), &finding.errors);
            for diff in &mut diffs {
                diff.file = finding.file.clone();
            }
            told.extend(diffs);
        }
        // A repair that is not the one still out is recorded and listed;
        // the one out moves the loop on when it lands.
        let out = repair.running && repair.repairs.last() != Some(&record.id);
        repair.failures.push(Failure {
            late: out,
            task: record.id.clone(),
            diffs: told,
        });
        if out {
            return self.repairs().put(repair);
        }
        repair.running = false;
        match self.stalled(record, &repair) {
            Some(why) => self.report(record, repair, (Some(why), &[])),
            None => self.next(record, repair),
        }
    }

    /// Send `repair`'s part for repair once more, or report it when the
    /// cap is reached or the repair can't start.
    fn next(self: &Arc<Self>, record: &mut TaskRecord, mut repair: Repair) {
        // The review of its pictures gets one round of repair.
        if crate::sheet_look::spent(&repair) {
            let why = crate::sheet_look::REVIEW_SPENT.to_owned();
            return self.report(record, repair, (Some(why), &[]));
        }
        // So does a picture that came back as one already made.
        if crate::outputs::alike::spent(&repair) {
            let why = crate::outputs::alike::SPENT.to_owned();
            return self.report(record, repair, (Some(why), &[]));
        }
        // A hooked-up agent's run was continued as far as it goes before
        // its task ended: no repair task follows it.
        if repair.repairs.len() as u32 >= MAX_REPAIRS || crate::run::is_hooked(record) {
            return self.report(record, repair, (None, &[]));
        }
        match self.start_repair(record, &repair) {
            Ok(task) => {
                // A plan in order whose step made the part waits on it.
                self.chain_follows(&record.id, &task);
                repair.repairs.push(task);
                repair.running = true;
                let item = repair.item.clone();
                self.repairs().put(repair);
                self.holds_changed(&item);
            }
            Err(stop) => self.report(record, repair, (Some(stop.why), &stop.held)),
        }
    }

    /// Whether `item`'s part `slot` keeps many files.
    fn keeps_many(&self, item: &ItemKey, slot: &str) -> bool {
        let kinds = self.kinds().ok();
        let found = kinds
            .as_ref()
            .and_then(|(catalog, _)| catalog.slot(item.kind.as_str(), slot));
        found.is_some_and(|part| part.many)
    }

    /// The agent that made `item`, as its record says.
    fn maker_of(&self, item: &ItemKey) -> Option<String> {
        let record = self.store.load_item(item).ok().flatten()?;
        record.provenance.and_then(|provenance| provenance.agent)
    }

    /// The contract `item`'s part `slot` holds to, its animation spec when
    /// it is a sprite, and its index as it is in the project.
    pub(crate) fn part_shape(
        &self,
        item: &ItemKey,
        slot: &str,
    ) -> (
        Option<ContractRef>,
        Option<AnimationSpec>,
        Option<animation::Index>,
    ) {
        let Ok((catalog, _)) = self.kinds() else {
            return (None, None, None);
        };
        let record = self
            .store
            .load_item(item)
            .ok()
            .flatten()
            .unwrap_or_else(|| ItemRecord::new(item.kind.clone(), item.id.clone()));
        let kind = item.kind.as_str();
        let contract = catalog.slot(kind, slot).and_then(|part| part.contract);
        let spec = catalog
            .part_spec(kind, slot, &record.fields)
            .and_then(Result::ok)
            .and_then(|spec| spec.animation());
        let index = spec
            .as_ref()
            .and_then(|_| animation::load_index(&self.project.root, &record, slot))
            .map(|(_, index)| index);
        (contract, spec, index)
    }

    /// What a sprite's repair asks of its frames: the states missing from
    /// its index or short of frames, for the frames they lack; with none,
    /// the frames its findings name (`redo`), drawn again alone
    /// ([`crate::outputs::pixels`]); with none of those either, the whole
    /// part again. Frames named while states are short are found again by
    /// the landing that completes them, and redrawn then.
    pub(crate) fn sprite_ask(
        spec: &AnimationSpec,
        index: Option<&animation::Index>,
        redo: Vec<(String, u32)>,
    ) -> AnimationAsk {
        let owed: Vec<String> = spec
            .states
            .iter()
            .filter(|state| {
                let had = index
                    .and_then(|index| index.states.iter().find(|s| s.name == state.name))
                    .map(|s| s.frames.len());
                had.is_none_or(|had| had < state.frames as usize)
            })
            .map(|state| state.name.clone())
            .collect();
        match owed.is_empty() {
            true => AnimationAsk {
                redo,
                ..AnimationAsk::default()
            },
            false => AnimationAsk {
                states: owed,
                missing: true,
                ..AnimationAsk::default()
            },
        }
    }

    /// Start the repair of `repair`'s part by its agent, told the last
    /// shortfall, on the item and slot it fills, in the conversation
    /// `record` belongs to. Err says why it couldn't start.
    fn start_repair(
        self: &Arc<Self>,
        record: &TaskRecord,
        repair: &Repair,
    ) -> Result<TaskId, Stop> {
        // The media editor, a built-in, comes before any project agent of
        // its id, as a dispatch takes it: it changes the part's file
        // again, on the models that edit its type now
        // ([`crate::media_edit`]).
        let editor = repair.agent == polywright_agents::MEDIA_EDITOR_ID;
        let edit = record
            .landing
            .as_ref()
            .and_then(|landing| landing.edit.as_ref());
        let agent = (!editor)
            .then(|| self.project_specialist(&repair.agent))
            .flatten();
        let (id, definition, file) = match (editor, edit, agent) {
            (true, Some(edit), _) => {
                let definition = self.edit_definition(&edit.path)?;
                (repair.agent.clone(), definition, Some(edit.path.clone()))
            }
            (true, None, _) => {
                return Err("its task named no file to change again".to_string().into());
            }
            (false, _, Some(agent)) => match self.ready(&agent)? {
                Ready::Run(definition) => (agent.id, *definition, None),
                Ready::Hold(_) => {
                    return Err("it waits for a model that can make it".to_string().into());
                }
            },
            (false, _, None) => {
                return Err(format!("there is no agent {:?} any more", repair.agent).into());
            }
        };
        let (item, slot) = (&repair.item, repair.slot.as_str());
        // A sound or clip no connected model was seen to make at the
        // spec's length would be refused at landing again: nothing is
        // spent on it.
        if let Some(refusal) = self.length_refusal(&item.to_string(), (Some(slot), &repair.agent)) {
            let why = Stop::from(refusal.said);
            return Err(Stop {
                held: refusal.held,
                ..why
            });
        }
        let (contract, spec, index) = self.part_shape(item, slot);
        let n = repair.repairs.len() + 1;
        let title = format!("Repair {item}'s {slot} ({n} of {MAX_REPAIRS})");
        let diffs = repair.last_diffs();
        // The editor's model reads its brief as its one prompt: no JSON.
        let task = match editor {
            true => crate::media_edit::repair_brief(&repair.asked, &diffs),
            false => repair_prompt(item, slot, contract, &diffs, &repair.asked),
        };
        let mut args = setup_args(&id, &title, task);
        args.constraints = record.constraints.clone();
        let plan = record
            .landing
            .as_ref()
            .and_then(|landing| landing.items.as_ref());
        args.items = plan
            .map(|plan| plan.from.iter().map(ToString::to_string).collect())
            .unwrap_or_default();
        args.target = Some(item.to_string());
        args.slot = Some(slot.to_owned());
        args.repairing = Some(repair.asked.clone());
        args.file = file;
        // After a change, never the whole part again ([`crate::animate`]).
        let redo = crate::outputs::pixels::redo(&diffs);
        let again = (spec.is_none() && !redo.is_empty()).then(|| AnimationAsk {
            redo: redo.clone(),
            ..AnimationAsk::default()
        });
        let ask = spec.map(|spec| Self::sprite_ask(&spec, index.as_ref(), redo));
        let ask = ask.or(again);
        args.animation = self.repair_ask(record, repair, ask)?;
        let conversation: ConversationId = record
            .conversation
            .clone()
            .or_else(|| repair.conversation.clone())
            .ok_or_else(|| "its task belongs to no conversation".to_string())?;
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let task = self.launch_task(Launch {
            args,
            definition,
            conversation,
            caller: None,
            scout: None,
            context: vec![("project".to_string(), project)],
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })?;
        if editor {
            self.runs_per_file(&task);
        }
        Ok(task)
    }

    /// Repairing `repair`'s part has stopped (`why`, or the cap): tell
    /// whoever asked for it, in detail. In the conversation it was asked
    /// in, the report is posted and the Project Agent takes a turn on it.
    /// The task's card says so too, and the part now reads as breaking its
    /// contract.
    fn report(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        mut repair: Repair,
        (why, held): (Option<String>, &[String]),
    ) {
        repair.exhausted = true;
        repair.running = false;
        let context = self
            .store
            .load_item(&repair.item)
            .ok()
            .flatten()
            .and_then(|item| self.part_context(&item, &repair.slot));
        let kinds = self.kinds().ok();
        let def = kinds
            .as_ref()
            .and_then(|(catalog, _)| catalog.get(repair.item.kind.as_str()));
        let maker = self.editor_maker(record, &repair);
        let text = report_text(
            &repair,
            context.as_ref(),
            why.as_deref(),
            (def, held),
            maker.as_deref(),
        );
        let first = text.lines().next().unwrap_or_default().to_owned();
        let result = record.result.get_or_insert_with(Default::default);
        result.notes.push(first.clone());
        // The part was asked in a conversation, where the Project Agent
        // takes it up; with none, the user hears.
        let home = record
            .conversation
            .clone()
            .or_else(|| repair.conversation.clone());
        let posted = home.is_some_and(|id| self.post_report(&id, REPORT_LEAD, &text));
        if !posted {
            self.warn(first);
        }
        self.save_and_show(record);
        let item = repair.item.clone();
        self.repairs().put(repair);
        self.holds_changed(&item);
    }

    /// Post `text` in the conversation `id` and give the Project Agent a
    /// turn on it, told it after `lead`; false when the conversation isn't
    /// open.
    pub(crate) fn post_report(
        self: &Arc<Self>,
        id: &ConversationId,
        lead: &str,
        text: &str,
    ) -> bool {
        let next = {
            let mut state = self.state();
            if !state.conversations.contains_key(id) {
                return false;
            }
            let conversation = conversation(&mut state, id);
            self.post(
                id,
                conversation,
                Role::System,
                MessageContent::Notice {
                    text: text.to_owned(),
                    tone: NoticeTone::Warning,
                },
            );
            conversation
                .queue
                .push_back(Queued::from(format!("{lead}\n\n{text}")));
            self.decide(&mut state, id)
        };
        self.resume(id, next);
        true
    }

    /// `slice`, each part of an item the ledger holds read as its repair
    /// stands: being made while a repair runs (a part with no file yet is
    /// listed so), breaking its contract once repairing stopped on the file
    /// that is there. A file replaced since reads as it is.
    pub(crate) fn with_holds(&self, mut slice: ModelSlice) -> ModelSlice {
        match &mut slice {
            ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => self.hold_item(item),
            ModelSlice::Collection { items } => {
                items.iter_mut().for_each(|item| self.hold_item(item))
            }
            _ => {}
        }
        slice
    }

    /// [`Self::with_holds`] of one item.
    pub(crate) fn hold_item(&self, item: &mut SliceItem) {
        let Ok(key) = ItemKey::parse(&item.key) else {
            return;
        };
        for repair in self.repairs().of_item(&key) {
            let status = match (repair.running, repair.exhausted) {
                (true, _) => PartStatus::Pending,
                (false, true) => PartStatus::Invalid,
                (false, false) => continue,
            };
            match item.parts.iter_mut().find(|part| part.slot == repair.slot) {
                Some(part) => {
                    // Once repairing stopped, only the file kept breaking
                    // its contract reads so: one replaced since, or one the
                    // repair never touched, reads as it is.
                    let same = repair.sha256.is_some() && repair.sha256 == part.sha256;
                    if status == PartStatus::Pending || same {
                        part.status = status;
                    }
                }
                None if status == PartStatus::Pending => item.parts.push(SlicePart {
                    slot: repair.slot.clone(),
                    status,
                    ..SlicePart::default()
                }),
                None => {}
            }
        }
    }
}

mod stalled;

#[cfg(test)]
mod tests;
